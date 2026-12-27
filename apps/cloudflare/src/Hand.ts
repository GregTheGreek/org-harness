import { Remote } from 'nanocode-ts'
import type { Contracts } from 'nanocode-ts'
import * as Engine from './Engine.ts'
import type { Identity, Policy, Command, DevelopmentLimits } from './HandControl.ts'
import type { Organization } from './Session.ts'

export function create(options: create.Options): create.ReturnType {
  if (!Number.isSafeInteger(options.timeoutMs) || options.timeoutMs <= 0)
    throw new Error('hand timeout must be a positive integer')
  const { execute } = Engine.bind(options, 'hand')
  const authorize = async (command: unknown) => {
    const result = await options.organization.execute(command) as { authorized?: boolean }
    if (result.authorized !== true) throw new Error('hand authorization was not confirmed')
  }
  const check = async (connection: string) => {
    const { authorization } = execute({ op: 'check', connection }) as { authorization: unknown }
    await authorize(authorization)
    return execute({ op: 'check', connection }) as { expires_at_ms: number }
  }
  let active: { connection: string; executor: Remote.Executor<WebSocket>; ready: Promise<string>; timer: ReturnType<typeof setTimeout> } | undefined
  const close = async (entry: NonNullable<typeof active>) => {
    if (active !== entry) return
    active = undefined
    clearTimeout(entry.timer)
    try { execute({ op: 'close', connection: entry.connection }) }
    finally { await entry.executor.dispose('hand attachment closed; dispatched work is not repeated') }
  }
  return {
    async control(identity, policy, command) {
      const authorization = execute({ op: 'control_authorization', identity })
      await authorize(authorization)
      if (command.op === 'issue') await authorize(execute({ op: 'authorization' }))
      const result = execute({ op: 'control', identity, policy, command })
      if (command.op === 'revoke' && active) {
        const entry = active
        active = undefined
        clearTimeout(entry.timer)
        await entry.executor.dispose('hand lease revoked; dispatched work is not repeated')
      }
      await authorize(authorization)
      return result
    },
    async bind(binding) {
      const typed = binding as { session: string; context: { scope: unknown } }
      await authorize({ op: 'session', scope: typed.context.scope, session: typed.session, command: { op: 'hand_authorize', binding } })
      execute({ op: 'bind', binding })
    },
    async issue(expiresAtMs, workbench, development = null) {
      if (!Number.isSafeInteger(expiresAtMs)) throw new Error('hand expiry must be an exact integer timestamp')
      await authorize(execute({ op: 'authorization' }))
      return execute({ op: 'issue', expires_at_ms: expiresAtMs, workbench, development })
    },
    async revoke() {
      await authorize(execute({ op: 'authorization' }))
      if (active) await close(active)
      execute({ op: 'revoke' })
    },
    async fetch(request) {
      if (request.method !== 'GET' || request.headers.get('upgrade')?.toLowerCase() !== 'websocket')
        return new Response('websocket upgrade required', { status: 426 })
      if (Remote.negotiateWireRequest(request) !== Remote.wireProtocol)
        return new Response('nanocode wire protocol required', { status: 426 })
      const token = Remote.bearerToken(request)
      if (!token) return new Response('unauthorized', { status: 401 })
      let connection: string
      let expires: number
      try {
        const redeemed = execute({ op: 'redeem', token }) as { connection: string; authorization: unknown }
        connection = redeemed.connection
        expires = (await check(connection)).expires_at_ms
      } catch {
        return new Response('unauthorized', { status: 401 })
      }
      const pair = new WebSocketPair()
      const socket = pair[1]
      socket.accept()
      const executor = Remote.accept(socket, { max_frame_bytes: options.limits.state_bytes, timeout_ms: options.timeoutMs, resumes: false })
      const ready = executor.ready().then(async () => {
        await check(connection)
        const { catalog } = execute({ op: 'offer', connection, catalog: executor.catalog }) as { catalog: string }
        return catalog
      })
      if (active) {
        clearTimeout(active.timer)
        await active.executor.dispose('hand lease replaced after expiry')
      }
      const expire = () => {
        const remaining = expires - Date.now()
        if (remaining > 0) entry.timer = setTimeout(expire, Math.min(remaining, 2 ** 31 - 1))
        else void close(entry).catch(() => executor.dispose('hand lease expired'))
      }
      const entry = { connection, executor, ready, timer: setTimeout(expire, Math.min(Math.max(0, expires - Date.now()), 2 ** 31 - 1)) }
      active = entry
      const failed = () => { void close(entry).catch(() => executor.dispose('hand attachment failed')) }
      socket.addEventListener('message', event => {
        try { executor.receive(event.data) } catch { failed() }
      })
      socket.addEventListener('close', failed)
      socket.addEventListener('error', failed)
      void ready.then(() => executor.sendFrame(Remote.handAccepted)).catch(failed)
      return new Response(null, { status: 101, webSocket: pair[0], headers: Remote.wireAccepted(request) })
    },
    async ready() {
      const entry = active
      if (!entry) throw new Error('no authenticated hand is attached')
      await entry.ready
      await check(entry.connection)
    },
    async remote(provider) {
      const entry = active
      if (!entry) throw new Error('no authenticated hand is attached; reconnect with a new token after restart')
      const catalog = await entry.ready
      await check(entry.connection)
      const { configuration, tools, instructions } = execute({ op: 'configuration', connection: entry.connection, provider }) as { configuration: Configuration; tools: Contracts.HostTool[]; instructions: string }
      const host = entry.executor.host()
      type Route = { command: object }
      type Slot = { index: number; key: string }
      const pending = new Map<string, { route: Route; intent: string }>()
      async function transfer(route: Route, operation: unknown) {
        return await options.organization.execute({ ...route, command: { ...route.command, transfer: operation } }) as { frame: string; intent?: string }
      }
      return {
        configuration, tools, instructions,
        failed: () => host.failed?.() ?? false,
        cancel: id => host.cancel(id),
        dispose: () => close(entry),
        async execute(request, id) {
          try {
            if (request.connection !== entry.connection) throw new Error('hand connection authority does not match')
            await check(entry.connection)
            if (request.op === 'remote_catalog') return { frame: catalog, max_frame_bytes: options.limits.state_bytes, timeout_ms: options.timeoutMs }
            if (request.op === 'remote_send') {
              const { frames, stages } = execute({ op: 'send', connection: entry.connection, frames: request.frames ?? [] }) as { frames: string[]; stages: (Slot & { route: Route })[] }
              for (const { index, key, route } of stages) {
                const staged = await transfer(route, { phase: 'stage', frame: frames[index] })
                if (pending.has(key)) throw new Error('duplicate in-flight hand request')
                if (staged.intent) pending.set(key, { route, intent: staged.intent })
                frames[index] = staged.frame
              }
              if (stages.length) await check(entry.connection)
              request = { ...request, frames }
            }
            const result = await host.execute(request, id)
            await check(entry.connection)
            if (request.op === 'remote_poll' && result && typeof result === 'object' && 'frames' in result) {
              const { frames, replies } = execute({ op: 'receive', connection: entry.connection, frames: result.frames }) as { frames: string[]; replies: Slot[] }
              for (const { index, key } of replies) {
                const item = pending.get(key)
                if (!item) continue
                pending.delete(key)
                await check(entry.connection)
                const saved = await transfer(item.route, { phase: 'finish', intent: item.intent, frame: frames[index] })
                await check(entry.connection)
                frames[index] = saved.frame
              }
              return { frames }
            }
            return result
          } catch (error) {
            await close(entry)
            throw error
          }
        },
      }
    },
  }
}

export type Configuration = Pick<Contracts.AgentConfiguration, 'provider' | 'hands' | 'attached_hands' | 'code_mode' | 'host_cells' | 'claude_orchestration' | 'codex_orchestration' | 'hand_tools'>

export declare namespace create {
  type Options = Engine.bind.Options & {
    organization: Organization
    timeoutMs: number
  }
  type ReturnType = {
    control(identity: Identity, policy: Policy, command: Command): Promise<unknown>
    bind(binding: unknown): Promise<void>
    issue(expiresAtMs: number, workbench: unknown, development?: DevelopmentLimits | null): Promise<unknown>
    revoke(): Promise<void>
    fetch(request: Request): Promise<Response>
    ready(): Promise<void>
    remote(provider: string): Promise<NonNullable<Contracts.RuntimeOptions['remote']> & { configuration: Configuration; tools: Contracts.HostTool[]; instructions: string }>
  }
}
