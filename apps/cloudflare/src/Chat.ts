import * as AgentRuntime from '../../../output/cloudflare-sdk/AgentRuntime.js'
import type * as Contracts from '../../../output/cloudflare-sdk/Contracts.js'
import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Engine from './Engine.ts'
import * as Turn from './Turn.ts'
import * as Session from './Session.ts'

export type Identity = { scope: Session.Scope; session: string }
export type Policy = { max_turns: number; requests_per_turn: number; timeout_ms: number; request_bytes: number }
/** `event` marks a task turn: the task event that the organization admitted. The organization then checks the session with the task permit rule. */
export type Command = { op: 'read'; event?: unknown } | { op: 'send'; request: string; prompt: string; after: string | null; acknowledge: string | null; event?: unknown } | { op: 'stop'; request: string }
type Dispatch = { request: string; prompt: string; deadline_ms: number; recover: string | null; event?: unknown }
type Reply = { conversation: unknown; host: unknown; dispatch: Dispatch | null; stop: string | null }
type Active = { request: string; abort: AbortController; done: Promise<void>; runtime?: AgentRuntime.AgentRuntime }

export async function create(options: create.Options) {
  options = { ...options, configuration: structuredClone(options.configuration), binding: structuredClone(options.binding), policy: structuredClone(options.policy), limits: { ...options.limits } }
  if (!Number.isSafeInteger(options.configuration.max_tokens) || options.configuration.max_tokens <= 0)
    throw new Error('Positive provider output-token policy required')
  const sql = Sql.create(options.storage, { valueLimit: options.sqlValueBytes })
  let engine: Engine.create.ReturnType | undefined
  const execute = (command: unknown) => {
    try {
      engine ??= Engine.create({ ...options, module: options.module, chat: true, sql })
      const current = engine
      return options.storage.transactionSync(() => current.execute(command))
    } catch (error) { engine = undefined; throw error }
  }
  const process = crypto.randomUUID()
  const identity: Identity = { scope: options.binding.context.scope, session: options.binding.session }
  const authorize = async (who = identity, event?: unknown) => {
    const command = execute({ op: 'authorization', identity: who, ...(event ? { event } : {}) })
    const result = await options.organization.execute(command) as { authorized?: boolean; started_at_ms?: number }
    if (result.authorized !== true) throw new Error('Conversation authority was not confirmed')
    return result.started_at_ms
  }
  execute({ op: 'bind', binding: options.binding, selection: { provider: options.configuration.provider, model: options.configuration.model } })
  await authorize(identity, options.event)
  await Session.connect({ organization: options.organization, ...identity, provider: options.configuration.provider, model: options.configuration.model, ...options.connection })
  let active: Active | undefined
  const run = async (input: Dispatch, job: Active) => {
    const command = (op: string, fields = {}) => execute({ op, process, request: input.request, ...fields })
    const check = async () => {
      job.abort.signal.throwIfAborted()
      command('check')
      await authorize()
      job.abort.signal.throwIfAborted()
      command('check')
    }
    let report: Contracts.TurnReport | null = null
    const cancel = async () => {
      if (job.runtime && !job.runtime.closed) await job.runtime.cancel(identity.session, input.request, {})
    }
    const timer = setTimeout(() => {
      job.abort.abort()
      void cancel().catch(() => {})
    }, input.deadline_ms - Date.now())
    try {
      await check()
      const connection = await Session.connect({ organization: options.organization, ...identity,
        provider: options.configuration.provider, model: options.configuration.model, ...options.connection, signal: job.abort.signal })
      job.runtime = await AgentRuntime.instantiate(options.agentModule, sql, {
        resume: true,
        published(events) {
          if (job.abort.signal.aborted) return
          try { command('events', { events }) }
          catch { job.abort.abort(); void cancel().catch(() => {}) }
        },
      })
      const runtime = job.runtime
      await check()
      await runtime.open({
        ...Turn.configuration(options.configuration, identity.session), ...connection.configuration, scope: identity.session,
      }, {
        ...connection.options,
        ...(options.cells ? { cells: options.cells } : {}),
        loopGuard: async (invocation, signal) => {
          await check()
          return connection.options.loopGuard!(invocation, signal)
        },
        tools: { call: async (name, value, signal, context) => {
          await check()
          const result = await connection.options.tools!.call(name, value, signal, context)
          await check()
          return result
        } },
        dispatch: Turn.dispatch({ send: options.dispatch, signal: job.abort.signal, check,
          charge: bytes => command('dispatch', { bytes }) }),
      })
      report = await Turn.drive(runtime, { session: identity.session, request: input.request, metadata: input.event ?? {}, recover: input.recover,
        prompt: input.prompt, check, signal: job.abort.signal })
    } catch {
      report = null
      job.abort.abort()
      await cancel().catch(() => {})
    } finally {
      clearTimeout(timer)
      await job.runtime?.dispose().catch(() => {})
      try { if (!(command('finish', { report }) as { completed: boolean }).completed) report = null }
      catch { report = null; command('finish', { report: null }) }
      options.finished?.(input.request, report)
    }
  }
  return {
    async control(who: Identity, command: Command) {
      const event = command.op === 'stop' ? undefined : command.event
      const started_at_ms = await authorize(who, event)
      if (command.op === 'read') command = { op: 'read' }
      if (command.op === 'send' && active && command.request !== active.request) throw new Error('Previous execution is still settling')
      const result = execute({ op: 'control', identity: who, process, policy: options.policy, active: active?.request ?? null,
        command: command.op === 'send' ? { ...command, started_at_ms } : command }) as Reply
      if (result.dispatch) {
        if (active) throw new Error('Previous native execution is still settling')
        const job: Active = { request: result.dispatch.request, abort: new AbortController(), done: Promise.resolve() }
        active = job
        job.done = run(result.dispatch, job).finally(() => { if (active === job) active = undefined })
        options.waitUntil(job.done)
      }
      if (result.stop && active?.request === result.stop) {
        active.abort.abort()
        await active.runtime?.cancel(identity.session, result.stop, {})
      }
      await authorize(who, event)
      return { conversation: result.conversation, host: result.host }
    },
    async dispose() {
      if (!active) return
      active.abort.abort()
      await active.runtime?.cancel(identity.session, active.request, {})
      await active.done
    },
  }
}

export declare namespace create {
  type Options = {
    module: WebAssembly.Module
    agentModule: WebAssembly.Module
    storage: DurableObjectStorage
    organization: Session.Organization
    binding: { session: string; context: { scope: Session.Scope }; [field: string]: unknown }
    configuration: Contracts.AgentConfiguration & { provider: Contracts.ModelProvider; model: string; max_tokens: number }
    policy: Policy
    limits: Engine.Limits
    sqlValueBytes: number
    dispatch: Turn.ProviderDispatch
    cells?: Contracts.RuntimeOptions['cells']
    connection?: Pick<Session.connect.Options, 'hand' | 'history'>
    waitUntil(promise: Promise<unknown>): void
    /** The admitted task event, for a session that is attached to a task. */
    event?: unknown
    /** Called one time when a turn ends. `report` is null when the turn did not confirm cleanly. */
    finished?(request: string, report: Contracts.TurnReport | null): void
  }
}
