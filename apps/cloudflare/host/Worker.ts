// Host Worker for one organization. It supplies what the adapters leave to the host: identity (Cloudflare Access),
// membership, routing, the task alarm and the model credential boundary. `deploy.mjs` builds and deploys it.
import { DurableObject } from 'cloudflare:workers'
import agentModule from './agent.wasm'
import organizationModule from './organization.wasm'
import * as Chat from '../src/Chat.ts'
import * as Organization from '../src/Organization.ts'
import type * as Session from '../src/Session.ts'
import * as Access from './Access.ts'
import * as Model from './Model.ts'
import * as Settings from './Settings.ts'

export type Env = {
  ORGANIZATIONS: DurableObjectNamespace
  SESSIONS: DurableObjectNamespace
  DIRECTORY: DurableObjectNamespace
  PLANS: DurableObjectNamespace
  /** Secret that seals the stored plan sign-in. */
  PLAN_SECRET: string
  RELAY_SECRET?: string
  RELAY_URL?: string
  /** For example `https://team.cloudflareaccess.com`. */
  ACCESS_ISSUER: string
  ACCESS_AUDIENCE: string
  /** The one email that becomes the organization owner on first sign-in. */
  OWNER_EMAIL: string
  /** Organization identifier: letters, digits, `.`, `_` and `-`. */
  ORGANIZATION: string
  OWNER_PROJECT: string
  READ_ACCOUNT: string
  CONTEXT_REVISION: string
  OPERATING_POLICY: string
  MODEL_PROVIDER: string
  MODEL: string
  /** JSON: sign-in email to member, `{ "a@b.c": { "principal": "id", "project": "id" } }`. Access must also allow each email. */
  MEMBERS?: string
}

type Member = { principal: string; project: string }
type Principal = Member & { email: string }
type Setup = { binding: Chat.create.Options['binding']; provider: string; model: string }
/** One admitted task turn, as the organization returned it. */
type Admitted = { binding: Setup['binding'] & { context: { task: string } }; event: unknown; attempt: unknown; request: string; prompt: string }
type TaskRun = Admitted & ({ state: 'due' | 'sent' } | { state: 'settling'; error: string | null })
type DirectoryTask = { task: Admitted; session: string; started_ms: number } & ({ state: 'waiting' } | { state: 'settling'; error: string })
const taskIdentity = (run: Admitted) => JSON.stringify([run.binding, run.event, run.attempt, run.request, run.prompt])
type DeskReply = { ok: unknown } | { error: string; denied: boolean }
type DeskHost = { desk(command: unknown): Promise<DeskReply>; execute(command: unknown): Promise<unknown> }

// The member whose desk tasks run here with no client. One task turn runs at a time.
const taskMember = 'owner'
// A session object that did not report back in this time is taken as lost. Its attempt stays reserved and never replays.
const taskStaleMs = 20 * 60_000
const taskUnconfirmed = 'Task turn did not confirm cleanly. Inspect the task, its drafts and native history before a new follow-up; dispatched effects may already exist.'
const limits = { page_items: 50, request_bytes: 2_097_152, result_bytes: 2_097_152, state_bytes: 2_097_152, tool_output_tokens: 4096 }
const sqlValueBytes = 2_097_152
const deskBytes = 2_097_152
// One alarm run can last 15 minutes, so a turn stops at 10.
const chatPolicy: Chat.Policy = { max_turns: 500, requests_per_turn: 30, timeout_ms: 600_000, request_bytes: 2_000_000 }
const identifier = /^[A-Za-z0-9._-]{1,64}$/

export const PlanVault = Model.PlanVault
export const OrganizationObject = Organization.create<Env>({ module: organizationModule, limits: () => limits, sqlValueBytes: () => sqlValueBytes })

