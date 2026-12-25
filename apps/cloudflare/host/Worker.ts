// Host Worker for one organization. It supplies what the adapters leave to the host: identity (Cloudflare Access),
// membership, routing, the task alarm and the model credential boundary. `deploy.mjs` builds and deploys it.
import { DurableObject } from 'cloudflare:workers'
import agentModule from './agent.wasm'
import organizationModule from './organization.wasm'
import * as Chat from '../src/Chat.ts'
import * as Organization from '../src/Organization.ts'
import type * as Session from '../src/Session.ts'
import fullDeskHtml from '../../local/ui/index.html'
import fullDeskScript from '../../local/ui/app.js.txt'
import fullDeskStyle from '../../local/ui/style.css'
import todayHtml from '../../local/ui-next/index.html'
import todayScript from '../../local/ui-next/app.js.txt'
import todayDelegation from '../../local/ui-next/delegation.js.txt'
import todayMorning from '../../local/ui-next/morning.js.txt'
import todayStyle from '../../local/ui-next/style.css'
import * as Access from './Access.ts'
import * as SignIn from './SignIn.ts'
import * as Model from './Model.ts'

export type Env = {
  ORGANIZATIONS: DurableObjectNamespace
  SESSIONS: DurableObjectNamespace
  DIRECTORY: DurableObjectNamespace
  PLANS: DurableObjectNamespace
  /** Secret that seals the stored plan sign-in. */
  PLAN_SECRET: string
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

type Member = { principal: string; project: string }
type Principal = Member & { email: string }
type Setup = { binding: Chat.create.Options['binding']; provider: string; model: string }
/** One admitted task turn, as the organization returned it. */
type Admitted = { binding: Setup['binding'] & { context: { task: string } }; event: unknown; attempt: unknown; request: string; prompt: string }
type TaskRun = Omit<Admitted, 'binding'> & { state: 'due' | 'sent' }
type DeskReply = { ok: unknown } | { error: string; denied: boolean }
type DeskHost = { desk(command: unknown): Promise<DeskReply>; execute(command: unknown): Promise<unknown> }

// The member whose desk tasks run here with no client. One task turn runs at a time.
const taskMember = 'owner'
// A session object that did not report back in this time is taken as lost. Its attempt stays reserved and never replays.
const taskStaleMs = 20 * 60_000
const taskUnconfirmed = 'Task turn did not confirm cleanly. Inspect the task, its drafts and native history before a new follow-up; dispatched effects may already exist.'
const limits = { page_items: 50, request_bytes: 2_097_152, result_bytes: 2_097_152, state_bytes: 2_097_152, tool_output_tokens: 4096 }
const sqlValueBytes = 2_097_152
const deskBytes = 2_097_152
// One alarm run can last 15 minutes, so a turn stops at 10.
const chatPolicy: Chat.Policy = { max_turns: 500, requests_per_turn: 30, timeout_ms: 600_000, request_bytes: 2_000_000 }
const identifier = /^[A-Za-z0-9._-]{1,64}$/

export const PlanVault = Model.PlanVault
export const OrganizationObject = Organization.create<Env>({ module: organizationModule, limits: () => limits, sqlValueBytes: () => sqlValueBytes })

/** Host records for one organization: the owner's sign-in and the task agenda. It owns the only task alarm. */
export class DirectoryObject extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    ctx.storage.sql.exec('CREATE TABLE IF NOT EXISTS members (email TEXT PRIMARY KEY, principal TEXT NOT NULL UNIQUE, project TEXT NOT NULL)')
  }
  /** Returns the member for a verified email. The configured owner email is admitted on first use. */
  member(email: string): Member | null {
    const sql = this.ctx.storage.sql
    const found = sql.exec('SELECT principal, project FROM members WHERE email = ?', email).toArray()[0] as Member | undefined
    if (found) return found
    if (email !== this.env.OWNER_EMAIL.toLowerCase()) return null
    sql.exec('INSERT INTO members (email, principal, project) VALUES (?, ?, ?)', email, 'owner', this.env.OWNER_PROJECT)
    return { principal: 'owner', project: this.env.OWNER_PROJECT }
  }
  async #arm(): Promise<void> {
    // While a task turn runs, look again each minute. Else wake when the next follow-up is due.
    const next = await this.ctx.storage.get('taskRun') ? Date.now() + 60_000 : await this.ctx.storage.get<number>('taskDue') ?? null
    if (next === null) await this.ctx.storage.deleteAlarm()
    else await this.ctx.storage.setAlarm(next)
  }
  /** Asks for a task pass soon. The desk calls it after a task operation, and a session calls it when its turn ends. */
  async wake(): Promise<void> {
    const current = await this.ctx.storage.getAlarm(), soon = Date.now() + 1_000
    if (current === null || current > soon) await this.ctx.storage.setAlarm(soon)
  }
  async taskActive(): Promise<string | null> {
    return (await this.ctx.storage.get<{ session: string }>('taskRun'))?.session ?? null
  }
  async taskDone(session: string): Promise<void> {
    if ((await this.ctx.storage.get<{ session: string }>('taskRun'))?.session === session) await this.ctx.storage.delete('taskRun')
    await this.wake()
  }
  /** Admits at most one task and starts its turn in the task's session object. The organization owns every task rule. */
  async #tasks(): Promise<void> {
    const running = await this.ctx.storage.get<{ session: string; started_ms: number }>('taskRun')
    if (running && Date.now() - running.started_ms < taskStaleMs) return
    if (running) await this.ctx.storage.delete('taskRun')
    const organization = this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName(this.env.ORGANIZATION)) as unknown as DeskHost
    const owner = scope(this.env, { principal: taskMember, project: this.env.OWNER_PROJECT })
    const desk = (request: unknown) => organization.desk({ policy: deskPolicy(this.env), principal: taskMember, automatic: taskMember, request })
    const reply = await desk({ kind: 'task_admit' })
    // No organization yet, or the member has no access: there is nothing to run.
    if (!('ok' in reply)) return
    const { task, next_due_ms } = reply.ok as { task: Admitted | null; next_due_ms: number | null }
    if (next_due_ms === null) await this.ctx.storage.delete('taskDue')
    else await this.ctx.storage.put('taskDue', next_due_ms)
    if (!task) return
    await this.ctx.storage.put('taskRun', { session: task.binding.session, started_ms: Date.now() })
    try {
      await organization.execute({ op: 'initialize', owner })
      await organization.execute({ op: 'attach_task', scope: owner, task: task.binding.context.task })
      const stub = this.env.SESSIONS.get(this.env.SESSIONS.idFromName(`${this.env.ORGANIZATION}/${task.binding.session}`)) as unknown as SessionObject
      await stub.provision({ binding: task.binding, provider: this.env.MODEL_PROVIDER, model: this.env.MODEL })
      await stub.startTask({ request: task.request, prompt: task.prompt, event: task.event, attempt: task.attempt })
    } catch (error) {
      console.error('task turn did not start:', error instanceof Error ? error.message.slice(0, 300) : 'error')
      await desk({ kind: 'task_finish', binding: task.binding, attempt: task.attempt, error: 'The host could not start the task turn. Nothing was sent to the model.' })
      await this.ctx.storage.delete('taskRun')
    }
  }
  /** Runs with no client. It only admits and starts a turn: the turn then runs inside its own session's alarm. */
  override async alarm(): Promise<void> {
    try { await this.#tasks() } catch (error) { console.error('task pass failed:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    await this.#arm()
  }
}

