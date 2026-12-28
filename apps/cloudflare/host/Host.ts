import { Sql } from 'nanocode-ts/cloudflare/session'
import type * as Chat from '../src/Chat.ts'
import type * as Review from '../src/Review.ts'
import type * as Session from '../src/Session.ts'
import type { DirectoryObject } from './DirectoryObject.ts'
import type { SessionObject } from './SessionObject.ts'
import * as Model from './Model.ts'

export type Env = {
  ORGANIZATIONS: DurableObjectNamespace
  SESSIONS: DurableObjectNamespace
  DIRECTORY: DurableObjectNamespace
  PLANS: DurableObjectNamespace
  /** Secret that seals the stored plan sign-in. */
  PLAN_SECRET: string
  TASK_QUOTA?: string
  TASK_WRITER_READBACK?: string
  PRIVATE_REPLY_WINDOW_MS?: string
  SPACE_WRITERS?: string
  ATTENTION_READER?: string
  ATTENTION_READER_TOKEN?: string
  GITHUB_ISSUES?: string
  GITHUB_ISSUES_TOKEN?: string
  /** JSON: `{ "client_id": "Iv23...", "repository": "owner/name" }` of the GitHub App members connect for pushes. Pushes stay off without it. */
  GITHUB_APP?: string
  /** The GitHub App's client secret. Pushes stay off without it. */
  GITHUB_APP_SECRET?: string
  /** The GitHub App's private key (PEM), which signs commits as the App's bot. Pushes stay off without it. */
  GITHUB_APP_PRIVATE_KEY?: string
  RELAY_SECRET?: string
  RELAY_URL?: string
  CHATGPT_RELAY?: Parameters<typeof import('nanocode-ts/plans/cloudflare/container').relay>[0]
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
  /** Secret for the development machine's vendor. The development hand stays off without it. */
  BOXD_API_KEY?: string
  /** JSON: `{ "id": "machine", "region"?: "eu", "endpoint"?: "https://...", "lease_minutes": 60 }`. The development hand stays off without it. */
  BOXD_MACHINE?: string
  /** Runs Code Mode cells, which an attached hand needs. The development hand stays off without it. */
  LOADER?: WorkerLoader
}

export type Member = { principal: string; project: string }
export type Setup = { binding: Chat.create.Options['binding']; provider: string; model: string; chatgpt?: string }
/** One admitted task turn, as the organization returned it. */
/** `sender` is the member the turn runs as: who started the task, or the member of a private task. */
export type Admitted = { binding: Setup['binding'] & { context: { task: string } }; event: unknown; attempt: unknown; request: string; prompt: string; sender?: string }
export type TeamReply = { ok: unknown } | { error: string; denied: boolean }
export type TeamHost = Session.Organization & { team(command: unknown): Promise<TeamReply> }

// The member whose member tasks run here with no client. Task turns run at once up to `taskParallel`, each in its own session.
export const taskMember = 'owner'
export const taskStaleMs = 20 * 60_000
/** Allow a pair of independent tasks to overlap without a machine pool. With a pool, respect its configured capacity. */
export const taskParallel = (env: Env) => devMachine(env)?.maxMachines ?? 2
export const taskUnconfirmed = 'Task turn did not confirm cleanly. Inspect the task, its drafts and native history before a new follow-up; dispatched effects may already exist.'
export const taskRetryMs = 60_000
export const sqlValueBytes = Sql.valueLimitBytes
export const apiBytes = sqlValueBytes
export const limits = { page_items: 50, request_bytes: apiBytes, result_bytes: apiBytes, state_bytes: sqlValueBytes, tool_output_tokens: 4096 }
// One alarm run can last 15 minutes, so a turn stops at 10. Raised from 30 requests for testing: multi-step code work
// ran out long before the deadline. The deadline and the turn limit still bound a runaway reply.
export const chatPolicy: Chat.Policy = { max_turns: 500, requests_per_turn: 200, timeout_ms: 600_000, request_bytes: 2_000_000 }
// Images on one message. Base64 makes four full ones about 1.4 MB: they fit one API request (apiBytes) and leave
// room in one model request (chatPolicy.request_bytes) for the conversation. Each also fits one SQLite value.
export const imagePolicy = { images: 4, bytes: 256 * 1024 }
// The default review of each private chat: a pass at most every 15 minutes, only after new human messages and once the
// reply has finished, with at most 6 model requests a pass and 20 passes (120 requests) per five-hour window.
export const reviewPolicy: Review.Policy = { interval_ms: 15 * 60_000, timeout_ms: 120_000, attempts: 20, requests: 120, requests_per_attempt: 6,
  request_bytes: 500_000, page_gates: 1000, page_bytes: 1_000_000, proposals: 10 }
