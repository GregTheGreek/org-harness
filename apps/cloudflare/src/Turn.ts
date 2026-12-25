import type * as AgentRuntime from '../../../output/cloudflare-sdk/AgentRuntime.js'
import type * as Contracts from '../../../output/cloudflare-sdk/Contracts.js'

export type ProviderDispatch = (...args: [...Parameters<Contracts.RuntimeOptions['dispatch']>, beforePhysicalDispatch: () => Promise<void>]) => ReturnType<Contracts.RuntimeOptions['dispatch']>

export function configuration(configuration: Contracts.AgentConfiguration, session: string): Contracts.AgentConfiguration {
  return { ...configuration, scope: session, session_id: session,
    subagents: false, codesign: false, code_mode: false, host_cells: false,
    claude_orchestration: 'direct', codex_orchestration: 'direct', headless: configuration.provider === 'codex' }
}

export function dispatch(options: dispatch.Options): Contracts.RuntimeOptions['dispatch'] {
  return async (request, signal, timing) => {
    await options.check()
    options.charge(request.length)
    const response = await options.send(request, AbortSignal.any([signal, options.signal]), timing, options.check)
    try { await options.check(); return response }
    catch (error) { await response.body?.cancel(); throw error }
  }
}

export declare namespace dispatch {
  type Options = {
    send: ProviderDispatch
    signal: AbortSignal
    check(): Promise<void>
    charge(bytes: number): void
  }
}

export async function drive(runtime: AgentRuntime.AgentRuntime, options: drive.Options): Promise<Contracts.TurnReport> {
  const { session, request, prompt, metadata, check, signal } = options
  await check()
  const pending = await runtime.pending(session)
  if (pending.length) {
    const prior = pending[0]?.report.request_id
    if (pending.length !== 1 || !prior || options.recover !== prior) throw new Error('Pending native execution requires review')
    await check()
    await runtime.cancel(session, prior, {})
    if ((await runtime.pending(session)).length) throw new Error('Native cancellation is unconfirmed')
  }
  await check()
  const submitted = await runtime.submit(session, { request_id: request, prompt, metadata })
  if (submitted.submitted !== 'accepted') throw new Error('Native admission is uncertain; do not replay')
  for (;;) {
    await check()
    const driven = await runtime.drive(request)
    if (driven.retry || driven.idle || driven.busy || (driven.request_id && driven.request_id !== request))
      throw new Error('Native execution is incomplete; do not replay')
    if (driven.finished) {
      if (driven.finished.report.request_id !== request) throw new Error('Unexpected native receipt')
      await check()
      return driven.finished.report
    }
    if (driven.waiting) await runtime.changed(signal)
    else if (driven.resumed !== request) throw new Error('Unexpected native continuation')
  }
}

export declare namespace drive {
  type Options = {
    session: string
    request: string
    prompt: string
    metadata: unknown
    recover: string | null
    signal: AbortSignal
    check(): Promise<void>
  }
}
