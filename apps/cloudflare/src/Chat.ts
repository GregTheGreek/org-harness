import * as Native from 'nanocode-ts/cloudflare/session'
import type { Contracts } from 'nanocode-ts'
import * as Engine from './Engine.ts'
import * as Turn from './Turn.ts'
import * as FirstPass from './FirstPass.ts'
import * as Session from './Session.ts'
import * as ToolQuestions from './ToolQuestions.ts'

export type TurnHandoff = { request: string; process: string; deadline_ms: number }
export type TaskLimit = 'deadline' | 'requests'
export type Identity = { scope: Session.Scope; session: string }
export type Policy = { max_turns: number; requests_per_turn: number; timeout_ms: number; request_bytes: number }
/** `event` marks a task turn: the task event that the organization admitted. The organization then checks the session with the task permit rule. */
export type Command = { op: 'question'; command: unknown } | { op: 'steer'; request: string; after: string; prompt: string } | { op: 'promote_now'; request: string; after: string; revision: number } | { op: 'queue'; command: unknown; images?: string[] } | { op: 'page'; window: unknown } | { op: 'receipt'; request: string } | { op: 'read'; event?: unknown } | { op: 'send'; request: string; prompt: string; after: string | null; acknowledge: string | null; event?: unknown; images?: readonly string[] } | { op: 'stop'; request: string }
export type Routing = { alternate: string; per_turn?: boolean; context_window: number; timeout_ms: number; max_tokens: number; effort?: { base: Contracts.Thinking; light: Contracts.Thinking } }
type Routed = { action: 'run'; resume_model?: Contracts.AgentConfiguration['resume_model']; route: { model: string; thinking?: Contracts.Thinking } }
type Selector = { action: 'classify'; instructions: string; prompt: string; model: string; timeout_ms: number; max_tokens: number }
type Dispatch = { queued_images?: string[]; automatic?: unknown; research?: boolean; procedure?: boolean; route: boolean; request: string; prompt: string; images?: readonly string[]; deadline_ms: number; recover: string | null; recover_steers: readonly string[]; hedge: NonNullable<Contracts.AgentConfiguration['hedge']>; event?: unknown; resume?: boolean; native?: string | null }
type Reply = { conversation: unknown; host: unknown; dispatch: Dispatch | null; stop: string | null }
type Active = {
  request: string
  abort: AbortController
  done: Promise<void>
  automatic?: boolean
  steer?: (id: string, text: string) => Promise<boolean>
  observeCorrection?: boolean
}

export async function authorizeTurn(organization: Session.Organization, execute: ReturnType<typeof Engine.bind>['execute'], who: Identity, event?: unknown, request?: string) {
  const command = execute({ op: 'authorization', identity: who, request, ...(event ? { event } : {}) })
  const result = await organization.execute(command) as { authorized?: boolean; started_at_ms?: number }
  if (result.authorized !== true) throw new Error('Conversation authority was not confirmed')
  return result.started_at_ms
}

