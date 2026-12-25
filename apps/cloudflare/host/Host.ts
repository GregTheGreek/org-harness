import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import type * as Chat from '../src/Chat.ts'
import type * as Session from '../src/Session.ts'
import type { DirectoryObject } from './DirectoryObject.ts'
import type { SessionObject } from './SessionObject.ts'

export type Env = {
  ORGANIZATIONS: DurableObjectNamespace
  SESSIONS: DurableObjectNamespace
  DIRECTORY: DurableObjectNamespace
  PLANS: DurableObjectNamespace
  /** Secret that seals the stored plan sign-in. */
  PLAN_SECRET: string
  RELAY_SECRET?: string
  RELAY_URL?: string
  /** For example `https://team.cloudflareaccess.com`. */
  ACCESS_ISSUER: string
  ACCESS_AUDIENCE: string
  /** The one email that becomes the organization owner on first sign-in. */
  OWNER_EMAIL: string
  /** Organization identifier: letters, digits, `.`, `_` and `-`. */
  ORGANIZATION: string
  OWNER_PROJECT: string
  READ_ACCOUNT: string
  CONTEXT_REVISION: string
  OPERATING_POLICY: string
  MODEL_PROVIDER: string
  MODEL: string
  /** JSON: sign-in email to member, `{ "a@b.c": { "principal": "id", "project": "id" } }`. Access must also allow each email. */
  MEMBERS?: string
}

export type Member = { principal: string; project: string }
export type Setup = { binding: Chat.create.Options['binding']; provider: string; model: string }
/** One admitted task turn, as the organization returned it. */
export type Admitted = { binding: Setup['binding'] & { context: { task: string } }; event: unknown; attempt: unknown; request: string; prompt: string }
export type DeskReply = { ok: unknown } | { error: string; denied: boolean }
export type DeskHost = Session.Organization & { desk(command: unknown): Promise<DeskReply> }

// The member whose desk tasks run here with no client. One task turn runs at a time.
export const taskMember = 'owner'
export const taskStaleMs = 20 * 60_000
export const taskUnconfirmed = 'Task turn did not confirm cleanly. Inspect the task, its drafts and native history before a new follow-up; dispatched effects may already exist.'
export const taskRetryMs = 60_000
export const sqlValueBytes = Sql.valueLimitBytes
export const deskBytes = sqlValueBytes
export const limits = { page_items: 50, request_bytes: deskBytes, result_bytes: deskBytes, state_bytes: sqlValueBytes, tool_output_tokens: 4096 }
// One alarm run can last 15 minutes, so a turn stops at 10.
export const chatPolicy: Chat.Policy = { max_turns: 500, requests_per_turn: 30, timeout_ms: 600_000, request_bytes: 2_000_000 }

export const owner = (env: Env): Session.Scope => ({ organization: env.ORGANIZATION, principal: 'owner', project: env.OWNER_PROJECT })
export const deskPolicy = (env: Env) => ({ scope: owner(env), port: 0, request_bytes: deskBytes, workspace_bytes: deskBytes,
  memory_page_items: 100, request_timeout_ms: 30_000, sweep_interval_ms: 15_000, connections: 32 })

export function organization(env: Env) {
  return env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as DeskHost
}

export function directory(env: Env) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName(env.ORGANIZATION)) as unknown as DirectoryObject
}

export function session(env: Env, id: string) {
  return env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${id}`)) as unknown as SessionObject
}