/** Host records for one organization: the owner's sign-in and the task agenda. It owns the only task alarm. */
export class DirectoryObject extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    ctx.storage.sql.exec('CREATE TABLE IF NOT EXISTS members (email TEXT PRIMARY KEY, principal TEXT NOT NULL UNIQUE, project TEXT NOT NULL)')
  }
  /** Returns the member for a verified email. The configured owner email is admitted on first use. */
  member(email: string): Member | null {
    if (email !== this.env.OWNER_EMAIL.toLowerCase()) return null
    const sql = this.ctx.storage.sql
    const found = sql.exec('SELECT principal, project FROM members WHERE email = ?', email).toArray()[0] as Member | undefined
    if (found) return found
    sql.exec('INSERT INTO members (email, principal, project) VALUES (?, ?, ?)', email, 'owner', this.env.OWNER_PROJECT)
    return { principal: 'owner', project: this.env.OWNER_PROJECT }
  }
  async #arm(): Promise<void> {
    // While a task turn runs, look again each minute. Else wake when the next follow-up is due.
    const next = await this.ctx.storage.get('taskRun') ? Date.now() + 60_000 : await this.ctx.storage.get<number>('taskDue') ?? null
    if (next === null) await this.ctx.storage.deleteAlarm()
    else await this.ctx.storage.setAlarm(next)
  }
  /** Asks for a task pass soon. The desk calls it after a task operation, and a session calls it when its turn ends. */
  async wake(): Promise<void> {
    const current = await this.ctx.storage.getAlarm(), soon = Date.now() + 1_000
    if (current === null || current > soon) await this.ctx.storage.setAlarm(soon)
  }
  async taskActive(): Promise<string | null> {
    return (await this.ctx.storage.get<{ session: string }>('taskRun'))?.session ?? null
  }
  async taskDone(session: string, request: string): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      const running = await transaction.get<DirectoryTask>('taskRun')
      if (running?.session === session && running.task.request === request) await transaction.delete('taskRun')
    })
    await this.wake()
  }
  async #settle(running: DirectoryTask, error: string): Promise<void> {
    const pending = await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<DirectoryTask>('taskRun')
      if (!current || taskIdentity(current.task) !== taskIdentity(running.task)) return false
      if (current.state !== 'settling') await transaction.put<DirectoryTask>('taskRun', { ...current, state: 'settling', error })
      return true
    })
    if (!pending) return
    const stub = this.env.SESSIONS.get(this.env.SESSIONS.idFromName(`${this.env.ORGANIZATION}/${running.session}`)) as unknown as SessionObject
    await stub.settleTask(running.task, running.state === 'settling' ? running.error : error)
  }
  /** Admits at most one task and starts its turn in the task's session object. The organization owns every task rule. */
  async #tasks(): Promise<void> {
    const running = await this.ctx.storage.get<DirectoryTask>('taskRun')
    if (running) {
      if (running.state === 'settling' || Date.now() - running.started_ms >= taskStaleMs) await this.#settle(running, taskUnconfirmed)
      return
    }
    const organization = this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName(this.env.ORGANIZATION)) as unknown as DeskHost
    const owner = scope(this.env, { principal: taskMember, project: this.env.OWNER_PROJECT })
    const desk = (request: unknown) => organization.desk({ policy: deskPolicy(this.env), principal: taskMember, automatic: taskMember, request })
    const reply = await desk({ kind: 'task_admit' })
    // No organization yet, or the member has no access: there is nothing to run.
    if (!('ok' in reply)) return
    const { task, next_due_ms } = reply.ok as { task: Admitted | null; next_due_ms: number | null }
    if (next_due_ms === null) await this.ctx.storage.delete('taskDue')
    else await this.ctx.storage.put('taskDue', next_due_ms)
    if (!task) return
    const admitted: DirectoryTask = { task, session: task.binding.session, started_ms: Date.now(), state: 'waiting' }
    await this.ctx.storage.put<DirectoryTask>('taskRun', admitted)
    try {
      await organization.execute({ op: 'initialize', owner })
      await organization.execute({ op: 'attach_task', scope: owner, task: task.binding.context.task })
      const stub = this.env.SESSIONS.get(this.env.SESSIONS.idFromName(`${this.env.ORGANIZATION}/${task.binding.session}`)) as unknown as SessionObject
      await stub.provision({ binding: task.binding, provider: this.env.MODEL_PROVIDER, model: this.env.MODEL })
      await stub.startTask(task)
    } catch (error) {
      console.error('task turn did not start:', error instanceof Error ? error.message.slice(0, 300) : 'error')
      await this.#settle(admitted, 'The host did not confirm task startup. Inspect its session before a new follow-up; dispatched effects may already exist.')
    }
  }
  /** Runs with no client. It only admits and starts a turn: the turn then runs inside its own session's alarm. */
  override async alarm(): Promise<void> {
    try { await this.#tasks() } catch (error) { console.error('task pass failed:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    await this.#arm()
  }
}

