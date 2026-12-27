import * as Native from 'nanocode-ts/cloudflare/session'
import type { Contracts } from 'nanocode-ts'
import * as Engine from './Engine.ts'
import * as Turn from './Turn.ts'
import * as Session from './Session.ts'

export type Identity = { scope: Session.Scope; session: string }
export type Policy = { max_turns: number; requests_per_turn: number; timeout_ms: number; request_bytes: number }
/** `event` marks a task turn: the task event that the organization admitted. The organization then checks the session with the task permit rule. */
export type Command = { op: 'queue'; command: unknown } | { op: 'page'; window: unknown } | { op: 'receipt'; request: string } | { op: 'read'; event?: unknown } | { op: 'send'; request: string; prompt: string; after: string | null; acknowledge: string | null; event?: unknown } | { op: 'stop'; request: string }
type Dispatch = { request: string; prompt: string; deadline_ms: number; recover: string | null; hedge: NonNullable<Contracts.AgentConfiguration['hedge']>; event?: unknown }
type Reply = { conversation: unknown; host: unknown; dispatch: Dispatch | null; stop: string | null }
type Active = { request: string; abort: AbortController; done: Promise<void> }

export async function authorizeTurn(organization: Session.Organization, execute: ReturnType<typeof Engine.bind>['execute'], who: Identity, event?: unknown) {
  const command = execute({ op: 'authorization', identity: who, ...(event ? { event } : {}) })
  const result = await organization.execute(command) as { authorized?: boolean; started_at_ms?: number }
  if (result.authorized !== true) throw new Error('Conversation authority was not confirmed')
  return result.started_at_ms
}

export async function create(options: create.Options) {
  options = { ...options, configuration: structuredClone(options.configuration), binding: structuredClone(options.binding), policy: structuredClone(options.policy), limits: { ...options.limits } }
  if (!Number.isSafeInteger(options.configuration.max_tokens) || options.configuration.max_tokens <= 0)
    throw new Error('Positive provider output-token policy required')
  const { sql, execute } = Engine.bind(options, 'chat')
  const process = crypto.randomUUID()
  const identity: Identity = { scope: options.binding.context.scope, session: options.binding.session }
  const authorize = (who = identity, event?: unknown) => authorizeTurn(options.organization, execute, who, event)
  execute({ op: 'bind', binding: options.binding, selection: { provider: options.configuration.provider, model: options.configuration.model } })
  await authorize(identity, options.event)
  await Session.connect({ organization: options.organization, ...identity, provider: options.configuration.provider, model: options.configuration.model, ...options.connection, sourceEvent: options.event })
  let active: Active | undefined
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
    let inputRecorded = false
    let resolutions: unknown
    const send: Turn.ProviderDispatch = async (request, signal, timing, before) => {
      if ((!input.event && !resolutions) || inputRecorded || request.subagent) {
        const response = await options.dispatch(request, signal, timing, before)
        if (!input.event && !request.subagent && response.status === 413) command('payload_refused')
        return response
      }
      const bytes = request.body instanceof Uint8Array ? request.body : new Uint8Array(await new Response(request.body).arrayBuffer())
      const response = await options.dispatch({ ...request, body: bytes }, signal, timing, before)
      try {
        const body = JSON.parse(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes))
        if (!input.event && response.status === 413) {
          command('payload_refused')
          return response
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
      const connection = await Session.connect({ organization: options.organization, ...identity,
        provider: options.configuration.provider, model: options.configuration.model, ...options.connection, budget, sourceEvent: input.event, signal: job.abort.signal,
        ...(input.event ? {} : { turn: { request: input.request, prompt: input.prompt }, onResolutions(page: unknown) { resolutions = page } }) })
      report = await Native.run({
        module: options.agentModule, sql,
        session: identity.session, request: input.request, metadata: input.event ?? {}, recover: input.recover,
        prompt: input.prompt, check, signal: job.abort.signal,
        published(events) {
          if (job.abort.signal.aborted) return
          try { command('events', { events }) }
          catch { job.abort.abort() }
        },
        configuration: {
          ...Turn.configuration(options.configuration, identity.session), ...connection.configuration, scope: identity.session, hedge: input.hedge,
        },
        runtime: {
          ...connection.options,
          ...(options.cells ? { cells: options.cells } : {}),
          tools: { call: async (name, value, signal, context) => {
            await check()
            const result = await connection.options.tools!.call(name, value, signal, context)
            await check()
            return result
          } },
          dispatch: Turn.dispatch({ send, signal: job.abort.signal, check,
            charge(bytes) {
              const result = command('dispatch', { bytes, terminal: true }) as { authorized: true } | { authorized: false; reason: string }
              if (result.authorized === true) return
              if (result.authorized !== false || !result.reason) throw new Error('Dispatch admission unconfirmed')
              job.abort.abort()
              job.abort.signal.throwIfAborted()
            } }),
        },
      })
      if (input.event && report?.status === 'completed') await check()
    } catch (error) {
      // The turn ends as interrupted; the reason stays in the host log, without model or member content.
      console.error('chat turn failed:', input.request, error instanceof Error ? `${error.name}: ${error.message}`.slice(0, 300) : 'error')
      report = null
      job.abort.abort()
    } finally {
      clearTimeout(timer)
      try { if (!(command('finish', { report }) as { completed: boolean }).completed) report = null }
      catch { report = null; command('finish', { report: null }) }
      options.finished?.(input.request, report)
    }
  }
  return {
    async control(who: Identity, command: Command) {
      const event = command.op === 'read' || command.op === 'send' ? command.event : undefined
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
      }
      await authorize(who, event)
      return { conversation: result.conversation, host: result.host }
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
    dispatch: Turn.ProviderDispatch
    cells?: Contracts.RuntimeOptions['cells']
    connection?: Pick<Session.connect.Options, 'hand' | 'history' | 'github' | 'readback'>
    waitUntil(promise: Promise<unknown>): void
    /** The admitted task event, for a session that is attached to a task. */
    event?: unknown
    /** Called one time when a turn ends. `report` is null when the turn did not confirm cleanly. */
    finished?(request: string, report: Contracts.TurnReport | null): void
  }
}