export async function create(options: create.Options) {
  options = { ...options, routing: structuredClone(options.routing), configuration: structuredClone(options.configuration), binding: structuredClone(options.binding), policy: structuredClone(options.policy), limits: { ...options.limits } }
  if (!Number.isSafeInteger(options.configuration.max_tokens) || options.configuration.max_tokens <= 0)
    throw new Error('Positive provider output-token policy required')
  const configured = options.routing === 'configured'
  const routing = options.routing === 'configured' ? undefined : options.routing
  if (options.routing && (options.configuration.resume_model || (configured || routing?.per_turn) && options.configuration.escalate))
    throw new Error('Conflicting model routing settings')
  const { sql, execute } = Engine.bind(options, 'chat')
  const process = crypto.randomUUID()
  const identity: Identity = { scope: options.binding.context.scope, session: options.binding.session }
  const authorize = (who = identity, event?: unknown, request?: string) => authorizeTurn(options.organization, execute, who, event, request)
  const bound = execute({ op: 'bind', binding: options.binding, routing, selection: { provider: options.configuration.provider, model: options.configuration.model } }) as { transcript?: Contracts.AgentConfiguration['inherited_transcript'] }
  const questions = ToolQuestions.create()
  const inputTools = options.toolQuestions ? execute({ op: 'question_tools' }) as Contracts.HostTool[] : []
  await authorize(identity, options.event)
  await Session.connect({ organization: options.organization, ...identity, provider: options.configuration.provider, model: options.configuration.model, ...options.connection, sourceEvent: options.event })
  let active: Active | undefined
  let generation = 0
  const start = (dispatch: Dispatch, images?: readonly string[]) => {
    const job: Active = { request: dispatch.request, automatic: !!dispatch.automatic || !!dispatch.research, abort: new AbortController(), done: Promise.resolve() }
    generation++
    active = job
    job.done = run({ ...dispatch, ...(images?.length ? { images } : {}) }, job).finally(() => { if (active === job) active = undefined })
    options.waitUntil(job.done, { request: dispatch.request, process, deadline_ms: dispatch.deadline_ms })
  }
  /** Resumes the turn a lost instance of this object was running. Every command checks for one before it reads the turn.
   * A task's own chat never adopts: task turns settle through the task path. */
  const adopt = () => {
    if (active || options.event) return
    const { dispatch } = execute({ op: 'adopt', identity, process, handoff: options.handoff }) as { dispatch: Dispatch | null }
    if (dispatch) start(dispatch)
  }
  const run = async (input: Dispatch, job: Active) => {
    const command = (op: string, fields = {}) => execute({ op, process, request: input.request, ...fields })
    const budget = async () => {
      job.abort.signal.throwIfAborted()
      command('check')
      await authorize()
      job.abort.signal.throwIfAborted()
      return (command('check') as { budget: unknown }).budget
    }
    const check = async () => { await budget() }
    let inputs: { tools: string[]; context: readonly string[] } | undefined
    let inputRecorded = false
    let resolutions: unknown
    let procedure: readonly string[] | undefined
    // Claude recognizes this error even when the upstream 413 had no structured body.
    const tooLarge = () => Response.json({ type: 'error', error: { type: 'request_too_large', message: 'Request size limit exceeded.' } }, { status: 413 })
    const refused = async (response: Response) => {
      await response.body?.cancel()
      if ((command('payload_refused') as { recover: boolean }).recover) return tooLarge()
      job.abort.abort()
      throw job.abort.signal.reason
    }
    const send: Turn.ProviderDispatch = async (request, signal, timing, before) => {
      const observeInitial = (input.event || resolutions || input.research) && !inputRecorded
      if ((!inputs && !observeInitial && !procedure && !job.observeCorrection) || request.subagent)
        return options.dispatch(request, signal, timing, before)
      const bytes = request.body instanceof Uint8Array ? request.body : new Uint8Array(await new Response(request.body).arrayBuffer())
      const response = await options.dispatch({ ...request, body: bytes }, signal, timing, before)
      if (response.status === 413 || response.status === 400) return response
      try {
        const body = JSON.parse(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes))
        if (inputs && response.status >= 200 && response.status < 300) {
          try {
            const recorded = command('turn_inputs', { input: { ...inputs, images: input.images ?? [], body, status: response.status } }) as { recorded: boolean }
            if (recorded.recorded) inputs = undefined
          } catch {
            inputs = undefined
            try { command('turn_inputs', { input: null }) }
            catch { console.warn('Private turn input metadata unavailable') }
          }
        }
        if (procedure && (command('procedure_input', { status: response.status, body, context: procedure }) as { recorded: boolean }).recorded)
          procedure = undefined
        if (job.observeCorrection && (command('steer_input', { status: response.status, body }) as { recorded: boolean }).recorded)
          job.observeCorrection = false
        if (!observeInitial) return response
        if (input.research) {
          inputRecorded = (command('research_input', { status: response.status, body }) as { recorded: boolean }).recorded
          if (!resolutions) return response
        }
        const receipt = input.event
          ? command('task_input', { status: response.status, body })
          : command('resolution_input', { status: response.status, body, page: resolutions })
        if (receipt !== null) {
          const result = await options.organization.execute(receipt) as { recorded?: boolean }
          if (!result.recorded) throw new Error('Model input receipt unconfirmed')
          inputRecorded = true
        }
        return response
      } catch (error) { await response.body?.cancel(); throw error }
    }
    let report: Contracts.TurnReport | null = null
    const timer = setTimeout(() => job.abort.abort(), input.deadline_ms - Date.now())
    try {
      await check()
      // Runs after the send returned and before the turn reads its connection, so a hand it attaches serves this turn.
      if (!job.automatic) await options.beforeTurn?.(input.request, !!input.resume)
      await check()
      const host = { ...options.connection }
      if (job.automatic) {
        delete host.hand
        delete host.push
        delete host.machine
        delete host.exec
        delete host.vfs
      }
      const base = options.configuration
      let routed: Routed = { action: 'run', route: { model: base.model } }
      if (input.route) {
        const step = (step: object) => command('route', { step })
        const plan = step({ step: 'plan', hand: !!host.hand, inline_attachments: input.images?.length ?? 0 }) as Routed | Selector
        if (plan.action === 'classify') {
          const signal = AbortSignal.any([job.abort.signal, AbortSignal.timeout(plan.timeout_ms)])
          const configuration = { ...base, model: plan.model, max_tokens: plan.max_tokens }
          if (base.provider === 'codex') configuration.codex_options = { ...base.codex_options, compact_instructions: false, max_output_tokens: plan.max_tokens }
          let answer: string | null = null
          try {
            answer = await FirstPass.run({
              module: options.agentModule, sql, configuration, instructions: { system: plan.instructions },
              prompt: plan.prompt, signal, send: options.dispatch, check,
              charge(bytes) {
                if ((step({ step: 'charge', bytes }) as { authorized: boolean }).authorized !== true)
                  throw new Error('Routing charge unconfirmed')
              },
            })
            signal.throwIfAborted()
          } catch { answer = null }
          await check()
          routed = step({ step: 'resolve', answer }) as Routed
        } else routed = plan
      }
      const { route, resume_model } = routed
      const settings = route.thinking ? { thinking: route.thinking } : undefined
      const research = async (plan: ToolQuestions.Research) => {
        if (plan.background) {
          if (!options.armResearch) throw new Error('Research delivery unavailable')
          await options.armResearch()
        }
        const signal = AbortSignal.any([job.abort.signal, AbortSignal.timeout(Math.max(0, input.deadline_ms - Date.now()))])
        const admission = Promise.withResolvers<void>()
        const run = FirstPass.run({
          module: options.agentModule, sql, configuration: { ...base, model: route.model },
          instructions: { system: plan.instructions }, prompt: plan.prompt, signal,
          send: options.dispatch,
          async check() { signal.throwIfAborted(); await authorize(); signal.throwIfAborted() },
          charge(bytes) {
            if (!(command('dispatch', { bytes }) as { authorized: boolean }).authorized)
              throw new Error('Research budget not confirmed')
            admission.resolve()
          },
        }).catch(() => null).then(async answer => {
          await authorize()
          return command('research_result', { id: plan.id, answer: signal.aborted ? null : answer })
        })
        if (!plan.background) return run
        options.waitUntil(run.then(() => undefined, () => {
          console.warn('Background result unavailable or no longer authorized')
        }))
        await Promise.race([admission.promise, run.then(() => { throw new Error('Research was not dispatched') })])
        return { id: plan.id, status: 'dispatched' }
      }
      const questionTools = !job.automatic && !input.event ? inputTools : []
      const connection = await Session.connect({ organization: options.organization, ...identity, questionTools,
        provider: base.provider, model: route.model, ...host, budget, sourceEvent: input.event, signal: job.abort.signal,
        ...(input.event ? {} : { turn: { request: input.request, prompt: input.prompt }, onResolutions(page: unknown) { resolutions = page },
          onTurnContext(context: readonly string[]) {
            if (input.procedure) procedure = context
            if (inputs) inputs.context = context
          } }) })
      const hostToolsOnly = job.automatic || connection.memoryOnly
      const tools = job.automatic ? [] : connection.configuration.tools ?? []
      // A resumed turn already recorded its inputs before the restart.
      if (!input.resume && !input.event && !job.automatic && !Session.spaceId(identity.scope))
        inputs = { tools: tools.map(tool => tool.name), context: [] }
      const drive = (native: { request: string; recover: string | null; recoverSteers: readonly string[]; resume: boolean }) => Native.run({
        steering(steer) { if (!input.event && !job.automatic) job.steer = steer },
        module: options.agentModule, sql,
        session: identity.session, metadata: input.event ?? input.automatic ?? {}, ...native,
        prompt: input.prompt, images: input.images, check, signal: job.abort.signal,
        ...(settings ? { settings } : {}),
        published(events) {
          if (job.abort.signal.aborted) return
          try {
            const { compaction } = command('events', { events }) as { compaction?: string }
            if (compaction) console.log('chat compaction:', input.request, base.provider, compaction)
          }
          catch { job.abort.abort() }
        },
        configuration: {
          ...Turn.configuration({ ...base, model: route.model }, identity.session), ...connection.configuration, scope: identity.session, hedge: input.hedge,
          // Compact before a model request reaches the host byte budget. A token is about 4 bytes of request JSON, and
          // half the budget stays free for escaping, thinking signatures and images, which cost bytes but few tokens.
          auto_compact_window_tokens: Math.min(base.auto_compact_window_tokens ?? Infinity, Math.ceil(options.policy.request_bytes / 8)),
          ...(bound.transcript ? { inherited_transcript: bound.transcript } : {}),
          tools,
          ...(hostToolsOnly ? Turn.hostToolsOnly : {}),
          ...(resume_model ? { resume_model } : {}),
        },
        runtime: {
          ...connection.options,
          ...(resume_model === 'observe' ? { opened({ session_id, model }: { session_id: string; model: string }) {
            const observed = command('route', { step: { step: 'reopened', session_id, model, hand: !!host.hand } }) as { thinking?: Contracts.Thinking }
            if (settings && observed.thinking) settings.thinking = observed.thinking
          } } : {}),
          ...(options.cells && !hostToolsOnly ? { cells: options.cells } : {}),
          tools: { call: async (name, value, signal, context) => {
            await check()
            if (job.automatic) throw new Error('Status updates cannot use tools')
            const result = questionTools.some(q => q.name === name) && tools.some(tool => tool.name === name)
              ? await questions.call(command, name, value, context, AbortSignal.any([job.abort.signal, signal]), research, options.standingPlan)
              : await connection.options.tools!.call(name, value, signal, context)
            await check()
            return result
          } },
          dispatch: Turn.dispatch({ send, signal: job.abort.signal, check,
            history: { limit: options.policy.request_bytes, prompt: input.prompt, refused,
              fit: layout => command('fit_history', layout) as { omit: number[]; shorten: number[] } | null },
            charge(bytes) {
              const result = command('dispatch', { bytes, terminal: true }) as { authorized: true } | { authorized: false; reason: string; recover?: boolean }
              if (result.authorized === true) return
              if (result.authorized !== false || !result.reason) throw new Error('Dispatch admission unconfirmed')
              if (result.recover === true) return tooLarge()
              job.abort.abort()
              job.abort.signal.throwIfAborted()
            } }),
        },
      })
      try {
        report = await drive({ request: input.native ?? input.request, recover: input.recover, recoverSteers: input.recover_steers, resume: !!input.resume })
      } catch (error) {
        if (!input.resume || job.abort.signal.aborted) throw error
        console.warn('chat turn did not resume:', input.request, error instanceof Error ? error.message.slice(0, 300) : 'error')
        const restart = command('restart') as { native: string; recover: string }
        report = await drive({ request: restart.native, recover: restart.recover, recoverSteers: [], resume: false })
      }
      if (job.automatic && !inputRecorded) throw new Error('The verified update did not reach the model')
      if ((input.event || job.automatic) && report?.status === 'completed') await check()
    } catch (error) {
      // The turn ends as interrupted; the reason stays in the host log, without model or member content.
      console.error('chat turn failed:', input.request, error instanceof Error ? `${error.name}: ${error.message}`.slice(0, 300) : 'error')
      report = null
      job.abort.abort()
    } finally {
      clearTimeout(timer)
      let limit: TaskLimit | undefined
      try {
        const receipt = command('finish', { report }) as { completed: boolean; limit?: TaskLimit }
        if (!receipt.completed && report) console.warn('chat turn incomplete:', input.request, report.status, receipt.limit ?? '')
        if (!receipt.completed) report = null
        limit = receipt.limit
      }
      catch { report = null; command('finish', { report: null }) }
      options.finished?.(input.request, report, limit)
    }
  }
  return {
    async drain(): Promise<boolean> {
      if (active) return true
      const result = await this.control(identity, { op: 'drain' }, generation)
      return result.conversation !== null
    },
    async control(who: Identity, command: Command | { op: 'drain' }, started?: number, attachments?: (fresh: boolean) => void) {
      const event = command.op === 'read' || command.op === 'send' ? command.event : undefined
      const started_at_ms = await authorize(who, event, command.op === 'send' ? command.request : undefined)
      adopt()
      if (command.op === 'question') {
        if (!options.toolQuestions) throw new Error('Private questions unavailable')
        const conversation = execute({ op: 'question_control', identity: who, command: command.command })
        questions.notify(conversation)
        await authorize(who)
        return { conversation, host: {} }
      }
      if (command.op === 'steer' || command.op === 'promote_now') {
        const job = active
        const steer = job?.request === command.after && !job.abort.signal.aborted && !job.automatic ? job.steer : undefined
        const offer = execute({ op: 'steer', identity: who, process, input: command, ready: !!steer }) as { receipt: unknown; input?: string }
        let conversation = offer.receipt
        if (offer.input && steer && job) {
          job.observeCorrection = true
          const accepted = await steer(command.request, offer.input)
          conversation = execute({ op: 'steer_result', after: command.after, request: command.request, accepted })
          if (!accepted) job.observeCorrection = false
        }
        await authorize(who)
        return { conversation, host: {} }
      }
      const verified = command.op === 'drain'
        ? await options.organization.execute({ op: 'session', ...identity, command: { op: 'conversation_wake' } })
        : undefined
      if (command.op === 'drain' && (active || started !== generation)) return { conversation: { pending: true }, host: {} }
      if (command.op === 'read') command = { op: 'read' }
      if (command.op === 'send' && active && command.request !== active.request) throw new Error('Previous execution is still settling')
      // Images go to the model with the turn they arrive with; the turn record keeps only the text.
      let images: readonly string[] | undefined
      if (command.op === 'send') ({ images, ...command } = command)
      const result = execute({ op: 'control', identity: who, process, policy: options.policy, routing, configured_model_only: configured, hand: !!options.connection?.hand, active: active?.request ?? null,
        command: command.op === 'drain' ? { op: 'drain', verified } : command.op === 'send' ? { ...command, started_at_ms, ...(images?.length ? { attached: images.length } : {}) } : command }, reply => {
        const { dispatch } = reply as Reply
        if (dispatch?.queued_images) {
          if (!options.takeImages) throw new Error('Queued images unavailable')
          images = options.takeImages(dispatch.request, dispatch.queued_images)
        }
        attachments?.(!!dispatch)
      }) as Reply
      if (result.dispatch) {
        if (active) throw new Error('Previous native execution is still settling')
        start(result.dispatch, images)
      }
      if (result.stop && active?.request === result.stop) {
        active.abort.abort()
      }
      await authorize(who, event)
      return { conversation: result.conversation, host: result.host }
    },
    /** Resumes a turn that a lost instance of this object left running. Returns whether a turn runs here now.
     * The resumed run checks authority before any other work, so a turn whose authority lapsed settles there. */
    async resume(): Promise<boolean> {
      adopt()
      return !!active
    },
    async dispose() {
      if (!active) return
      active.abort.abort()
      await active.done
    },
  }
}

