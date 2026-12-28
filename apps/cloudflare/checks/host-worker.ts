import * as Decision from './decision-provider.ts'
import * as GitHub from './github.ts'
import * as Issues from '../host/GitHub.ts'
import * as Host from '../host/Host.ts'
import * as Session from '../src/Session.ts'
import { DurableObject } from 'cloudflare:workers'
import { secret } from 'nanocode-ts/plans/cloudflare/container'
import { handoffStep } from './handoff-provider.ts'
import * as Provider from './Provider.ts'
import Worker, { DirectoryObject as HostedDirectory, SessionObject as HostedSession, OrganizationObject as HostedOrganization, type Env } from '../host/Worker.ts'
export { PlanVault } from '../host/Worker.ts'

export class DirectoryObject extends HostedDirectory {
  async taskAlarm() { return this.ctx.storage.getAlarm() }
}

declare const decisionCheck: boolean
declare const handoffCheck: boolean

type FixtureEnv = Env & { FIXTURE_JWKS: string }
type PlanFixture = { status: unknown; unavailable?: boolean; delay_ms?: number }

/** The private binding receives the SDK relay request. Stand in for Docker and ChatGPT only. */
export class FixtureRelay extends DurableObject<FixtureEnv> {
  override async fetch(request: Request) {
    if (request.method !== 'POST' || request.url !== 'http://relay.internal/backend-api/codex/responses' ||
        request.headers.get('chatgpt-account-id') !== 'PRIVATE_ACCOUNT' ||
        request.headers.get('authorization') !== 'Bearer PRIVATE_TOKEN' ||
        request.headers.get('x-nanocode-relay-secret') !== await secret(this.env.PLAN_SECRET) ||
        (await request.json<{ model: string }>()).model !== 'gpt-6.2-astra') throw new Error('Incorrect private relay request')
    return Provider.response(null, 'codex', 'Owner reply')
  }
}

export class OrganizationObject extends HostedOrganization {
  #missWatch = false
  override team(command: Parameters<InstanceType<typeof HostedOrganization>['team']>[0]) {
    if (decisionCheck && command.request.kind === 'conversation_watch') {
      const step = command.request.step as { op: string; observation?: { provider_id?: string } }
      if (step.op === 'poll' && this.#missWatch) {
        this.#missWatch = false
        throw new Error('Simulated lost watch poll')
      }
      if (step.op === 'observe' && step.observation?.provider_id === 'private-reply-test-wake-d') {
        const result = super.team(command) as Host.TeamReply
        if ('ok' in result && !(result.ok as { duplicate: boolean }).duplicate) {
          this.#missWatch = true
          throw new Error('Simulated lost reply notification after commit')
        }
        return result
      }
    }
    return super.team(command)
  }
  privateWatches() {
    return this.ctx.storage.sql.exec("SELECT id,request FROM org_private_reply WHERE id LIKE 'wake-%' ORDER BY id").toArray()
  }
  privateInputs() {
    return this.ctx.storage.sql.exec("SELECT id,revision,request FROM org_action_input WHERE id LIKE 'wake-%' ORDER BY id").toArray()
  }
  installAccepted(accepted: any) {
    const scope = JSON.stringify(Host.owner(this.env))
    const sql = this.ctx.storage.sql
    const {record} = sql.exec<{record:string}>("SELECT record FROM org_actions WHERE scope=? AND id='brief-send'",scope).one()
    const draft = JSON.parse(record)
    if (draft.state.status !== 'pending_review') return false
    if (accepted.id !== draft.id || accepted.origin !== draft.origin || accepted.revision !== 4 || accepted.task !== draft.task ||
        JSON.stringify(accepted.message) !== JSON.stringify(draft.message) || accepted.state.status !== 'accepted' ||
        accepted.state.dispatch.review.reviewed_revision !== draft.revision) throw new Error('Wrong approved delivery')
    sql.exec("UPDATE org_actions SET revision='4', record=? WHERE scope=? AND id='brief-send' AND revision='1'", JSON.stringify(accepted),scope)
    return true
  }
  seedAccepted(copy?: { id: string; digest: string }) {
    const sql = this.ctx.storage.sql
    const scope = JSON.stringify(Host.owner(this.env))
    const id = copy?.id ?? 'wait-copy'
    const { record } = sql.exec<{ record: string }>("SELECT record FROM org_actions WHERE scope=? AND id=? AND revision='1'", scope, id).one()
    const draft = JSON.parse(record)
    if (draft.state.status !== 'pending_review') throw new Error('Wrong pending draft')
    let digest = copy?.digest
    if (!copy) {
      const task = sql.exec<{ record: string }>("SELECT record FROM org_tasks WHERE scope=? AND id='verify-copy'", scope).one()
      const wait = JSON.parse(task.record).state.wait
      if (wait.action !== draft.id || wait.action_revision !== draft.revision) throw new Error('Wrong task wait')
      digest = wait.payload_digest
    }
    const review = { actor: draft.scope.principal, reviewed_revision: draft.revision, payload_digest: digest, connection_revision: 'fixture', expires_at_ms: 100 }
    const dispatch = { attempt: 'one', started_at_ms: 3, review }
    const receipt = { attempt: dispatch.attempt, provider_id: copy ? 'accepted-' + copy.id : 'accepted', account: draft.message.account, payload_digest: review.payload_digest, accepted_at_ms: 4 }
    sql.exec("UPDATE org_actions SET revision='4', record=? WHERE scope=? AND id=? AND revision='1'",
      JSON.stringify({ ...draft, revision: 4, state: { status: 'accepted', dispatch, receipt } }), scope, id)
  }
}

export class SessionObject extends HostedSession {
  async issueDrift() {
    const { binding } = (await this.ctx.storage.get<Host.Setup>('hostSetup'))!
    const { session, context: { scope } } = binding
    const organization = Host.organization(this.env)
    const transport = Issues.connection(this.env, this.ctx.storage).github!
    let reads = 0
    const client = await Session.connect({ organization, scope, session, provider: this.env.MODEL_PROVIDER, model: this.env.MODEL,
      github: { source: transport.source, async read(...args) {
        const result = await transport.read(...args)
        if (!result.success) throw new Error('Expected a successful issue read before drift')
        reads++
        const account = 'local-imports'
        const { revision, catalog } = await organization.execute({ op: 'catalog_read', scope, account }) as { revision: number; catalog: unknown }
        await organization.execute({ op: 'catalog_replace', scope, account, expected: revision, catalog })
        return result
      } } })
    const call = (id: string) => client.options.tools!.call('github_issues_list', { limit: 1 }, new AbortController().signal,
      { session_id: id, call_id: 'source', turn_id: 'turn', model: this.env.MODEL, instruction_revision: null, origin: null, subagent: null })
    try { await call('other'); throw new Error('Foreign root accepted') }
    catch (error) { if (reads || !/session|authorized|scope/i.test(String(error))) throw error }
    try { await call(session) }
    catch (error) {
      if (reads === 1 && /catalog|review|session|authorized/i.test(String(error))) return { withheld: true, reads }
      throw error
    }
    throw new Error('Released data after catalog drift')
  }
  async pendingAck(seed: boolean) {
    const key = 'taskAck:fixture-previous-turn'
    if (seed) {
      const setup = await this.ctx.storage.get<{ binding: { session: string } }>('hostSetup')
      if (!setup) throw new Error('Fixture session missing')
      await this.ctx.storage.transaction(async tx => {
        await tx.put(key, { binding: setup.binding, request: 'fixture-previous-turn' })
        await tx.setAlarm(Date.now())
      })
    }
    return { pending: !!await this.ctx.storage.get(key), next: await this.ctx.storage.getAlarm() }
  }
}

