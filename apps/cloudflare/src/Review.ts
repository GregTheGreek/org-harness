import * as Native from 'nanocode-ts/cloudflare/session'
import type { Contracts } from 'nanocode-ts'
import * as FirstPass from './FirstPass.ts'
import * as Alarm from './Alarm.ts'
import * as Engine from './Engine.ts'
import * as Turn from './Turn.ts'
import type * as Chat from './Chat.ts'

export type Policy = { interval_ms: number; timeout_ms: number; attempts: number; requests: number; requests_per_attempt: number; request_bytes: number; page_gates: number; adjacent_gates?: number; page_bytes: number; proposals: number }
export type Audience = 'personal' | 'project' | 'organization'
export type Copy = { audience: Audience; target: { id: string; revision: number } | null; kind: 'preference' | 'feedback' | 'procedure' | 'reference' | 'observation' | 'unspecified'; title: string; summary: string; document: string; evidence: string; uncertainty: string }
export type EvidenceRequest = { session: string }
type Collection = { attempt: string; requests: EvidenceRequest[] }
export type Command = { op: 'link'; revision: number; coordinator: string | null; patterns?: boolean } | { op: 'consolidate'; revision: number; sources: string[]; patterns?: boolean } | { op: 'inspect'; audience: Audience; id: string } | { op: 'search'; audience: Audience; query: string; after: string | null } | { op: 'edit'; revision: number; id: string; copy: Copy } | { op: 'approve' | 'reconcile' | 'retry_publication'; revision: number; id: string } | { op: 'read' } | { op: 'enable'; revision: number; policy: Policy } | { op: 'pause'; revision: number } | { op: 'retry'; revision: number; acknowledge: string; policy: Policy } | { op: 'dismiss'; revision: number; id: string }
type State = { revision: number; cursor: number; attempts: number; requests: number; phase: { status: string; attempt?: string }; pending: unknown[]; last_review: { skipped: string | null; question: string | null } | null; group: unknown; comparison?: unknown; alarm_ms: number | null }
type ControlResult<C extends Command> = C extends { op: 'inspect' | 'search' } ? unknown : State
type Dispatch = { automatic: boolean; attempt: string; session: string; deadline_ms: number; instructions: string; prompt: string; tools: Contracts.HostTool[] }
type Reply = { maintenance?: { id: string; request: unknown } | null; confirm_patterns?: EvidenceRequest[]; state: State; collection?: Collection; comparison?: unknown; dispatch: Dispatch | null; memory_request?: unknown; publication_done?: { id: string; request: string } | null }
type Active = { abort: AbortController; done: Promise<void> }

