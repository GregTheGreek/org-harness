// Model credential boundary. It uses the sign-in that the nanocode SDK already ships: a sealed vault in a
// Durable Object holds the owner's Claude plan sign-in, and each model request gets its credential here only.
// A ChatGPT plan is not wired: on Cloudflare it needs the SDK's relay container.
import * as Egress from '../../../.deps/nanocode-ts/src/plans/Egress.ts'
import type * as Plans from '../../../.deps/nanocode-ts/src/plans/Plans.ts'
import type * as Chat from '../src/Chat.ts'
export { PlanVault } from '../../../.deps/nanocode-ts/src/plans/cloudflare/PlanVault.ts'

type Env = { PLANS: DurableObjectNamespace; ORGANIZATION: string }

/** The organization's plan vault. The owner signs in one time; all members' turns and all task turns use it. */
export const account = (env: Env) => env.PLANS.get(env.PLANS.idFromName(env.ORGANIZATION)) as unknown as Plans.Account

export function configuration(provider: string, model: string) {
  if (provider !== 'claude' || !model) throw new Error('This host serves the Claude plan only')
  return { provider, model, subscription: true, endpoint: 'https://api.anthropic.com/v1/messages?beta=true', google: { auth: 'api_key' }, max_tokens: 8192 }
}

export function dispatch(env: Env): Chat.create.Options['dispatch'] {
  const remembered: Egress.Remembered = { injection: undefined }
  return async (request, signal) => Egress.send(account(env), {
    provider: 'claude', endpoint: request.endpoint, method: request.method, headers: request.headers,
    body: new Uint8Array(await new Response(request.body as BodyInit).arrayBuffer()),
  }, { remembered, signal })
}
