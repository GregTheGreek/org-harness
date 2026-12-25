import * as Body from '../src/Body.ts'
import organizationModule from './organization.wasm'
import type * as Review from '../src/Review.ts'
import type * as Chat from '../src/Chat.ts'
import * as Organization from '../src/Organization.ts'
import * as Host from './Host.ts'
import type { DeskReply, Env, Member, Setup } from './Host.ts'
import * as Access from './Access.ts'
import * as Model from './Model.ts'
import * as Settings from './Settings.ts'

export type { Env } from './Host.ts'
export { DirectoryObject } from './DirectoryObject.ts'
export { SessionObject } from './SessionObject.ts'

const identifier = /^[A-Za-z0-9._-]{1,64}$/

export const PlanVault = Model.PlanVault
export const OrganizationObject = Organization.create<Env>({ module: organizationModule, limits: () => Host.limits, sqlValueBytes: () => Host.sqlValueBytes })

const plain = (status: number, text: string) => new Response(text, { status, headers: { 'cache-control': 'no-store', 'content-type': 'text/plain; charset=utf-8', 'x-content-type-options': 'nosniff' } })
const sameOrigin = (request: Request, url: URL) => {
  const origin = request.headers.get('origin'), site = request.headers.get('sec-fetch-site')
  // Browsers set Sec-Fetch-Site themselves; a page cannot forge it. Origin is the fallback for clients without it.
  return (origin === url.origin || site === 'same-origin') &&
    (origin === null || origin === url.origin) && (site === null || site === 'same-origin')
}

let verifier: { key: string; value: ReturnType<typeof Access.create> } | undefined
function access(env: Env) {
  for (const name of ['ORGANIZATION', 'OWNER_PROJECT', 'READ_ACCOUNT', 'CONTEXT_REVISION'] as const)
    if (!identifier.test(env[name] ?? '')) throw new Error(`Invalid ${name}`)
  if (!env.OWNER_EMAIL?.includes('@') || !env.OPERATING_POLICY) throw new Error('Owner email and operating policy required')
  Model.configuration(env)
  const key = env.ACCESS_ISSUER + ' ' + env.ACCESS_AUDIENCE
  if (verifier?.key !== key) verifier = { key, value: Access.create({ issuer: env.ACCESS_ISSUER, audience: env.ACCESS_AUDIENCE }) }
  return verifier.value
}

async function principal(request: Request, env: Env): Promise<Member | null> {
  const identity = await access(env).verify(request.headers.get('cf-access-jwt-assertion'))
  if (!identity) return null
  return await Host.directory(env).member(identity.email) ?? configured(env, identity.email)
}

function configured(env: Env, email: string): Member | null {
  const found = (JSON.parse(env.MEMBERS || '{}') as Record<string, Partial<Member>>)[email]
  if (!found || !identifier.test(found.principal ?? '') || !identifier.test(found.project ?? '') || found.principal === 'owner') return null
  return { principal: found.principal!, project: found.project! }
}