export class MockPlans extends DurableObject<FixtureEnv> {
  async configure(fixture: PlanFixture) { await this.ctx.storage.put('fixture', fixture) }
  async status() {
    const fixture = await this.ctx.storage.get<PlanFixture>('fixture')
    if (fixture?.unavailable) throw new Error('Synthetic vault unavailable')
    // A slow vault holds a mention between its post and its reply opening.
    if (fixture?.delay_ms) await new Promise(resolve => setTimeout(resolve, fixture.delay_ms))
    return fixture ? fixture.status : { claude: { state: 'signed_out' } }
  }
  async signOut() {
    await this.configure({ status: { claude: { state: 'signed_out' } } })
    await this.ctx.storage.put('operations', (await this.operations()) + 1)
  }
  async signedIn(provider: string) { return ((await this.status()) as Record<string, { state?: string }>)[provider]?.state === 'authenticated' }
  // A configured synthetic Claude plan supplies a fixture credential; the fixture's fetch answers for Anthropic.
  async inject(provider: string) {
    if (provider !== 'claude' || !await this.signedIn(provider)) throw new Error('Synthetic plan is not signed in')
    return { headers: { authorization: 'Bearer PRIVATE_CLAUDE_PLAN' }, generation: 'fixture-1' }
  }
  async rejected() { throw new Error('Synthetic credential rejected') }
  async signIn() { throw new Error('No model sign-in is permitted in this fixture') }
  async complete() { throw new Error('No model sign-in is permitted in this fixture') }
  async operations() { return await this.ctx.storage.get<number>('operations') ?? 0 }
}

let release: (() => void) | undefined
const executing = new Map<string, () => void>()
let jwks = ''
let keyReads = 0
let blockedFetches = 0
let relayed = 0, taskRequests = 0, reviewRequests = 0, externalRequests = 0
let claudeRequests = 0
const openaiModels: string[] = []
// The space's provider fails once, after a tool call; later prompts may still quote the failed mention.
let toolFailed = false
// First passes over space messages: the model each used, in order.
const passes: string[] = []
const spaceModels: string[] = []
// The first pass acts only on a marked newest message. It never sees tools or anything private.
function firstPass(body: string, payload: { model?: string; tools?: unknown[] }, provider: 'claude' | 'codex') {
  if (payload.tools?.length || /PRIVATE_|CLAUDE_PRIVATE_SENTINEL/.test(body)) throw new Error('First pass scope')
  passes.push(payload.model ?? '')
  if (/NEWEST [^\\]*MALFORMED_PASS/.test(body)) return Provider.response(null, provider, 'no verdict')
  const act = /NEWEST [^\\]*PROACTIVE_REPLY/.test(body) ? 'reply' : /NEWEST [^\\]*PROACTIVE_REMEMBER/.test(body) ? 'remember' : 'quiet'
  return Provider.response(null, provider, JSON.stringify({ act }))
}
const passMarker = 'Decide whether the agent in this shared space should act'
// The reply can cite only the current post. The fixture deliberately emits text on background turns.
function toolResultIn(body: string) {
  const latest = JSON.parse(body).messages.at(-1)
  return Array.isArray(latest?.content) && latest.content.some((part: { type: string }) => part.type === 'tool_result')
}
function maintainLaunch(payload: { input: { type?: string; role?: string; output?: string }[]; tools?: { name: string }[] }, latest: string) {
  const tools = (payload.tools ?? []).map(tool => tool.name)
  if (tools.some(name => !['memory_search', 'memory_read', 'org_learning_propose'].includes(name))) throw new Error('Unexpected memory tool ' + tools)
  const results = payload.input.slice(payload.input.findLastIndex(item => item.role === 'user')).filter(i => i.type === 'function_call_output')
  const forget = latest.includes('Launch cancelled.')
  const excerpt = forget ? 'Launch cancelled.' : latest.includes('Launch now Tuesday.') ? 'Launch now Tuesday.' : 'Launch moves to Monday.'
  if (!results.length) return Provider.response({ name: 'memory_search', input: { query: 'Launch' } }, 'codex')
  const { space, entries } = JSON.parse(results[0]!.output!)
  if (space.visibility !== 'space') throw new Error('Silent recall searched the wrong audience')
  const found = entries.find((note: { title: string }) => note.title === 'Launch')
  const launch = found && { space, id: found.id, revision: found.revision }
  if (launch && results.length === 1) return Provider.response({ name: 'memory_read', input: { space, id: launch.id } }, 'codex')
  if (results.length === (launch ? 2 : 1)) {
    if (launch && JSON.parse(results[1]!.output!).revision !== launch.revision) throw new Error('Stale launch note')
    const input = forget ? { excerpt, target: launch, forget } :
      { excerpt, target: launch, title: 'Launch', summary: excerpt, document: excerpt, uncertainty: 'Decision in chat.' }
    return Provider.response({ name: 'org_learning_propose', input }, 'codex')
  }
  const result = JSON.parse(results.at(-1)!.output!)
  if (result.status !== (forget ? 'forgotten' : 'saved')) throw new Error('Memory not maintained: ' + JSON.stringify(result))
  if (launch && result.receipt.id !== launch.id) throw new Error('Updated a different launch note')
  return Provider.response(null, 'codex', 'This text must never reach the space.')
}
function remember(payload: { input: { type?: string; role?: string; output?: string }[] }, excerpt: string, answer?: string) {
  const turn = payload.input.slice(payload.input.findLastIndex(item => item.role === 'user'))
  const output = turn.find(item => item.type === 'function_call_output')?.output
  if (!output) return Provider.response({ name: 'org_learning_propose', input: { excerpt, title: 'Remembered', summary: excerpt, document: excerpt, uncertainty: 'Stated once in chat.' } }, 'codex')
  if (JSON.parse(output).status !== 'saved') throw new Error('Memory not saved: ' + output)
  return Provider.response(null, 'codex', answer)
}
let reviewReads = 0
// The image blocks of one Claude message, as the provider receives them.
const imagesOf = (message: { content?: unknown } | undefined) =>
  (Array.isArray(message?.content) ? message.content : []).filter((part: { type: string }) => part.type === 'image').map((part: { source: unknown }) => part.source as { type: string; media_type?: string; data?: string })
