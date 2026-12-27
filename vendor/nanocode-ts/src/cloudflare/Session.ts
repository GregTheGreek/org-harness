import * as AgentRuntime from '../AgentRuntime.ts'
import type * as Contracts from '../Contracts.ts'

export * as Sql from './Sql.ts'

export async function run(options: run.Options): Promise<Contracts.TurnReport> {
  if (options.configuration.session_id !== options.session)
    throw new Error('Native session mismatch')
  await check(options)
  const runtime = await AgentRuntime.instantiate(options.module, options.sql, {
    resume: true,
    ...(options.published ? { published: options.published } : {}),
  })
  try {
    await check(options)
    await runtime.open(options.configuration, options.runtime)
    return await drive(runtime, options)
  } finally {
    await runtime.dispose()
  }
}

export declare namespace run {
  type Options = drive.Options & {
    configuration: Contracts.AgentConfiguration
    module: WebAssembly.Module
    published?: Contracts.HostOptions['published']
    runtime: Contracts.RuntimeOptions
    sql: Contracts.SqlHost
  }
}

async function check(options: drive.Options) {
  options.signal.throwIfAborted()
  await options.check()
  options.signal.throwIfAborted()
}

export async function drive(
  runtime: AgentRuntime.AgentRuntime,
  options: drive.Options,
): Promise<Contracts.TurnReport> {
  const { images, metadata, prompt, request, session, signal } = options
  if (!request || request === options.recover) throw new Error('A fresh native request is required')
  if (options.resume && options.recover) throw new Error('A resumed request recovers no other request')
  await check(options)
  let pending = await runtime.pending(session)
  const resumed = options.resume === true && pending.some(({ report }) => report.request_id === request)
  if (resumed && pending[0]?.report.request_id !== request)
    throw new Error('Pending native execution requires review')
  if (options.resume && !resumed) {
    const known = await runtime.turn(session, request)
    if (known) return known.report
  }
  if (options.recover && options.recoverSteers?.length && pending.length) {
    const queued = pending.filter(({ report }) => report.request_id !== options.recover)
    if (
      queued.some(
        ({ report }) =>
          report.status !== 'queued' ||
          report.request_id === request ||
          !options.recoverSteers?.includes(report.request_id),
      )
    )
      throw new Error('Pending native execution requires review')
    for (const { report } of queued) {
      await check(options)
      const result = await runtime.cancel(session, report.request_id, {})
      if (
        !result.dequeued ||
        result.turn?.report.request_id !== report.request_id ||
        result.turn.report.status !== 'cancelled'
      )
        throw new Error('Queued steering cancellation is unconfirmed')
    }
    pending = await runtime.pending(session)
  }
  if (pending.length && !resumed) {
    const prior = pending[0]?.report.request_id
    if (pending.length !== 1 || !prior || options.recover !== prior)
      throw new Error('Pending native execution requires review')
    await check(options)
    await runtime.cancel(session, prior, {})
    if ((await runtime.pending(session)).length) {
      await check(options)
      const driven = await runtime.drive(prior)
      if (driven.finished?.report.request_id !== prior)
        throw new Error('Native cancellation is unconfirmed')
    }
    if ((await runtime.pending(session)).length)
      throw new Error('Native cancellation is unconfirmed')
  }
  await check(options)
  if (options.settings) {
    await runtime.settings(options.settings)
    await check(options)
  }
  if (!resumed) {
    const submitted = await runtime.submit(session, {
      ...(images?.length ? { images: [...images] } : {}),
      metadata,
      prompt,
      request_id: request,
    })
    if (submitted.submitted !== 'accepted')
      throw new Error('Native admission is uncertain; do not replay')
  }
  let cancellation: Promise<unknown> | undefined
  const cancel = () => {
    cancellation ??= runtime.cancel(session, request, {}).catch(() => undefined)
  }
  signal.addEventListener('abort', cancel, { once: true })
  const inflight = new Set<Promise<boolean>>()
  let live = true
  try {
    options.steering?.((id, text) => {
      if (!live || signal.aborted) return Promise.resolve(false)
      const pending = runtime.steer(id, text, request)
      inflight.add(pending)
      const release = () => inflight.delete(pending)
      void pending.then(release, release)
      return pending
    })
    for (;;) {
      await check(options)
      const driven = await runtime.drive(request)
      if (
        driven.retry ||
        driven.idle ||
        driven.busy ||
        (driven.request_id && driven.request_id !== request)
      )
        throw new Error('Native execution is incomplete; do not replay')
      if (driven.finished) {
        if (driven.finished.report.request_id !== request)
          throw new Error('Unexpected native receipt')
        await check(options)
        return driven.finished.report
      }
      if (driven.waiting) await runtime.changed(signal)
      else if (driven.resumed !== request) throw new Error('Unexpected native continuation')
    }
  } catch (error) {
    cancel()
    await cancellation
    throw error
  } finally {
    live = false
    signal.removeEventListener('abort', cancel)
    await Promise.allSettled(inflight)
  }
}

export declare namespace drive {
  type Options = {
    steering?(steer: (id: string, prompt: string) => Promise<boolean>): void
    images?: readonly string[] | undefined
    session: string
    request: string
    prompt: string
    metadata: unknown
    settings?: Contracts.RuntimeSettings
    recover: string | null
    recoverSteers?: readonly string[] | undefined
    resume?: boolean | undefined
    signal: AbortSignal
    check(): Promise<void>
  }
}
