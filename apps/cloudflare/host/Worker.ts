import * as Body from '../src/Body.ts'
import organizationModule from './organization.wasm'
import type * as Review from '../src/Review.ts'
import type * as Chat from '../src/Chat.ts'
import * as Organization from '../src/Organization.ts'
import * as Host from './Host.ts'
import type { TeamReply, Env, Member, Setup } from './Host.ts'
import * as Access from './Access.ts'
import * as Feeds from './Feeds.ts'
import * as GitHub from './GitHub.ts'
import * as Images from './Images.ts'
import * as GitHubPush from './GitHubPush.ts'
import * as Model from './Model.ts'
import * as Settings from './Settings.ts'
import * as SpaceAgent from './SpaceAgent.ts'
import ui from 'harness:ui'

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

const uiTypes: Record<string, string> = { html: 'text/html', css: 'text/css', js: 'text/javascript' }
/** One file of the chat client, for a signed-in member. Access signs the browser in, so the page carries the edge-session marker instead of a token. */
function page(url: URL): Response | null {
  const name = url.pathname === '/' ? 'index.html' : url.pathname.slice(1)
  if (!Object.hasOwn(ui, name)) return null
  const file = ui[name]!
  const body = name === 'index.html' && !/<html[^>]*\bdata-session=/i.test(file) ? file.replace(/<html\b/i, '<html data-session="edge"') : file
  return new Response(body, { headers: { 'content-type': `${uiTypes[name.split('.').pop()!]}; charset=utf-8`, 'cache-control': 'no-store',
    'x-content-type-options': 'nosniff', 'referrer-policy': 'no-referrer',
    'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'" } })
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

// The UTC day each teammate's sign-in was last stored from this isolate, so the directory is written at most once a day per isolate.
const signedInToday = new Map<string, string>()

type SignedIn = Member & { email: string }

async function principal(request: Request, env: Env): Promise<SignedIn | null> {
  const identity = await access(env).verify(request.headers.get('cf-access-jwt-assertion'))
  if (!identity) return null
  const directory = Host.directory(env)
  const owner = await directory.member(identity.email)
  if (owner) return { ...owner, email: identity.email }
  const teammate = configured(env, identity.email)
  const day = new Date().toISOString().slice(0, 10)
  if (teammate && signedInToday.get(identity.email) !== day) {
    // A failed record leaves that day unobserved; it never blocks the teammate.
    try { await directory.signedIn(identity.email); signedInToday.set(identity.email, day) }
    catch (error) { console.error('sign-in record failed:', error instanceof Error ? error.message.slice(0, 200) : 'error') }
  }
  return teammate && { ...teammate, email: identity.email }
}

function teammates(env: Env): [string, Member][] {
  return Object.keys(JSON.parse(env.MEMBERS || '{}') as object).flatMap(email => {
    const found = email === email.toLowerCase() ? configured(env, email) : null
    return found ? [[email, found] as [string, Member]] : []
  })
}

function configured(env: Env, email: string): Member | null {
  const found = (JSON.parse(env.MEMBERS || '{}') as Record<string, Partial<Member>>)[email]
  if (!found || !identifier.test(found.principal ?? '') || !identifier.test(found.project ?? '') || found.principal === 'owner') return null
  return { principal: found.principal!, project: found.project! }
}

/** The member a space manager means: a member name, or the email that teammate signs in with. */
function teammate(env: Env, name: string): string | { error: string } {
  if (!name.includes('@')) return identifier.test(name) ? name
    : { error: `"${name.slice(0, 80)}" is not a member name. Pick a teammate from the list, or enter the email they sign in with.` }
  const email = name.toLowerCase()
  if (email === env.OWNER_EMAIL.toLowerCase()) return 'owner'
  const member = configured(env, name) ?? configured(env, email)
  return member?.principal ?? { error: `Nobody in this organization signs in as ${name.slice(0, 120)}. Check the address they use to sign in, or pick a teammate from the list.` }
}

const json = (status: number, value: unknown) => Response.json(value, { status, headers: { 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' } })

/** One Team operation. The team's own Rust handler runs it inside the organization object, over that object's SQLite. */
async function teamApi(request: Request, options: teamApi.Options): Promise<Response> {
  const { env, who, url, background } = options
  if (!sameOrigin(request, url)) return json(403, { error: 'Same-origin request required' })
  if (url.search || url.hash) return json(400, { error: 'Query parameters are not accepted' })
  if (request.headers.get('content-type') !== 'application/json') return json(415, { error: 'JSON required' })
  const body = await Body.read(request, { limit: Host.apiBytes, tooLarge: 'Request exceeds the team byte policy', invalid: 'Invalid operation encoding' })
  if ('error' in body) return json(body.status, { error: body.error })
  let operation: { op?: unknown; command?: { command?: unknown } }
  try { operation = JSON.parse(body.text) } catch { return json(400, { error: 'Invalid operation or fields' }) }
  if (typeof operation?.op !== 'string') return json(400, { error: 'Operation name required' })
  const op = operation.op
  const policy = Host.teamPolicy(env)
  const organization = Host.organization(env)
  const team = (request: unknown) => organization.team({ policy, principal: who.principal, automatic: Host.taskMember, request })
  try {
    if (op === 'procedure_learning') {
      if (!('session' in operation) || typeof operation.session !== 'string' || !operation.command || Object.keys(operation).length !== 3)
        return json(400, { error: 'Session and procedure command required' })
      const source = await team({ kind: 'binding', session: operation.session })
      if (!('ok' in source)) return json(source.denied ? 401 : 409, { error: source.error })
      return json(200, await Host.session(env, operation.session).learnProcedure(source.ok as Setup['binding'], operation.command))
    }
    if (op === 'conversation_watch') {
      if (who.principal !== Host.taskMember) return json(403, { error: 'Owner required' })
      if (!('session' in operation) || typeof operation.session !== 'string' || !operation.command || Object.keys(operation).length !== 3)
        return json(400, { error: 'Session and watch control required' })
      const source = await Host.teamReply(team({ kind: 'binding', session: operation.session }))
      if (!('ok' in source)) return json(source.denied ? 401 : 409, { error: source.error })
      const result = await Host.teamReply(Host.session(env, operation.session).conversationWatch({ op: 'member', command: operation.command }))
      return 'ok' in result ? json(200, result.ok) : json(result.denied ? 401 : 409, { error: result.error })
    }
    if (op === 'conversation_recovery' || op === 'conversation_branch') {
      if (!('session' in operation) || typeof operation.session !== 'string' || !operation.command || Object.keys(operation).length !== 3)
        return json(400, { error: 'Session and continuation selection required' })
      const session = operation.session
      const source = await team({ kind: 'binding', session })
      if (!('ok' in source)) return json(source.denied ? 401 : 409, { error: source.error })
      const stub = Host.session(env, session)
      const branch = op === 'conversation_branch'
      const evidence = branch ? await stub.branchEvidence(source.ok as Setup['binding'], operation.command)
        : await stub.recoveryEvidence(source.ok as Setup['binding'])
      const result = await team({ kind: branch ? 'branch' : 'recovery', session, command: operation.command, evidence })
      if (branch && 'ok' in result) {
        const { created, session: child } = result.ok as { created?: boolean; session: string }
        if (created) {
          const found = await team({ kind: 'binding', session: child })
          if (!('ok' in found)) return json(found.denied ? 401 : 409, { error: found.error })
          await Host.session(env, child).installBranch(found.ok as Setup['binding'], evidence)
        }
      }
      return 'ok' in result ? json(200, result.ok) : json(result.denied ? 401 : 409, { error: result.error })
    }
    if (op === 'source_correction') {
      if (!('control' in operation) || Object.keys(operation).length !== 2) return json(400, { error: 'Correction control required' })
      return json(200, await GitHub.review(env, who.principal, operation.control, request.signal))
    }
    if (op === 'connection_learning') {
      if (!('control' in operation) || Object.keys(operation).length !== 2) return json(400, { error: 'Learning control required' })
      return json(200, await Host.learning(env, who).learn(who.principal, operation.control))
    }
    if (op === 'standing_list') {
      if (!('page' in operation) || Object.keys(operation).length !== 2) return json(400, { error: 'Assignment page required' })
      const result = await team({ kind: 'standing_list', project: who.project, page: operation.page })
      return 'ok' in result ? json(200, result.ok) : json(result.denied ? 401 : 409, { error: result.error })
    }
    if (op === 'standing') {
      if (!('assignment' in operation) || typeof operation.assignment !== 'string' || !identifier.test(operation.assignment)
          || !('control' in operation) || Object.keys(operation).length !== 3)
        return json(400, { error: 'Assignment name and control required' })
      const { principal, project } = who
      const { assignment } = operation
      return json(200, await Host.standing(env, who, assignment).standing({ principal, project, assignment }, operation.control))
    }
    if (op === 'attention') {
      if (who.principal !== Host.taskMember) return json(403, { error: 'Owner required' })
      if (!('control' in operation) || Object.keys(operation).length !== 2) return json(400, { error: 'Attention control required' })
      await organization.execute({ op: 'initialize', owner: Host.owner(env) })
      return json(200, await Host.attention(env).attention(operation.control))
    }
    if (op === 'attention_catalog') {
      if (who.principal !== Host.taskMember) return json(403, { error: 'Owner required' })
      if (Object.keys(operation).length !== 1) return json(400, { error: 'Invalid discovery request' })
      const scope = { organization: env.ORGANIZATION, principal: who.principal, project: who.project }
      const execution = { provider: env.MODEL_PROVIDER, model: env.MODEL }
      await organization.execute({ op: 'initialize', owner: Host.owner(env) })
      const signal = AbortSignal.any([request.signal, AbortSignal.timeout(Host.chatPolicy.timeout_ms)])
      const response = await Feeds.read(env, '/catalog', { scope }, signal)
      return json(200, await organization.execute({ op, scope, registry: JSON.parse(response.body), execution }))
    }
    if (op === 'github_catalog') {
      const source = GitHub.source(env)
      if (!source || Object.keys(operation).length !== 1) return json(409, { error: 'GitHub Issues source unavailable' })
      await organization.execute({ op: 'initialize', owner: Host.owner(env) })
      const scope = { organization: env.ORGANIZATION, principal: who.principal, project: who.project }
      const execution = { provider: env.MODEL_PROVIDER, model: env.MODEL }
      return json(200, await organization.execute({ op, scope, source, execution }))
    }
    if (op === 'teammate_sign_ins') {
      if (who.principal !== 'owner') return json(403, { error: 'Only the owner sees teammate sign-ins.' })
      if (Object.keys(operation).length !== 1) return json(400, { error: 'Invalid operation or fields' })
      const { since, days } = await Host.directory(env).signIns()
      // Configured means this host admits the email; Access must also allow it. A visit is a request that passed Access.
      return json(200, { observed_since: since, teammates: teammates(env).map(([email, { principal }]) =>
        ({ email, principal, first_seen: days[email]?.first ?? null, last_seen: days[email]?.last ?? null })) })
    }
    if (op === 'github' || op === 'github_disconnect') {
      if (Object.keys(operation).length !== 1) return json(400, { error: 'Invalid operation or fields' })
      const github = Host.github(env)
      return json(200, op === 'github' || !GitHubPush.app(env) ? await github.githubAccount(who.principal) : await github.githubDisconnect(who.principal))
    }
    if (op.startsWith('settings')) {
      if (who.principal !== 'owner') return json(403, { error: 'Only the owner manages model sign-in.' })
      const { provider = Model.configuration(env).provider } = operation as { provider?: unknown }
      if ((provider !== 'claude' && provider !== 'codex') || !Model.providers(env).includes(provider)) return json(409, { error: 'This host does not connect that provider.' })
      return json(200, await Settings.control(Model.account(env, provider), { input: operation, provider, ...(Model.method(env, provider) === 'key' ? { keys: Model.keys(env) } : {}) }))
    }
    if (op === 'memory_review' || op === 'conversation' || op === 'conversation_page' || op === 'conversation_question' || op === 'conversation_receipt' || op === 'conversation_queue' || op === 'conversation_steer' || op === 'conversation_promote_now' || op === 'conversation_send' || op === 'conversation_stop') return await teamChat(operation as ChatOperation, { env, team, url })
    if (op === 'development_hand') return await developmentHand(operation as { op: string }, options)
    // A task's turns, for a member whose activity lists the task. The read takes no process, so a running turn keeps running.
    if (op === 'task_conversation') {
      const { session } = operation as { session?: unknown }
      if (typeof session !== 'string' || Object.keys(operation).length !== 2) return json(400, { error: 'Task session required' })
      const listed = await team({ kind: 'operation', operation: { op: 'activity' } })
      const places = 'ok' in listed ? (listed.ok as { places: { tasks: { session: string }[] }[] }).places : []
      if (!places.some(place => place.tasks.some(task => task.session === session))) return json(404, { error: 'Task not found' })
      const stub = Host.session(env, session)
      if (!await stub.provisioned()) return json(200, { turns: [] })
      // Images attached to a follow-up or answer, by ID; GET /images/thread/<session>/<id> serves each.
      const transcript = await stub.transcript() as { turns: { request: string; images?: string[] }[] }
      Images.label(transcript.turns, await stub.attachedImages())
      return json(200, transcript)
    }
    if (op === 'model_roles') {
      if (who.principal !== 'owner') return json(403, { error: 'Only the owner picks models.' })
      const { roles } = operation as { roles?: Record<string, unknown> }
      const available = await Model.available(env, true), current = await Host.roles(env, who.principal)
      if (roles !== undefined) {
        if (!roles || typeof roles !== 'object' || Object.keys(operation).length !== 2 ||
            Object.keys(roles).some(key => !(Model.roleNames as readonly string[]).includes(key)) ||
            Model.roleNames.some(name => typeof roles[name] !== 'string' || (roles[name] !== current[name] && !available.includes(roles[name] as string))))
          return json(400, { error: 'Pick a model the plan serves for each role.' })
        if (env.CHATGPT_RELAY && (['decision', 'hand'] as const).some(name => roles[name] !== current[name] && Model.providerOf(roles[name] as string) === 'codex'))
          return json(403, { error: 'Personal models are for Chat only.' })
        await Host.directory(env).setModelRoles(roles as Model.Roles)
      } else if (Object.keys(operation).length !== 1) return json(400, { error: 'Invalid operation or fields' })
      return json(200, { available, roles: roles ?? current, ...(env.CHATGPT_RELAY && { personal: true }), providers: Model.providers(env) })
    }
    if (op === 'space_question') {
      const { space, request, command } = operation as { space?: unknown; request?: unknown; command?: { op?: unknown; id?: unknown; answer?: unknown } }
      // The asker answers or cancels; reading and listing go through space_messages.
      const settles = command?.op === 'answer' ? typeof command.answer === 'string' && Object.keys(command).length === 3
        : command?.op === 'cancel' && Object.keys(command).length === 2
      if (typeof space !== 'string' || typeof request !== 'string' || Object.keys(operation).length !== 4 || !settles || typeof command?.id !== 'string')
        return json(400, { error: 'Space, request and an answer or cancellation required' })
      return json(200, await SpaceAgent.answer(env, who, space, request, command))
    }
    if (op === 'space_stop') {
      const { space, request } = operation as { space?: unknown; request?: unknown }
      if (typeof space !== 'string' || typeof request !== 'string' || Object.keys(operation).length !== 3) return json(400, { error: 'Space and request required' })
      await SpaceAgent.stop(env, who, space, request)
      return json(200, { stop_requested: true, request })
    }
  } catch (error) {
    if (op === 'conversation_question' || op === 'space_question') return json(409, { error: 'Question unavailable or already settled. Read the receipt before retrying.' })
    if (op === 'conversation_watch') return json(409, { error: 'Watch unavailable. Read its current revision before retrying.' })
    if (op === 'procedure_learning') return json(409, { error: 'Procedure review unavailable or refused. Recheck the session, revision, example and catalog before retrying.' })
    if (op === 'source_correction') return json(409, { error: 'Correction refused. Read the current review and recheck its evidence before deciding again.' })
    if (op === 'connection_learning') return json(409, { error: 'Connection learning refused. Check the reviewed account, source learning switch, policy and revision.' })
    if (op === 'standing') return json(409, { error: 'Assignment refused. Check the approved procedure, clock, scope, budget and revision.' })
    if (op === 'attention') return json(409, { error: 'Attention unavailable or refused. Check the reviewed source, limits and current revision.' })
    if (op === 'memory_review') return json(409, { error: 'Memory review unavailable or refused. Read the current state before retrying.' })
    if (op === 'space_stop') return json(409, { error: error instanceof Error ? error.message.slice(0, 300) : 'This reply is no longer running.' })
    if (op === 'development_hand') return json(409, { error: error instanceof Error ? error.message.slice(0, 300) : 'The development hand refused this request.' })
    console.error('Team host operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: error instanceof Error ? error.message.slice(0, 300) : 'The server refused this operation.' })
  }
  if (op === 'space_member' && typeof (operation as { principal?: unknown }).principal === 'string') {
    const target = teammate(env, (operation as { principal: string }).principal)
    if (typeof target !== 'string') return json(409, { error: target.error })
    ;(operation as { principal: string }).principal = target
  }
  // The team records a space message's text; its images stay with the space (Images.store).
  let images: Images.Image[] = []
  if (op === 'space_send') {
    const read = await Images.read((operation as { images?: unknown }).images)
    if ('error' in read) return json(400, { error: read.error })
    images = read
    // Only the Worker counts the images it stores; a client's own count is dropped.
    delete (operation as { images?: unknown }).images
    delete (operation as { attached?: unknown }).attached
    if (images.length) (operation as { attached?: number }).attached = images.length
  }
  // A thread's follow-up or answer may carry images, as a chat message does. They are stored with the thread's session for the
  // revision the change makes, before the change, so its turn always finds them; a refused change drops them.
  let threadImages: { session: string; revision: number } | undefined
  if ((op === 'space_task_change' || op === 'tasks') && (operation as { images?: unknown }).images !== undefined) {
    type ThreadChange = { id?: unknown; revision?: unknown; change?: { command?: unknown; message?: unknown; answer?: unknown } }
    const change = (op === 'space_task_change' ? operation : operation.command?.command === 'change' ? operation.command : undefined) as ThreadChange | undefined
    const kind = change?.change?.command
    if (!change || (kind !== 'followup' && kind !== 'answer') || typeof change.id !== 'string' || !Number.isSafeInteger(change.revision))
      return json(400, { error: 'Only a follow-up or an answer carries images.' })
    const read = await Images.read((operation as { images?: unknown }).images)
    if ('error' in read) return json(400, { error: read.error })
    delete (operation as { images?: unknown }).images
    if (read.length) {
      // A thread message needs text, so an images-only one says what it sent.
      const field = kind === 'followup' ? 'message' : 'answer'
      if (typeof change.change![field] !== 'string' || !(change.change![field] as string).trim())
        change.change![field] = `Sent ${read.length === 1 ? 'an image' : `${read.length} images`}.`
      const listed = await team({ kind: 'operation', operation: { op: 'activity' } })
      const places = 'ok' in listed ? (listed.ok as { places: { kind: string; space?: string; tasks: { id: string; session: string }[] }[] }).places : []
      const place = places.find(place => op === 'space_task_change' ? place.kind === 'space' && place.space === (operation as { space?: unknown }).space : place.kind === 'private')
      const found = place?.tasks.find(task => task.id === change.id)
      if (!found) return json(404, { error: 'Thread not found' })
      threadImages = { session: found.session, revision: (change.revision as number) + 1 }
      await Host.session(env, found.session).taskImagesPut(threadImages.revision, read)
    }
  }
  const dropThreadImages = () => threadImages ? Host.session(env, threadImages.session).taskImagesDrop(threadImages.revision)
    .catch(error => console.error('thread images not dropped:', error instanceof Error ? error.message.slice(0, 300) : 'error')) : undefined
  const control = { kind: 'operation', operation, space_writers: op === 'space_writer' ? env.SPACE_WRITERS : undefined }
  const space = (operation as { space?: unknown }).space
  // The space's running reply lives in its session object: settle a finished one before reading, and show progress.
  let live: Awaited<ReturnType<typeof SpaceAgent.settle>> = null
  if (op === 'space_messages' && typeof space === 'string') {
    try { live = await SpaceAgent.settle(env, who, space) }
    catch (error) { console.error('space reply not settled:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
  }
  let reply: TeamReply
  try {
    // Any change may make a task runnable; the scheduler then runs it. The origin lets task turns reach the machine.
    if ((op === 'tasks' && operation.command?.command !== 'event_receipt') || op === 'space_task_change') {
      const directory = Host.directory(env)
      await directory.wake(url.origin)
      try { reply = await team(control) }
      finally { await directory.wake() }
    } else reply = await team(control)
    // A task that ended, or was archived with its chat or space, gives up its development machine.
    if (machineOps.has(op) && 'ok' in reply) await Host.machine(env).machineSweep()
      .catch(error => console.error('machine sweep failed:', error instanceof Error ? error.message.slice(0, 300) : 'error'))
  }
  catch (error) {
    await dropThreadImages()
    console.error('Team operation failed:', op, error instanceof Error ? error.message.slice(0, 300) : 'error')
    return json(409, { error: 'The server refused this operation.' })
  }
  if (!('ok' in reply) && reply.denied && who.principal !== 'owner' && await admit(who, { organization, policy })) reply = await team(control)
  // A configured teammate joins the team at their first sign-in. A space manager who adds them before that
  // admits them the same way, so the add does not wait on them. Revoked members stay revoked.
  if (op === 'space_member' && !('ok' in reply) && !reply.denied && reply.error.includes('is not an active member')) {
    const target = teammates(env).find(([, member]) => member.principal === (operation as { principal: string }).principal)?.[1]
    if (target && await admit(target, { organization, policy })) reply = await team(control)
  }
  if (!('ok' in reply)) {
    await dropThreadImages()
    return json(reply.denied ? 401 : 409, { error: reply.error })
  }
  // The organization deleted the records first; each session object still holds that chat's transcript and review.
  // Repeating the delete returns the same sessions, so a failed erase can finish later.
  if (op === 'delete_session' || op === 'delete_space') {
    const stores = op === 'delete_space' ? [Images.store(env, { space: String((operation as { id?: unknown }).id) })] : []
    const results = await Promise.allSettled([...(reply.ok as { sessions: string[] }).sessions.map(id => Host.session(env, id)), ...stores].map(stub => stub.erase()))
    const failed = results.filter(result => result.status === 'rejected')
    for (const { reason } of failed) console.error('session erase failed:', reason instanceof Error ? reason.message.slice(0, 300) : 'error')
    if (failed.length) return json(409, { error: 'Deleted, but some messages are not erased yet. Delete again to finish.' })
  }
  if (op === 'space_send' && typeof space === 'string') {
    const posted = reply.ok as { at_ms: number; request: string; seq: number; mention?: boolean }
    if (images.length) await Images.store(env, { space }).attachImages(posted.request, images, posted.seq)
    // The agent starts or takes its first pass after the post returns, so posting never waits on the agent or a model.
    // Readers see a mention as starting until its reply opens; one that never opens reads as failed.
    await Host.spaceQueue(env, space).enqueuePost({ space, who: { principal: who.principal, project: who.project }, origin: url.origin, ...posted })
  }
  if (op === 'space_messages' && typeof space === 'string')
    Images.label((reply.ok as { messages: { request: string }[] }).messages, await Images.store(env, { space }).attachedImages())
  // This host passes over messages without a mention, so readers follow one still waiting for its pass. The organization takes a
  // message for 30 minutes while waiting behind a running reply.
  if (op === 'space_messages' && typeof space === 'string') {
    const page = reply.ok as { messages: { at_ms: number; mention?: boolean; reply?: unknown }[]; next?: unknown }
    for (const message of page.messages)
      if (!message.mention && !message.reply && Date.now() - message.at_ms < SpaceAgent.passWindowMs) message.reply = { status: 'pending' }
  }
  if (live) for (const message of (reply.ok as { messages: { request: string; reply?: { status: string; [key: string]: unknown } }[] }).messages)
    if (message.request === live.request && message.reply?.status === 'running') message.reply = { status: 'running', stage: live.state.stage, partial: live.state.partial, ...(Array.isArray(live.state.steps) && live.state.steps.length ? { steps: live.state.steps } : {}), ...(live.question ? { question: live.question } : {}) }
  if (op === 'space_messages' && typeof space === 'string' && !live) {
    const posts = (reply.ok as { messages: { reply?: { status?: string } }[] }).messages
    if (posts.some(post => post.reply?.status === 'queued' || post.reply?.status === 'pending'))
      background(Host.spaceQueue(env, space).drainPosts())
  }
  // Chat runs on this host for every member, so the snapshot says so. Access verified the member's email.
  if (op === 'snapshot') {
    const snapshot = reply.ok as { foreground: unknown; models?: unknown; member: Record<string, unknown>; spaces?: SpaceView[] }
    const roles = await Host.roles(env, who.principal)
    snapshot.foreground = { enabled: true, backend: Model.providerOf(roles.chat), model: roles.chat }
    snapshot.models = { available: await Model.available(env, who.principal === 'owner'), ...(env.CHATGPT_RELAY && { personal: true }), roles, providers: Model.providers(env) }
    snapshot.member.email = who.email
    await waitingTeammates(snapshot, { env, organization, policy })
  }
  if ((op === 'snapshot' || op === 'catalog_replace' || op === 'workflow_set' || op === 'team_set') && (GitHub.source(env) || env.ATTENTION_READER)) {
    const changed = op !== 'snapshot'
    background((async () => {
      if (who.principal === Host.taskMember) await Host.attention(env).attentionByDefault(changed)
        .catch(() => console.error('Default monitoring unavailable'))
      await Host.learning(env, who).learnConnected(who.principal, changed)
        .catch(() => console.error('Connection sample unavailable'))
    })())
  }
  return json(200, reply.ok)
}

declare namespace teamApi {
  type Options = { env: Env; who: SignedIn; url: URL; background(work: Promise<unknown>): void }
}

async function admit(who: Member, options: admit.Options): Promise<boolean> {
  const { organization, policy } = options
  const asOwner = (operation: unknown) => organization.team({ policy, principal: 'owner', request: { kind: 'operation', operation } })
  const team = await asOwner({ op: 'team' })
  if (!('ok' in team)) return false
  const page = team.ok as { revision: number; members: Record<string, unknown> }
  if (page.members[who.principal]) return false
  return 'ok' in await asOwner({ op: 'team_set', revision: page.revision, principal: who.principal,
    membership: { status: 'active', project: who.project, project_access: 'write', organization_access: 'read' } })
}

declare namespace admit {
  type Options = { organization: Host.TeamHost; policy: unknown }
}

type SpaceView = { can_manage?: boolean; state?: string; members: { principal: string }[]; candidates?: string[] }
/** Adds configured teammates who have not signed in yet to the people a space manager can add. Members the owner revoked are not offered. */
async function waitingTeammates(snapshot: { spaces?: SpaceView[] }, options: admit.Options & { env: Env }) {
  const managed = snapshot.spaces?.filter(space => space.can_manage && space.state === 'open') ?? []
  const configured = teammates(options.env).map(([, member]) => member.principal)
  if (!managed.length || !configured.length) return
  const team = await options.organization.team({ policy: options.policy, principal: 'owner', request: { kind: 'operation', operation: { op: 'team' } } })
  if (!('ok' in team)) return
  const known = (team.ok as { members: Record<string, unknown> }).members
  const waiting = configured.filter(principal => !Object.hasOwn(known, principal))
  for (const space of managed) {
    const present = new Set(space.members.map(member => member.principal))
    space.candidates = [...new Set([...(space.candidates ?? []), ...waiting.filter(principal => !present.has(principal))])].sort()
  }
}

/** Operations after which a task may have ended or left the lists, so its machine is deleted. */
const machineOps = new Set(['tasks', 'space_task_change', 'archive_task', 'archive_session', 'archive_space'])

/**
 * The owner attaches an open task's own development machine to that task's session, reads the pool, or puts every machine to
 * sleep. A chat or space session holds no machine. The grant goes from the session object to the machine; no reply carries it.
 */
async function developmentHand(operation: { op: string; action?: unknown; session?: unknown }, options: teamApi.Options): Promise<Response> {
  const { env, who, url } = options
  if (who.principal !== 'owner') return json(403, { error: 'Only the owner manages the development hand.' })
  if (!Host.devMachine(env)) return json(409, { error: 'The development hand is not configured on this host.' })
  const { action, session } = operation
  const fields = action === 'enable' ? ['op', 'action', 'session'] : ['op', 'action']
  if (!['enable', 'inspect', 'revoke'].includes(action as string) || Object.keys(operation).length !== fields.length || !fields.every(key => key in operation))
    return json(400, { error: 'Development hand action required: enable with a session, inspect or revoke' })
  const machine = Host.machine(env)
  if (action === 'inspect') {
    const { machines, ...state } = await machine.machineView()
    return json(200, { machine: state, machines, hand: state.session ? await Host.session(env, state.session).handView() : null })
  }
  if (action === 'revoke') return json(200, { machine: await machine.machineRelease() })
  if (typeof session !== 'string' || !identifier.test(session)) return json(400, { error: 'Session required' })
  await Host.organization(env).execute({ op: 'initialize', owner: Host.owner(env) })
  const open = await Host.organization(env).team({ policy: Host.teamPolicy(env), principal: Host.taskMember, automatic: Host.taskMember, request: { kind: 'task_open', sessions: [session] } })
  if (!('ok' in open)) return json(409, { error: open.error })
  if (!(open.ok as string[]).includes(session) || !await Host.session(env, session).provisioned())
    return json(403, { error: 'The development hand attaches only to an open task that has run.' })
  return json(200, { machine: await machine.machineAttach(session, Host.handUrl(session, url)) })
}
/** The hand's own connection. Access lets `/hand/*` through; the one-use grant is the credential, and only the attaching session is reachable. */
async function handRoute(request: Request, env: Env, session: string): Promise<Response> {
  if (!Host.devMachine(env) || !identifier.test(session) || request.method !== 'GET' || request.headers.get('upgrade')?.toLowerCase() !== 'websocket' ||
      !request.headers.get('authorization')?.startsWith('Bearer ') || !await Host.machine(env).machineExpects(session)) return plain(404, 'Not found')
  return Host.session(env, session).fetch(request)
}

/** Connects the signed-in member's own GitHub account: a top-level navigation from Settings to GitHub and back. */
async function githubConnect(url: URL, env: Env, who: SignedIn): Promise<Response> {
  if (!GitHubPush.app(env)) return plain(404, 'Not found')
  const github = Host.github(env)
  const callback = new URL('/github/callback', url).toString()
  if (url.pathname === '/github/connect') return Response.redirect(await github.githubBegin(who.principal, callback), 302)
  const state = url.searchParams.get('state'), code = url.searchParams.get('code')
  try {
    if (!state || !code) throw new Error('GitHub returned no authorization.')
    await github.githubFinish(who.principal, state, code)
  } catch (error) {
    console.error('github connect failed:', error instanceof Error ? error.message.slice(0, 200) : 'error')
    return plain(409, 'GitHub was not connected. Try again from Settings.')
  }
  return new Response(null, { status: 302, headers: { location: '/', 'cache-control': 'no-store' } })
}

type ChatOperation = { op: string; revision?: unknown; window?: unknown; command?: Review.Command; session?: unknown; request?: unknown; prompt?: unknown; after?: unknown; acknowledge?: unknown; images?: unknown }
/** A private conversation. The organization returns the session's registered binding; the session object runs the turn. */
async function teamChat(operation: ChatOperation, options: teamChat.Options): Promise<Response> {
  const { env, team } = options
  if (operation.op === 'conversation_promote_now' && (typeof operation.session !== 'string' || typeof operation.request !== 'string' ||
      typeof operation.after !== 'string' || typeof operation.revision !== 'number' || !Number.isSafeInteger(operation.revision) || operation.revision < 1 ||
      Object.keys(operation).some(key => !['op', 'session', 'request', 'after', 'revision'].includes(key)))) return json(400, { error: 'Session, active request, queued ID and queue revision required' })
  if (operation.op === 'conversation_steer' && (typeof operation.session !== 'string' || typeof operation.request !== 'string' ||
      typeof operation.after !== 'string' || typeof operation.prompt !== 'string' ||
      Object.keys(operation).some(key => !['op', 'session', 'request', 'after', 'prompt'].includes(key)))) return json(400, { error: 'Session, active request, correction ID and text required' })
  if ((operation.op === 'conversation_question' || operation.op === 'conversation_queue') && (!operation.command || typeof operation.session !== 'string' ||
      Object.keys(operation).some(key => !['op', 'session', 'command'].includes(key) && !(operation.op === 'conversation_queue' && key === 'images')))) return json(400, { error: 'Session and command required' })
  if (operation.op === 'memory_review' && (!operation.command || typeof operation.session !== 'string' ||
      Object.keys(operation).some(key => !['op', 'session', 'command'].includes(key)))) return json(400, { error: 'Session and review command required' })
  if (operation.op === 'conversation_receipt' && (typeof operation.session !== 'string' || typeof operation.request !== 'string' ||
      Object.keys(operation).some(key => !['op', 'session', 'request'].includes(key)))) return json(400, { error: 'Session and request ID required' })
  if (operation.op === 'conversation_page' && (typeof operation.session !== 'string' || !operation.window ||
      Object.keys(operation).some(key => !['op', 'session', 'window'].includes(key)))) return json(400, { error: 'Session and receipt window required' })
  const session = String(operation.session ?? ''), request = String(operation.request ?? '')
  if (operation.op === 'conversation_send' && (request.startsWith('org-action-') || request.startsWith('org-research-') || request.startsWith('org-machine-')))
    return json(409, { error: 'Generated request ID is reserved' })
  const images = operation.op === 'conversation_send' || operation.op === 'conversation_queue' ? await Images.read(operation.images) : []
  if ('error' in images) return json(400, { error: images.error })
  // Session objects authorize each turn against the organization's cloud owner record. This call is idempotent.
  await Host.organization(env).execute({ op: 'initialize', owner: Host.owner(env) })
  const found = await team({ kind: 'binding', session })
  if (!('ok' in found)) return json(found.denied ? 401 : 409, { error: found.error })
  const stub = Host.session(env, session)
  const binding = found.ok as Setup['binding']
  if (operation.op === 'conversation_receipt') return json(200, await stub.receipt(binding, request))
  // A new chat uses the owner's chat model; an existing one keeps the model it started with.
  const principal = binding.context.scope.principal
  const { chat } = await Host.roles(env, principal)
  const setup = await stub.provision({ binding, ...Model.selection(env, chat, principal) })
  const identity = { scope: binding.context.scope, session }
  if (operation.op === 'memory_review') return json(200, await stub.review(identity, operation.command!))
  const text = (value: unknown) => typeof value === 'string' ? value : null
  const command: Chat.Command = operation.op === 'conversation' ? { op: 'read' }
    : operation.op === 'conversation_promote_now' ? { op: 'promote_now', request, after: String(operation.after), revision: Number(operation.revision) }
    : operation.op === 'conversation_steer' ? { op: 'steer', request, after: String(operation.after), prompt: String(operation.prompt) }
    : operation.op === 'conversation_question' ? { op: 'question', command: operation.command }
    : operation.op === 'conversation_queue' ? { op: 'queue', command: operation.command }
    : operation.op === 'conversation_page' ? { op: 'page', window: operation.window }
    : operation.op === 'conversation_stop' ? { op: 'stop', request }
    : { op: 'send', request, prompt: String(operation.prompt ?? ''), after: text(operation.after), acknowledge: text(operation.acknowledge) }
  // A chat never holds a development machine: its agent hands shell work to tasks, which each get their own.
  const result = await stub.converse(identity, command, { images, sender: binding.context.scope.principal, origin: options.url.origin }) as { conversation: { turns?: { request: string }[] }; host: Record<string, unknown> }
  if (command.op === 'question' || command.op === 'page' || command.op === 'queue' || command.op === 'steer' || command.op === 'promote_now') return json(200, result.conversation)
  if (command.op === 'send') return json(200, { request, accepted: true, replayed: false })
  if (command.op === 'stop') return json(200, { stop_requested: true, request })
  Images.label(result.conversation.turns ?? [], await stub.attachedImages())
  return json(200, { conversation: result.conversation, host: { ...result.host, enabled: true, backend: setup.provider, model: (result.host.routing as { model: string } | undefined)?.model ?? setup.model,
    turns_remaining: Math.max(0, Host.chatPolicy.max_turns - (result.conversation.turns?.length ?? 0)) } })
}

declare namespace teamChat {
  type Options = { env: Env; url: URL; team(request: unknown): Promise<TeamReply> }
}

/**
 * `GET /images/chat/<session>/<id>`, `/images/space/<space>/<id>` or `/images/thread/<task session>/<id>`: one attached image, for a member who can read that
 * chat. Every refusal looks the same, so a link reveals nothing about a chat the reader cannot open.
 */
async function image(env: Env, who: SignedIn, url: URL): Promise<Response> {
  const [, , kind, chat, id, ...rest] = url.pathname.split('/')
  if (url.search || rest.length || (kind !== 'chat' && kind !== 'space' && kind !== 'thread') || !identifier.test(chat ?? '') || !/^[0-9a-f]{64}$/.test(id ?? ''))
    return plain(404, 'Not found')
  const team = (request: unknown) => Host.organization(env).team({ policy: Host.teamPolicy(env), principal: who.principal, automatic: Host.taskMember, request })
  // A thread's images go to a member whose activity lists the thread, as its transcript does.
  const readable = kind === 'chat' ? await team({ kind: 'binding', session: chat })
    : kind === 'thread' ? await team({ kind: 'operation', operation: { op: 'activity' } }).then(listed => 'ok' in listed &&
        (listed.ok as { places: { tasks: { session: string }[] }[] }).places.some(place => place.tasks.some(task => task.session === chat)) ? listed : { error: 'not listed', denied: false })
    : await team({ kind: 'operation', operation: { op: 'space_messages', space: chat, after: Number.MAX_SAFE_INTEGER } })
  const found = 'ok' in readable ? await Images.store(env, kind === 'space' ? { space: chat! } : { session: chat! }).image(id!) : null
  if (!found) return plain(404, 'Not found')
  // An image never changes under its ID, so the reader's browser may keep it for a day.
  return new Response(found.bytes, { headers: { 'content-type': found.type, 'cache-control': 'private, max-age=86400', 'x-content-type-options': 'nosniff',
    'content-security-policy': "default-src 'none'; sandbox", 'referrer-policy': 'no-referrer' } })
}

export default {
  async fetch(request: Request, env: Env, ctx?: ExecutionContext): Promise<Response> {
    const url = new URL(request.url)
    // The machine's push. Access lets `/hand/*` through; the one-use grant in the path is the credential.
    if (url.pathname.startsWith('/hand/git/')) return GitHubPush.route(request, env, url.pathname.slice('/hand/git/'.length), (grant, consume) => Host.github(env).githubRedeem(grant, consume))
    if (url.pathname.startsWith('/hand/')) return handRoute(request, env, url.pathname.slice('/hand/'.length))
    let who: SignedIn | null
    try {
      // Only the token that the Access edge adds is accepted from outside. A client-sent bearer is never trusted.
      who = await principal(request, env)
    } catch (error) {
      console.error('sign-in check failed:', error instanceof Error ? error.message : String(error))
      return plain(503, 'Sign-in is unavailable. Try again.')
    }
    if (!who) return plain(403, 'Access denied. Sign in with an account that is a member of this organization.')

    // Without an execution context, as in some checks, background work finishes before the response.
    const pending: Promise<unknown>[] = []
    const background = (work: Promise<unknown>) => ctx ? ctx.waitUntil(work) : void pending.push(work)
    if (url.pathname === '/api' && request.method === 'POST') {
      const response = await teamApi(request, { env, who, url, background })
      await Promise.all(pending)
      return response
    }
    if (request.method === 'GET' && url.pathname.startsWith('/images/')) return await image(env, who, url)
    if (request.method === 'GET' && (url.pathname === '/github/connect' || url.pathname === '/github/callback')) return githubConnect(url, env, who)
    if (request.method === 'GET') { const file = page(url); if (file) return file }
    return plain(404, 'Not found')
  },
}