globalThis.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
  const url = input instanceof Request ? input.url : String(input)
  if (input instanceof Request && url.startsWith('https://reader.invalid/')) {
    if (input.redirect !== 'manual' || input.method !== 'POST' || input.headers.get('authorization') !== 'Bearer PRIVATE_READER')
      throw new Error('Incorrect reader request')
    const { scope, account, after, snapshot, limit } = await input.json<{
      scope: { organization: string; principal: string }
      account: { id: string; self_identity: string }
      after: string | null; snapshot: string | null; limit: number
    }>()
    if (scope.organization === 'org' && scope.principal === 'editor' && url.endsWith('/catalog'))
      return new Response('PRIVATE_ACCOUNT_DIAGNOSTIC', { status: 403 })
    if (scope.organization !== 'org' || scope.principal !== 'owner') throw new Error('Reader scope')
    if (url.endsWith('/catalog')) return Response.json({ scope, accounts: ['two', 'one'].map(id => ({
      id, service: 'mail', label: 'Inbox ' + id, self_identity: 'me-' + id, configuration: 'r1', health: { status: 'available' },
    })) })
    if (!url.endsWith('/page') || after !== null || snapshot !== null || account.self_identity !== 'me-' + account.id)
      throw new Error('Unbound read')
    if (limit === 6 && account.id === 'two') return new Response('Unavailable', { status: 503 })
    if (limit === 13) {
      if (account.id !== 'one') throw new Error('Unexpected task source')
      return Response.json({ scope, account, after, snapshot: 'forecast', total: 1, next: null,
        items: [{ id: 'forecast', reference: 'record:forecast', revision: 'r7', at_ms: 2300,
          summary: 'FORECAST_REVIEW Check the revised shipping forecast before the next planning cycle.',
          event: { kind: 'work', status: 'open' } }] })
    }
    if (limit === 12) {
      if (account.id !== 'one') throw new Error('Briefing account')
      return Response.json({ scope, account, after, snapshot: 'bulletin', total: 1, next: null,
        items: [{ id: 'bulletin', reference: 'reference:material', revision: 'v2', at_ms: 2000,
          summary: 'MATERIAL_CHANGE The schedule now includes an evening session. No response necessary.',
          event: { kind: 'message', thread: 'event', author: 'broadcast' } }] })
    }
    if (limit === 14) {
      if (account.id !== 'one') throw new Error('Expected the selected sample account')
      const summaries = ['SAMPLE_TOPICS Asked the organizer for an agenda ahead of Monday.',
        'SAMPLE_TOPICS Requested the agenda for a budget session.', 'SAMPLE_TOPICS Sent a recap to the planning group.',
        'SAMPLE_TOPICS Shared the written follow-up after a site visit.']
      return Response.json({ scope, account, after, snapshot: 'topics', total: summaries.length, next: null,
        items: summaries.map((summary, i) => ({ id: 'topic-' + i, reference: 'item:' + i, revision: 'r2', at_ms: 2400 + i, summary,
          event: { kind: 'message', thread: 'topic-' + i, author: 'me-one' } })) })
    }
    if (limit === 11) {
      if (account.id !== 'one') throw new Error('Sample account')
      return Response.json({ scope, account, after, snapshot: 'sample', total: 17, next: 'unread',
        items: ['north', 'south'].map((thread, i) => ({
          id: 'sample-' + i, reference: 'mail:' + thread, revision: 'v1', at_ms: 2200 + i,
          summary: 'SAMPLE_REVIEW ' + thread + ' asked the coordinator for cutoffs before confirming.',
          event: { kind: 'message', thread, author: 'me-one' },
        })) })
    }
    if (limit === 9 || limit === 10) {
      const item = account.id === 'one' ? {
        id: 'confirm', reference: 'conversation:time', revision: 'r1', at_ms: 2000,
        summary: 'CONFIRM_SOURCE Is the workshop starting at ten?', event: { kind: 'message', thread: 'start', author: 'peer' },
      } : {
        id: 'record', reference: 'schedule:workshop', revision: limit === 9 ? 'r1' : 'r2', at_ms: 2100,
        summary: limit === 9 ? 'CHECKED_START Workshop starts at eleven' : 'Workshop postponed',
        event: { kind: 'observation', subject: { account: 'one', thread: 'start', id: 'confirm' } },
      }
      return Response.json({ scope, account, after, snapshot: 'v1', next: null, total: 1, items: [item] })
    }
    if (limit === 8) return Response.json({ scope, account, after, snapshot: 'empty', next: null, total: 0, items: [] })
    if (limit === 7) return Response.json({ scope, account, after, snapshot: 'v1', next: null, total: 1, items: [{
      id: 'pair', reference: 'conversation:' + account.id, revision: 'r1', at_ms: 2000,
      summary: 'PAIR_REVIEW ' + account.id, event: { kind: 'message', thread: 'beta', author: 'peer' },
    }] })
    const changed = limit === 4 && account.id === 'two' && ++reviewReads > 1
    const request = limit === 5 ? 'Independent preparation' : 'FEED_REQUEST Can we confirm the date?'
    const messageId = 'msg' + limit
    return Response.json({ scope, account, after, snapshot: 'v1', next: null, total: 1, items: account.id === 'one' ? [{
      id: messageId, reference: 'inbox:' + messageId, revision: 'r1', at_ms: 1000,
      summary: limit === 3 ? request + '\nOn March 2, 2026, Peer wrote:\nPRIVATE_QUOTED_HISTORY' : request,
      ...(limit === 3 ? { participants: { to: ['me-one', 'Reviewer'], cc: ['REVIEWER', 'PRIVATE_AUDIENCE'], reply_to: ['Records'], aliases: ['alias'], fold_ascii: true } } : {}),
      event: { kind: 'message', thread: 'alpha', author: 'peer' },
    }] : [{ id: messageId, reference: 'job:' + messageId, revision: changed ? 'r2' : 'r1', at_ms: 1500, summary: 'CLOSED_OTHER_REQUEST', event: { kind: 'work', status: 'resolved' } }] })
  }
  // OpenAI by API key, beside the Claude plan: the key arrives only here, and replies go to whoever is asking.
  if (url === 'https://api.openai.com/v1/models' || url === 'https://api.openai.com/v1/responses') {
    const authorized = new Headers(init?.headers).get('authorization') === 'Bearer sk-fixture-openai-key-0123456789'
    if (url.endsWith('/models')) return Response.json({ data: [{ id: 'gpt-6.2-astra' }, { id: 'gpt-5.4-mini' }, { id: 'gpt-5-realtime' }] }, { status: authorized ? 200 : 401 })
    if (!authorized || init?.redirect !== 'manual') throw new Error('Incorrect OpenAI API request')
    const body = new TextDecoder().decode(init?.body as ArrayBuffer)
    const payload = JSON.parse(body)
    openaiModels.push(payload.model)
    if (body.includes(passMarker)) return firstPass(body, payload, 'codex')
    return Provider.response(null, 'codex', body.includes('@agent') ? 'OpenAI space answer' : 'OpenAI answer')
  }
  if (url === 'https://api.anthropic.com/v1/messages?beta=true') {
    if (new Headers(init?.headers).get('authorization') !== 'Bearer PRIVATE_CLAUDE_PLAN') throw new Error('Incorrect Claude plan request')
    const body = new TextDecoder().decode(init?.body as Uint8Array)
    claudeRequests++
    // Claude refuses an empty text block, so an image-only message must send none.
    if (JSON.parse(body).messages?.some((m: { content?: unknown }) => Array.isArray(m.content) && m.content.some((p: { type: string; text?: string }) => p.type === 'text' && p.text === '')))
      throw new Error('Empty text block')
    if (body.includes(passMarker)) return firstPass(body, JSON.parse(body), 'claude')
    if (body.includes('TEXT_PHOTO_SUMMARY') && body.includes('AFTER_PHOTOS')) return Provider.response(null, 'claude', 'Continued after photos')
    if (body.includes('PHOTO_BATCH_')) {
      const batch = body.includes('PHOTO_BATCH_B') ? 'B' : 'A'
      const images: ReturnType<typeof imagesOf> = JSON.parse(body).messages.flatMap(imagesOf)
      if (images.length !== 4 || images.some(image => !image.data?.endsWith(batch.repeat(260_000))) ||
          (batch === 'B' && !body.includes('Earlier conversation omitted')) || new TextEncoder().encode(body).length > 2_000_000)
        throw new Error('Expected only the current four full images within the request limit')
      if (JSON.parse(body).compaction?.type === 'summarize') return new Response('Summary unavailable', { status: 413 })
      if (body.includes('Respond with TEXT ONLY')) return Provider.response(null, 'claude', 'TEXT_PHOTO_SUMMARY')
      return Provider.response(null, 'claude', 'Saw four ' + batch, undefined, batch === 'B' ? 250_000 : 8)
    }
    if (body.includes('PROACTIVE_REMEMBER Reviews move to Friday.')) {
      const tools = JSON.parse(body).tools.map((tool: { name: string }) => tool.name).sort()
      if (tools.join(',') !== 'memory_read,memory_search,org_learning_propose') throw new Error('Unexpected memory tools ' + tools)
      if (toolResultIn(body)) return Provider.response(null, 'claude', 'This text must stay hidden.')
      const excerpt = 'Reviews move to Friday.'
      return Provider.response({ name: 'org_learning_propose', input: { excerpt, title: 'Reviews', summary: excerpt, document: excerpt, uncertainty: 'Team decision.' } }, 'claude')
    }
    if (body.includes('SPACE_NEW_IMAGE')) return new Response('Oversized', { status: 413 })
    if (body.includes('SPACE_SUMMARY')) return Provider.response(null, 'claude', 'Continued from summary')
    if (body.includes('SPACE_SIZE_TEST')) {
      if (JSON.parse(body).messages.flatMap(imagesOf).length) return new Response('Oversized', { status: 413 })
      if (!body.includes('[image]')) throw new Error('Expected placeholders for earlier images')
      return Provider.response(null, 'claude', 'SPACE_SUMMARY')
    }
    if (body.includes('followup_due') && body.includes('Supplier reminder')) {
      if (toolResultIn(body)) return Provider.response(null, 'claude', 'Done.')
      return Provider.response({ name: 'current_task_outcome', input: { revision: 2, summary: 'Supplier check ran once.' } }, 'claude')
    }
    if (body.includes('CHANGE_REMINDER') && !body.includes('<task_start>')) {
      const parts = JSON.parse(body).messages.flatMap((m: any) => Array.isArray(m.content) ? m.content : [])
      const instruction = parts.findLast((x: any) => x.type === 'text' && x.text.includes('CHANGE_REMINDER')).text
      const [, op, id, revision, deadline] = instruction.match(/CHANGE_REMINDER (move|cancel) (task-[a-z0-9]+) (\d+) (\d+)/)
      if (parts.slice(parts.findLastIndex((x: any) => x.text === instruction)).some((p: any) => p.type === 'tool_result'))
        return Provider.response(null, 'claude', 'Checked.')
      return Provider.response({ name: 'change_reminder', input: { op, id, revision: Number(revision),
        ...(op === 'move' ? { run_at_ms: Number(deadline) } : {}) } }, 'claude')
    }
    if (body.includes('REMINDER_WAKE')) {
      if (toolResultIn(body)) {
        if (!body.includes('waiting_for_followup')) throw new Error('Reminder has no durable wake')
        return Provider.response(null, 'claude', 'Scheduled.')
      }
      return Provider.response({ name: 'create_task', input: { request_id: 'supplier', start: false, run_at_ms: Date.now() + (body.includes('editable reminder') ? 60_000 : 4000),
        details: { title: 'Supplier reminder', rationale: 'Requested by member', description: 'Supplier reminder for the launch.' } } }, 'claude')
    }
    if (body.includes('<task_start>')) {
      const title = body.match(/(?:Space|Private) (?:launch checklist|budget review)/)?.[0]
      if (!title) throw new Error('Unexpected task dispatch')
      if (title.startsWith('Space') ? !/started_by\\*"\s*:\s*\\*"member/.test(body) : !/started_by\\*"\s*:\s*\\*"owner/.test(body))
        throw new Error('Task lost its starter')
      if (toolResultIn(body)) return Provider.response(null, 'claude', 'Done.')
      if (executing.has(title)) throw new Error('Duplicate task dispatch')
      await new Promise<void>(resolve => executing.set(title, resolve))
      executing.delete(title)
      return Provider.response({ name: 'current_task_outcome', input: { revision: 2, summary: title + ' ready.' } }, 'claude')
    }
    if (body.includes('TASK_BATCH')) {
      const scope = body.includes('You are the agent in the shared space') ? 'Space' : 'Private'
      const created = JSON.parse(body).messages.flatMap((m: { content: unknown }) => Array.isArray(m.content) ? m.content : [])
        .filter((part: { name?: string }) => part.name === 'create_task').length
      const work = ['launch checklist', 'budget review', 'venue search', 'launch checklist']
      const job = work[created]
      if (job) {
        const title = scope + ' ' + job
        return Provider.response({ name: 'create_task', input: { request_id: job.replace(' ', '-'), start: job !== 'venue search',
          details: { title, rationale: 'Requested in this chat.', description: title } } }, 'claude')
      }
      await new Promise<void>(resolve => { release = resolve })
      release = undefined
      return Provider.response(null, 'claude', 'Two started, one saved.')
    }
    // The space request carries only the space's conversation, never the member's private chat.
    if (body.includes('You are the agent in the shared space')) {
      if (!toolResultIn(body)) spaceModels.push(JSON.parse(body).model)
      if (/CLAUDE_PRIVATE_SENTINEL|PRIVATE_/.test(body)) throw new Error('Space agent received private context')
      // The agent asks the member who mentioned it, then answers with their choice. Only the newest mention asks:
      // a fresh session's prompt carries the earlier ones too.
      const prompt = JSON.stringify(JSON.parse(body).messages.filter((m: { content: unknown }) => JSON.stringify(m.content).includes('You are the agent in the shared space')).at(-1))
      if (/SPACE_QUESTION_TEST(\\n)+Answer/.test(prompt)) {
        if (!body.includes('request_member_input')) throw new Error('Space agent lacks the question tool')
        const last = JSON.parse(body).messages.at(-1)?.content
        const result = (Array.isArray(last) ? last : []).find((part: { type: string }) => part.type === 'tool_result') as { content: string | { text: string }[] } | undefined
        if (!result) return Provider.response({ name: 'request_member_input', input: { question: 'Which venue?', choices: ['north', 'south'] } }, 'claude')
        const receipt = JSON.parse(typeof result.content === 'string' ? result.content : result.content.map(part => part.text).join(''))
        return Provider.response(null, 'claude', receipt.state.status === 'cancelled' ? 'SPACE_CANCELLED' : `SPACE_USED_${receipt.state.answer}`)
      }
      // Like a live Claude turn, the agent looks something up before it answers.
      const latest = JSON.parse(body).messages.at(-1)
      // The PNG on the mention that asks what is next arrives with it as an image block, and its prompt line notes it. The
      // next mention receives the JPEG posted alone before it, noted the same way, with the PNG only in the history. A new
      // session starts without either.
      const pictures: ReturnType<typeof imagesOf> = JSON.parse(body).messages.flatMap(imagesOf)
      const types = body.includes('@agent review remaining') ? [...Array(4).fill('image/png'), 'image/jpeg']
        : body.includes('@agent review newest') ? Array(4).fill('image/png')
        : /and the budget\?(\\n)+Answer/.test(body) ? ['image/png', 'image/jpeg'] : /what is next\? \[attached an image\](\\n)+Answer/.test(body) ? ['image/png'] : []
      if (pictures.some(p => p.type !== 'base64') || pictures.map(p => p.media_type).join() !== types.join() || (types.length > 0 && !body.includes('[attached an image]')))
        throw new Error('Space images missing or delivered again')
      const toolResult = Array.isArray(latest?.content) && latest.content.some((part: { type: string }) => part.type === 'tool_result')
      if (!toolResult) return Provider.response({ name: 'memory_search', input: { query: 'launch' } }, 'claude')
      // A provider failure after the tool call leaves the native turn open, as a live outage does.
      const asked = JSON.stringify(JSON.parse(body).messages.filter((m: { content: unknown }) => JSON.stringify(m.content).includes('You are the agent in the shared space')).at(-1))
      if (asked.includes('SPACE_TOOL_FAIL') && !toolFailed) { toolFailed = true; throw new Error('Synthetic provider failure after a tool call') }
      return Provider.response(null, 'claude', 'Space answer')
    }
    if (body.includes('CHECK_NEW_SESSION_CLEAN')) {
      if (!body.includes('New private session after an oversized request') || !body.includes('CHECK_OVERSIZED_REQUEST') || body.includes('CLAUDE_PRIVATE_SENTINEL'))
        throw new Error('Unexpected clean handoff')
      return Provider.response(null, 'claude', 'Fresh request')
    }
    if (body.includes('CHECK_OVERSIZED_REQUEST')) return new Response('Oversized', { status: 413 })
    const only = JSON.parse(body).messages.flatMap(imagesOf) as ReturnType<typeof imagesOf>
    if (body.includes('Check the image list') && only.length === 4) return Provider.response(null, 'claude', 'Four images')
    if (!body.includes('CLAUDE_PRIVATE_SENTINEL') && only.length === 1 && only[0]!.media_type === 'image/jpeg') return Provider.response(null, 'claude', 'Image-only answer')
    if (!body.includes('CLAUDE_PRIVATE_SENTINEL')) throw new Error('Unexpected Claude request')
    const pictures: ReturnType<typeof imagesOf> = JSON.parse(body).messages.flatMap(imagesOf)
    if (pictures.length !== 2 || pictures.some(p => p.type !== 'base64' || !p.data) || pictures[1]!.media_type !== 'image/jpeg') throw new Error('Private images missing')
    return Provider.response(null, 'claude', 'Private answer')
  }
  if (input instanceof Request && url === 'https://api.github.com/graphql') return GitHub.request(input)
  if (url === 'https://fixture-access.invalid/cdn-cgi/access/certs') {
    keyReads++
    return Response.json(JSON.parse(jwks))
  }
  if (url === 'https://auth.openai.com/api/accounts/deviceauth/usercode')
    return Response.json({ device_auth_id: 'PRIVATE_DEVICE', user_code: 'fixture-code', interval: 1 })
  if (url === 'https://auth.openai.com/api/accounts/deviceauth/token')
    return Response.json({ authorization_code: 'PRIVATE_CODE', code_verifier: 'PRIVATE_VERIFIER' })
  if (url === 'https://auth.openai.com/oauth/token') {
    const claims = btoa(JSON.stringify({ 'https://api.openai.com/auth': { chatgpt_account_id: 'PRIVATE_ACCOUNT' } }))
    return Response.json({ access_token: 'PRIVATE_TOKEN', refresh_token: 'PRIVATE_REFRESH', id_token: 'fixture.' + claims + '.fixture' })
  }
  if (input instanceof Request && url === 'https://relay.invalid/backend-api/codex/responses') {
    if (input.method !== 'POST' || input.redirect !== 'manual' ||
        input.headers.get('authorization') !== 'Bearer PRIVATE_TOKEN' ||
        input.headers.get('chatgpt-account-id') !== 'PRIVATE_ACCOUNT' ||
        input.headers.get('x-nanocode-relay-secret') !== 'synthetic-relay-secret-for-testing')
      throw new Error('Incorrect relay request')
    const body = await input.text()
    if (body.includes('A proposal awaits human review')) throw new Error('Obsolete memory policy')
    const payload = JSON.parse(body)
    if (handoffCheck) {
      const response = await handoffStep(body, payload.input, async () => {
        await new Promise<void>(resolve => { release = resolve })
        release = undefined
      })
      if (response) return response
    }
    if (body.includes(passMarker)) return firstPass(body, payload, 'codex')
    if (decisionCheck && /MEMBER_QUESTION_TEST|RECOVER_QUESTION_TEST/.test(body) && body.includes('request_member_input')) {
      const current = payload.input.slice(payload.input.findLastIndex((item: any) => item.role === 'user'))
      const output = current.find((item: any) => item.type === 'function_call_output')?.output
      if (!output) {
        const id = body.match(/RECOVER_QUESTION_TEST ([a-f0-9]{64})/)?.[1]
        return Provider.response(id ? { name: 'member_input_read', input: { id } }
          : { name: 'request_member_input', input: { question: 'Which depot?', choices: ['north', 'south'] } }, 'codex')
      }
      const receipt = JSON.parse(output)
      if (receipt.state.status === 'cancelled') return Provider.response(null, 'codex', 'CANCELLED_INPUT')
      if (receipt.ticket.request !== 'lookup' || receipt.state.answer !== 'north') throw new Error('Private input did not reach the correct tool')
      return Provider.response(null, 'codex', 'USED_NORTH')
    }
    if (decisionCheck && /BRANCH_(POINT|LATER|CHILD|AGAIN)/.test(body)) {
      if (/BRANCH_(CHILD|AGAIN)/.test(body)) {
        const roles = (word: string) => payload.input.filter((m: any) => JSON.stringify(m.content ?? null).includes(word)).map((m: any) => m.role).join()
        const ok = roles('BRANCH_POINT') === 'user' && roles('BRANCH_ANSWER') === 'assistant' && !body.includes('BRANCH_LATER')
        return Provider.response(null, 'codex', ok ? 'EXACT_CUT' : 'missing prefix ' + roles('BRANCH_POINT') + '/' + roles('BRANCH_ANSWER'))
      }
      return Provider.response(null, 'codex', body.includes('BRANCH_LATER') ? 'BRANCH_LATER_ANSWER' : 'BRANCH_ANSWER')
    }
    if (decisionCheck && body.includes('SCHEDULED_REPORT')) {
      if (payload.tools?.length || !body.includes('Compare the approved reporting periods.') || body.includes('OLD_CLIENT'))
        throw new Error('Standing assignment scope')
      return Provider.response(null, 'codex', 'Scheduled brief ready')
    }
    if (decisionCheck && body.includes('PROCEDURE_SOURCE')) {
      const corrected = body.includes('previous completed quarter')
      if (body.includes('Generalize a completed private conversation')) {
        if (payload.tools?.length || !corrected || !body.includes('period-corrected') || !body.includes('period-original')) throw new Error('Missing source selection')
        return Provider.response(null, 'codex', JSON.stringify({
          copy: { id: 'closed-period', title: 'Closed period', description: 'Report closed totals', required: [],
            inputs: { account: 'Source', period: 'Quarter' }, steps: ['Only inspect fully closed periods.'],
            output: 'Account, quarter, total', checks: ['Check the period has closed.'] },
          evidence: ['period-original', 'period-corrected'], questions: ['Which accounts?', 'Which output?'],
        }))
      }
      return Provider.response(null, 'codex', corrected ? 'OLD_CLIENT closed total 75.' : 'Open total 59.')
    }
    if (decisionCheck && body.includes('REHEARSAL_FACTS')) {
      if (payload.tools?.length || body.includes('OLD_CLIENT') || !body.includes('fully closed periods')) throw new Error('Rehearsal scope')
      return Provider.response(null, 'codex', 'Beta Q3 total 90')
    }
    if (decisionCheck && body.includes('Review repeated uses of one approved procedure')) {
      if (payload.tools?.length || !['example-1', 'example-2', 'fully closed periods', 'Show the unit', 'State the currency'].every(v => body.includes(v))
          || body.includes('OLD_CLIENT') || body.includes('REHEARSAL_FACTS')) throw new Error('Example selection')
      if (body.includes('once only')) return Provider.response(null, 'codex', JSON.stringify({ decision: 'keep', why: 'Temporary request.' }))
      return Provider.response(null, 'codex', JSON.stringify({
        decision: 'revise', why: 'Repeated unit ambiguity.', inputs: { account: 'Source', period: 'Quarter' },
        steps: ['Verify the period has closed and name the currency.'], output: 'Account, period, total and currency',
        checks: ['Compare amounts in the same unit.'], evidence: ['example-1', 'example-2'], questions: ['Which accounts?', 'Which units?'],
      }))
    }
    if (decisionCheck && body.includes('NEW_FACTS')) {
      if (payload.tools?.length || !body.includes('name the currency') || body.includes('State the currency')) throw new Error('Unexpected evidence in rehearsal')
      return Provider.response(null, 'codex', body.includes('EUR') ? 'Delta Q1 55 EUR' : 'Echo Q4 22 GBP')
    }
    if (decisionCheck && body.includes('REVISED_REUSE')) {
      if (body.includes('fully closed periods') || body.includes('Show the unit') || !body.includes('name the currency')) throw new Error('Superseded method')
      return Provider.response(null, 'codex', 'New method in use')
    }
    if (decisionCheck && body.includes('REUSE_METHOD')) {
      if (body.includes('OLD_CLIENT') || !body.includes('fully closed periods')) throw new Error('Bad invocation')
      return Provider.response(null, 'codex', 'Reviewed method in use')
    }
    if (body.includes('FORECAST_REVIEW')) {
      const input = JSON.stringify(payload.input).replaceAll(String.fromCharCode(92), '')
      if (payload.store !== false || payload.tools?.length || !input.includes('"task_limit":2') ||
          /PRIVATE_|REVIEW_MY_CHOICE|SAMPLE_REVIEW|CONFIRM_SOURCE|CHECKED_START/.test(body))
        throw new Error('Unexpected task sweep context')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'review', items: [
        { kind: 'task', ref: 1, change: { op: 'suggest', labels: ['ops'], checks: [],
          details: { title: 'Review the shipping forecast', rationale: 'Check the planning window',
            description: 'Compare the current projection to the prior period and report any missing evidence.' } } },
      ], briefing: [{ section: 'hot', refs: [1], text: 'Review forecast.' }] }))
    }
    if (body.includes('MATERIAL_CHANGE')) {
      if (payload.store !== false || payload.tools?.length || !body.includes('heads_up') ||
          /PRIVATE_|SAMPLE_REVIEW|CONFIRM_SOURCE|organization-visible title/.test(body)) throw new Error('Briefing scope')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'review', items: [{ kind: 'finding', ref: 1 }],
        briefing: [{ section: 'heads_up', refs: [1], text: 'An evening slot has been added.' }] }))
    }
    if (body.includes('SAMPLE_TOPICS')) {
      if (payload.store !== false || payload.tools?.length || !body.includes('observations') ||
          /SAMPLE_REVIEW|PRIVATE_|CONFIRM_SOURCE|memory_read/.test(body)) throw new Error('Topic sample scope')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'propose', observations: [
        { sources: ['1', '2'], uncertainty: 'Two meetings only.', title: 'Requesting agendas',
          summary: 'Agendas help prepare.', document: 'Ask whether there is a written plan before a meeting.' },
        { sources: ['3', '4'], uncertainty: 'Only two examples.', title: 'Written follow-up',
          summary: 'Recaps help teammates.', document: 'Consider preparing a short recap after an event.' },
      ], workflows: [] }))
    }
    if (body.includes('SAMPLE_REVIEW')) {
      if (payload.store !== false || payload.tools?.length || !body.includes('SAMPLE_REVIEW north') ||
          !body.includes('SAMPLE_REVIEW south') || /PRIVATE_|REVIEW_MY_CHOICE|EARLY_CONTROL_|CONFIRM_SOURCE|actions_prepare|memory_read/.test(body))
        throw new Error('Sample scope')
      return Provider.response(null, 'codex', JSON.stringify({
        decision: 'propose', sources: ['1', '2'], uncertainty: 'Two conversations in one sample only.',
        observation: { title: 'Confirming cutoffs', summary: 'Deadlines need coordination',
          document: 'Ask the coordinator about deadlines before confirming the booking.' }, guide: null,
      }))
    }
    if (body.includes('Look for one useful recurring responsibility')) {
      if (payload.store !== false || payload.tools?.length || !body.includes('EARLY_CONTROL_A') || !body.includes('EARLY_CONTROL_B') ||
          /BODY_LEAK|PRIVATE_|history_query|memory_read|actions_prepare|SOURCE_ONLY_SENTINEL|CHECKED_ORGANIZATION_NOTE|Check dependencies before drafting/.test(body))
        throw new Error('Assignment review scope')
      return Provider.response(null, 'codex', JSON.stringify({
        decision: 'propose', sources: ['I_one', 'I_two'], uncertainty: 'Only a sample',
        observation: { title: 'Release coordination', summary: 'A recurring review', document: 'Check dependencies before drafting.' },
        guide: { title: 'Prepare a release brief', description: 'When a milestone approaches',
          instructions: 'Refresh the issues and verify blockers. Return a private draft for review.' },
      }))
    }
    if (body.includes('REVIEW_MY_CHOICE') && body.includes('Triage this private work queue')) {
      const input = JSON.stringify(payload.input).replaceAll(String.fromCharCode(92), '')
      const session = input.match(/"session_changes":\["([a-f0-9-]+)"\]/)?.[1]
      if (!session || !input.includes('"changes":[]') || !input.includes('"human"') ||
          payload.store !== false || payload.tools?.length || /STAGING_REVIEW_DONE|PRIVATE_|SOURCE_ONLY_SENTINEL/.test(body))
        throw new Error('Review scope')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'review', items: [],
        sessions: [{ session, kind: 'attention', reason: 'decision' }] }))
    }
    if (body.includes('CONFIRM_SOURCE') && body.includes('Triage this private work queue')) {
      if (!body.includes('CHECKED_START') || !body.includes('observations') || !body.includes('schedule:workshop') ||
          payload.store !== false || payload.tools?.length || /PRIVATE_|REVIEW_MY_CHOICE/.test(body))
        throw new Error('Invalid record scope')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'review', items: [
        { kind: 'draft', ref: 1, intent: 'answer', body: 'The workshop starts at eleven.', basis: { kind: 'record', index: 1 } },
      ] }))
    }
    if (body.includes('PAIR_REVIEW')) {
      if (!body.includes('PAIR_REVIEW one') || !body.includes('PAIR_REVIEW two') || payload.store !== false ||
        payload.tools?.length || /PRIVATE_|My reply|Which date works/.test(body)) throw new Error('Invalid joint review context')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'review', items: [
        { kind: 'draft', ref: 2, intent: 'answer', body: 'Earlier priority' },
        { kind: 'draft', ref: 1, intent: 'answer', body: 'Next priority' },
      ] }))
    }
    if (body.includes('FEED_REQUEST') || body.includes('Independent preparation')) {
      if (!body.includes('CLOSED_OTHER_REQUEST') || /private_audience/i.test(body) || payload.store !== false || payload.tools?.length ||
        /PRIVATE_|STAGING_REVIEW_DONE|SOURCE_ONLY_SENTINEL|CHECKED_ORGANIZATION_NOTE/.test(body)) throw new Error('Outside reader grant')
      const source_id = JSON.stringify(payload.input).replaceAll(String.fromCharCode(92), '').match(/"changes":\[\{"id":"([a-f0-9]{64})"/)?.[1]
      if (!source_id) throw new Error('Missing verified reply key')
      if (body.includes('Independent preparation')) return Provider.response(null, 'codex', JSON.stringify({
        decision: 'propose', source_id, details: { title: 'Prepare a date comparison', rationale: 'Avoid overlap', description: 'Verify both windows' },
      }))
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'draft', source_id, intent: 'answer', body: 'Which date works?' }))
    }
    if (body.includes('Triage this private work queue')) {
      if (body.includes('I_confirmed') || body.includes('I_changing')) {
        if (!body.includes('STAGING_REVIEW_DONE') || !body.includes('recent_sessions') || !body.includes('historical context') ||
            payload.tools?.length || /SOURCE_ONLY_SENTINEL|Inspect authorized context|PRIVATE_|STALE_BODY_WITHHOLD|Check a different member/.test(body))
          throw new Error('Attention digest missing or out of scope')
        if (body.includes('I_confirmed')) return Provider.response(null, 'codex', JSON.stringify({ decision: 'quiet' }))
        await new Promise<void>(resolve => { release = resolve })
        release = undefined
        return Provider.response(null, 'codex', JSON.stringify({ decision: 'propose', source_id: 'I_changing',
          details: { title: 'Stale proposal', rationale: 'Old evidence', description: 'Should be withheld' } }))
      }
      if (body.includes('STAGING_REVIEW_DONE') || body.includes('recent_sessions')) throw new Error('Unexpected digest without a grant')
      if (body.includes('I_interrupted')) {
        await new Promise<void>(resolve => { release = resolve })
        throw new Error('Interrupted attention was replayed')
      }
      if (payload.store !== false || payload.model !== 'gpt-6.2-astra' || !body.includes('I_plan') || !body.includes('Release timing') ||
          payload.tools?.length || /I_closed|history_query|memory_read|actions_prepare|SOURCE_ONLY_SENTINEL|PRIVATE_|Check timeline/.test(body))
        throw new Error('Attention scope or tools')
      return Provider.response(null, 'codex', JSON.stringify({ decision: 'propose', source_id: 'I_plan',
        details: { title: 'Verify issue schedule', description: 'Confirm current timing with a fresh read.', rationale: 'Launch dependency.' } }))
    }
    if (payload.store !== false || payload.model !== 'gpt-6.2-astra' || payload.max_output_tokens !== 8192 ||
        !body.includes('memory') || body.includes('PRIVATE_')) throw new Error('Incorrect native model request')
    const history = body.includes('history_query')
    if (body.includes('You are the agent in the shared space')) {
      // Earlier turns stay in the request, so only the latest message steers the fixture.
      const latest = JSON.stringify(payload.input.filter((item: { role?: string }) => item.role === 'user').at(-1))
      if (/Inspect authorized context|Continue with the reviewed note|github_issues_list|PRIVATE_/.test(body)) throw new Error('Space agent received private context')
      if (!/s last message (for everyone in the space|is for you|may change)/.test(latest) ||
          (latest.includes('what should we check first') && !(latest.includes('owner: Context line from member') && latest.includes('Answer Ody Lam (@member)')))) throw new Error('Space prompt lost the conversation')
      if (latest.includes('SPACE_FAIL')) throw new Error('Synthetic provider failure')
      if (latest.includes('SPACE_HOLD')) { await new Promise<void>(resolve => { release = resolve }); release = undefined }
      if (latest.includes('SPACE_REMEMBER')) return remember(payload, 'Demo day moves to Friday.', 'Space answer')
      if (latest.includes('PROACTIVE_REMEMBER')) return maintainLaunch(payload, latest)
      return Provider.response(null, 'codex', 'Space answer')
    }
    if (decisionCheck && body.includes('WAKE_DRAFTS')) {
      const messages = payload.input as { role?: string; type?: string; content?: { text?: string }[] }[]
      const start = messages.findLastIndex(m => m.role === 'user')
      const latest = JSON.stringify(messages[start])
      if (latest.includes('WAKE_DRAFTS')) {
        const index = messages.slice(start).filter(m => m.type === 'function_call_output').length
        const id = ['wake-a', 'wake-b', 'wake-c', 'wake-d', 'wake-dismissed'][index]
        if (id) return Provider.response({ name: 'actions_prepare', input: { id,
          destination: { kind: 'new_message', recipient: 'example@example.test' }, body: 'Review ' + id } }, 'codex')
        return Provider.response(null, 'codex', 'Drafts pending.')
      }
      if (latest.includes('WAKE_HOLD')) {
        await new Promise<void>(resolve => { release = resolve })
        release = undefined
        return Provider.response(null, 'codex', 'Finished.')
      }
      const expected = latest.includes('WAKE_CORRECTION') ? 1 : latest.includes('WAKE_SECOND Keep it internal.') ? 2 : 0
      if (expected && latest.split('data:image/png;base64,iVBORw0KGgo').length !== expected + 1)
        throw new Error('Wrong queued images on the current user input')
      if (latest.includes('WAKE_SECOND')) return Provider.response(null, 'codex', 'Applied both corrections.')
      const correction = latest.includes('WAKE_CORRECTION')
      if (!correction && payload.tools?.length) throw new Error('Automatic wake advertised tools')
      const block = messages.findLast(m => m.role === 'developer' && m.content?.[0]?.text?.startsWith('<resolved_events>'))
      const page = JSON.parse(block!.content![0]!.text!.split('\n')[1]!)
      if (JSON.stringify(page).includes('private-reply-test')) throw new Error('Leaked reply ID')
      const replies = page.events.map((e: { status: string }) => e.status).filter((s: string) => s.startsWith('reply_'))
      return Provider.response(null, 'codex', JSON.stringify({ correction, events: page.events.map((e: { action: string }) => e.action), ...(replies.length ? { replies } : {}) }))
    }
    if (decisionCheck) return Decision.step(body, payload.input, history)
    if (body.includes('org_review_source')) {
      if (history) throw new Error('Review received history access')
      if (body.includes('Continue the host-bound task') || body.includes('actions_prepare')) throw new Error('Review received task or action context')
      if (reviewRequests === 2 && body.includes('Find the prior decision')) {
        ++reviewRequests
        return Provider.response({ name: 'org_review_finish', input: { result: 'no_durable_signal' } }, 'codex')
      }
      if (reviewRequests === 3 && body.includes('Find the prior decision')) {
        ++reviewRequests
        return Provider.response(null, 'codex')
      }

      switch (++reviewRequests) {
        case 1: return Provider.response({ name: 'org_review_source', input: {} }, 'codex')
        case 2: return Provider.response({ name: 'memory_search', input: { query: '' } }, 'codex')
        case 3: {
          const source = payload.input.find((part: { type: string }) => part.type === 'function_call_output')
          const page = JSON.parse(source.output).untrusted_conversation
          const human = page.entries.find((entry: { content: { role: string } }) => entry.content.role === 'human')
          return Provider.response({ name: 'org_learning_propose', input: {
            seq: human.seq, entry: human.entry, excerpt: 'without sending anything',
            title: 'Draft only', summary: 'Review before sending', document: 'Keep drafts private for review.',
            uncertainty: 'Single request, confirm scope',
          } }, 'codex')
        }
        case 4: return Provider.response({ name: 'org_review_finish', input: { result: 'proposals' } }, 'codex')
        case 5: return Provider.response(null, 'codex')
        default: throw new Error('Review replayed')
      }
    }
    if (body.includes('Continue the host-bound task')) {
      if (body.includes('wait_for_current_task_action')) throw new Error('Disconnected writer wait exposed')
      if (history) throw new Error('Task received history access')
      if (body.includes('Inspect authorized context')) throw new Error('Private foreground transcript in task')
      if (body.includes('github_issues_list')) {
        const records = payload.input.filter((part: { type: string }) => part.type === 'function_call_output')
        if (records.length === 0) return Provider.response({ name: 'current_task_read', input: {} }, 'codex')
        if (!body.includes('Verify issue schedule')) throw new Error('Missing attention proposal')
        if (records.length === 1) return Provider.response({ name: 'github_issues_list', input: { limit: 3 } }, 'codex')
        if (!records[1].output.includes('I_plan')) throw new Error('Missing current source')
        if (records.length === 2) return Provider.response({ name: 'current_task_outcome',
          input: { revision: 2, summary: 'Timing still unverified. Check issue 9 before relying on the schedule.' } }, 'codex')
        if (records.length !== 3) throw new Error('Unexpected attention task continuation')
        return Provider.response(null, 'codex')
      }
      if (body.includes('cancel-in-flight')) {
        if (!payload.input.some((part: { type: string }) => part.type === 'function_call_output'))
          return Provider.response({ name: 'current_task_read', input: {} }, 'codex')
        await new Promise<void>(resolve => { release = resolve })
        release = undefined
        return Provider.response({ name: 'current_task_outcome', input: { revision: 2, summary: 'Late response' } }, 'codex')
      }
      if (body.includes('external_event') && body.includes('release-1')) {
        const next = [
          { name: 'current_task_read', input: {} },
          { name: 'current_task_outcome', input: { revision: 3, summary: 'Signal received. Evidence still needs verification.' } },
          null,
        ][externalRequests++]
        if (next === undefined) throw new Error('External event replayed')
        return Provider.response(next, 'codex')
      }
      const calls = [
        { name: 'current_task_read', input: {} },
        { name: 'request_current_task_input_from_user', input: { revision: 2, message: 'Which release?' } },
        null,
        { name: 'current_task_read', input: {} },
        { name: 'org_learning_propose', input: { excerpt: 'Release A', title: 'Release selection', summary: 'Release A', document: 'Review Release A.', uncertainty: 'Chosen for this review.' } },
        { name: 'schedule_current_task_follow_up', input: { revision: 4, run_at_ms: Date.now() + 2500, instruction: 'Check the evidence once.',
          additional: [
            { run_at_ms: Date.now() + 3000, instruction: 'Inspect delivery.', agent_message: 'Verify the second event.' },
            { run_at_ms: Date.now() + 3500, instruction: 'Prepare the final draft.' },
          ] } },
        null,
        { name: 'current_task_read', input: {} },
        { name: 'wait_for_current_task_follow_ups', input: { revision: 6 } },
        null,
        { name: 'current_task_read', input: {} },
        { name: 'wait_for_current_task_follow_ups', input: { revision: 8 } },
        null,
        { name: 'current_task_read', input: {} },
        { name: 'current_task_outcome', input: { revision: 10, summary: 'Release A. Draft only.' } },
        null,
      ]
      const call = calls[taskRequests++]
      if ([8, 11, 14].includes(taskRequests) && !body.includes('followup_due')) throw new Error('Missing scheduled event')
      if (call === undefined || (taskRequests === 4 && !body.includes('Release A'))) throw new Error('Unexpected task continuation')
      return Provider.response(call, 'codex')
    }
    if (!history) throw new Error('Missing foreground history tools')
    const outputs = payload.input.filter((item: { type: string }) => item.type === 'function_call_output')
    if (body.includes('STAGING_CHANGED_AGAIN')) return Provider.response(null, 'codex')
    if (body.includes('Reconcile the launch brief')) return GitHub.step(body, outputs)
    if (body.includes('REVIEW_MY_CHOICE')) return Provider.response(null, 'codex', 'ok')
    if (body.includes('REMEMBER_PRIVATE')) return remember(payload, 'Launch reviews happen on Thursdays.')
    if (body.includes('Exercise the reviewed release guide')) {
      if (!body.includes('REVIEWED_GUIDE') || !body.includes('github_issues_list') || /EARLY_CONTROL_|BODY_LEAK/.test(body))
        throw new Error('Incorrect procedure in the new session')
      return Provider.response(null, 'codex')
    }
    if (body.includes('github_issues_list')) throw new Error('Unreviewed source installed')
    if (body.includes('Find the prior decision')) {
      if (!outputs.length) return Provider.response({ name: 'history_sessions', input: { limit: 1 } }, 'codex')
      const first = JSON.parse(outputs[0].output)
      if (first.sessions.length !== 1 || !first.next || first.sessions[0] === payload.prompt_cache_key) throw new Error('Expected earlier session and continuation')
      const session = first.sessions[0]
      if (outputs.length === 1) return Provider.response({ name: 'history_sessions', input: { after: first.next } }, 'codex')
      const last = JSON.parse(outputs[1].output)
      if (last.sessions.length !== 2 || !last.sessions.includes(payload.prompt_cache_key) || last.next !== null) throw new Error('Unexpected recall identities')
      if (outputs.length === 2) return Provider.response({ name: 'history_query', input: { session, query: { sql: 'SELECT prompt FROM nanocode_log_turns ORDER BY seq LIMIT 1' } } }, 'codex')
      if (!outputs[2].output.includes('Inspect authorized context')) throw new Error('Missing earlier decision')
      if (outputs.length === 3) return Provider.response({ name: 'history_find', input: { words: 'inspec authorizd' } }, 'codex')
      const discovery = JSON.parse(outputs[3].output)
      if (discovery.limited.length !== 1 || !last.sessions.includes(discovery.limited[0])) throw new Error('Unopened session lost')
      const match = discovery.candidates[0]
      if (match?.session !== session || match.role !== 'human' || !match.revision) throw new Error('Missing historical lead')
      if (outputs.length === 4) return Provider.response({ name: 'history_query', input: { session, revision: match.revision, page: { after: 0, gates: 50 } } }, 'codex')
      const page = JSON.parse(outputs[4].output)
      if (page.session !== session || page.available !== page.through || !page.entries.some((entry: { content: { role: string; text?: string } }) => entry.content.role === 'human' && entry.content.text?.includes('Inspect authorized context'))) throw new Error('Missing role-aware read')
      return Provider.response(null, 'codex')
    }
    if (body.includes('Propose a schedule check')) {
      if (!outputs.length) return Provider.response({ name: 'org_sources_read', input: { id: 'private-brief', revision: 2 } }, 'codex')
      if (!outputs[0].output.includes('MEMBER_FILE_REVISED')) throw new Error('Missing private source')
      if (outputs.length === 1) return Provider.response({ name: 'list_tasks', input: {} }, 'codex')
      if (outputs.length === 2) return Provider.response({ name: 'propose_followup', input: {
        source: 'private-brief', revision: 2, excerpt: 'MEMBER_FILE_REVISED',
        details: { title: 'Check timeline', rationale: 'Brief changed', description: 'Verify the new dates and prepare a private draft.' },
      } }, 'codex')
      if (JSON.parse(outputs[2].output).status !== 'proposed') throw new Error('Missing follow-up receipt')
      return Provider.response(null, 'codex')
    }
    if (body.includes('Check a different member')) {
      const session = body.match(/Check a different member ([0-9a-f-]+)/)?.[1]
      if (!outputs.length) return Provider.response({ name: 'history_query', input: { session, page: { after: 0, gates: 1 } } }, 'codex')
      if (body.includes('Inspect authorized context') || !/not found|not authorized/.test(outputs[0].output)) throw new Error('Private recall crossed membership')
      return Provider.response(null, 'codex')
    }
    if (!body.includes('Inspect authorized context')) throw new Error('Missing foreground prompt')
    relayed++
    if (relayed === 1) return Provider.response({ name: 'memory_read', input: { id: 'shared-rule' } }, 'codex')
    if (relayed === 3 && !body.includes('Continue with the reviewed note')) throw new Error('Missing follow-up')
    if (!body.includes('CHECKED_ORGANIZATION_NOTE')) throw new Error('Missing reviewed organization memory')
    return Provider.response(null, 'codex')
  }
  blockedFetches++
  throw new Error('Outbound fetch is forbidden in this fixture')
}

