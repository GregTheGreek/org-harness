import * as PlanModels from '../../../.deps/nanocode-ts/src/client/Plans.ts'
import * as Egress from '../../../.deps/nanocode-ts/src/plans/Egress.ts'
import type * as Plans from '../../../.deps/nanocode-ts/src/plans/Plans.ts'
import * as Cloudflare from '../../../.deps/nanocode-ts/src/plans/cloudflare/Egress.ts'
import type * as Chat from '../src/Chat.ts'

export type Route =
  | { readonly provider: 'claude' }
  | { readonly provider: 'codex'; readonly relay: Cloudflare.Relay }

export function route(env: route.Env): Route {
  if (!env.MODEL?.trim() || env.MODEL !== env.MODEL.trim()) throw new Error('An exact model name is required')
  const provider = env.MODEL_PROVIDER
  if (provider !== 'codex' && provider !== 'claude') throw new Error('This host supports claude and codex plans')
  if (!PlanModels.serves(provider, env.MODEL)) throw new Error('Model does not match the configured plan')
  if (typeof env.PLAN_SECRET !== 'string' || env.PLAN_SECRET.length < 32) throw new Error('PlanVault requires PLAN_SECRET of at least 32 characters')
  if (provider === 'claude') return { provider }
  const url = env.RELAY_URL
  const secret = env.RELAY_SECRET
  const origin = url && URL.parse(url)
  if (!origin || origin.protocol !== 'https:' || origin.origin !== url)
    throw new Error('Codex requires a trusted HTTPS relay origin without a path')
  if (typeof secret !== 'string' || !/^[!-~]{32,}$/.test(secret) || secret === env.PLAN_SECRET)
    throw new Error('Codex requires a separate RELAY_SECRET of at least 32 printable characters without spaces')
  return { provider, relay: Cloudflare.relay({ url: origin.origin, secret }) }
}

export declare namespace route {
  type Env = {
    readonly MODEL: string
    readonly MODEL_PROVIDER: string
    readonly PLAN_SECRET: string
    readonly RELAY_SECRET?: string
    readonly RELAY_URL?: string
  }
}

export function create(options: create.Options): Chat.create.Options['dispatch'] {
  const { route } = options
  return async (request, signal, _timing, beforePhysicalDispatch) => {
    if (request.provider !== route.provider) throw new Error('Request does not match the configured backend')
    if (typeof beforePhysicalDispatch !== 'function') throw new Error('Current physical-dispatch authorization required')
    signal.throwIfAborted()
    let dispatched = false
    return Egress.send(options.account(), {
      provider: route.provider, endpoint: request.endpoint, method: request.method, headers: request.headers,
      body: new Uint8Array(await new Response(request.body as BodyInit).arrayBuffer()),
    }, {
      signal,
      fetch: async (input, init) => {
        if (dispatched) throw new Error('Automatic plan retry refused: a new native dispatch reservation is required')
        await beforePhysicalDispatch()
        signal.throwIfAborted()
        dispatched = true
        if (route.provider === 'codex') return route.relay.fetch(new Request(input, init))
        return (options.fetch ?? fetch)(input, init)
      },
    })
  }
}

export declare namespace create {
  type Options = {
    readonly account: () => Plans.Account
    readonly fetch?: typeof fetch
    readonly route: Route
  }
}