/** One private session: native gate store and chat adapter. Its alarm slot has one use: an admitted task turn. */
export class SessionObject extends DurableObject<Env> {
  #chat: ReturnType<typeof Chat.create> | undefined
  #work = new Set<Promise<unknown>>()

  #organization(): Session.Organization {
    return this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName(this.env.ORGANIZATION)) as unknown as Session.Organization
  }
  async #setup(): Promise<Setup> {
    const setup = await this.ctx.storage.get<Setup>('hostSetup')
    if (!setup) throw new Error('Session is not provisioned')
    return setup
  }
  #configuration(setup: Setup): Chat.create.Options['configuration'] {
    return { scope: setup.binding.session, session_id: setup.binding.session, ...Model.configuration(setup.provider, setup.model) } as Chat.create.Options['configuration']
  }
  /** Stores the registered binding one time. A session never changes its binding or model selection. */
  async provision(setup: Setup): Promise<void> {
    const current = await this.ctx.storage.get<Setup>('hostSetup')
    if (current) { if (JSON.stringify(current) !== JSON.stringify(setup)) throw new Error('Session binding is immutable'); return }
    await this.ctx.storage.put('hostSetup', setup)
  }
  #open() {
    return this.#chat ??= (async () => {
      const setup = await this.#setup()
      return Chat.create({ module: organizationModule, agentModule, storage: this.ctx.storage, organization: this.#organization(), binding: setup.binding,
        limits, sqlValueBytes, configuration: this.#configuration(setup), policy: chatPolicy,
        dispatch: Model.dispatch(this.env),
        waitUntil: work => { this.#work.add(work); void work.finally(() => this.#work.delete(work)); this.ctx.waitUntil(work) } })
    })().catch(error => { this.#chat = undefined; throw error })
  }
  async converse(identity: Chat.Identity, command: Chat.Command) { return (await this.#open()).control(identity, command) }
  /** Accepts one admitted task turn. A task keeps its session, so each new task event arrives here. */
  async startTask(run: Omit<TaskRun, 'state'>): Promise<void> {
    if ((await this.ctx.storage.get<TaskRun>('taskRun'))?.request === run.request) return
    await this.ctx.storage.put<TaskRun>('taskRun', { ...run, state: 'due' })
    await this.ctx.storage.setAlarm(Date.now())
  }
  async #runTask(task: TaskRun): Promise<void> {
    const setup = await this.#setup()
    const identity = { scope: setup.binding.context.scope, session: setup.binding.session }
    const outcome: { report: { status?: string } | null } = { report: null }
    if (task.state === 'due') {
      // Written before the send: a task event is sent at most one time, also if the runtime runs this handler again.
      await this.ctx.storage.put<TaskRun>('taskRun', { ...task, state: 'sent' })
      try {
        // A chat for this event only: the organization checks every step against the admitted event.
        const chat = await Chat.create({ module: organizationModule, agentModule, storage: this.ctx.storage, organization: this.#organization(), binding: setup.binding,
          limits, sqlValueBytes, configuration: this.#configuration(setup), policy: chatPolicy, dispatch: Model.dispatch(this.env), event: task.event,
          finished: (_request, report) => { outcome.report = report as { status?: string } | null },
          waitUntil: work => { this.#work.add(work); void work.finally(() => this.#work.delete(work)); this.ctx.waitUntil(work) } })
        const read = await chat.control(identity, { op: 'read', event: task.event }) as { conversation: { turns: { request: string; state: { status: string } }[] } }
        const last = read.conversation.turns.at(-1)
        await chat.control(identity, { op: 'send', request: task.request, prompt: task.prompt, after: last?.request ?? null,
          acknowledge: last && last.state.status !== 'completed' ? last.request : null, event: task.event })
        // The turn ends inside this handler: the alarm keeps the object alive with no client. The chat policy stops a turn at 10 minutes.
        await Promise.allSettled([...this.#work])
      } catch (error) { console.error('task turn failed:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    }
    await this.ctx.storage.delete('taskRun')
    const organization = this.#organization() as unknown as DeskHost
    try {
      await organization.desk({ policy: deskPolicy(this.env), principal: setup.binding.context.scope.principal, automatic: taskMember,
        request: { kind: 'task_finish', binding: setup.binding, attempt: task.attempt, error: outcome.report?.status === 'completed' ? null : taskUnconfirmed } })
    } catch (error) { console.error('task attempt was not recorded:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    await (this.env.DIRECTORY.get(this.env.DIRECTORY.idFromName(this.env.ORGANIZATION)) as unknown as DirectoryObject).taskDone(setup.binding.session)
  }
  override async alarm() {
    const task = await this.ctx.storage.get<TaskRun>('taskRun')
    if (task) await this.#runTask(task)
  }
}

const plain = (status: number, text: string) => new Response(text, { status, headers: { 'cache-control': 'no-store', 'content-type': 'text/plain; charset=utf-8', 'x-content-type-options': 'nosniff' } })
const sameOrigin = (request: Request, url: URL) => {
  const origin = request.headers.get('origin'), site = request.headers.get('sec-fetch-site')
  // Browsers set Sec-Fetch-Site themselves; a page cannot forge it. Origin is the fallback for clients without it.
  return site === null ? origin === url.origin : site === 'same-origin'
}
// The desk pages run in "edge session" mode: the browser holds no credential. Access admits the request.
const edge = (html: string) => {
  const marked = html.replace('<html lang="en">', '<html lang="en" data-session="edge">')
  if (marked === html) throw new Error('Desk page does not support edge sessions')
  return marked
}

// Durable Object stubs belong to one request, so they are made per call. Only the Access verifier (keys) is kept.
let verifier: { key: string; value: ReturnType<typeof Access.create> } | undefined
function host(env: Env) {
  for (const name of ['ORGANIZATION', 'OWNER_PROJECT', 'READ_ACCOUNT', 'CONTEXT_REVISION'] as const)
    if (!identifier.test(env[name] ?? '')) throw new Error(`Invalid ${name}`)
  if (!env.OWNER_EMAIL?.includes('@') || !env.OPERATING_POLICY) throw new Error('Owner email and operating policy required')
  const key = env.ACCESS_ISSUER + ' ' + env.ACCESS_AUDIENCE
  if (verifier?.key !== key) verifier = { key, value: Access.create({ issuer: env.ACCESS_ISSUER, audience: env.ACCESS_AUDIENCE }) }
  return {
    access: verifier.value,
    directory: env.DIRECTORY.get(env.DIRECTORY.idFromName(env.ORGANIZATION)) as unknown as DirectoryObject,
    organization: env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as Session.Organization,
  }
}

async function principal(request: Request, env: Env): Promise<Principal | null> {
  const { access, directory } = host(env)
  // The token arrives as the header that Access adds, or as the bearer this Worker derives from that header.
  const bearer = request.headers.get('authorization')
  const identity = await access.verify(bearer?.startsWith('Bearer ') ? bearer.slice(7) : request.headers.get('cf-access-jwt-assertion'))
  if (!identity) return null
  const member = await directory.member(identity.email) ?? configured(env, identity.email)
  return member ? { ...member, email: identity.email } : null
}
/** A member from the deploy configuration. The desk's Team view still decides what that member may do. */
function configured(env: Env, email: string): Member | null {
  const found = (JSON.parse(env.MEMBERS || '{}') as Record<string, Partial<Member>>)[email]
  if (!found || !identifier.test(found.principal ?? '') || !identifier.test(found.project ?? '') || found.principal === 'owner') return null
  return { principal: found.principal!, project: found.project! }
}
const scope = (env: Env, who: Member): Session.Scope => ({ organization: env.ORGANIZATION, principal: who.principal, project: who.project })

// The full desk: the org-harness desk UI as built, served unchanged except for the edge-session mark.
const asset = (type: string, body: string) => () => new Response(body, { headers: { 'content-type': type, 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', 'x-content-type-options': 'nosniff',
  'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'" } })
const fullDesk: Record<string, () => Response> = {
  '/': asset('text/html; charset=utf-8', edge(fullDeskHtml)),
  '/app.js': asset('text/javascript; charset=utf-8', fullDeskScript),
  '/style.css': asset('text/css; charset=utf-8', fullDeskStyle),
  // The daily dashboard ("Today"), from apps/local/ui-next.
  '/next': asset('text/html; charset=utf-8', edge(todayHtml)),
  '/next/app.js': asset('text/javascript; charset=utf-8', todayScript),
  '/next/delegation.js': asset('text/javascript; charset=utf-8', todayDelegation),
  '/next/morning.js': asset('text/javascript; charset=utf-8', todayMorning),
  '/next/style.css': asset('text/css; charset=utf-8', todayStyle),
}
const json = (status: number, value: unknown) => Response.json(value, { status, headers: { 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' } })
const deskPolicy = (env: Env) => ({ scope: scope(env, { principal: 'owner', project: env.OWNER_PROJECT }), port: 0, request_bytes: deskBytes, workspace_bytes: deskBytes,
  memory_page_items: 100, request_timeout_ms: 30_000, sweep_interval_ms: 15_000, connections: 32 })

/** One desk operation. The desk's own Rust handler runs it inside the organization object, over that object's SQLite. */
async function deskApi(request: Request, env: Env, who: Principal, url: URL): Promise<Response> {
  if (!sameOrigin(request, url)) return json(403, { error: 'Same-origin request required' })
  const text = await request.text()
  if (text.length > deskBytes) return json(413, { error: 'Request exceeds the desk byte policy' })
  let operation: { op?: unknown }
  try { operation = JSON.parse(text) } catch { return json(400, { error: 'Invalid operation or fields' }) }
  const op = String(operation?.op ?? '')
  const policy = deskPolicy(env)
  const organization = env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as { desk(command: unknown): Promise<DeskReply> }
  const desk = (request: unknown) => organization.desk({ policy, principal: who.principal, automatic: taskMember, request })
  try {
    // The host owns two groups of desk operations: provider sign-in (the plan vault) and conversations (session objects).
    if (op === 'settings' || op === 'settings_sign_in' || op === 'settings_sign_out') return await deskSettings(env, who, op, url)
    if (op === 'conversation' || op === 'conversation_send' || op === 'conversation_stop') return await deskChat(env, who, operation as ChatOperation, desk)
  } catch (error) {
    console.error('desk host operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: error instanceof Error ? error.message.slice(0, 300) : 'The desk refused this operation.' })
  }
  let reply: DeskReply
  try { reply = await desk({ kind: 'operation', operation }) }
  catch (error) {
    console.error('desk operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: 'The desk refused this operation.' })
  }
  if (!('ok' in reply) && reply.denied && who.principal !== 'owner' && await admit(who, organization, policy)) reply = await desk({ kind: 'operation', operation })
  if (!('ok' in reply)) return json(reply.denied ? 401 : 409, { error: reply.error })
  // Chat runs on this host for every member, so the snapshot says so.
  if (op === 'snapshot') (reply.ok as Record<string, unknown>).foreground = { enabled: true, backend: env.MODEL_PROVIDER, model: env.MODEL }
  // This host runs the owner's tasks from its alarm. A task operation asks for a pass now.
  if (who.principal === taskMember) {
    const directory = host(env).directory
    if (op === 'tasks') await directory.wake()
    if (op === 'snapshot') {
      const active = await directory.taskActive()
      ;(reply.ok as Record<string, unknown>).task_worker = { enabled: true, active: active !== null, active_session: active, scheduling_failed: false }
    }
  }
  return json(200, reply.ok)
}

/** Adds a configured member to the organization one time. A member that the owner revoked in the Team view stays revoked. */
async function admit(who: Principal, organization: { desk(command: unknown): Promise<DeskReply> }, policy: unknown): Promise<boolean> {
  const asOwner = (operation: unknown) => organization.desk({ policy, principal: 'owner', request: { kind: 'operation', operation } })
  const team = await asOwner({ op: 'team' })
  if (!('ok' in team)) return false
  const page = team.ok as { revision: number; members: Record<string, unknown> }
  if (page.members[who.principal]) return false
  // Own private project, read access to organization memory: the Team view's defaults. The owner can change both there.
  return 'ok' in await asOwner({ op: 'team_set', revision: page.revision, principal: who.principal,
    membership: { status: 'active', project: who.project, project_access: 'write', organization_access: 'read' } })
}

const claudeWarning = 'Anthropic may not support subscription access through third-party clients, and it can restrict the account.'
/** The desk's Settings view, served from the sealed plan vault. The browser finishes sign-in on this host's own page. */
async function deskSettings(env: Env, who: Principal, op: string, url: URL): Promise<Response> {
  if (who.principal !== 'owner') return json(409, { error: 'Only the owner manages model sign-in.' })
  const account = Model.account(env)
  if (op === 'settings_sign_out') await account.signOut({ provider: 'claude' })
  const state = await account.status().then(status => status.claude.state as string, () => 'unavailable')
  const signIn = op === 'settings_sign_in' ? { state: 'pending', authorization_url: `${url.origin}/model/sign-in` }
    : state === 'unavailable' ? { state: 'failed', error: 'The plan vault did not answer.' } : { state: 'idle' }
  return json(200, { backend: 'claude', provider: 'claude', subscription_selected: true, account: { signed_in: state === 'authenticated' },
    credential_file: 'Sealed plan vault on this host', warning: claudeWarning, sign_in: signIn, chat_waiting: state !== 'authenticated', chat_error: null })
}

type ChatOperation = { op: string; session?: unknown; request?: unknown; prompt?: unknown; after?: unknown; acknowledge?: unknown }
/** A desk conversation. The organization returns the session's registered binding; the session object runs the turn. */
async function deskChat(env: Env, who: Principal, operation: ChatOperation, desk: (request: unknown) => Promise<DeskReply>): Promise<Response> {
  const session = String(operation.session ?? ''), request = String(operation.request ?? '')
  // Session objects authorize each turn against the organization's cloud owner record. This call is idempotent.
  await host(env).organization.execute({ op: 'initialize', owner: scope(env, { principal: 'owner', project: env.OWNER_PROJECT }) })
  const found = await desk({ kind: 'binding', session })
  if (!('ok' in found)) return json(found.denied ? 401 : 409, { error: found.error })
  const stub = env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${session}`)) as unknown as SessionObject
  await stub.provision({ binding: found.ok as Setup['binding'], provider: env.MODEL_PROVIDER, model: env.MODEL })
  const text = (value: unknown) => typeof value === 'string' ? value : null
  const command: Chat.Command = operation.op === 'conversation' ? { op: 'read' }
    : operation.op === 'conversation_stop' ? { op: 'stop', request }
    : { op: 'send', request, prompt: String(operation.prompt ?? ''), after: text(operation.after), acknowledge: text(operation.acknowledge) }
  // The binding carries the member's current scope, as the Team view set it.
  const result = await stub.converse({ scope: (found.ok as { context: { scope: Session.Scope } }).context.scope, session }, command) as { conversation: { turns?: unknown[] }; host: Record<string, unknown> }
  if (command.op === 'send') return json(200, { request, accepted: true, replayed: false })
  if (command.op === 'stop') return json(200, { stop_requested: true, request })
  return json(200, { conversation: result.conversation, host: { ...result.host, enabled: true, backend: env.MODEL_PROVIDER, model: env.MODEL,
    turns_remaining: Math.max(0, chatPolicy.max_turns - (result.conversation.turns?.length ?? 0)) } })
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url)
    let who: Principal | null
    try {
      // Only the token that the Access edge adds is accepted from outside. A client-sent bearer is never trusted.
      const inbound = new Headers(request.headers)
      inbound.delete('authorization')
      who = await principal(new Request(request.url, { headers: inbound }), env)
    } catch (error) {
      console.error('sign-in check failed:', error instanceof Error ? error.message : String(error))
      return plain(503, 'Sign-in is unavailable. Try again.')
    }
    if (!who) return plain(403, 'Access denied. Sign in with an account that is a member of this organization.')

    if (request.method === 'GET' && fullDesk[url.pathname]) return fullDesk[url.pathname]!()
    if (url.pathname === '/api' && request.method === 'POST') return deskApi(request, env, who, url)
    // Model sign-in: the desk's Settings view opens this page. The owner pastes the code; the credential stays in the sealed vault.
    if (url.pathname === '/model/sign-in' && request.method === 'GET' || url.pathname === '/model/complete' && request.method === 'POST') {
      if (who.principal !== 'owner') return plain(403, 'Only the owner manages model sign-in.')
      try {
        if (request.method === 'GET') {
          const started = await Model.account(env).signIn({ provider: 'claude' })
          if (started.provider !== 'claude') throw new Error('Unexpected sign-in')
          return SignIn.page(started.authorization_url)
        }
        if (!sameOrigin(request, url)) return plain(403, 'Same-origin request required')
        const code = String((await request.formData()).get('code') ?? '').trim()
        if (!code) return plain(400, 'Paste the code from the Claude page.')
        await Model.account(env).complete({ code, provider: 'claude' })
        return Response.redirect(`${url.origin}/`, 303)
      } catch (error) {
        console.error('model sign-in failed:', error instanceof Error ? error.name : 'error')
        return plain(502, 'Model sign-in did not complete. Go back and start it again.')
      }
    }
    return plain(404, 'Not found')
  },
}
