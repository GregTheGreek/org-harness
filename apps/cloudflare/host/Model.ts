import * as Pool from '../../../.deps/nanocode-ts/src/plans/Pool.ts'
import * as Cloudflare from '../../../.deps/nanocode-ts/src/plans/cloudflare/Egress.ts'
import * as PlanTransport from './PlanTransport.ts'
export { PlanVault } from '../../../.deps/nanocode-ts/src/plans/cloudflare/PlanVault.ts'

type Env = PlanTransport.route.Env & { PLANS: DurableObjectNamespace; ORGANIZATION: string }

const vault = Cloudflare.durable<Env>(env => env.PLANS)
export const account = (env: Env) => vault(env, env.ORGANIZATION)

export function configuration(env: Env, selection?: { provider: string; model: string }) {
  const { provider } = PlanTransport.route(env)
  const model = env.MODEL
  if (selection && (selection.provider !== provider || selection.model !== model))
    throw new Error('Session model selection differs from the host configuration')
  const endpoint = Pool.endpointFor(provider)
  const max_tokens = 8192
  if (provider === 'codex') return {
    provider, model, subscription: true, endpoint: new URL('.', endpoint).href, max_tokens,
    codex_options: { subscription_https: true, max_output_tokens: max_tokens },
  }
  return { provider, model, subscription: true, endpoint, max_tokens }
}

export function dispatch(env: Env) {
  return PlanTransport.create({ account: () => account(env), route: PlanTransport.route(env) })
}