/** One private session: native gate store and chat adapter. Its alarm slot has one use: an admitted task turn. */
export class SessionObject extends DurableObject<Env> {
  #chat: ReturnType<typeof Chat.create> | undefined
  #work = new Set<Promise<unknown>>()
  #taskChat: { request: string; chat: Awaited<ReturnType<typeof Chat.create>> } | undefined
  #taskAbort: { request: string; abort: AbortController } | undefined

  #organization(): Session.Organization {
    return this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName(this.env.ORGANIZATION)) as unknown as Session.Organization
  }
  async #setup(): Promise<Setup> {
    const setup = await this.ctx.storage.get<Setup>('hostSetup')
    if (!setup) throw new Error('Session is not provisioned')
    return setup
  }
  #configuration(setup: Setup): Chat.create.Options['configuration'] {
    return { scope: setup.binding.session, session_id: setup.binding.session, ...Model.configuration(this.env, setup) }
  }
  /** Stores the registered binding one time. A session never changes its binding or model selection. */
  async provision(setup: Setup): Promise<void> {
    Model.configuration(this.env, setup)
    const current = await this.ctx.storage.get<Setup>('hostSetup')
    if (current) { if (JSON.stringify(current) !== JSON.stringify(setup)) throw new Error('Session binding is immutable'); return }
    await this.ctx.storage.put('hostSetup', setup)
  }
  #open() {
    return this.#chat ??= (async () => {
      const setup = await this.#setup()
      return Chat.create({ module: organizationModule, agentModule, storage: this.ctx.storage, organization: this.#organization(), binding: setup.binding,
        limits, sqlValueBytes, configuration: this.#configuration(setup), policy: chatPolicy,
        dispatch: Model.dispatch(this.env),
        waitUntil: work => { this.#work.add(work); void work.finally(() => this.#work.delete(work)); this.ctx.waitUntil(work) } })
    })().catch(error => { this.#chat = undefined; throw error })
  }
  async converse(identity: Chat.Identity, command: Chat.Command) { return (await this.#open()).control(identity, command) }
  /** Accepts one admitted task turn. A task keeps its session, so each new task event arrives here. */
  async startTask(run: Admitted): Promise<void> {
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
      await transaction.setAlarm(Date.now())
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
      await transaction.setAlarm(Date.now())
    })
    if (this.#taskAbort?.request === run.request) this.#taskAbort.abort.abort()
    if (this.#taskChat?.request === run.request) this.ctx.waitUntil(this.#taskChat.chat.dispose())
  }
  async #notifyTask(run: Admitted): Promise<void> {
    await (this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(this.env.ORGANIZATION)) as unknown as DirectoryObject).taskDone(run.binding.session, run.request)
    await this.ctx.storage.delete(`taskAck:${run.request}`)
  }
  async #finishTask(task: TaskRun & { state: 'settling' }): Promise<void> {
    const organization = this.#organization() as unknown as DeskHost
    const reply = await organization.desk({ policy: deskPolicy(this.env), principal: task.binding.context.scope.principal, automatic: taskMember,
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
      this.#taskAbort = { request: task.request, abort }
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
            await beforePhysicalDispatch()
            await checkTaskDispatch()
          })
        const chat = await Chat.create({ module: organizationModule, agentModule, storage: this.ctx.storage, organization: this.#organization(), binding: task.binding,
          limits, sqlValueBytes, configuration: this.#configuration(setup), policy: chatPolicy, dispatch: taskDispatch, event: task.event,
          finished: (_request, report) => { outcome.report = report as { status?: string } | null },
          waitUntil: work => { this.#work.add(work); void work.finally(() => this.#work.delete(work)); this.ctx.waitUntil(work) } })
        this.#taskChat = { request: task.request, chat }
        const current = await this.ctx.storage.get<TaskRun>('taskRun')
        if (current?.state !== 'sent' || taskIdentity(current) !== taskIdentity(task)) throw new Error('Task execution was withdrawn')
        const read = await chat.control(identity, { op: 'read', event: task.event }) as { conversation: { turns: { request: string; state: { status: string } }[] } }
        const last = read.conversation.turns.at(-1)
        const sending = await this.ctx.storage.get<TaskRun>('taskRun')
        if (sending?.state !== 'sent' || taskIdentity(sending) !== taskIdentity(task)) throw new Error('Task execution was withdrawn')
        await chat.control(identity, { op: 'send', request: task.request, prompt: task.prompt, after: last?.request ?? null,
          acknowledge: last && last.state.status !== 'completed' ? last.request : null, event: task.event })
        await Promise.allSettled([...this.#work])
      } catch (error) { console.error('task turn failed:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
      finally {
        const active = this.#taskChat
        if (active?.request === task.request) { await active.chat.dispose(); this.#taskChat = undefined }
        if (this.#taskAbort?.request === task.request) this.#taskAbort = undefined
      }
    }
    const settling = await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<TaskRun>('taskRun')
      if (!current || taskIdentity(current) !== taskIdentity(task)) return undefined
      if (current.state === 'settling') return current
      const next: TaskRun & { state: 'settling' } = { ...task, state: 'settling', error: outcome.report?.status === 'completed' ? null : taskUnconfirmed }
      await transaction.put<TaskRun>('taskRun', next)
      return next
    })
    if (settling) await this.#finishTask(settling)
  }
  override async alarm() {
    try {
      let startAfter: string | undefined
      for (;;) {
        const acknowledgments = await this.ctx.storage.list<Admitted>({ prefix: 'taskAck:', ...(startAfter ? { startAfter } : {}) })
        if (acknowledgments.size === 0) break
        for (const [key, run] of acknowledgments) { await this.#notifyTask(run); startAfter = key }
      }
      const task = await this.ctx.storage.get<TaskRun>('taskRun')
      if (task) await this.#runTask(task)
    } catch (error) { console.error('task settlement or execution remains pending:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    finally {
      const pending = await this.ctx.storage.get('taskRun') || (await this.ctx.storage.list({ prefix: 'taskAck:', limit: 1 })).size > 0
      if (pending) await this.ctx.storage.setAlarm(Date.now() + 60_000)
    }
  }
}

const plain = (status: number, text: string) => new Response(text, { status, headers: { 'cache-control': 'no-store', 'content-type': 'text/plain; charset=utf-8', 'x-content-type-options': 'nosniff' } })
const sameOrigin = (request: Request, url: URL) => {
  const origin = request.headers.get('origin'), site = request.headers.get('sec-fetch-site')
  // Browsers set Sec-Fetch-Site themselves; a page cannot forge it. Origin is the fallback for clients without it.
  return (origin === url.origin || site === 'same-origin') &&
    (origin === null || origin === url.origin) && (site === null || site === 'same-origin')
}
// Durable Object stubs belong to one request, so they are made per call. Only the Access verifier (keys) is kept.
let verifier: { key: string; value: ReturnType<typeof Access.create> } | undefined
function host(env: Env) {
  for (const name of ['ORGANIZATION', 'OWNER_PROJECT', 'READ_ACCOUNT', 'CONTEXT_REVISION'] as const)
    if (!identifier.test(env[name] ?? '')) throw new Error(`Invalid ${name}`)
  if (!env.OWNER_EMAIL?.includes('@') || !env.OPERATING_POLICY) throw new Error('Owner email and operating policy required')
  Model.configuration(env)
  const key = env.ACCESS_ISSUER + ' ' + env.ACCESS_AUDIENCE
  if (verifier?.key !== key) verifier = { key, value: Access.create({ issuer: env.ACCESS_ISSUER, audience: env.ACCESS_AUDIENCE }) }
  return {
    access: verifier.value,
    directory: env.DIRECTORY.get(env.DIRECTORY.idFromName(env.ORGANIZATION)) as unknown as DirectoryObject,
    organization: env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as Session.Organization,
  }
}

async function principal(request: Request, env: Env): Promise<Principal | null> {
  const { access, directory } = host(env)
  // The token arrives as the header that Access adds, or as the bearer this Worker derives from that header.
  const bearer = request.headers.get('authorization')
  const identity = await access.verify(bearer?.startsWith('Bearer ') ? bearer.slice(7) : request.headers.get('cf-access-jwt-assertion'))
  if (!identity) return null
  const member = await directory.member(identity.email) ?? configured(env, identity.email)
  return member ? { ...member, email: identity.email } : null
}
/** A member from the deploy configuration. The desk's Team view still decides what that member may do. */
function configured(env: Env, email: string): Member | null {
  const found = (JSON.parse(env.MEMBERS || '{}') as Record<string, Partial<Member>>)[email]
  if (!found || !identifier.test(found.principal ?? '') || !identifier.test(found.project ?? '') || found.principal === 'owner') return null
  return { principal: found.principal!, project: found.project! }
}
const scope = (env: Env, who: Member): Session.Scope => ({ organization: env.ORGANIZATION, principal: who.principal, project: who.project })

const json = (status: number, value: unknown) => Response.json(value, { status, headers: { 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' } })
const deskPolicy = (env: Env) => ({ scope: scope(env, { principal: 'owner', project: env.OWNER_PROJECT }), port: 0, request_bytes: deskBytes, workspace_bytes: deskBytes,
  memory_page_items: 100, request_timeout_ms: 30_000, sweep_interval_ms: 15_000, connections: 32 })

/** One desk operation. The desk's own Rust handler runs it inside the organization object, over that object's SQLite. */
async function deskApi(request: Request, env: Env, who: Principal, url: URL): Promise<Response> {
  if (!sameOrigin(request, url)) return json(403, { error: 'Same-origin request required' })
  if (url.search || url.hash) return json(400, { error: 'Query parameters are not accepted' })
  if (request.headers.get('content-type') !== 'application/json') return json(415, { error: 'JSON required' })
  const reader = request.body?.getReader()
  if (!reader) return json(400, { error: 'Command required' })
  let text = '', bytes = 0
  try {
    const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: false })
    for (;;) {
      const next = await reader.read()
      if (next.done) break
      bytes += next.value.byteLength
      if (bytes > deskBytes) { await reader.cancel(); return json(413, { error: 'Request exceeds the desk byte policy' }) }
      text += decoder.decode(next.value, { stream: true })
    }
    text += decoder.decode()
  } catch { return json(400, { error: 'Invalid operation encoding' }) }
  let operation: { op?: unknown }
  try { operation = JSON.parse(text) } catch { return json(400, { error: 'Invalid operation or fields' }) }
  const op = String(operation?.op ?? '')
  const policy = deskPolicy(env)
  const organization = env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as { desk(command: unknown): Promise<DeskReply> }
  const desk = (request: unknown) => organization.desk({ policy, principal: who.principal, automatic: taskMember, request })
  try {
    // The host owns two groups of desk operations: provider sign-in (the plan vault) and conversations (session objects).
    if (op.startsWith('settings')) {
      if (who.principal !== 'owner') return json(403, { error: 'Only the owner manages model sign-in.' })
      return json(200, await Settings.control(Model.account(env), { input: operation, provider: Model.configuration(env).provider }))
    }
    if (op === 'conversation' || op === 'conversation_send' || op === 'conversation_stop') return await deskChat(env, who, operation as ChatOperation, desk)
  } catch (error) {
    console.error('desk host operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: error instanceof Error ? error.message.slice(0, 300) : 'The desk refused this operation.' })
  }
  let reply: DeskReply
  try { reply = await desk({ kind: 'operation', operation }) }
  catch (error) {
    console.error('desk operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: 'The desk refused this operation.' })
  }
  if (!('ok' in reply) && reply.denied && who.principal !== 'owner' && await admit(who, organization, policy)) reply = await desk({ kind: 'operation', operation })
  if (!('ok' in reply)) return json(reply.denied ? 401 : 409, { error: reply.error })
  // Chat runs on this host for every member, so the snapshot says so.
  if (op === 'snapshot') (reply.ok as Record<string, unknown>).foreground = { enabled: true, backend: env.MODEL_PROVIDER, model: env.MODEL }
  // This host runs the owner's tasks from its alarm. A task operation asks for a pass now.
  if (who.principal === taskMember) {
    const directory = host(env).directory
    if (op === 'tasks') await directory.wake()
    if (op === 'snapshot') {
      const active = await directory.taskActive()
      ;(reply.ok as Record<string, unknown>).task_worker = { enabled: true, active: active !== null, active_session: active, scheduling_failed: false }
    }
  }
  return json(200, reply.ok)
}

/** Adds a configured member to the organization one time. A member that the owner revoked in the Team view stays revoked. */
async function admit(who: Principal, organization: { desk(command: unknown): Promise<DeskReply> }, policy: unknown): Promise<boolean> {
  const asOwner = (operation: unknown) => organization.desk({ policy, principal: 'owner', request: { kind: 'operation', operation } })
  const team = await asOwner({ op: 'team' })
  if (!('ok' in team)) return false
  const page = team.ok as { revision: number; members: Record<string, unknown> }
  if (page.members[who.principal]) return false
  // Own private project, read access to organization memory: the Team view's defaults. The owner can change both there.
  return 'ok' in await asOwner({ op: 'team_set', revision: page.revision, principal: who.principal,
    membership: { status: 'active', project: who.project, project_access: 'write', organization_access: 'read' } })
}

type ChatOperation = { op: string; session?: unknown; request?: unknown; prompt?: unknown; after?: unknown; acknowledge?: unknown }
/** A desk conversation. The organization returns the session's registered binding; the session object runs the turn. */
async function deskChat(env: Env, who: Principal, operation: ChatOperation, desk: (request: unknown) => Promise<DeskReply>): Promise<Response> {
  const session = String(operation.session ?? ''), request = String(operation.request ?? '')
  // Session objects authorize each turn against the organization's cloud owner record. This call is idempotent.
  await host(env).organization.execute({ op: 'initialize', owner: scope(env, { principal: 'owner', project: env.OWNER_PROJECT }) })
  const found = await desk({ kind: 'binding', session })
  if (!('ok' in found)) return json(found.denied ? 401 : 409, { error: found.error })
  const stub = env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${session}`)) as unknown as SessionObject
  await stub.provision({ binding: found.ok as Setup['binding'], provider: env.MODEL_PROVIDER, model: env.MODEL })
  const text = (value: unknown) => typeof value === 'string' ? value : null
  const command: Chat.Command = operation.op === 'conversation' ? { op: 'read' }
    : operation.op === 'conversation_stop' ? { op: 'stop', request }
    : { op: 'send', request, prompt: String(operation.prompt ?? ''), after: text(operation.after), acknowledge: text(operation.acknowledge) }
  // The binding carries the member's current scope, as the Team view set it.
  const result = await stub.converse({ scope: (found.ok as { context: { scope: Session.Scope } }).context.scope, session }, command) as { conversation: { turns?: unknown[] }; host: Record<string, unknown> }
  if (command.op === 'send') return json(200, { request, accepted: true, replayed: false })
  if (command.op === 'stop') return json(200, { stop_requested: true, request })
  return json(200, { conversation: result.conversation, host: { ...result.host, enabled: true, backend: env.MODEL_PROVIDER, model: env.MODEL,
    turns_remaining: Math.max(0, chatPolicy.max_turns - (result.conversation.turns?.length ?? 0)) } })
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url)
    let who: Principal | null
    try {
      // Only the token that the Access edge adds is accepted from outside. A client-sent bearer is never trusted.
      const inbound = new Headers(request.headers)
      inbound.delete('authorization')
      who = await principal(new Request(request.url, { headers: inbound }), env)
    } catch (error) {
      console.error('sign-in check failed:', error instanceof Error ? error.message : String(error))
      return plain(503, 'Sign-in is unavailable. Try again.')
    }
    if (!who) return plain(403, 'Access denied. Sign in with an account that is a member of this organization.')

    if (url.pathname === '/api' && request.method === 'POST') return deskApi(request, env, who, url)
    return plain(404, 'Not found')
  },
}