// Default attention once a source is configured: a check every 4 hours, 6 checks a grant, up to 4 pages of 25 items each.
// A check whose items are unchanged makes no model call. After a successful series, alarms renew the same bounded grant.
export const attentionPolicy = { interval_ms: 4 * 3_600_000, attempts: 6, timeout_ms: 60_000, pages: 4, page_items: 25, request_bytes: 500_000 }
export const attentionRecheckMs = 3_600_000
export const learningPolicy = { items: 10, timeout_ms: 60_000, request_bytes: 500_000 }

// The development hand: one lease per attachment, at most a day (the hand and every command it started stop when it ends), and the frame size and call timeout the hand runs with.
export const handPolicy = { max_lease_ms: 86_400_000, timeout_ms: 30_000, attach_wait_ms: 20_000, machine_timeout_ms: 30_000, exec_timeout_ms: 300_000 }
export const handWorkbench = { request_bytes: 32768, result_bytes: 32768, file_bytes: 8192, workspace_bytes: 65536, paths: 32, path_bytes: 1024,
  fuel: 1_000_000, operations: 10_000, depth: 64, memory_bytes: 262144, timeout_ms: 5000, slice: 1024 }
/** The development shell on the machine: commands run as the agent user under its home. */
export const handDevelopment = { root: '/home/agent', max_sessions: 4, output_bytes: 65536, max_yield_ms: 30_000 }
export type DevMachine = { apiKey: string; region?: string; endpoint?: string; leaseMs: number; idleMs: number; template: string; maxMachines: number; keepSeconds: number; development: typeof handDevelopment }

/** The development machine settings, or null when any is missing: the hand route, operation and tools then stay off. */
export function devMachine(env: Env): DevMachine | null {
  if (!env.BOXD_API_KEY || !env.BOXD_MACHINE || !env.LOADER) return null
  // endpoint and root exist for the local check, which runs a stub boxd and a hand without the machine's /home/agent.
  // Every machine is a copy restored from the template snapshot. An `id` or `name` left from the single machine is ignored.
  const value = JSON.parse(env.BOXD_MACHINE) as { region?: unknown; endpoint?: unknown; root?: unknown; lease_minutes?: unknown; idle_seconds?: unknown; template?: unknown; max_machines?: unknown; keep_hours?: unknown }
  const minutes = value.lease_minutes, idle = value.idle_seconds ?? 300, max = value.max_machines ?? 20, keep = value.keep_hours ?? 24
  const template = value.template ?? 'remorse-template'
  if (!Number.isSafeInteger(minutes) || (minutes as number) <= 0 || (minutes as number) * 60_000 > handPolicy.max_lease_ms ||
      (value.region !== undefined && typeof value.region !== 'string') || (value.endpoint !== undefined && typeof value.endpoint !== 'string') ||
      (value.root !== undefined && typeof value.root !== 'string') || !Number.isSafeInteger(idle) || (idle as number) <= 0 ||
      typeof template !== 'string' || !template || !Number.isSafeInteger(max) || (max as number) < 1 || !Number.isSafeInteger(keep) || (keep as number) < 1)
    throw new Error('Invalid BOXD_MACHINE')
  return { apiKey: env.BOXD_API_KEY, leaseMs: (minutes as number) * 60_000, idleMs: (idle as number) * 1000, template, maxMachines: max as number, keepSeconds: (keep as number) * 3600, development: { ...handDevelopment, ...(value.root ? { root: value.root as string } : {}) },
    ...(value.region ? { region: value.region as string } : {}), ...(value.endpoint ? { endpoint: value.endpoint as string } : {}) }
}

export const owner = (env: Env): Session.Scope => ({ organization: env.ORGANIZATION, principal: 'owner', project: env.OWNER_PROJECT })
export const teamPolicy = (env: Env) => ({ scope: owner(env), port: 0, request_bytes: apiBytes, state_bytes: apiBytes,
  memory_page_items: 100, request_timeout_ms: 30_000, sweep_interval_ms: 15_000, connections: 32 })

export function organization(env: Env) {
  return env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as TeamHost
}

export function directory(env: Env) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName(env.ORGANIZATION)) as unknown as DirectoryObject
}

export async function actionReadback(env: Env, result: {
  action: string
  revision: number
  connection_revision: string
  readback: { provider_id: string; message: unknown; observed_at_ms: number }
}) {
  const watch = env.PRIVATE_REPLY_WINDOW_MS === undefined ? undefined : {
    window_ms: env.PRIVATE_REPLY_WINDOW_MS, route: env.TASK_WRITER_READBACK ? JSON.parse(env.TASK_WRITER_READBACK) : null,
  }
  const receipt = await taskSignal(env, { kind: 'action_readback', action: result.action, revision: result.revision, connection_revision: result.connection_revision, readback: result.readback, watch })
  if ('ok' in receipt) {
    const target = (receipt.ok as { wake_session?: string }).wake_session
    if (target) {
      const bound = session(env, target)
      if (watch && (receipt.ok as { watch?: {status: string} }).watch?.status === 'waiting') {
        const poll = await teamReply(bound.conversationWatch({ op: 'poll' }))
        if (!('ok' in poll)) throw new Error('Reply alarm unconfirmed. Retry the readback receipt only.')
      }
      await bound.resumeConversation()
    }
  }
  return receipt
}