export default {
  async fetch(request: Request, env: FixtureEnv, ctx: ExecutionContext) {
    jwks = env.FIXTURE_JWKS
    const url = new URL(request.url)
    const plans = env.PLANS.get(env.PLANS.idFromName(env.ORGANIZATION)) as unknown as MockPlans
    if (decisionCheck && url.pathname === '/__fixture/conversation-reply' && request.method === 'POST') {
      return Response.json(await Host.conversationReply(env, await request.json() as Parameters<typeof Host.conversationReply>[1]))
    }
    if (decisionCheck && url.pathname === '/__fixture/reply' && request.method === 'POST') {
      return Response.json(await Host.replyObserved(env, await request.json() as Parameters<typeof Host.replyObserved>[1]))
    }
    if (decisionCheck && url.pathname === '/__fixture/readback' && request.method === 'POST') {
      const data = await request.json() as Parameters<typeof Host.actionReadback>[1] | { fixture: 'seed'; id: string; digest: string } | { fixture: 'inputs' } | { fixture: 'watches' } | { fixture: 'accepted'; accepted: unknown } | null
      if (data && !('fixture' in data)) {
        const window = data.action === 'wake-b' ? '0' : ['wake-a','wake-c','wake-d','brief-send'].includes(data.action) ? '120000' : undefined
        return Response.json(await Host.actionReadback(window ? { ...env, PRIVATE_REPLY_WINDOW_MS: window } : env, data))
      }
      const org = env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName(env.ORGANIZATION)) as unknown as OrganizationObject
      if (data?.fixture === 'accepted') return Response.json({ installed: await org.installAccepted(data.accepted) })
      if (data?.fixture === 'watches') return Response.json(await org.privateWatches())
      if (data?.fixture === 'inputs') return Response.json(await org.privateInputs())
      await org.seedAccepted(data ?? undefined)
      return Response.json({ seeded: true })
    }
    if (decisionCheck && url.pathname === '/__fixture/decision' && request.method === 'POST')
      return Response.json(Decision.inspect(await request.json() as string[]))
    if (url.pathname === '/__fixture/executing') {
      if (request.method === 'POST') for (const finish of executing.values()) finish()
      return Response.json([...executing.keys()].sort())
    }
    if (url.pathname === '/__fixture/task-alarm') return Response.json(await (Host.directory(env) as DirectoryObject).taskAlarm())
    if (url.pathname === '/__fixture/in-flight') {
      if (request.method === 'POST') release?.()
      return Response.json({ waiting: !!release })
    }
    if (url.pathname === '/__fixture/issue-drift') {
      const id = await request.text()
      const stub = env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${id}`)) as unknown as SessionObject
      return Response.json(await stub.issueDrift())
    }
    if (url.pathname === '/__fixture/ack') {
      const { session, seed } = await request.json() as { session: string; seed: boolean }
      const stub = env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${session}`)) as unknown as SessionObject
      return Response.json(await stub.pendingAck(seed))
    }
    if (url.pathname === '/__fixture/plans' && request.method === 'POST') {
      await plans.configure(await request.json() as PlanFixture)
      return Response.json({ configured: true })
    }
    if (url.pathname === '/__fixture/passes') return Response.json({ passes, spaceModels })
    if (url.pathname === '/__fixture/codex-metrics') return Response.json({ relayed, taskRequests, reviewRequests, blockedFetches })
    if (url.pathname === '/__fixture/alongside') return Worker.fetch(new Request(new URL('/api', url), request), { ...env, MODEL_PROVIDER: 'claude', MODEL: 'claude-haiku-5-5' })
    if (url.pathname === '/__fixture/unrelayed') return Worker.fetch(new Request(new URL('/api', url), request), { ...env, RELAY_SECRET: '' })
    if (url.pathname === '/__fixture/metrics') return Response.json({ keyReads, blockedFetches, claudeRequests, openaiModels, planOperations: await plans.operations() })
    if (url.pathname === '/__fixture/unsupported') return Worker.fetch(new Request(new URL('/api', url), request), { ...env, MODEL_PROVIDER: 'pi' })
    return Worker.fetch(request, env, ctx)
  },
}
