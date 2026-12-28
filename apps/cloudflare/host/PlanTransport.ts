import { Plans as PlanModels } from 'nanocode-ts/client'
import { Egress } from 'nanocode-ts/plans'
import type { Plans } from 'nanocode-ts/plans'
import * as Cloudflare from 'nanocode-ts/plans/cloudflare/egress'
import type * as Chat from '../src/Chat.ts'

export type Route =
  | { readonly provider: 'claude' }
  | { readonly provider: 'codex'; readonly relay: Cloudflare.Relay }
  | { readonly provider: 'codex'; readonly key: true }

/** OpenAI's API, the only origin an OpenAI API key is sent to. */
export const openaiApi = 'https://api.openai.com/v1'
// Stable reasoning models, excluding audio, realtime, image and dated variants.
export const apiModel = (name: unknown): name is string => typeof name === 'string' && /^gpt-[56](?:\.\d{1,2})?(?:-mini|-nano|-astra|-sol|-terra|-luna|-codex)?$/.test(name)

/** The host's configured plan, which runs its own tasks and background turns. */
export function route(env: route.Env): Route {
  if (!env.MODEL?.trim() || env.MODEL !== env.MODEL.trim()) throw new Error('An exact model name is required')
  const provider = env.MODEL_PROVIDER
  if (provider !== 'codex' && provider !== 'claude') throw new Error('This host supports claude and codex plans')
  if (!PlanModels.serves(provider, env.MODEL)) throw new Error('Model does not match the configured plan')
  if (typeof env.PLAN_SECRET !== 'string' || env.PLAN_SECRET.length < 32) throw new Error('PlanVault requires PLAN_SECRET of at least 32 characters')
  if (provider === 'claude') return { provider }
  return { provider, relay: relay(env) }
}

/**
 * Every provider this host connects, its configured plan first. Beside a Claude plan, OpenAI signs in with a ChatGPT
 * plan when a relay is configured, because chatgpt.com refuses requests from Workers, and with an API key otherwise.
 */
export function routes(env: route.Env): [Route, ...Route[]] {
  const host = route(env)
  if (host.provider !== 'claude') return [host]
  const container = env.CHATGPT_RELAY
  if (container) {
    if (env.RELAY_URL) throw new Error('Choose one ChatGPT relay')
    // Only workerd can load the Container module. The same route validator runs in Node at packaging time.
    return [host, { provider: 'codex', relay: { async fetch(request) {
      const { relay } = await import('nanocode-ts/plans/cloudflare/container')
      return relay(container, { secret: env.PLAN_SECRET }).fetch(request)
    } } }]
  }
  return [host, env.RELAY_URL ? { provider: 'codex', relay: relay(env) } : { provider: 'codex', key: true }]
}

function relay(env: route.Env): Cloudflare.Relay {
  const url = env.RELAY_URL
  const secret = env.RELAY_SECRET
  const origin = url && URL.parse(url)
  if (!origin || origin.protocol !== 'https:' || origin.origin !== url)
    throw new Error('Codex requires a trusted HTTPS relay origin without a path')
  if (typeof secret !== 'string' || !/^[!-~]{32,}$/.test(secret) || secret === env.PLAN_SECRET)
    throw new Error('Codex requires a separate RELAY_SECRET of at least 32 printable characters without spaces')
  return Cloudflare.relay({ url: origin.origin, secret })
}

export declare namespace route {
  type Env = {
    readonly MODEL: string
    readonly MODEL_PROVIDER: string
    readonly PLAN_SECRET: string
    readonly RELAY_SECRET?: string
    readonly RELAY_URL?: string
    readonly CHATGPT_RELAY?: Parameters<typeof import('nanocode-ts/plans/cloudflare/container').relay>[0]
  }
}

export function create(options: create.Options): Chat.create.Options['dispatch'] {
  return async (request, signal, _timing, beforePhysicalDispatch) => {
    const route = options.routes.find(route => route.provider === request.provider)
    if (!route) throw new Error('Request does not match the configured backend')
    if (typeof beforePhysicalDispatch !== 'function') throw new Error('Current physical-dispatch authorization required')
    signal.throwIfAborted()
    if ('key' in route) {
      // The key goes to OpenAI's API only, once per reserved dispatch, in place of any authorization the request carried.
      if (request.method !== 'POST' || ![openaiApi + '/responses', openaiApi + '/responses/compact'].includes(request.endpoint))
        throw new Error('An OpenAI API key is sent only to api.openai.com Responses')
      const key = await options.key()
      if (!key) throw new Error('OpenAI is not connected')
      const headers = Egress.headers(request.headers, { headers: { authorization: `Bearer ${key}` }, generation: 'api' })
      const body = await new Response(request.body as BodyInit).arrayBuffer()
      await beforePhysicalDispatch()
      signal.throwIfAborted()
      const response = await (options.fetch ?? fetch)(request.endpoint, { method: 'POST', headers, body, signal, redirect: 'manual' })
      // Preserve status for the native loop (including 413 recovery), but not errors that can quote a rejected key.
      if (response.ok) return response
      await response.body?.cancel()
      return Response.json({ error: { message: 'OpenAI request failed' } }, { status: response.status })
    }
    return Egress.send(options.account(), {
      provider: route.provider, endpoint: request.endpoint, method: request.method, headers: request.headers,
      body: new Uint8Array(await new Response(request.body as BodyInit).arrayBuffer()),
    }, {
      signal,
      beforeDispatch: async ({ retry }) => {
        if (retry) throw new Error('Automatic plan retry refused: a new native dispatch reservation is required')
        await beforePhysicalDispatch()
      },
      fetch: async (input, init) => {
        if ('relay' in route) return route.relay.fetch(new Request(input, init))
        return (options.fetch ?? fetch)(input, init)
      },
    })
  }
}

export declare namespace create {
  type Options = {
    readonly account: () => Plans.Account
    readonly fetch?: typeof fetch
    readonly key: () => Promise<string | null>
    readonly routes: readonly Route[]
  }
}
