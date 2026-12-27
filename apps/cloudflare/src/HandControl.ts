import * as Body from './Body.ts'
import type { Scope } from './Session.ts'

export type Identity = { scope: Scope; session: string }
/** Development shell limits. A grant without them installs no shell on the hand. */
export type DevelopmentLimits = { root: string; max_sessions: number; output_bytes: number; max_yield_ms: number }
export type Policy = { provider: string; workbench: unknown; development?: DevelopmentLimits | null; max_lease_ms: number }
export type Command = { op: 'inspect' } | { op: 'issue'; review: string; expires_at_ms: number } | { op: 'revoke'; review: string }
export type Target = { handUrl: string; control(command: Command): Promise<unknown> }

export function create<E, Principal>(options: create.Options<E, Principal>) {
  return {
    async fetch(request: Request, env: E): Promise<Response> {
      const headers = { 'content-type': 'application/json', 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', 'x-content-type-options': 'nosniff' }
      const reply = (status: number, value: unknown) => new Response(JSON.stringify(value), { status, headers })
      if (request.method !== 'POST') return reply(405, { error: 'POST required' })
      const url = new URL(request.url)
      if (url.search || url.hash || request.headers.has('cookie') || request.headers.has('origin') || request.headers.has('sec-fetch-site'))
        return reply(403, { error: 'Native authenticated host control required' })
      if (request.headers.get('content-type') !== 'application/json') return reply(415, { error: 'JSON required' })
      if (!request.headers.get('authorization')?.startsWith('Bearer ')) return reply(401, { error: 'Host credential required' })
      let principal: Principal | null
      try { principal = await options.authenticate(request, env) }
      catch { return reply(503, { error: 'Host authentication unavailable' }) }
      if (principal === null) return reply(401, { error: 'Host credential expired or revoked' })
      const max = options.requestBytes(env)
      if (!Number.isSafeInteger(max) || max <= 0) return reply(503, { error: 'Invalid host byte policy' })
      const body = await Body.read(request, { limit: max, tooLarge: 'Command exceeds host byte policy', invalid: 'Invalid command body' })
      if ('error' in body) return reply(body.status, { error: body.error })
      let command: Command
      try { command = JSON.parse(body.text) as Command }
      catch { return reply(400, { error: 'Invalid command JSON' }) }
      try {
        const target = await options.target(principal, request, env)
        if (!target) return reply(403, { error: 'No grant for this session control' })
        const result = await target.control(command) as Record<string, unknown>
        return reply(200, { ...result, hand_url: target.handUrl })
      } catch {
        return reply(409, { error: 'Control refused or outcome uncertain. Refresh canonical state before another issue or revoke.' })
      }
    },
  }
}

export declare namespace create {
  type Options<E, Principal> = {
    authenticate(request: Request, env: E): Principal | null | Promise<Principal | null>
    target(principal: Principal, request: Request, env: E): Target | null | Promise<Target | null>
    requestBytes(env: E): number
  }
}