export declare namespace create {
  type Options = Engine.bind.Options & {
    agentModule: WebAssembly.Module
    organization: Session.Organization
    binding: { session: string; context: { scope: Session.Scope }; [field: string]: unknown }
    configuration: Contracts.AgentConfiguration & { provider: Contracts.ModelProvider; model: string; max_tokens: number }
    policy: Policy
    routing?: Routing | 'configured' | undefined
    toolQuestions?: boolean
    armResearch?(): Promise<void>
    standingPlan?(plan: unknown): Promise<unknown>
    takeImages?(request: string, ids: string[]): string[]
    dispatch: Turn.ProviderDispatch
    cells?: Contracts.RuntimeOptions['cells']
    connection?: Pick<Session.connect.Options, 'hand' | 'machine' | 'exec' | 'vfs' | 'push' | 'tasks' | 'onTaskReady' | 'history' | 'github' | 'readback'>
    handoff?: TurnHandoff | undefined
    waitUntil(promise: Promise<unknown>, turn?: TurnHandoff): void
    /** Prepares the turn `request` after its send returned, or after a new instance of the object resumed it. A failure here interrupts the turn. */
    beforeTurn?(request: string, resumed: boolean): Promise<void>
    /** The admitted task event, for a session that is attached to a task. */
    event?: unknown
    /** Called one time when a turn ends. `report` is null when the turn did not confirm cleanly; `limit` then names the host limit that stopped it, if one did. */
    finished?(request: string, report: Contracts.TurnReport | null, limit?: TaskLimit): void
  }
}