export async function teamReply(pending: Promise<TeamReply>) {
  const result = await pending
  try { return structuredClone(result) }
  finally { (result as Partial<Disposable>)[Symbol.dispose]?.() }
}

export function conversationReply(env: Env, observation: Omit<Parameters<typeof replyObserved>[1], 'task'>) {
  if (!env.TASK_WRITER_READBACK) throw new Error('Missing private writer route')
  return teamReply(session(env, observation.session).conversationWatch({ op: 'observe', observation: { ...observation, task: observation.session } }))
}

export async function replyObserved(env: Env, observation: {
  task: string
  session: string
  revision: number
  action: string
  verified_revision: number
  account: string
  connection_revision: string
  in_reply_to: string
  provider_id: string
  received_at_ms: number
}) {
  if (!env.TASK_WRITER_READBACK) throw new Error('Missing task writer route')
  return taskSignal(env, { kind: 'reply_observed', route: JSON.parse(env.TASK_WRITER_READBACK), observation })
}

async function taskSignal(env: Env, request: unknown) {
  const scheduler = directory(env)
  await scheduler.wake()
  try {
    return await organization(env).team({ policy: teamPolicy(env), principal: taskMember, automatic: taskMember, request })
  } finally { await scheduler.wake() }
}

export function learning(env: Env, who: Member) {
  const name = ['learning', env.ORGANIZATION, who.principal, who.project].join('/')
  return env.DIRECTORY.get(env.DIRECTORY.idFromName(name)) as unknown as DirectoryObject
}

/** The organization's development machines, one per task, and their lifecycle state. */
export function machine(env: Env) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName('machine/' + env.ORGANIZATION)) as unknown as DirectoryObject
}

/** Each member's GitHub connection and the one-use push grants. */
export function github(env: Env) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName('github/' + env.ORGANIZATION)) as unknown as DirectoryObject
}

/** The model each role uses on this host: the owner's choice, else the default. */
export async function roles(env: Env, principal?: string): Promise<Model.Roles> {
  return Model.roles(env, await directory(env).modelRoles(!!env.CHATGPT_RELAY && principal === 'owner'))
}

export function spaceQueue(env: Env, space: string) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName(['space-posts', env.ORGANIZATION, space].join('/'))) as unknown as DirectoryObject
}

/** Where first passes over space messages run, apart from the task and attention schedules. */
export function decisions(env: Env) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName('decision/' + env.ORGANIZATION)) as unknown as DirectoryObject
}

export function standing(env: Env, who: Member, assignment: string) {
  const name = ['standing', env.ORGANIZATION, who.principal, who.project, assignment].join('/')
  return env.DIRECTORY.get(env.DIRECTORY.idFromName(name)) as unknown as DirectoryObject
}

export function attention(env: Env) {
  return env.DIRECTORY.get(env.DIRECTORY.idFromName('attention/' + env.ORGANIZATION)) as unknown as DirectoryObject
}

export function session(env: Env, id: string) {
  return env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${id}`)) as unknown as SessionObject
}

export function handUrl(session: string, url: URL) {
  const hand = new URL('/hand/' + session, url)
  hand.protocol = url.protocol === 'http:' ? 'ws:' : 'wss:'
  return hand.toString()
}

const handDecision = `You route one task message. A remote Linux development machine with a shell, git and the organization's code repository can be attached for the task's turn.
Answer YES when the reply needs it: running commands, reading or changing code in a repository, downloading or cloning, building, testing, installing packages or using git, or when the message asks to use the dev machine, a hand, boxd or a shell.
Answer NO for anything else, including questions answered from knowledge, memory or the conversation. Answer with one word: YES or NO.`

/**
 * At the start of a task turn, wakes the task's own development machine when the turn needs it, or makes one for a task that has
 * none. The decision model reads the task's message, unless the task already has a machine. A failure leaves the turn to run
 * without the hand.
 */
export async function autoHand(env: Env, session: string, hand: string, prompt: string) {
  try {
    const stub = machine(env)
    const { machines } = await stub.machineView()
    // A task that already has its machine, awake or asleep, uses it without a decision pass.
    if (!machines.some(held => held.task_session === session)) {
      const answer = await decisions(env).decide({ prompt: prompt.slice(0, 8000), instructions: handDecision, model: (await roles(env)).decision })
      if (!/^\W*yes\b/i.test(answer)) return
    }
    await stub.machineAuto(session, hand)
  } catch (error) {
    console.error('development machine not attached:', error instanceof Error ? error.message.slice(0, 300) : 'error')
  }
}
