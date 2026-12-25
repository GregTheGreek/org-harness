import * as AgentRuntime from '../../../output/cloudflare-sdk/AgentRuntime.js'
import type * as Contracts from '../../../output/cloudflare-sdk/Contracts.js'
import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Engine from './Engine.ts'
import type * as Chat from './Chat.ts'

export type Policy = { interval_ms: number; timeout_ms: number; attempts: number; requests: number; requests_per_attempt: number; request_bytes: number; page_gates: number; page_bytes: number; proposals: number }
export type Audience = 'personal' | 'project' | 'organization'
export type Copy = { audience: Audience; target: { id: string; revision: number } | null; kind: 'preference' | 'feedback' | 'procedure' | 'reference' | 'observation' | 'unspecified'; title: string; summary: string; document: string; evidence: string; uncertainty: string }
export type Command = { op: 'inspect'; audience: Audience; id: string } | { op: 'search'; audience: Audience; query: string; after: string | null } | { op: 'edit'; revision: number; id: string; copy: Copy } | { op: 'approve' | 'reconcile' | 'retry_publication'; revision: number; id: string } | { op: 'read' } | { op: 'enable'; revision: number; policy: Policy } | { op: 'pause'; revision: number } | { op: 'retry'; revision: number; acknowledge: string; policy: Policy } | { op: 'dismiss'; revision: number; id: string }
type State = { revision: number; cursor: number; attempts: number; requests: number; phase: { status: string; attempt?: string }; pending: unknown[]; alarm_ms: number | null }
type ControlResult<C extends Command> = C extends { op: 'inspect' | 'search' } ? unknown : State
type Dispatch = { attempt: string; session: string; deadline_ms: number; instructions: string; prompt: string; tools: Contracts.HostTool[] }
type Reply = { state: State; dispatch: Dispatch | null; memory_request?: unknown; publication_done?: { id: string; request: string } | null }
type Active = { session: string; attempt: string; abort: AbortController; done: Promise<void>; runtime?: AgentRuntime.AgentRuntime }

