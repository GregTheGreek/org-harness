import { Pool } from 'nanocode-ts/plans'
import { Plans as PlanModels } from 'nanocode-ts/client'
import * as Cloudflare from 'nanocode-ts/plans/cloudflare/egress'
import * as PlanTransport from './PlanTransport.ts'
import type { Routing } from '../src/Chat.ts'
export { PlanVault } from 'nanocode-ts/plans/cloudflare'

type Env = PlanTransport.route.Env & { PLANS: DurableObjectNamespace; ORGANIZATION: string }

const vault = Cloudflare.durable<Env>(env => env.PLANS)
export const account = (env: Env) => vault(env, env.ORGANIZATION)

/** What each model role drives. `hand` is for turns that have the development hand attached. */
export type Roles = { chat: string; decision: string; hand: string }
export const roleNames = ['chat', 'decision', 'hand'] as const

// The models each plan offers, most capable first. The host's configured model is always offered.
const offered: Record<string, string[]> = {
  claude: ['claude-fable-5-2', 'claude-opus-5-6', 'claude-opus-5-5', 'claude-sonnet-5-6', 'claude-sonnet-5-5', 'claude-haiku-5-5'],
  codex: ['gpt-6.2-astra'],
}
// The cheapest model of each plan, for the decision role's default.
const cheapest: Record<string, string> = { claude: 'claude-haiku-5-5' }

/** The models the connected plan serves, for the role pickers. */
export function available(env: Env): string[] {
  const { provider } = PlanTransport.route(env)
  return [...new Set([env.MODEL, ...(offered[provider] ?? [])])].filter(model => PlanModels.serves(provider, model))
}

/**
 * The model each role uses: the owner's choice, else a default. Chat and hand default to the host's model.
 * Decision defaults to the plan's cheapest model, or the host's model when the plan offers one model only.
 */
export function roles(env: Env, chosen: Partial<Roles> = {}): Roles {
  const models = available(env)
  const pick = (model: string | undefined, fallback: string) => model && models.includes(model) ? model : fallback
  const cheap = cheapest[PlanTransport.route(env).provider]
  return {
    chat: pick(chosen.chat, env.MODEL),
    decision: pick(chosen.decision, cheap && models.includes(cheap) ? cheap : env.MODEL),
    hand: pick(chosen.hand, env.MODEL),
  }
}

/** A session's configuration. A session keeps the model it was provisioned with; it must be one the plan serves. */
export function configuration(env: Env, selection?: { provider: string; model: string }, max_tokens = 8192) {
  const { provider } = PlanTransport.route(env)
  const model = selection?.model ?? env.MODEL
  if (selection && (selection.provider !== provider || !available(env).includes(model)))
    throw new Error('Session model selection differs from the host configuration')
  const endpoint = Pool.endpointFor(provider)
  if (provider === 'codex') return {
    provider, model, subscription: true, endpoint: new URL('.', endpoint).href, max_tokens,
    codex_options: { subscription_https: true, max_output_tokens: max_tokens },
  }
  return { provider, model, subscription: true, endpoint, max_tokens }
}

export function routing(env: Env & { MODEL_ROUTING?: string }, selection: { provider: string; model: string }): Routing | undefined {
  if (env.MODEL_ROUTING === undefined) return
  const { base, ...config } = JSON.parse(env.MODEL_ROUTING) as Routing & {base: string}
  if (!available(env).includes(base) || !config.alternate || !PlanModels.serves(selection.provider, config.alternate))
    throw new Error('Routing requires a configured chat model and an alternate on the same plan')
  if (selection.model === base) return config
}

export function dispatch(env: Env) {
  return PlanTransport.create({ account: () => account(env), route: PlanTransport.route(env) })
}