const json = (status: number, value: unknown) => Response.json(value, { status, headers: { 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' } })

/** One desk operation. The desk's own Rust handler runs it inside the organization object, over that object's SQLite. */
async function deskApi(request: Request, env: Env, who: Member, url: URL): Promise<Response> {
  if (!sameOrigin(request, url)) return json(403, { error: 'Same-origin request required' })
  if (url.search || url.hash) return json(400, { error: 'Query parameters are not accepted' })
  if (request.headers.get('content-type') !== 'application/json') return json(415, { error: 'JSON required' })
  const body = await Body.read(request, Host.deskBytes, { tooLarge: 'Request exceeds the desk byte policy', invalid: 'Invalid operation encoding' })
  if ('error' in body) return json(body.status, { error: body.error })
  let operation: { op?: unknown }
  try { operation = JSON.parse(body.text) } catch { return json(400, { error: 'Invalid operation or fields' }) }
  if (typeof operation?.op !== 'string') return json(400, { error: 'Operation name required' })
  const op = operation.op
  const policy = Host.deskPolicy(env)
  const organization = Host.organization(env)
  const desk = (request: unknown) => organization.desk({ policy, principal: who.principal, automatic: Host.taskMember, request })
  try {
    if (op.startsWith('settings')) {
      if (who.principal !== 'owner') return json(403, { error: 'Only the owner manages model sign-in.' })
      return json(200, await Settings.control(Model.account(env), { input: operation, provider: Model.configuration(env).provider }))
    }
    if (op === 'memory_review' || op === 'conversation' || op === 'conversation_send' || op === 'conversation_stop') return await deskChat(env, operation as ChatOperation, desk)
  } catch (error) {
    if (op === 'memory_review') return json(409, { error: 'Memory review unavailable or refused. Read the current state before retrying.' })
    console.error('desk host operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: error instanceof Error ? error.message.slice(0, 300) : 'The desk refused this operation.' })
  }
  let reply: DeskReply
  try {
    if (op === 'tasks' && who.principal === Host.taskMember) {
      const directory = Host.directory(env)
      await directory.wake()
      try { reply = await desk({ kind: 'operation', operation }) }
      finally { await directory.wake() }
    } else reply = await desk({ kind: 'operation', operation })
  }
  catch (error) {
    console.error('desk operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: 'The desk refused this operation.' })
  }
  if (!('ok' in reply) && reply.denied && who.principal !== 'owner' && await admit(who, organization, policy)) reply = await desk({ kind: 'operation', operation })
  if (!('ok' in reply)) return json(reply.denied ? 401 : 409, { error: reply.error })
  // Chat runs on this host for every member, so the snapshot says so.
  if (op === 'snapshot') (reply.ok as Record<string, unknown>).foreground = { enabled: true, backend: env.MODEL_PROVIDER, model: env.MODEL }
  return json(200, reply.ok)
}

async function admit(who: Member, organization: Host.DeskHost, policy: unknown): Promise<boolean> {
  const asOwner = (operation: unknown) => organization.desk({ policy, principal: 'owner', request: { kind: 'operation', operation } })
  const team = await asOwner({ op: 'team' })
  if (!('ok' in team)) return false
  const page = team.ok as { revision: number; members: Record<string, unknown> }
  if (page.members[who.principal]) return false
  return 'ok' in await asOwner({ op: 'team_set', revision: page.revision, principal: who.principal,
    membership: { status: 'active', project: who.project, project_access: 'write', organization_access: 'read' } })
}

type ChatOperation = { op: string; command?: Review.Command; session?: unknown; request?: unknown; prompt?: unknown; after?: unknown; acknowledge?: unknown }
/** A desk conversation. The organization returns the session's registered binding; the session object runs the turn. */
async function deskChat(env: Env, operation: ChatOperation, desk: (request: unknown) => Promise<DeskReply>): Promise<Response> {
  if (operation.op === 'memory_review' && (!operation.command || typeof operation.session !== 'string' ||
      Object.keys(operation).some(key => !['op', 'session', 'command'].includes(key)))) return json(400, { error: 'Session and review command required' })
  const session = String(operation.session ?? ''), request = String(operation.request ?? '')
  // Session objects authorize each turn against the organization's cloud owner record. This call is idempotent.
  await Host.organization(env).execute({ op: 'initialize', owner: Host.owner(env) })
  const found = await desk({ kind: 'binding', session })
  if (!('ok' in found)) return json(found.denied ? 401 : 409, { error: found.error })
  const stub = Host.session(env, session)
  const binding = found.ok as Setup['binding']
  await stub.provision({ binding, provider: env.MODEL_PROVIDER, model: env.MODEL })
  const identity = { scope: binding.context.scope, session }
  if (operation.op === 'memory_review') return json(200, await stub.review(identity, operation.command!))
  const text = (value: unknown) => typeof value === 'string' ? value : null
  const command: Chat.Command = operation.op === 'conversation' ? { op: 'read' }
    : operation.op === 'conversation_stop' ? { op: 'stop', request }
    : { op: 'send', request, prompt: String(operation.prompt ?? ''), after: text(operation.after), acknowledge: text(operation.acknowledge) }
  const result = await stub.converse(identity, command) as { conversation: { turns?: unknown[] }; host: Record<string, unknown> }
  if (command.op === 'send') return json(200, { request, accepted: true, replayed: false })
  if (command.op === 'stop') return json(200, { stop_requested: true, request })
  return json(200, { conversation: result.conversation, host: { ...result.host, enabled: true, backend: env.MODEL_PROVIDER, model: env.MODEL,
    turns_remaining: Math.max(0, Host.chatPolicy.max_turns - (result.conversation.turns?.length ?? 0)) } })
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url)
    let who: Member | null
    try {
      // Only the token that the Access edge adds is accepted from outside. A client-sent bearer is never trusted.
      who = await principal(request, env)
    } catch (error) {
      console.error('sign-in check failed:', error instanceof Error ? error.message : String(error))
      return plain(503, 'Sign-in is unavailable. Try again.')
    }
    if (!who) return plain(403, 'Access denied. Sign in with an account that is a member of this organization.')

    if (url.pathname === '/api' && request.method === 'POST') return deskApi(request, env, who, url)
    return plain(404, 'Not found')
  },
}