export function create(options: create.Options) {
  options = { ...options, binding: structuredClone(options.binding), configuration: structuredClone(options.configuration), limits: { ...options.limits } }
  if (!Number.isSafeInteger(options.configuration.max_tokens) || options.configuration.max_tokens <= 0)
    throw new Error('Positive provider output-token policy required')
  const sql = Sql.create(options.storage, { valueLimit: options.sqlValueBytes })
  let engine: Engine.create.ReturnType | undefined
  const execute = (command: unknown): unknown => {
    try {
      engine ??= Engine.create({ ...options, review: { provider: options.configuration.provider }, sql })
      const current = engine
      return options.storage.transactionSync(() => current.execute(command))
    } catch (error) { engine = undefined; throw error }
  }
  const organization = async (command: unknown): Promise<unknown> => {
    const result = await options.organization.execute(command)
    try { return structuredClone(result) }
    finally { (result as Partial<Disposable> | null)?.[Symbol.dispose]?.() }
  }
  const process = crypto.randomUUID()
  const identity = { scope: options.binding.context.scope, session: options.binding.session }
  execute({ op: 'bind', binding: options.binding })
  const authorize = async (who = identity) => {
    const result = await organization(execute({ op: 'authorization', identity: who })) as { authorized?: boolean }
    if (result.authorized !== true) throw new Error('Review authority was not confirmed')
  }
  const read = (): Reply => execute({ op: 'control', identity, command: { op: 'read' } }) as Reply
  const settle = async (command?: unknown): Promise<Reply> => options.storage.transaction(async transaction => {
    const reply = command ? execute(command) as Reply : read()
    if (reply.state.alarm_ms === null) await transaction.deleteAlarm()
    else await transaction.setAlarm(reply.state.alarm_ms)
    return reply
  })
  let active: Active | undefined
  const run = async (input: Dispatch, job: Active) => {
    const command = (op: string, fields = {}) => execute({ op, process, attempt: input.attempt, ...fields })
    const check = async () => {
      job.abort.signal.throwIfAborted()
      command('check')
      await authorize()
      job.abort.signal.throwIfAborted()
      command('check')
    }
    const cancel = async () => {
      if (job.runtime && !job.runtime.closed) await job.runtime.cancel(input.session, input.attempt, {})
    }
    let report: Contracts.TurnReport | null = null
    const timer = setTimeout(() => { job.abort.abort(); void cancel().catch(() => {}) }, input.deadline_ms - Date.now())
    try {
      await check()
      job.runtime = await AgentRuntime.instantiate(options.agentModule, sql, { resume: true })
      const runtime = job.runtime
      await check()
      await runtime.open({ ...options.configuration, scope: input.session, session_id: input.session,
        subagents: false, codesign: false, code_mode: false, host_cells: false,
        claude_orchestration: 'direct', codex_orchestration: 'direct', headless: options.configuration.provider === 'codex', tools: input.tools,
      }, {
        instructions: input.instructions,
        loopGuard: async invocation => { await check(); return command('guard', { invocation }) as Contracts.GuardDecision },
        tools: { call: async (name, input, _signal, context) => {
          await check()
          const result = command('tool', { session: context.session_id, name, input }) as { output?: unknown; memory_request?: unknown }
          if (result.memory_request) {
            const response = await organization(result.memory_request) as { success: boolean; output: unknown }
            await check()
            if (!response.success) throw new Error('Authorized memory read failed')
            command('memory_done')
            return response.output
          }
          await check()
          return result.output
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
      const submitted = await runtime.submit(input.session, { request_id: input.attempt, prompt: input.prompt, metadata: {} })
      if (submitted.submitted !== 'accepted') throw new Error('Review admission is uncertain; do not replay')
      for (;;) {
        await check()
        const driven = await runtime.drive(input.attempt)
        if (driven.retry || driven.idle) throw new Error('Review execution is incomplete; do not replay')
        if (driven.finished) { report = driven.finished.report; break }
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
      try { await settle({ op: 'finish', process, attempt: input.attempt, report }) }
      catch {
        try { await settle({ op: 'finish', process, attempt: input.attempt, report: null }) }
        catch { /* A concurrent pause or timeout already fenced this attempt. */ }
      }
      await settle()
    }
  }
  return {
    async control<C extends Command>(who: Chat.Identity, command: C): Promise<ControlResult<C>> {
      await authorize(who)
      if (active && (command.op === 'enable' || command.op === 'retry')) throw new Error('Previous review is still settling')
      let reply = await settle({ op: 'control', identity: who, command })
      if (active && reply.state.phase.status !== 'running') {
        active.abort.abort()
        await active.runtime?.cancel(active.session, active.attempt, {}).catch(() => {})
      }
      await settle()
      await authorize(who)
      if (reply.memory_request) {
        const result = await organization(reply.memory_request)
        await authorize(who)
        if (!reply.publication_done) return result as ControlResult<C>
        reply = await settle({ op: 'publication_done', identity: who, ...reply.publication_done, outcome: result })
        await authorize(who)
      }
      return reply.state as ControlResult<C>
    },
    async export(who: Chat.Identity, after: number, gates: number) {
      await authorize(who)
      const value = execute({ op: 'export', identity: who, after, gates })
      await authorize(who)
      return value as unknown
    },
    async alarm() {
      await authorize()
      if (active && read().state.phase.status !== 'running') {
        await active.done
        await settle()
        return
      }
      const reply = await settle({ op: 'alarm', process })
      if (active && reply.state.phase.status !== 'running') active.abort.abort()
      await settle()
      if (!reply.dispatch) return
      if (active) throw new Error('Previous review is still settling')
      const job: Active = { session: reply.dispatch.session, attempt: reply.dispatch.attempt, abort: new AbortController(), done: Promise.resolve() }
      active = job
      job.done = run(reply.dispatch, job).finally(() => { if (active === job) active = undefined })
      await job.done
    },
    async dispose() { active?.abort.abort(); await active?.done },
  }
}

export declare namespace create {
  type Options = Pick<Chat.create.Options, 'module' | 'agentModule' | 'storage' | 'organization' | 'binding' | 'configuration' | 'limits' | 'sqlValueBytes' | 'dispatch'>
}
