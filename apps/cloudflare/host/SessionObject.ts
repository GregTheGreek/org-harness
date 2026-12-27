import { DurableObject } from 'cloudflare:workers'
import agentModule from './agent.wasm'
import organizationModule from './organization.wasm'
import * as Alarm from '../src/Alarm.ts'
import * as Review from '../src/Review.ts'
import * as History from '../src/History.ts'
import * as Chat from '../src/Chat.ts'
import * as Engine from '../src/Engine.ts'
import * as Hand from '../src/Hand.ts'
import type * as HandControl from '../src/HandControl.ts'
import { HostCells } from 'nanocode-ts'
import * as LoaderCells from 'nanocode-ts/cloudflare/loader-cells'
import * as Procedure from './Procedure.ts'
import * as SourceTurn from './SourceTurn.ts'
import * as Standing from './Standing.ts'
import * as Host from './Host.ts'
import type { Admitted, Env, Setup } from './Host.ts'
import * as GitHub from './GitHub.ts'
import * as Images from './Images.ts'
import * as GitHubPush from './GitHubPush.ts'
import * as Model from './Model.ts'

type Active = { request: string; abort: AbortController; chat?: Awaited<ReturnType<typeof Chat.create>> }
type TaskRun = Admitted & ({ state: 'due' | 'sent' } | { state: 'settling'; error: string | null })
/** What a running chat turn holds only in memory, stored so a new instance of the object can resume the turn after a restart. */
type TurnHost = { turn?: Chat.TurnHandoff; until_ms: number; machine?: string; sender?: string; wake?: { request: string; text: string; url: string } }
/** The tail of a machine command's output the agent sees; the omitted head is counted. */
const execOutputChars = 50_000
/** The host's HTTP origin from a hand URL. */
const hostOrigin = (hand: string) => { const url = new URL(hand); url.protocol = url.protocol === 'ws:' ? 'http:' : 'https:'; return url.origin }
const taskIdentity = (run: Admitted) => JSON.stringify([run.binding, run.event, run.attempt, run.request, run.prompt])

export class SessionObject extends DurableObject<Env> {
  #schedule = Alarm.create({ storage: this.ctx.storage, module: organizationModule, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes,
    taskPending: transaction => this.#taskPending(transaction) })
  #review: Promise<ReturnType<typeof Review.create>> | undefined
  #chat: ReturnType<typeof Chat.create> | undefined
  #active: Active | undefined
  #hand: Hand.create.ReturnType | undefined
  #handLive = false
  /** Chat turns still running in this object. The machine's idle release waits for them. */
  #busy = 0
  /** The hand URL while the current turn's sender may use the development machine. */
  #machineUrl: string | undefined
  /** The member who sent the current turn's message. A push from that turn uses their GitHub account. */
  #sender: string | undefined
  /** The sender's connected GitHub login, read when their message arrives. */
  #senderGithub: string | null = null
  /** The private chat turn after which the host continues with the machine the agent just attached. */
  #continuation: { identity: Chat.Identity; after: string; url: string; sender: string | undefined } | undefined
  #lastSend: { identity: Chat.Identity; request: string } | undefined
  /** The message whose turn first decides whether to wake a development machine, and the text the decision reads. */
  #wake: { request: string; text: string; url: string } | undefined

