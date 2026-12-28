import { Pool, Vault } from 'nanocode-ts/plans'
import { Plans as PlanModels } from 'nanocode-ts/client'
import * as Cloudflare from 'nanocode-ts/plans/cloudflare/egress'
import type { DirectoryObject } from './DirectoryObject.ts'
import * as PlanTransport from './PlanTransport.ts'
export { PlanVault } from 'nanocode-ts/plans/cloudflare'

type Env = PlanTransport.route.Env & { PLANS: DurableObjectNamespace; DIRECTORY: DurableObjectNamespace; ORGANIZATION: string }

const vault = Cloudflare.durable<Env>(env => env.PLANS)
export const account = (env: Env, provider?: string) =>
  vault(env, env.CHATGPT_RELAY && provider === 'codex' ? `chatgpt/${env.ORGANIZATION}/owner` : env.ORGANIZATION)

/** What each model role drives. `hand` is for turns that have the development hand attached. */
export type Roles = { chat: string; decision: string; hand: string }
export const roleNames = ['chat', 'decision', 'hand'] as const

// Subscription models. API keys instead offer the Responses models returned by OpenAI.
const offered = {
  claude: ['claude-fable-5-2', 'claude-opus-5-6', 'claude-opus-5-5', 'claude-sonnet-5-6', 'claude-sonnet-5-5', 'claude-haiku-5-5'],
  codex: ['gpt-6.3-astra', 'gpt-6.2-astra', 'gpt-6.2-sol', 'gpt-6-luna'],
}
// The cheapest model of each plan, for the decision role's default.
const cheapest: Record<string, string> = { claude: 'claude-haiku-5-5' }

/** The provider that serves `model`: GPT models run on OpenAI, the rest on the host's Claude plan. */
export function providerOf(model: string): 'claude' | 'codex' {
  return PlanModels.serves('codex', model) ? 'codex' : 'claude'
}

/** The providers this host connects, its configured plan first. */
export function providers(env: Env): PlanTransport.Route['provider'][] {
  return PlanTransport.routes(env).map(route => route.provider)
}

/** Only the owner's picker checks additional connections. A vault status read can advance device sign-in. */
export async function available(env: Env, owner: boolean): Promise<string[]> {
  const [host, extra] = PlanTransport.routes(env)
  const models = new Set([env.MODEL, ...offered[host.provider]])
  if (owner && extra) {
    // PlanVault.signedIn caches the pre-login result across a device exchange.
    if ('key' in extra) for (const model of await keys(env).models()) models.add(model)
    else if ((await account(env, 'codex').status().catch(() => null))?.codex.state === 'authenticated')
      for (const model of offered.codex) models.add(model)
  }
  return [...models]
}

export function selection(env: Env, model: string, principal: string) {
  const provider = providerOf(model)
  const personal = env.CHATGPT_RELAY && provider === 'codex'
  if (personal && principal !== 'owner') throw new Error('ChatGPT is only available to the owner')
  return { provider, model, ...(personal ? { chatgpt: principal } : {}) }
}

/**
 * The model each role uses: the owner's choice, else a default. Chat and hand default to the host's model.
 * Decision defaults to the plan's cheapest model, or the host's model when the plan offers one model only.
 */
export function roles(env: Env, chosen: Partial<Roles> = {}): Roles {
  // Connection loss must never send the next prompt to another provider.
  return {
    chat: chosen.chat ?? env.MODEL,
    decision: chosen.decision ?? cheapest[env.MODEL_PROVIDER] ?? env.MODEL,
    hand: chosen.hand ?? env.MODEL,
  }
}

/** How a provider signs in: `plan` through the sealed vault, `key` with an OpenAI API key the owner enters. */
export function method(env: Env, provider: PlanTransport.Route['provider']): 'plan' | 'key' {
  const route = PlanTransport.routes(env).find(route => route.provider === provider)
  return route && 'key' in route ? 'key' : 'plan'
}

/** A session's configuration. A session keeps the model it was provisioned with; it must be one this host serves. */
export function configuration(env: Env, selection?: { provider: string; model: string }, max_tokens = 8192) {
  const model = selection?.model ?? env.MODEL
  const provider = providerOf(model)
  const route = PlanTransport.routes(env).find(route => route.provider === provider)
  if (!route || (selection && selection.provider !== provider) ||
      (model !== env.MODEL && !offered[provider].includes(model) && !PlanTransport.apiModel(model)))
    throw new Error('Session model selection differs from the host configuration')
  if ('key' in route) return {
    provider, model, subscription: false, endpoint: PlanTransport.openaiApi, max_tokens,
    codex_options: { max_output_tokens: max_tokens },
  }
  const endpoint = Pool.endpointFor(provider)
  if (provider === 'codex') return {
    provider, model, subscription: true, endpoint: new URL('.', endpoint).href, max_tokens,
    codex_options: { subscription_https: true, max_output_tokens: max_tokens },
  }
  return { provider, model, subscription: true, endpoint, max_tokens }
}

/** The OpenAI API key, sealed with a key derived from PLAN_SECRET and stored in the directory. It is never returned to a client. */
export function keys(env: Env) {
  const directory = () => env.DIRECTORY.get(env.DIRECTORY.idFromName(env.ORGANIZATION)) as unknown as DirectoryObject
  const context = { context: `remorse:${env.ORGANIZATION}:openai-api-key` }
  return {
    async models() { return (await directory().openaiKey())?.models ?? [] },
    async read(): Promise<string | null> {
      const saved = await directory().openaiKey()
      return saved ? (await Vault.create(env.PLAN_SECRET)).open(saved.sealed, context) : null
    },
    async write(key: string | null, models: string[]) {
      if (key === null) return await directory().setOpenaiKey(null)
      const sealed = await (await Vault.create(env.PLAN_SECRET)).seal(key, context)
      await directory().setOpenaiKey({ sealed, models })
    },
  }
}
export type Keys = ReturnType<typeof keys>

export function dispatch(env: Env, chatgpt?: string) {
  // Never switch a pinned session between the owner's plan and an organization key.
  const routes = PlanTransport.routes(env).filter(route => chatgpt
    ? chatgpt === 'owner' && env.CHATGPT_RELAY && route.provider === 'codex'
    : !env.CHATGPT_RELAY || route.provider !== 'codex')
  return PlanTransport.create({ account: () => account(env, chatgpt ? 'codex' : undefined), routes, key: () => keys(env).read() })
}
