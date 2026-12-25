import * as AgentRuntime from '../../../output/cloudflare-sdk/AgentRuntime.js'
import type * as Contracts from '../../../output/cloudflare-sdk/Contracts.js'
import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Engine from './Engine.ts'
import * as Session from './Session.ts'

export type Identity = { scope: Session.Scope; session: string }
export type Policy = { max_turns: number; requests_per_turn: number; timeout_ms: number; request_bytes: number }
/** `event` marks a task turn: the task event that the organization admitted. The organization then checks the session with the task permit rule. */
export type Command = { op: 'read'; event?: unknown } | { op: 'send'; request: string; prompt: string; after: string | null; acknowledge: string | null; event?: unknown } | { op: 'stop'; request: string }
type Dispatch = { request: string; prompt: string; deadline_ms: number; event?: unknown }
type Reply = { conversation: unknown; host: unknown; dispatch: Dispatch | null; stop: string | null }
type ProviderDispatch = (...args: [...Parameters<Contracts.RuntimeOptions['dispatch']>, beforePhysicalDispatch: () => Promise<void>]) => ReturnType<Contracts.RuntimeOptions['dispatch']>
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
    const result = await options.organization.execute(command) as { authorized?: boolean }
    if (result.authorized !== true) throw new Error('Conversation authority was not confirmed')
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
        ...options.configuration,
        subagents: false, codesign: false, code_mode: false, host_cells: false,
        claude_orchestration: 'direct', codex_orchestration: 'direct', headless: options.configuration.provider === 'codex',
        ...connection.configuration, scope: identity.session,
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
        dispatch: async (request, signal, timing) => {
          await check()
          command('dispatch', { bytes: request.length })
          const response = await options.dispatch(request, AbortSignal.any([signal, job.abort.signal]), timing, check)
          try { await check(); return response }
          catch (error) { await response.body?.cancel(); throw error }
        },
      })
      await check()
      for (const pending of await runtime.pending(identity.session))
        await runtime.cancel(identity.session, pending.report.request_id, {})
      const submitted = await runtime.submit(identity.session, { request_id: input.request, prompt: input.prompt, metadata: input.event ?? {} })
      if (submitted.submitted !== 'accepted') throw new Error('Native admission is uncertain; do not replay')
      for (;;) {
        await check()
        const driven = await runtime.drive(input.request)
        if (driven.retry) throw new Error('Interrupted native execution requires review')
        if (driven.finished) { report = driven.finished.report; break }
        if (driven.idle) throw new Error('Native execution ended without a receipt')
        if (driven.waiting) await runtime.changed(job.abort.signal)
      }
      await check()
    } catch {
      report = null
      job.abort.abort()
      await cancel().catch(() => {})
    } finally {
      clearTimeout(timer)
      await job.runtime?.dispose().catch(() => {})
      try { command('finish', { report }) }
      catch { report = null; command('finish', { report: null }) }
      options.finished?.(input.request, report)
    }
  }
  return {
    async control(who: Identity, command: Command) {
      const event = command.op === 'stop' ? undefined : command.event
      await authorize(who, event)
      if (command.op === 'read') command = { op: 'read' }
      if (command.op === 'send' && active && command.request !== active.request) throw new Error('Previous execution is still settling')
      const result = execute({ op: 'control', identity: who, process, policy: options.policy, active: active?.request ?? null, command }) as Reply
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
    dispatch: ProviderDispatch
    cells?: Contracts.RuntimeOptions['cells']
    connection?: Pick<Session.connect.Options, 'hand' | 'history'>
    waitUntil(promise: Promise<unknown>): void
    /** The admitted task event, for a session that is attached to a task. */
    event?: unknown
    /** Called one time when a turn ends. `report` is null when the turn did not confirm cleanly. */
    finished?(request: string, report: Contracts.TurnReport | null): void
  }
}