  async #setup(): Promise<Setup> {
    const setup = await this.ctx.storage.get<Setup>('hostSetup')
    if (!setup) throw new Error('Session is not provisioned')
    return setup
  }
  #options(setup: Setup) {
    return { module: organizationModule, agentModule, storage: this.ctx.storage, organization: Host.organization(this.env), binding: setup.binding,
      limits: Host.limits, sqlValueBytes: Host.sqlValueBytes, policy: Host.chatPolicy,
      configuration: { scope: setup.binding.session, session_id: setup.binding.session, ...Model.configuration(this.env, setup) } }
  }
  /** The session's hand attachment. Only a development machine attaches one; the grant and lease live in this object's storage. */
  #attachment() {
    return this.#hand ??= Hand.create({ module: organizationModule, storage: this.ctx.storage, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes,
      organization: Host.organization(this.env), timeoutMs: Host.handPolicy.timeout_ms })
  }
  /** Chat options that carry the hand while one is attached and ready. Session.connect reads `hand` at the start of each turn.
   * `inline` marks a turn the host cannot continue, a space reply or a task turn: a machine it attaches is reached through dev_machine_exec. */
  #handOptions(connection: NonNullable<Chat.create.Options['connection']>, inline: boolean): Pick<Chat.create.Options, 'connection' | 'cells'> {
    if (!this.env.LOADER || !Host.devMachine(this.env)) return { connection }
    // The machine's attachment outlives a turn: the runtime disposes its remote when a turn ends, but only revoke, expiry or a failed call close it.
    const remote: Hand.create.ReturnType['remote'] = async provider => ({ ...await this.#hand!.remote(provider), dispose: async () => {} })
    const live = () => this.#handLive && this.#hand ? { bind: this.#hand.bind, remote } : undefined
    const machine = () => !this.#handLive && this.#machineUrl ? { attach: (fresh: boolean, signal: AbortSignal) => this.#attachMachine(this.#machineUrl!, fresh, signal) } : undefined
    const exec = () => inline && !this.#handLive && this.#machineUrl ? { run: (cmd: string, workdir: string | undefined, signal: AbortSignal) => this.#exec(cmd, workdir, signal) } : undefined
    const push = () => {
      const app = GitHubPush.app(this.env)
      if (!app?.privateKey || !this.#sender) return undefined
      const sender = this.#sender, url = this.#machineUrl
      return { repository: app.repository, login: this.#senderGithub,
        run: this.#handLive && url ? (signal: AbortSignal) => this.#push(sender, url, signal) : undefined }
    }
    return { connection: Object.defineProperties(connection, { hand: { get: live, enumerable: true }, machine: { get: machine, enumerable: true }, exec: { get: exec, enumerable: true }, push: { get: push, enumerable: true } }),
      cells: HostCells.create({ evaluate: LoaderCells.create({ loader: this.env.LOADER }) }) }
  }
  /** The agent's own request for a development machine. A private chat continues in a new turn that has the machine's shell. */
  async #attachMachine(url: string, fresh: boolean, signal: AbortSignal): Promise<string> {
    const { binding } = await this.#setup()
    const { name, record } = await Host.machine(this.env).machineAuto(binding.session, url, fresh)
    signal.throwIfAborted()
    if (record.state !== 'Attached' || record.session !== binding.session)
      return `No development machine could be attached now${name ? ` (${name} is ${record.state})` : ''}${record.reason ? `: ${record.reason}` : ''}. Say so plainly, and do not ask the person to run anything.`
    const which = `The development machine ${name} is attached as the \`workbench\` hand; name it when you report work on it.`
    const space = binding.context.scope.principal.startsWith('space:')
    if (space || this.#active)
      return `${which} Its shell tools reach you at the next ${this.#active ? 'turn of this task' : 'message in this space'}; until then run commands on it in this reply with dev_machine_exec, which starts in ~/work/remorse.`
    if (this.#lastSend) this.#continuation = { identity: this.#lastSend.identity, after: this.#lastSend.request, url, sender: this.#sender }
    return `${which} End this reply now in one short sentence: the host continues the request at once in a new turn that has its shell.`
  }
  /** One command on the machine attached in this space reply, as the agent user. A lost reply is reported, never run again. */
  async #exec(cmd: string, workdir: string | undefined, signal: AbortSignal): Promise<string> {
    const { binding } = await this.#setup()
    const script = 'cd -- "${2:-$HOME/work/remorse}" || exit 125\nexec bash -lc "$1" 2>&1'
    let result: { exitCode: number; stdout: string } | null
    try { result = await Host.machine(this.env).machineRun(binding.session, ['sudo', '-n', '-u', 'agent', '-H', '--', 'sh', '-c', script, 'exec', cmd, workdir ?? ''], Host.handPolicy.exec_timeout_ms) }
    catch (error) {
      console.error('machine command outcome unknown:', error instanceof Error ? error.message.slice(0, 200) : 'error')
      return 'The command may or may not have run: the call failed or passed five minutes. Check its effects before running it again.'
    }
    signal.throwIfAborted()
    if (!result) return 'No development machine is attached to this conversation. Call dev_machine_attach first.'
    const output = result.stdout.length > execOutputChars
      ? `[first ${result.stdout.length - execOutputChars} characters omitted]\n${result.stdout.slice(-execOutputChars)}` : result.stdout
    return `exit ${result.exitCode}\n${output}`
  }
  /**
   * Pushes the machine's commits to GitHub as `sender`. The machine gets a one-use grant for a temporary branch, never the
   * member's token, and the grant is revoked once the push returns. The host then publishes the branch to master as the
   * App's bot with the sender as co-author. A lost reply is reported, never run again.
   */
  async #push(sender: string, handUrl: string, signal: AbortSignal): Promise<string> {
    const { binding } = await this.#setup()
    const settings = GitHubPush.app(this.env)!
    const github = Host.github(this.env)
    const granted = await github.githubGrant(sender)
    signal.throwIfAborted()
    if (!granted) return 'The person who sent this message has not connected GitHub, or their connection lapsed. Ask them to connect GitHub in Settings, then push again. Do not push another way.'
    const url = new URL(`/hand/git/${granted.grant}/${settings.repository}.git`, handUrl)
    url.protocol = url.protocol === 'ws:' ? 'http:' : 'https:'
    let result: { exitCode: number; stdout: string } | null
    try { result = await Host.machine(this.env).machineRun(binding.session, GitHubPush.command(url.toString(), granted.ref)) }
    catch (error) {
      console.error('push outcome unknown:', error instanceof Error ? error.message.slice(0, 200) : 'error')
      return `The push may or may not have reached GitHub. Compare \`git ls-remote origin master\` with HEAD before pushing again.`
    }
    finally { await github.githubRevoke(granted.grant) }
    if (!result) return 'No development machine is attached to this conversation, so nothing was pushed.'
    const output = result.stdout.trim()
    if (result.exitCode !== 0) return `Nothing was pushed (exit ${result.exitCode}).${output ? `\n${output}` : ''}`
    let published: Awaited<ReturnType<typeof github.githubPublish>>
    try { published = await github.githubPublish(sender, granted.ref) }
    catch (error) { return `Nothing reached master. ${error instanceof Error ? error.message.slice(0, 300) : ''}`.trim() }
    // GitHub made new commits, so the checkout moves to them; a failure here leaves master correct and the checkout behind.
    const settled = await Host.machine(this.env).machineRun(binding.session, GitHubPush.settle(published.pushed)).catch(() => null)
    const lines = published.commits.map(commit => `${commit.sha.slice(0, 9)} ${commit.subject}`).join('\n')
    return `Pushed to ${settings.repository} master by @${granted.login}, authored by the Remorse agent with @${granted.login} as co-author, signed by GitHub:\n${lines}` +
      (settled?.exitCode === 0 ? '' : '\nThe checkout was not moved to the new master: run `git fetch origin master && git reset --hard FETCH_HEAD` before more work.')
  }
  async #handReady() {
    this.#handLive = !!this.#hand && await this.#hand.ready().then(() => true, () => false)
    return this.#handLive
  }
  async #handControl(command: { op: 'inspect' } | { op: 'issue'; expires_at_ms: number } | { op: 'revoke' }) {
    const setup = await this.#setup()
    const hand = this.#attachment()
    const identity: HandControl.Identity = { scope: setup.binding.context.scope, session: setup.binding.session }
    const policy: HandControl.Policy = { provider: setup.provider, workbench: Host.handWorkbench, development: Host.devMachine(this.env)?.development ?? null, max_lease_ms: Host.handPolicy.max_lease_ms }
    await hand.bind(setup.binding)
    const current = await hand.control(identity, policy, { op: 'inspect' }) as { view: { review: string }; grant: null }
    if (command.op === 'inspect') return current
    return await hand.control(identity, policy, { ...command, review: current.view.review }) as { view: unknown; grant: unknown }
  }
  /** Issues the one-use grant for the development machine. Only the machine lifecycle calls this; the grant goes to the machine, never to a client. */
  async handIssue(expiresAtMs: number): Promise<string> {
    const { grant } = await this.#handControl({ op: 'issue', expires_at_ms: expiresAtMs })
    if (!grant) throw new Error('Hand grant was not issued')
    return JSON.stringify(grant)
  }
  /** Whether the attached hand is ready. Only a turn decides whether it uses the hand. */
  async handReady(): Promise<boolean> { return !!this.#hand && await this.#hand.ready().then(() => true, () => false) }
  async handRevoke(): Promise<void> {
    this.#handLive = false
    await this.#handControl({ op: 'revoke' })
  }
  async handBusy(): Promise<boolean> { return this.#busy > 0 }
  async handView(): Promise<unknown> { return (await this.#handControl({ op: 'inspect' })).view }
  /** The hand's connection. The Worker routes `/hand/<session>` here only for the session the machine is attaching or attached to. */
  override async fetch(request: Request): Promise<Response> {
    if (!Host.devMachine(this.env)) return new Response('Not found', { status: 404 })
    return this.#attachment().fetch(request)
  }
  /**
   * Stores the registered binding one time and returns the stored setup. A session never changes its binding or
   * model selection: `setup`'s model applies only to a new session, and an existing one keeps the model it started with.
   */
  async provision(setup: Setup): Promise<Setup> {
    Model.configuration(this.env, setup)
    return await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<Setup>('hostSetup')
      if (!current) { await transaction.put('hostSetup', setup); return setup }
      if (JSON.stringify(current.binding) !== JSON.stringify(setup.binding) || current.provider !== setup.provider)
        throw new Error('Session binding is immutable')
      return current
    })
  }
  #history() {
    return History.create({ module: organizationModule, storage: this.ctx.storage, organization: Host.organization(this.env),
      chat: true, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes })
  }
  #storedChat() {
    return Engine.bind({ module: organizationModule, storage: this.ctx.storage, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes }, 'chat')
  }
  async receipt(binding: Setup['binding'], request: string) {
    const setup = await this.#setup()
    if (JSON.stringify(setup.binding) !== JSON.stringify(binding)) throw new Error('Session binding changed')
    const identity = { scope: binding.context.scope, session: binding.session }
    const command = { op: 'receipt' as const, request }
    const { execute } = this.#storedChat()
    const check = () => Chat.authorizeTurn(Host.organization(this.env), execute, identity)
    // A turn left by a lost instance resumes through the chat, never settles under a throwaway process.
    if (!this.#chat && await this.ctx.storage.get('chatTurn')) await this.#open()
    if (!this.#chat) await check()
    if (this.#chat) return (await (await this.#chat).control(identity, command)).conversation
    const result = execute({ op: 'control', identity, process: crypto.randomUUID(), policy: Host.chatPolicy, active: null, command }) as { conversation: unknown }
    await check()
    return result.conversation
  }
  async learnProcedure(binding: Setup['binding'], command: unknown) {
    const setup = await this.#setup()
    if (JSON.stringify(setup.binding) !== JSON.stringify(binding)) throw new Error('Session binding changed')
    return Procedure.run(this.ctx.storage, this.env, setup, this.#storedChat().execute, command)
  }
  async procedureEvidence(binding: Setup['binding'], read: unknown) {
    const setup = await this.#setup()
    if (JSON.stringify(setup.binding) !== JSON.stringify(binding)) throw new Error('Session binding changed')
    return Procedure.evidence(this.env, setup, this.#storedChat().execute, read)
  }
  async installBranch(binding: Setup['binding'], evidence: unknown) {
    const { execute } = this.#storedChat()
    return execute({ op: 'install_branch', binding, evidence })
  }
  async branchEvidence(binding: Setup['binding'], command: unknown) {
    const setup = await this.#setup()
    const { execute } = this.#storedChat()
    return execute({ op: 'branch_evidence', images: [...(await this.attachedImages()).keys()], binding, selection: { provider: setup.provider, model: setup.model }, command })
  }
  async recoveryEvidence(binding: Setup['binding']) {
    const setup = await this.#setup()
    const { execute } = this.#storedChat()
    return execute({ op: 'recovery_evidence', binding, selection: { provider: setup.provider, model: setup.model } })
  }
  async attentionDigest(attempt: string, target: SourceTurn.Target, revision?: number) {
    const command = SourceTurn.bind(this.env, 'attention', Host.taskMember)
    const check = async () => {
      const reply = await command<{ authorized?: boolean }>({ op: 'check', attempt, target })
      if (reply.authorized !== true) throw new Error('Attention read refused')
    }
    await check()
    const setup = await this.#setup()
    const { execute } = Engine.bind(this.#options(setup), 'chat')
    const { binding, provider, model } = setup
    const result = execute({ op: 'attention_digest', target, binding, selection: { provider, model }, revision })
    await check()
    return result
  }
  async readHistory(read: unknown) {
    const setup = await this.ctx.storage.get<Setup>('hostSetup')
    if (!setup) return { success: false, output: 'Session is not provisioned' }
    const history = this.#history()
    await history.bind(setup.binding)
    return history.read(read)
  }
  #open() {
    return this.#chat ??= (async () => {
      const setup = await this.#setup()
      const prior = await this.ctx.storage.get<TurnHost>('chatTurn')
      const local = this.#history()
      return Chat.create({ ...this.#options(setup), routing: 'configured', toolQuestions: true, handoff: prior?.turn,
        armResearch: () => this.#armConversation(),
        standingPlan: plan => Standing.plan(this.env, setup.binding, plan),
        takeImages: (request, ids) => this.#takeImages(request, ids),
        // A space's agent never uses a member's connectors.
        ...this.#handOptions({ ...(setup.binding.context.scope.principal.startsWith('space:') ? {} : GitHub.connection(this.env, this.ctx.storage)), history: {
          bind: local.bind,
          read: async ({ target_session, read }, signal) => {
            signal.throwIfAborted()
            const result = target_session === setup.binding.session
              ? await local.read(read)
              : await Host.session(this.env, target_session).readHistory(read)
            signal.throwIfAborted()
            return result
          },
        } }, setup.binding.context.scope.principal.startsWith('space:')),
        dispatch: Model.dispatch(this.env),
        // The decision model and a waking machine can take from seconds to minutes, so the turn waits for them, not the send.
        beforeTurn: async (request, resumed) => {
          if (resumed) {
            if (prior?.turn?.request !== request) throw new Error('Lost turn context')
            this.#machineUrl = Host.devMachine(this.env) ? prior.machine : undefined
            this.#sender = prior.sender
            this.#wake = prior.wake
            await this.#restoreTurn(request)
          }
          const wake = this.#wake
          if (wake?.request !== request) return
          this.#wake = undefined
          await Host.autoHand(this.env, setup.binding.session, wake.url, wake.text)
          await this.#handReady()
        },
        waitUntil: (work, turn) => {
          this.#busy++
          const context = prior?.turn && turn?.request === prior.turn.request ? prior : {
            ...(this.#machineUrl ? { machine: this.#machineUrl } : {}),
            ...(this.#sender ? { sender: this.#sender } : {}),
            ...(this.#wake ? { wake: this.#wake } : {}),
          }
          const marked = turn && this.#markTurn({ ...context, turn, until_ms: turn.deadline_ms }).catch(error => console.error('chat turn marker not stored:', error instanceof Error ? error.message.slice(0, 300) : 'error'))
          this.ctx.waitUntil(work.finally(async () => {
            await marked
            if (this.#busy === 1) await this.#markTurn(null).catch(error => console.error('chat turn marker not cleared:', error instanceof Error ? error.message.slice(0, 300) : 'error'))
            // The idle period of an automatic attachment starts when the session's last turn ends.
            if (--this.#busy === 0 && this.#handLive) await Host.machine(this.env).machineTouch(setup.binding.session).catch(() => {})
            const next = this.#continuation
            this.#continuation = undefined
            if (next && this.#busy === 0) await this.converse(next.identity, { op: 'send', request: 'org-machine-' + crypto.randomUUID(), after: next.after, acknowledge: null,
              prompt: 'The development machine is attached now. Continue my previous request with it.' }, { machine: next.url, sender: next.sender })
              .catch(error => console.error('machine continuation not sent:', error instanceof Error ? error.message.slice(0, 300) : 'error'))
            await this.#drainConversation()
            // A turn may have recorded and started a task; the scheduler picks it up now.
            await Host.directory(this.env).wake(this.#machineUrl && hostOrigin(this.#machineUrl)).catch(() => {})
          }))
        } })
    })().catch(error => { this.#chat = undefined; throw error })
  }
  /**
   * Stores what the running turn holds in memory and keeps the alarm due while it runs, or clears both when `host` is null.
   * After a release or any other restart, the next alarm or command resumes the turn from the SDK's saved session.
   */
  async #markTurn(host: TurnHost | null) {
    await this.ctx.storage.transaction(async transaction => {
      if (host) {
        await transaction.put('chatTurn', host)
        await this.#schedule(transaction, { op: 'task_ready' })
      } else {
        await transaction.delete('chatTurn')
        if (!await this.#taskPending(transaction)) await this.#schedule(transaction, { op: 'task_drained' })
      }
    })
  }
  /** Prepares a resumed turn: the sender's GitHub login, and the development machine it was using, attached again. */
  async #restoreTurn(request: string) {
    const { binding } = await this.#setup()
    const sender = this.#sender
    this.#senderGithub = sender && GitHubPush.app(this.env)
      ? (await Host.github(this.env).githubAccount(sender).catch(() => null))?.login ?? null : null
    if (this.#wake?.request === request || !this.#machineUrl) return
    // The machine's hand connection ended with the old instance. A machine still held for this session attaches again with a new grant.
    try {
      const { machines } = await Host.machine(this.env).machineView()
      if (machines.some(held => held.session === binding.session && held.state !== 'Hibernated'))
        await Host.machine(this.env).machineAuto(binding.session, this.#machineUrl)
    } catch (error) {
      console.error('development machine not attached again:', error instanceof Error ? error.message.slice(0, 300) : 'error')
    }
    await this.#handReady()
  }
  /** Resumes the chat turn a lost instance of this object was running, if one is still open. A failure retries at the next alarm until the turn's deadline. */
  async #resumeTurn() {
    const host = await this.ctx.storage.get<TurnHost>('chatTurn')
    if (this.#busy || !host) return
    try {
      if (await (await this.#open()).resume() || this.#busy) return
    } catch (error) {
      console.error('chat turn not resumed:', error instanceof Error ? error.message.slice(0, 300) : 'error')
      if (Date.now() < host.until_ms) return
    }
    if (!this.#busy) await this.#markTurn(null)
  }
  #reviewer() {
    return this.#review ??= this.#setup().then(setup => Review.create({
      ...this.#options(setup), dispatch: Model.dispatch(this.env), schedule: this.#schedule,
      evidence: read => Host.session(this.env, read.session).reviewEvidence(read),
    })).catch(error => { this.#review = undefined; throw error })
  }
  async reviewEvidence(read: Review.EvidenceRequest): Promise<unknown> {
    return (await this.#reviewer()).evidence(read)
  }
  async review(identity: Chat.Identity, command: Review.Command) {
    const result = await (await this.#reviewer()).control(identity, command)
    // An explicit enable, retry or pause through the API replaces the default from then on.
    if (command.op === 'enable' || command.op === 'retry' || command.op === 'pause') await this.ctx.storage.put('reviewDefault', command.op === 'pause' ? 'paused' : 'explicit')
    return result
  }
  /**
   * Runs one chat command. `options.machine` is the hand URL when the sender may use the development machine: the owner in a private
   * chat, or any contributor in a space. A space's turn without it gets no hand or machine tool.
   * `options.wake` is the sender's text that decides, at the start of the turn, whether to wake a machine for it.
   */
  async converse(identity: Chat.Identity, command: Chat.Command, options: { machine?: string | undefined; wake?: string; sender?: string | undefined; images?: Images.Image[] } = {}) {
    if (command.op === 'send') {
      this.#machineUrl = Host.devMachine(this.env) ? options.machine : undefined
      this.#sender = options.sender
      // A failed read leaves the agent told the sender is not connected; github_push still checks the real connection.
      this.#senderGithub = options.sender && GitHubPush.app(this.env)
        ? (await Host.github(this.env).githubAccount(options.sender).catch(() => null))?.login ?? null : null
      this.#wake = this.#machineUrl && options.wake !== undefined ? { request: command.request, text: options.wake, url: this.#machineUrl } : undefined
      this.#lastSend = { identity, request: command.request }
      if (identity.scope.principal.startsWith('space:') && !options.machine) this.#handLive = false
      else await this.#handReady()
    }
    const queue = command.op === 'queue' ? (command.command as { op: string }).op : undefined
    const chat = await this.#open()
    if (queue === 'send_next' && this.#busy) await this.#armConversation()
    const { images } = options
    let result
    if (command.op === 'send' && images) {
      result = await chat.control(identity, { ...command, images: images.map(Images.dataUrl) }, undefined,
        fresh => this.#attachImages(command.request, images, fresh))
    } else if (command.op === 'queue' && (images?.length || queue === 'delete')) {
      const { request } = command.command as { request: string }
      result = await chat.control(identity, { ...command, images: (images ?? []).map(image => image.id) }, undefined, () => {
        const sql = this.#pendingImages()
        if (queue === 'delete') sql.exec('DELETE FROM chat_queued_images WHERE request = ?', request)
        else images?.forEach((image, ord) => sql.exec(
          'INSERT INTO chat_queued_images (request, ord, id, type, bytes) VALUES (?, ?, ?, ?, ?)', request, ord, image.id, image.type, image.bytes))
      })
    } else {
      result = await chat.control(identity, command)
    }
    if (queue === 'promote') await this.resumeConversation()
    if (command.op === 'read' && await this.ctx.storage.get('chatBlocked'))
      return { ...result, host: { ...result.host as object, continuation: 'review_required' } }
    if (command.op === 'send') this.ctx.waitUntil(this.#reviewByDefault(identity).catch(error =>
      console.error('default chat review not armed:', error instanceof Error ? error.message.slice(0, 300) : 'error')))
    return result
  }
  /** Every private chat is reviewed with Host.reviewPolicy unless someone set its review explicitly. A review left incomplete
   * resumes at the member's next message while the chat's lifetime budget lasts; the budget itself never renews. */
  async #reviewByDefault(identity: Chat.Identity) {
    const { binding } = await this.#setup()
    // A space's agent shares this method; task turns never send through it, and the review refuses task sessions anyway.
    if (binding.context.scope.principal.startsWith('space:')) return
    const mode = await this.ctx.storage.get<'on' | 'explicit' | 'paused'>('reviewDefault')
    if (mode === 'explicit' || mode === 'paused') return
    const reviewer = await this.#reviewer(), policy = Host.reviewPolicy
    const state = await reviewer.control(identity, { op: 'read' }) as { revision: number; attempts: number; requests: number; pending: unknown[]; phase: { status: string; attempt?: string } }
    if (state.phase.status === 'paused' && mode === undefined) {
      await reviewer.control(identity, { op: 'enable', revision: state.revision, policy })
      await this.ctx.storage.put('reviewDefault', 'on')
    } else if (state.phase.status === 'incomplete' && mode === 'on' && state.phase.attempt && state.attempts < policy.attempts
      && state.requests < policy.requests && state.pending.length < policy.proposals)
      await reviewer.control(identity, { op: 'retry', revision: state.revision, acknowledge: state.phase.attempt, policy })
  }
  // Images members attached to the chat's messages (see Images.store). `seq` is a space message's place in the space,
  // and `delivered` marks the images a space reply has received.
  #pendingImages() {
    const sql = this.ctx.storage.sql
    sql.exec('CREATE TABLE IF NOT EXISTS chat_queued_images (request TEXT NOT NULL, ord INTEGER NOT NULL, id TEXT NOT NULL, type TEXT NOT NULL, bytes BLOB NOT NULL, PRIMARY KEY (request, ord))')
    return sql
  }
  #takeImages(request: string, ids: string[]): string[] {
    const sql = this.#pendingImages()
    const rows = sql.exec<{ id: string; type: string; bytes: ArrayBuffer }>(
      'SELECT id, type, bytes FROM chat_queued_images WHERE request = ? ORDER BY ord', request).toArray()
    if (rows.length !== ids.length || rows.length > Host.imagePolicy.images ||
        rows.some((row, i) => row.id !== ids[i] || row.bytes.byteLength > Host.imagePolicy.bytes))
      throw new Error('Queued images missing or outside current limits')
    const images = rows.map(row => ({ ...row, bytes: new Uint8Array(row.bytes) }))
    this.#attachImages(request, images, true)
    sql.exec('DELETE FROM chat_queued_images WHERE request = ?', request)
    return images.map(Images.dataUrl)
  }
  #images() {
    const sql = this.ctx.storage.sql
    sql.exec('CREATE TABLE IF NOT EXISTS chat_images (id TEXT PRIMARY KEY, type TEXT NOT NULL, bytes BLOB NOT NULL)')
    sql.exec('CREATE TABLE IF NOT EXISTS chat_attached (request TEXT NOT NULL, ord INTEGER NOT NULL, id TEXT NOT NULL, seq INTEGER, delivered INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (request, ord))')
    return sql
  }
  /** Attaches `images` to message `request` once. A message sent again must carry the same images. */
  async attachImages(request: string, images: Images.Image[], seq: number): Promise<void> {
    this.ctx.storage.transactionSync(() => this.#attachImages(request, images, true, seq))
  }
  #attachImages(request: string, images: Images.Image[], fresh: boolean, seq?: number) {
    const sql = this.#images()
    const known = sql.exec<{ id: string }>('SELECT id FROM chat_attached WHERE request = ? ORDER BY ord', request).toArray().map(row => row.id)
    if (!fresh || known.length) {
      if (known.join() !== images.map(image => image.id).join()) throw new Error('A sent message keeps its images.')
      return
    }
    images.forEach((image, ord) => {
      sql.exec('INSERT OR IGNORE INTO chat_images (id, type, bytes) VALUES (?, ?, ?)', image.id, image.type, image.bytes)
      sql.exec('INSERT INTO chat_attached (request, ord, id, seq) VALUES (?, ?, ?, ?)', request, ord, image.id, seq ?? null)
    })
  }
  /** Image IDs by message, for the messages that have images. */
  async attachedImages(): Promise<Map<string, string[]>> {
    const attached = new Map<string, string[]>()
    for (const { request, id } of this.#images().exec<{ request: string; id: string }>('SELECT request, id FROM chat_attached ORDER BY request, ord'))
      attached.set(request, [...attached.get(request) ?? [], id])
    return attached
  }
  async image(id: string): Promise<Images.Image | null> {
    const row = this.#images().exec<{ type: string; bytes: ArrayBuffer }>('SELECT type, bytes FROM chat_images WHERE id = ?', id).toArray()[0]
    return row ? { id, type: row.type, bytes: new Uint8Array(row.bytes) } : null
  }
  /** The newest `limit` images on space messages up to `seq` that no reply has received, oldest first. */
  async undeliveredImages(seq: number, limit: number): Promise<(Images.Image & { seq: number; ord: number })[]> {
    return this.#images().exec<{ id: string; type: string; bytes: ArrayBuffer; seq: number; ord: number }>(`SELECT seq, ord, id, type, bytes FROM (SELECT a.seq, a.ord, i.id, i.type, i.bytes
      FROM chat_attached a JOIN chat_images i ON i.id = a.id WHERE a.delivered = 0 AND a.seq <= ? ORDER BY a.seq DESC, a.ord DESC LIMIT ?) ORDER BY seq, ord`, seq, limit)
      .toArray().map(row => ({ seq: row.seq, ord: row.ord, id: row.id, type: row.type, bytes: new Uint8Array(row.bytes) }))
  }
  async imagesDelivered(selected: { seq: number; ord: number; id: string }[]): Promise<void> {
    this.ctx.storage.transactionSync(() => {
      const sql = this.#images()
      for (const { seq, ord, id } of selected)
        sql.exec('UPDATE chat_attached SET delivered = 1 WHERE seq = ? AND ord = ? AND id = ?', seq, ord, id)
    })
  }
  /** Erases everything this object stores: transcript, images, memory review, hand grant and lease, and alarm. The Worker calls it only after the organization deleted the session. */
  async erase(): Promise<void> {
    this.#active?.abort.abort()
    const chat = this.#chat
    this.#chat = undefined
    this.#review = undefined
    this.#hand = undefined
    this.#handLive = false
    await chat?.then(open => open.dispose(), () => {})
    await this.ctx.storage.deleteAlarm()
    await this.ctx.storage.deleteAll()
  }
  /** Accepts one admitted task turn. A task keeps its session, so each new task event arrives here. `origin` is the host's address for the machine. */
  async startTask(run: Admitted, origin?: string): Promise<void> {
    const setup = await this.#setup()
    if (JSON.stringify(setup.binding) !== JSON.stringify(run.binding)) throw new Error('Task binding does not match this session')
    await this.ctx.storage.transaction(async transaction => {
      const known = await transaction.get<Admitted>(`taskIdentity:${run.request}`)
      if (known) {
        if (taskIdentity(known) !== taskIdentity(run)) throw new Error('Task request identity is immutable')
        return
      }
      if (await transaction.get('taskRun')) throw new Error('Previous task execution or settlement is still pending')
      await transaction.put(`taskIdentity:${run.request}`, run)
      await transaction.put<TaskRun>('taskRun', { ...run, state: 'due' })
      if (origin) await transaction.put('taskOrigin', origin)
      await this.#schedule(transaction, { op: 'task_ready' })
    })
  }
  async settleTask(run: Admitted, error: string): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      const known = await transaction.get<Admitted>(`taskIdentity:${run.request}`)
      if (known && taskIdentity(known) !== taskIdentity(run)) throw new Error('Task request identity is immutable')
      const current = await transaction.get<TaskRun>('taskRun')
      if (current && current.request !== run.request) {
        if (!known) throw new Error('Another task execution or settlement is still pending')
        await transaction.put(`taskAck:${run.request}`, run)
      } else if (!current && known) {
        await transaction.put(`taskAck:${run.request}`, run)
      } else {
        if (current && taskIdentity(current) !== taskIdentity(run)) throw new Error('Task request identity is immutable')
        if (!known) await transaction.put(`taskIdentity:${run.request}`, run)
        if (current?.state !== 'settling') await transaction.put<TaskRun>('taskRun', { ...run, state: 'settling', error })
      }
      await this.#schedule(transaction, { op: 'task_ready' })
    })
    const active = this.#active
    if (active?.request === run.request) {
      active.abort.abort()
      if (active.chat) this.ctx.waitUntil(active.chat.dispose())
    }
  }
  async #notifyTask(run: Admitted): Promise<void> {
    await Host.directory(this.env).taskDone(run.binding.session, run.request)
    await this.ctx.storage.delete(`taskAck:${run.request}`)
  }
  async #finishTask(task: TaskRun & { state: 'settling' }): Promise<void> {
    const organization = Host.organization(this.env)
    const reply = await organization.desk({ policy: Host.deskPolicy(this.env), principal: Host.taskMember, automatic: Host.taskMember,
      request: { kind: 'task_finish', binding: task.binding, attempt: task.attempt, error: task.error } })
    if (!('ok' in reply) || (reply.ok as { finished?: boolean } | null)?.finished !== true) throw new Error('Task settlement was not confirmed')
    await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<TaskRun>('taskRun')
      if (!current || taskIdentity(current) !== taskIdentity(task) || current.state !== 'settling' || current.error !== task.error) throw new Error('Task settlement identity changed')
      await transaction.put(`taskAck:${task.request}`, task)
      await transaction.delete('taskRun')
    })
    await this.#notifyTask(task)
  }
  async #runTask(task: TaskRun): Promise<void> {
    if (task.state === 'settling') { await this.#finishTask(task); return }
    const outcome: { report: { status?: string } | null } = { report: null }
    if (task.state === 'due') {
      const admitted = await this.ctx.storage.transaction(async transaction => {
        const current = await transaction.get<TaskRun>('taskRun')
        if (!current || taskIdentity(current) !== taskIdentity(task) || current.state !== 'due') return false
        await transaction.put<TaskRun>('taskRun', { ...task, state: 'sent' })
        return true
      })
      if (!admitted) return
      const abort = new AbortController()
      const active: Active = { request: task.request, abort }
      this.#active = active
      try {
        const setup = await this.#setup()
        if (JSON.stringify(setup.binding) !== JSON.stringify(task.binding)) throw new Error('Task binding does not match this session')
        const identity = { scope: task.binding.context.scope, session: task.binding.session }
        const dispatch = Model.dispatch(this.env)
        const checkTaskDispatch = async () => {
          abort.signal.throwIfAborted()
          const current = await this.ctx.storage.get<TaskRun>('taskRun')
          if (current?.state !== 'sent' || taskIdentity(current) !== taskIdentity(task)) throw new Error('Task execution was withdrawn')
          abort.signal.throwIfAborted()
        }
        const taskDispatch: Chat.create.Options['dispatch'] = (request, signal, timing, beforePhysicalDispatch) =>
          dispatch(request, AbortSignal.any([signal, abort.signal]), timing, async () => {
            await checkTaskDispatch()
            const reply = await Host.organization(this.env).desk({
              policy: Host.deskPolicy(this.env), principal: Host.taskMember, automatic: Host.taskMember,
              request: { kind: 'task_dispatch', binding: task.binding, request: task.request, attempt: task.attempt, timeout_ms: Host.chatPolicy.timeout_ms, quota: this.env.TASK_QUOTA },
            })
            if (!('ok' in reply) || (reply.ok as { charged?: boolean })?.charged !== true) throw new Error('Task dispatch refused')
            await beforePhysicalDispatch()
            await checkTaskDispatch()
          })
        const work: Promise<unknown>[] = []
        // A task runs as its sender, the member who started it, with the tools that member's chat turn gets: in a space any
        // contributor gets the machine, in a private chat only the owner. A space's agent never uses a member's connectors.
        const space = identity.scope.principal.startsWith('space:'), sender = task.sender
        const origin = await this.ctx.storage.get<string>('taskOrigin')
        this.#sender = sender
        this.#senderGithub = sender && GitHubPush.app(this.env) ? (await Host.github(this.env).githubAccount(sender).catch(() => null))?.login ?? null : null
        this.#machineUrl = sender && (space || sender === Host.taskMember) && origin && Host.devMachine(this.env) ? Host.handUrl(setup.binding.session, new URL(origin)) : undefined
        if (this.#machineUrl) await Host.autoHand(this.env, setup.binding.session, this.#machineUrl, task.prompt)
        await this.#handReady()
        const chat = await Chat.create({ ...this.#options(setup), routing: 'configured', dispatch: taskDispatch, event: task.event,
          ...this.#handOptions(space ? {} : { ...GitHub.connection(this.env, this.ctx.storage),
            readback: this.env.TASK_WRITER_READBACK ? JSON.parse(this.env.TASK_WRITER_READBACK) : undefined }, true),
          finished: (_request, report) => { outcome.report = report as { status?: string } | null },
          waitUntil: pending => { work.push(pending); this.ctx.waitUntil(pending) } })
        active.chat = chat
        await checkTaskDispatch()
        await chat.control(identity, { op: 'send', request: task.request, prompt: task.prompt, after: null, acknowledge: null, event: task.event })
        await Promise.all(work)
      } catch (error) { console.error('task turn failed:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
      finally {
        // The idle period of an automatic attachment starts when the task turn ends.
        if (this.#handLive) await Host.machine(this.env).machineTouch(task.binding.session).catch(() => {})
        this.#sender = undefined; this.#senderGithub = null; this.#machineUrl = undefined
        try { await active.chat?.dispose() }
        finally { if (this.#active === active) this.#active = undefined }
      }
    }
    const settling = await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<TaskRun>('taskRun')
      if (!current || taskIdentity(current) !== taskIdentity(task)) return undefined
      if (current.state === 'settling') return current
      const next: TaskRun & { state: 'settling' } = { ...task, state: 'settling', error: outcome.report?.status === 'completed' ? null : Host.taskUnconfirmed }
      await transaction.put<TaskRun>('taskRun', next)
      return next
    })
    if (settling) await this.#finishTask(settling)
  }
  async conversationWatch(step: { op: 'member'; command: unknown } | { op: 'observe'; observation: unknown } | { op: 'poll' }): Promise<Host.DeskReply> {
    const { binding } = await this.#setup()
    if (binding.context.scope.principal !== Host.taskMember) throw new Error('Private owner watch required')
    const organization = Host.organization(this.env)
    const route = this.env.TASK_WRITER_READBACK ? JSON.parse(this.env.TASK_WRITER_READBACK) : null
    const run = (step: unknown) => Host.deskReply(organization.desk({ policy: Host.deskPolicy(this.env), principal: Host.taskMember, automatic: Host.taskMember,
      request: { kind: 'conversation_watch', session: binding.session, route, step } }))
      .catch(() => null)
    const unavailable = { error: 'Watch unavailable. Read its current revision before retrying.', denied: false }
    if (step.op === 'member' && (step.command as { op?: unknown })?.op === 'read') return await run(step) ?? unavailable
    const { result, drain } = await this.ctx.blockConcurrencyWhile(async () => {
      if (step.op !== 'poll') await this.ctx.storage.transaction(async transaction => {
        await this.#schedule(transaction, { op: 'watch', due_ms: Date.now() })
      })
      const result = await run(step)
      const poll = step.op === 'poll' ? result : await run({ op: 'poll' })
      const next = poll && 'ok' in poll ? poll.ok as { pending: boolean; due_ms: number | null } : null
      await this.ctx.storage.transaction(async transaction => {
        if (next?.pending) {
          await transaction.put('chatPending', crypto.randomUUID())
          await transaction.delete('chatBlocked')
          await this.#schedule(transaction, { op: 'task_ready' })
        }
        if (next) await this.#schedule(transaction, { op: 'watch', due_ms: next.due_ms })
        else if (poll) {
          await transaction.put('chatBlocked', true)
          await this.#schedule(transaction, { op: 'watch', due_ms: null })
        }
      })
      return { result: result ?? unavailable, drain: next?.pending }
    })
    if (drain) await this.#drainConversation()
    return result
  }
  /** Internal signal only. Rust loads the eligible records again before admitting any work. */
  async resumeConversation(): Promise<void> {
    await this.#armConversation()
    await this.#drainConversation()
  }
  async #armConversation() {
    await this.ctx.storage.transaction(async transaction => {
      await transaction.put('chatPending', crypto.randomUUID())
      await transaction.delete('chatBlocked')
      await this.#schedule(transaction, { op: 'task_ready' })
    })
  }
  async #drainConversation() {
    if (this.#busy) return
    const token = await this.ctx.storage.get<string>('chatPending')
    if (!token || this.#busy) return
    let blocked = false
    try {
      if (await (await this.#open()).drain()) return
    } catch {
      blocked = true
    }
    await this.ctx.storage.transaction(async transaction => {
      if (await transaction.get('chatPending') !== token) return
      if (blocked) await transaction.put('chatBlocked', true)
      await transaction.delete('chatPending')
      if (!await this.#taskPending(transaction)) await this.#schedule(transaction, { op: 'task_drained' })
    })
  }
  async #taskPending(transaction: DurableObjectTransaction) {
    return !!await transaction.get('chatPending') || !!await transaction.get('chatTurn') || !!await transaction.get('taskRun') || (await transaction.list({ prefix: 'taskAck:', limit: 1 })).size > 0
  }
  override async alarm() {
    const source = await this.ctx.storage.transaction(async transaction => this.#schedule(transaction, {
      op: 'poll', task_pending: await this.#taskPending(transaction), retry_ms: Host.taskRetryMs,
    }))
    if (source === null) return
    if (source === 'watch') {
      await this.conversationWatch({ op: 'poll' })
      return
    }
    if (source === 'review') {
      await (await this.#reviewer()).alarm()
      return
    }
    try {
      let startAfter: string | undefined
      for (;;) {
        const acknowledgments = await this.ctx.storage.list<Admitted>({ prefix: 'taskAck:', ...(startAfter ? { startAfter } : {}) })
        if (acknowledgments.size === 0) break
        for (const [key, run] of acknowledgments) { await this.#notifyTask(run); startAfter = key }
      }
      const task = await this.ctx.storage.get<TaskRun>('taskRun')
      if (task) await this.#runTask(task)
      else {
        await this.#resumeTurn()
        await this.#drainConversation()
      }
    } catch (error) { console.error('task settlement or execution remains pending:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    finally {
      await this.ctx.storage.transaction(async transaction => {
        if (!await this.#taskPending(transaction)) await this.#schedule(transaction, { op: 'task_drained' })
      })
    }
  }
}