export function create(options: create.Options) {
  options = { ...options, binding: structuredClone(options.binding), configuration: structuredClone(options.configuration), limits: { ...options.limits } }
  if (!Number.isSafeInteger(options.configuration.max_tokens) || options.configuration.max_tokens <= 0)
    throw new Error('Positive provider output-token policy required')
  const schedule = options.schedule ?? Alarm.create(options)
  const { sql, execute } = Engine.bind(options, { review: options.configuration.provider })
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
  const commit = async (command?: unknown): Promise<Reply> => options.storage.transaction(async transaction => {
    const reply = command ? execute(command) as Reply : read()
    if (reply.confirm_patterns) return reply
    await schedule(transaction, { op: 'review', due_ms: reply.state.alarm_ms })
    return reply
  })
  const collect = async ({ attempt, requests }: Collection): Promise<Reply> => {
    const route = options.evidence
    let unavailable: string | undefined
    try {
      if (!route) throw new Error('Private review routing unavailable')
      const read = async (request: EvidenceRequest) => {
        unavailable = request.session
        const value = await route(request)
        unavailable = undefined
        return value
      }
      await authorize()
      let remaining = options.limits.result_bytes
      const bounded = (value: unknown) => {
        remaining -= new TextEncoder().encode(JSON.stringify(value)).byteLength
        if (remaining < 0) throw new Error('Joint review exceeds result policy')
        return value
      }
      const snapshots: unknown[] = []
      for (const request of requests) snapshots.push(bounded(await read(request)))
      const plan = execute({ op: 'compare_plan', attempt, snapshots }) as { reads: unknown[]; confirm: EvidenceRequest[]; index?: unknown }
      const notes = []
      for (const command of plan.reads) notes.push(bounded(await organization(command)))
      const confirm = async () => {
        for (const request of plan.confirm) {
          const result = await read(request) as { current?: boolean }
          if (result.current !== true) throw new Error('Review source changed')
        }
        await authorize()
      }
      await confirm()
      if (plan.index) {
        const pattern = async (op: string, answer?: string) => {
          const index = await organization(plan.index)
          await confirm()
          return execute({ op: 'pattern', attempt, snapshots, step: { op, index, answer } }) as
            { work?: { prompt: string; instructions: string; request_bytes: number; timeout_ms: number } }
        }
        const { work } = await pattern('start')
        if (work) {
          const answer = await FirstPass.run({
            module: options.agentModule, sql, configuration: options.configuration, instructions: { project: work.instructions },
            prompt: work.prompt, signal: AbortSignal.timeout(work.timeout_ms), send: options.dispatch,
            check: async () => { await pattern('check') },
            charge(bytes) { if (bytes > work.request_bytes) throw new Error('Joint review request too large') },
          })
          await pattern('finish', answer)
        }
      }
      return await commit({ op: 'compared', attempt, result: { snapshots, notes } })
    } catch {
      return commit({ op: 'compared', attempt, result: null, unavailable })
    }
  }
  const settle = async (command?: unknown) => {
    const reply = await commit(command)
    return reply.collection ? collect(reply.collection) : reply
  }
  let maintaining: Promise<void> | undefined
  const maintain = () => maintaining ??= (async () => {
    await authorize()
    let reply = await settle({ op: 'maintain', identity })
    while (reply.maintenance) {
      const { id, request } = reply.maintenance
      const result = await organization(request) as { status: string }
      if (!['saved', 'forgotten', 'unchanged', 'superseded', 'skipped'].includes(result.status))
        throw new Error('Memory change was not confirmed')
      await authorize()
      reply = await settle({ op: 'maintain', identity, completed: id })
    }
  })().finally(() => { maintaining = undefined })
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
    let report: Contracts.TurnReport | null = null
    const timer = setTimeout(() => job.abort.abort(), input.deadline_ms - Date.now())
    try {
      await check()
      const related = input.automatic && options.related
      report = await Native.run({
        module: options.agentModule, sql,
        session: input.session, request: input.attempt, metadata: {}, recover: null,
        prompt: input.prompt, check, signal: job.abort.signal,
        configuration: { ...Turn.configuration(options.configuration, input.session), ...Turn.hostToolsOnly, tools: input.tools },
        runtime: {
          instructions: input.instructions,
          loopGuard: async invocation => { await check(); return command('guard', { invocation }) as Contracts.GuardDecision },
          tools: { call: async (name, input, _signal, context) => {
            await check()
            const result = command('tool', { session: context.session_id, name, input }) as { output?: unknown; index_request?: unknown; memory_request?: unknown; read?: boolean; proposal?: unknown }
            if (result.index_request) {
              const index = await organization(result.index_request)
              await check()
              const prior = related && await related()
              await check()
              const source = command('source_done', { index })
              return prior ? { ...source as object, untrusted_prior: prior } : source
            }
            if (result.memory_request) {
              const response = await organization(result.memory_request) as { success: boolean; output: unknown }
              await check()
              if (!response.success) throw new Error('Authorized memory read failed')
              if (result.read) {
                const receipt = command('read_done', { output: response.output, proposal: result.proposal }) as { output?: unknown }
                if (result.proposal) return receipt.output
              } else command('memory_done')
              return response.output
            }
            await check()
            return result.output
          } },
          dispatch: Turn.dispatch({ send: options.dispatch, signal: job.abort.signal, check,
            charge: bytes => command('dispatch', { bytes }) }),
        },
      })
      await check()
    } catch {
      report = null
      job.abort.abort()
    } finally {
      clearTimeout(timer)
      try { await settle({ op: 'finish', process, attempt: input.attempt, report }) }
      catch {
        try { await settle({ op: 'finish', process, attempt: input.attempt, report: null }) }
        catch { /* A concurrent pause or timeout already fenced this attempt. */ }
      }
      await settle()
    }
  }
  return {
    async evidence(read: EvidenceRequest) {
      await authorize()
      const value = execute({ op: 'evidence', read })
      await authorize()
      return value
    },
    async control<C extends Command>(who: Chat.Identity, command: C, automatic = false): Promise<ControlResult<C>> {
      await authorize(who)
      if (automatic && command.op === 'read' && read().state.pending.length) await maintain()
      if (active && (command.op === 'enable' || command.op === 'retry')) throw new Error('Previous review is still settling')
      let reply = await settle({ op: 'control', identity: who, command })
      if (reply.confirm_patterns) {
        if (!options.evidence) throw new Error('Private review routing unavailable')
        for (const request of reply.confirm_patterns) {
          const result = await options.evidence(request) as { current?: boolean }
          if (result.current !== true) throw new Error('Review source changed')
        }
        await authorize(who)
        reply = await settle({ op: 'confirmed', identity: who, command, reads: reply.confirm_patterns })
      }
      if (active && reply.state.phase.status !== 'running') {
        active.abort.abort()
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
      return (reply.comparison ? { ...reply.state, comparison: reply.comparison } : reply.state) as ControlResult<C>
    },
    async related(who: Chat.Identity) {
      await authorize(who)
      const value = execute({ op: 'related', identity: who })
      await authorize(who)
      return value as unknown
    },
    async export(who: Chat.Identity, after: number, gates: number) {
      await authorize(who)
      const value = execute({ op: 'export', identity: who, after, gates })
      await authorize(who)
      return value as unknown
    },
    async alarm(automatic = false) {
      await authorize()
      if (active && read().state.phase.status !== 'running') {
        await active.done
        await settle()
        return
      }
      if (automatic) await maintain()
      const reply = await settle({ op: 'alarm', process, automatic })
      if (active && reply.state.phase.status !== 'running') active.abort.abort()
      await settle()
      if (!reply.dispatch) return
      if (active) throw new Error('Previous review is still settling')
      const job: Active = { abort: new AbortController(), done: Promise.resolve() }
      active = job
      job.done = run(reply.dispatch, job).finally(() => { if (active === job) active = undefined })
      await job.done
      if (automatic) await maintain()
    },
    async dispose() { active?.abort.abort(); await active?.done },
  }
}

export declare namespace create {
  type Options = Engine.bind.Options & Pick<Chat.create.Options,
    'agentModule' | 'organization' | 'binding' | 'configuration' | 'dispatch'
  > & { schedule?: ReturnType<typeof Alarm.create>; evidence?(read: EvidenceRequest): Promise<unknown>; related?(): Promise<unknown> }
}
