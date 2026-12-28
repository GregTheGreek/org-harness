// A mock server for UI work: serves apps/ui as the host Worker does and answers POST /api from fixtures, with no Rust.
// Usage: node apps/ui/test/mock.mjs [PORT]. Open the printed URL; `#token=maya` signs in as a member instead of the owner.
// Requests must match the server's Rust `Operation` enum (contract.mjs): anything else gets the server's own 400 and is logged.
// Test hooks: POST /__mock/reset, POST /__mock/fail {op, status, error, times}, GET /__mock/refusals.
// control.deploy() changes the served app.js, as a new release would.
import http from 'node:http'
import { readFile, readdir } from 'node:fs/promises'
import { createHash, randomUUID } from 'node:crypto'
import { operations, refusal } from './contract.mjs'
import { MEMBERS, MODEL, MODELS, scenario } from './fixtures.mjs'

const ui = new URL('../', import.meta.url)
const ops = operations()
export const COMMIT = '0123456789abcdef0123456789abcdef01234567'
const TYPES = { html: 'text/html', css: 'text/css', js: 'text/javascript' }
// Replies take this long, so the running stage ("Thinking…") shows. Tests may shorten it with REPLY_MS.
const REPLY_MS = Number(process.env.REPLY_MS || 1500)

let state, refusals, faults, deploys, images
// The key the mock's OpenAI accepts, and the GPT models it offers once connected.
export const OPENAI_KEY = 'sk-mock-openai-key-0123456789'
const GPT = ['gpt-6.3-astra', 'gpt-6.2-astra']
const available = () => state.openai ? [...MODELS, ...GPT] : MODELS
function openai(p, provider, act) {
  if (!MEMBERS[p].owner) refuse('Only the owner manages model sign-in.', 403)
  if (provider !== 'codex') refuse('The mock signs in to OpenAI only.')
  const sign_in = act?.() || { state: 'idle' }
  return { backend: 'codex', provider: 'codex', method: state.relay ? 'plan' : 'key', subscription_selected: true, account: { state: state.openai ? 'authenticated' : 'signed_out', signed_in: !!state.openai },
    sign_in, chat_waiting: !state.openai, chat_error: null }
}
function reset() { state = { ...scenario(Date.now()), questions: [] }; refusals = []; faults = []; deploys = 0; images = new Map() }
// Like the Worker (Images.ts): stores a send's data URLs under `images/<chat|space>/<id>/<sha256>` and returns the IDs.
const store = (path, urls = []) => urls.map(url => {
  const [, type, data] = url.match(/^data:(image\/[a-z]+);base64,(.+)$/) || refuse('Images must be PNG, JPEG, GIF or WebP.', 400)
  const bytes = Buffer.from(data, 'base64'), id = createHash('sha256').update(bytes).digest('hex')
  images.set(`/images/${path}/${id}`, { type, bytes })
  return id
})
const withImages = ids => ids.length ? { images: ids } : {}
reset()

class Refused extends Error { constructor(status, message) { super(message); this.status = status } }
const refuse = (message, status = 409) => { throw new Refused(status, message) }
const spaceOf = (id, principal) => {
  const space = state.spaces.find(s => s.id === id && s.members.some(m => m.principal === principal))
  return space || refuse('record not found in the authorized scope')
}
const managed = (principal, id, revision) => {
  const space = spaceOf(id, principal)
  if (space.owner !== principal && !MEMBERS[principal].owner) refuse('invalid input: no such space, or you cannot do that in it; ask its owner')
  if (space.revision !== revision) refuse('revision conflict')
  return space
}
const roleIn = (space, principal) => space.members.find(m => m.principal === principal)?.role
const later = fn => setTimeout(fn, REPLY_MS)
// A reply in GitHub-flavoured Markdown, shaped like a real one: a quoted table, emphasis, links, lists and code.
const RICH = `## Rollout status

The **hosted server** is ready; one check is still *pending*.

> **Summary:** two of three regions pass.
>
> | Region | Status | Notes |
> |---|---|---|
> | \`us-east\` | **Ready** | Deployed at 09:14 |
> | \`eu-west\` | Ready | Waiting on the [runbook](https://example.com/runbook) sign-off from the on-call engineer |
> | \`ap-south\` | ~~Blocked~~ Retrying | Cache warm-up |

1. Confirm the \`eu-west\` sign-off
2. Watch \`ap-south\`
   - retry every 5 minutes

\`\`\`sh
scripts/check-ui
\`\`\``
const question = (request, prompt) => ({ id: `q-${request}`, ticket: { request, call_id: 'call-1', tool: 'request_member_input',
  prompt: { question: 'Which city should I use?', choices: /which/i.test(prompt) ? ['Athens', 'Berlin'] : [] } }, state: { status: 'pending' } })
const answerFor = (prompt, ids = []) => ids.length ? `I can see ${ids.length === 1 ? 'the image' : `all ${ids.length} images`} you attached.` : /\btable\b/i.test(prompt) ? RICH : /option|choose|which/i.test(prompt)
  ? 'Here is what I found.\n\nWhich one should I do next?\n\n1. **Draft it** (recommended) – I write a first version\n2. **Research more** – I look for more sources'
  : `Done. Here is a short answer to “${prompt.replace(/@agent\s*/i, '').slice(0, 80)}”.`

function snapshot(principal) {
  const member = MEMBERS[principal]
  const spaces = state.spaces.filter(s => s.members.some(m => m.principal === principal)).map(({ messages, learning, ...s }) => {
    // A manager of an open space sees the active members not in it yet (api/spaces.rs).
    const can_manage = s.owner === principal || member.owner
    const candidates = can_manage && s.state === 'open' ? Object.keys(MEMBERS).filter(p => !s.members.some(m => m.principal === p)).sort() : []
    return { ...s, role: roleIn(s, principal), can_manage, candidates }
  })
  const records = {
    account: 'local-imports', format: 1, revision: 5, learning_enabled: true, learning_epoch: 1, attention_enabled: true, attention_epoch: 0, attention: member.owner ? state.attention : {}, endorsements: {},
    candidates: member.owner ? state.candidates : {}, sources: member.owner ? state.sources : {},
    last_sweep: { attention_ran: true, learning_ran: true, completed_at_ms: Date.now() - 7200000, coverage: {}, imported_sources: 1, new_attention: 0, new_candidates: 1, source_revisions: {} },
    scope: { organization: 'personal', principal },
  }
  return { actions: state.drafts?.[principal] || [], background_error: null, delivery: 'disconnected', records, hand: null, hand_host: null, max_bytes: 16777216, mode: 'local_rules', now_ms: Date.now(),
    // The hosted Worker adds `email`; see Worker.ts teamApi.
    member: { directory_revision: 6, membership: member.membership, owner: member.owner, principal, name: state.names[principal] ?? null, email: member.email },
    people: { ...state.names },
    // The hosted Worker sets `foreground`; see Worker.ts teamApi.
    foreground: { enabled: true, backend: state.roles.chat.startsWith('gpt-') ? 'codex' : 'claude', model: state.roles.chat },
    // The hosted Worker adds the models its plan serves and the one each role uses.
    models: { available: member.owner ? available() : MODELS, roles: { ...state.roles }, personal: !!state.relay, providers: ['claude', 'codex'] },
    model_review: { enabled: false }, reviewed_copies: state.endorsed?.[principal] || [], spaces, task_attempts: [], task_worker: { enabled: false }, tasks: [],
    visible_attention: member.owner ? Object.values(state.attention).filter(a => a.state.status === 'open').map(a => a.id) : [] }

}

const audiences = principal => ({ personal: `personal:${principal}`, organization: 'organization:' })
function memoryList(principal, audience, write = false) {
  const keys = audiences(principal)
  if (!Object.hasOwn(keys, audience)) refuse('Invalid memory audience', 400)
  const grant = audience === 'personal' ? 'write' : MEMBERS[principal].membership[audience + '_access']
  if (!grant || (write && grant !== 'write')) refuse('access denied')
  return state.memories[keys[audience]] ||= []
}
const memoryScope = (principal, audience) => audience === 'personal' ? { organization: 'personal', principal, visibility: 'personal' }
  : { organization: 'personal', visibility: 'organization' }
const binding = (principal, session) => ({ session, context: { operating_policy: '# Executive operation', preference_profile: 'p1', preferences: [], read_account: 'local-imports', revision: 'role2.1.executive',
  scope: { organization: 'personal', principal }, task: session } })
const chatOf = (principal, session) => state.chats[principal].find(c => c.session === session) || refuse('record not found in the authorized scope')
const revisionOf = chat => chat.revision ?? chat.turns.length
const digestOf = chat => chat.digest || 'd'.repeat(64)
function continueChat(p, { op, session, command }) {
  const chat = chatOf(p, session), { destination, request, revision, digest } = command
  const index = chat.turns.findIndex(t => t.request === request)
  if (index < 0 || revisionOf(chat) !== revision || chat.archived || chat.recovery) refuse('Original Thread changed')
  const source = { source: session, revision, source_digest: digestOf(chat) }
  const result = { session: destination, previous: session, role: chat.role || 'executive', preferences: [], catalog: null,
    prompt_revision: 'role2.1.executive', account: 'local-imports', attachments: [] }
  const child = { session: destination, role: result.role, turns: [] }
  if (op === 'conversation_branch') {
    const transcript = [...(chat.inherited || [])]
    for (const turn of chat.turns.slice(0, index + 1)) {
      transcript.push({ role: 'user', content: turn.prompt })
      for (const c of turn.corrections || []) if (c.status === 'model_input') transcript.push({ role: 'user', content: c.prompt })
      transcript.push({ role: 'assistant', content: turn.state.answer })
    }
    child.inherited = transcript
    child.branch = { ...source, request, digest: createHash('sha256').update(JSON.stringify(transcript)).digest('hex') }
    result.branch = { ...child.branch, transcript }
  } else {
    if (index !== chat.turns.length - 1 || chat.turns[index].state.reason !== 'request_too_large') refuse('Interruption changed')
    const pins = chat.attachments || [], recent = chat.excerpts || chat.turns.map(t => ({ request: t.request, at_ms: t.at_ms, text: t.prompt, omitted_chars: 0 }))
    child.attachments = result.attachments = command.attachments.map(id => pins.find(pin => pin.id === id) || refuse('Document changed'))
    child.recovery = result.recovery = { evidence: { ...source, recent, omitted_turns: chat.turns.length - recent.length },
      omitted_attachments: pins.length - result.attachments.length, artifacts: command.artifacts }
  }
  child.digest = result.digest = createHash('sha256').update(JSON.stringify(result)).digest('hex')
  if (!digest) return result
  const existing = state.chats[p].find(c => c.session === destination)
  if (digest !== child.digest || existing && existing.digest !== digest) refuse('Selection changed')
  if (!existing) state.chats[p].unshift(child)
  return { created: true, session: destination, digest }
}

const draftOf = (rows, { id, revision }) => rows?.find(a => a.id === id && a.revision === revision && a.state.status === 'pending_review') || refuse('Draft changed')
function revise(row, { body, recipient, destination }) {
  row.message.body = body
  if (destination) row.message.destination = destination
  else if (recipient) row.message.destination.recipient = recipient
  return { id: row.id, revision: ++row.revision }
}
const handlers = {
  member_clock(p, { command }) {
    const clocks = state.clocks ||= {}
    const clock = clocks[p] ||= { revision: 0, zone: null }
    if (command.op === 'read') return clock
    if (command.op !== 'confirm' || clock.revision !== command.revision) refuse('Clock changed')
    return clocks[p] = { revision: clock.revision + 1, zone: command.zone }
  },
  space_artifact(p, { space, command }) {
    spaceOf(space, p)
    const items = state.spaceFiles?.[space] || []
    if (command.op === 'files') return { entries: items.filter(f => f.info.session === command.session).map(f => f.info), next: null }
    if (command.op === 'download') return items.find(f => f.info.id === command.id && f.info.revision === command.revision) || refuse('File unavailable')
    refuse('Invalid operation')
  },
  artifact_files(p, { session }) {
    const items = state.files?.[p] || []
    return { entries: items.filter(f => f.info.session === session).map(f => f.info), next: null }
  },
  artifact_download(p, { id, revision }) {
    return state.files?.[p]?.find(f => f.info.id === id && f.info.revision === revision) || refuse('File unavailable')
  },
  standing_list(p, { page }) {
    const rows = Object.entries(state.plans?.[p] || {}).map(([assignment, { status, revision, origin }]) => ({ assignment, status, revision, origin }))
    return { items: rows.slice(0, page.limit), next: null }
  },
  standing(p, { assignment, control }) {
    const row = state.plans?.[p]?.[assignment] || refuse('No report')
    if (control.op === 'read') return row
    if (row.revision !== control.revision) refuse('Report changed')
    if (control.op === 'approve' && row.status === 'preview' && control.proof === row.review.proof) {
      row.status = 'scheduled'
      row.grant = { review: row.review, remaining: row.review.assignment.budget.runs }
      delete row.review
    } else if (control.op === 'pause' && row.status === 'scheduled') {
      row.status = 'paused'
      row.review = row.grant.review
      delete row.grant
    } else if (control.op === 'preview') {
      row.review.assignment = control.assignment
      row.review.proof += '-fresh'
      row.status = 'preview'
    } else if (control.op === 'revoke') row.status = 'revoked'
    else refuse('Invalid schedule change')
    row.revision++
    return row
  },
  copy_preview(p, change) {
    const { id, revision, message } = draftOf(state.drafts?.[p], change)
    return { preview: { id, revision, message, route: { status: 'disconnected' }, payload_digest: 'fixture-digest' }, send_authorized: false }
  },
  endorse(p, change) {
    const row = draftOf(state.drafts?.[p], change)
    const endorsements = state.endorsed ||= {}
    ;(endorsements[p] ||= []).push(row.id)
    return { ok: true, send_authorized: false }
  },
  revise(p, change) {
    const row = draftOf(state.drafts?.[p], change)
    if (state.endorsed?.[p]) state.endorsed[p] = state.endorsed[p].filter(id => row.id !== id)
    return revise(row, change)
  },
  revise_reply(p, change) { return handlers.revise(p, change) },
  dismiss_action(p, change) {
    draftOf(state.drafts?.[p], change).state.status = 'dismissed'
    return { ok: true }
  },
  space_writer(p, { space, command }) {
    const s = spaceOf(space, p)
    if (roleIn(s, p) !== 'contributor' || s.state !== 'open') refuse('Access denied')
    const actions = state.spaceDrafts?.[space] || []
    if (command.op === 'list') return { actions }
    const row = (command.op === 'dismiss' && actions.find(a => a.id === command.id && a.revision === command.revision && a.state.status === 'approved')) || draftOf(actions, command.preview || command)
    if (command.op === 'revise') return revise(row, command)
    if (command.op === 'dismiss') { row.state.status = 'dismissed'; return { ok: true } }
    if (!state.writerExpiry) refuse('Writer unavailable')
    const preview = { id: row.id, revision: row.revision, schema: 'message.v1', route: { status: 'connected', connection_revision: 'r1' },
      message: row.message, scope: { space }, payload_digest: 'fixture-digest' }
    if (command.op === 'preview') return { preview, grant_expires_at_ms: state.writerExpiry }
    if (command.op !== 'approve' || JSON.stringify(preview) !== JSON.stringify(command.preview) || command.expires_at_ms !== state.writerExpiry) refuse('Wrong preview')
    row.revision++
    row.state = { status: 'approved', review: { actor: p, expires_at_ms: state.writerExpiry } }
    return { dispatched: false }
  },
  snapshot: (p) => snapshot(p),
  sessions: (p) => ({ profile: 'p1', preferences: [], entries: state.chats[p].map(c => ({ session: c.session, role: c.role || 'executive', digest: digestOf(c), prompt_revision: 'role2.1.executive', start: 'started', archived: !!c.archived, preference_count: 0, preference_drift: false, catalog_drift: false })) }),
  archive_session: (p, { session, archived }) => { chatOf(p, session).archived = archived; return { session, archived } },
  delete_session: (p, { session }) => { const chat = chatOf(p, session); state.chats[p].splice(state.chats[p].indexOf(chat), 1); return { deleted: true, sessions: [session] } },
  conversation: (p, { session }) => {
    const chat = chatOf(p, session), record = binding(p, session)
    if (chat.attachments) record.context.attachments = chat.attachments
    if (chat.branch) record.branch = chat.branch
    if (chat.recovery) record.recovery = chat.recovery
    return { conversation: { binding: record, revision: revisionOf(chat), turns: chat.turns },
      host: { enabled: true, backend: chat.backend || (chat.model?.startsWith('gpt-') ? 'codex' : 'claude'), model: chat.model || MODEL, turns_remaining: 50, active: null } }
  },
  session_new: (p, { role, previous }) => ({ session: randomUUID().replace(/(?<=^.{14})4/, '7'), role, previous, digest: 'd'.repeat(64), account: 'local-imports', attachments: [], catalog: null, preferences: [], prompt_revision: 'role2.1.executive',
    scope: { organization: 'personal', principal: p } }),
  conversation_receipt(p, { session, request }) {
    const chat = chatOf(p, session), turn = chat.turns.find(t => t.request === request) || refuse('Not found')
    const { status, reason } = turn.state
    return { session, request, revision: revisionOf(chat), latest: turn === chat.turns.at(-1), poll: status === 'running', state: { status, reason } }
  },
  conversation_branch: continueChat,
  conversation_recovery: continueChat,
  session_create: (p, { session, digest }) => { if (!state.chats[p].some(c => c.session === session)) state.chats[p].unshift({ session, model: state.roles.chat, turns: [] }); return { created: true, digest, session } },
  conversation_send: (p, { session, request, prompt, images }, queuedIds) => {
    const chat = chatOf(p, session)
    if (!chat.turns.some(t => t.request === request)) {
      const ids = queuedIds || store(`chat/${session}`, images)
      const t = { request, prompt, ...withImages(ids), at_ms: Date.now(), state: { status: 'running', process: 'mock', stage: 'thinking', partial: '', steps: ['memory_search'] } }
      chat.turns.push(t)
      // "ask me …" makes the agent stop mid-reply with a question, as the hosted request_member_input tool does; "which" offers choices.
      if (/^ask me\b/i.test(prompt)) later(() => { if (t.state.status === 'running') state.questions.push({ session, ...question(request, prompt) }) })
      else later(() => {
        if (t.state.status !== 'running') return
        t.state = { status: 'completed', answer: answerFor(prompt, ids) }
        const next = chat.queue?.items.find(m => m.send_next && m.after === request)
        if (next && !chat.archived) handlers.conversation_queue(p, { session, command: { op: 'promote', request: next.request, after: request, revision: chat.queue.revision } })
      })
    }
    return { request, accepted: true, replayed: false }
  },
  conversation_queue: (p, { session, command, images }) => {
    const chat = chatOf(p, session), turn = chat.turns.at(-1), queue = chat.queue ||= { revision: 0, items: [] }
    const { op, after, prompt, request, revision, acknowledge } = command
    if (op === 'list') return queue
    if (queue.revision !== revision || chat.archived) refuse('Queue changed')
    const item = queue.items.find(m => m.request === request)
    if (['enqueue', 'send_next'].includes(op)) {
      if (item || turn?.request !== after || turn.state.status !== 'running' || !prompt.trim() && !images?.length) refuse('Reply changed')
      queue.items.push({ request, after, prompt, ...withImages(store(`chat/${session}`, images)), ...(op === 'send_next' ? { send_next: true } : {}) })
    } else {
      if (!item) refuse('Message missing')
      if (op === 'promote') {
        if (turn?.request !== after || turn.state.status === 'running' || turn.state.status === 'interrupted' && acknowledge !== after) refuse('Review the last reply')
        if (item.send_next && item.after === after) for (const m of queue.items) if (m.send_next && m.after === after) m.after = request
        handlers.conversation_send(p, { session, request, prompt: item.prompt }, item.images)
      }
      queue.items.splice(queue.items.indexOf(item), 1)
    }
    queue.revision++
    return op === 'promote' ? handlers.conversation(p, { session }).conversation : queue
  },
  conversation_promote_now: (p, { session, request, after, revision }) => {
    const queue = chatOf(p, session).queue, item = queue?.items.find(m => m.request === request)
    if (!item || item.after !== after || item.images || queue.revision !== revision) refuse('Queue changed')
    const receipt = handlers.conversation_steer(p, { session, request, after, prompt: item.prompt })
    queue.items.splice(queue.items.indexOf(item), 1)
    queue.revision++
    return receipt
  },
  // The hosted Worker's private tool questions (conversation/questions.rs): a pending page, and an answer that resumes the reply.
  conversation_question: (p, { session, command }) => {
    const chat = chatOf(p, session), mine = state.questions.filter(q => q.session === session)
    if (command.op === 'pending') return { pending: mine.filter(q => q.state.status === 'pending').map(({ session, ...q }) => q), next: null }
    if (command.op === 'read') {
      const {session: _, ...receipt} = mine.find(q => q.id === command.id) || refuse('Question unavailable.')
      return receipt
    }
    const q = ['answer', 'cancel'].includes(command.op) && mine.find(q => q.id === command.id) || refuse('Question unavailable or already settled. Read the receipt before retrying.')
    const t = chat.turns.find(t => t.request === q.ticket.request)
    if (command.op === 'cancel') {
      if (q.state.status !== 'pending') refuse('Question unavailable or already settled. Read the receipt before retrying.')
      q.state = { status: 'cancelled' }
      later(() => { if (t.state.status === 'running') t.state = { status: 'completed', answer: 'Skipped the question.' } })
      const { session: _, ...receipt } = q
      return receipt
    }
    const { choices } = q.ticket.prompt, answer = command.answer
    if (q.state.status !== 'pending' || !answer?.trim() || (choices.length && !choices.includes(answer))) refuse('Question unavailable or already settled. Read the receipt before retrying.')
    q.state = { status: 'answered', answer }
    later(() => { if (t.state.status === 'running') t.state = { status: 'completed', answer: `Using ${answer}.` } })
    const { session: _, ...receipt } = q
    return receipt
  },
  // The Worker's answer to a space reply's question: only the contributor whose mention started the reply (SpaceAgent.answer).
  space_question: (p, { space, request, command }) => {
    const s = spaceOf(space, p), m = s.messages.find(m => m.request === request), q = m?.reply?.status === 'running' && m.reply.question
    const settled = 'Question unavailable or already settled. Read the receipt before retrying.'
    if (!q || roleIn(s, p) !== 'contributor' || m.sender !== p || !['answer', 'cancel'].includes(command.op) || command.id !== q.id) refuse(settled)
    delete m.reply.question
    if (command.op === 'cancel') {
      later(() => { if (m.reply.status === 'running') m.reply = { status: 'completed', answer: 'Skipped the question.' } })
      return { ...q, state: { status: 'cancelled' } }
    }
    const { choices } = q.ticket.prompt
    if (!command.answer?.trim() || (choices.length && !choices.includes(command.answer))) { m.reply.question = q; refuse(settled) }
    later(() => { if (m.reply.status === 'running') m.reply = { status: 'completed', answer: `Using ${command.answer}.` } })
    return { ...q, state: { status: 'answered', answer: command.answer } }
  },
  conversation_steer: (p, { session, request, after, prompt }) => {
    const {turns} = chatOf(p, session), turn = turns.at(-1)
    const prior = turns.find(t => t.corrections?.some(c => c.request === request))
    if (prior) {
      const saved = prior.corrections.find(c => c.request === request)
      if (prior.request !== after || saved.prompt !== prompt) refuse('Correction changed.')
      return { request, after, status: saved.status }
    }
    if (!prompt.trim() || turn?.request !== after || turn.state.status !== 'running' ||
      turn.corrections?.some(c => ['accepted', 'uncertain'].includes(c.status))) refuse('This reply cannot take a correction.')
    const correction = { request, prompt, status: 'accepted', token: randomUUID() }
    turn.corrections = [...(turn.corrections || []), correction]
    later(() => { if (turn.state.status === 'running') correction.status = 'model_input' })
    return { request, after, status: correction.status }
  },
  conversation_stop: (p, { session, request }) => {
    const t = chatOf(p, session).turns.find(t => t.request === request && t.state.status === 'running') || refuse('This reply is no longer running.')
    t.state = { status: 'interrupted', reason: 'cancelled', partial: '' }
    for (const q of state.questions) if (q.session === session && q.ticket.request === request && q.state.status === 'pending') q.state = { status: 'cancelled' }
    return { stop_requested: true, request }
  },
  space_messages: (p, { space, after }) => {
    const s = spaceOf(space, p)
    const messages = s.messages.map((m, i) => ({ seq: i + 1, ...m })).filter(m => m.seq > (after || 0))
      .map(({ reply, mention, ...m }) => ({ ...m, ...(mention ? { mention } : {}), ...(reply ? { reply } : {}) }))
    return { messages, next: null }
  },
  space_send: (p, { space, request, text, images, after }) => {
    const s = spaceOf(space, p)
    if (roleIn(s, p) !== 'contributor' || s.state !== 'open') refuse('Only contributors of an open space can write in it.')
    let m = s.messages.find(m => m.request === request)
    if (!m) {
      if (after != null && s.messages.slice(after).some(m => m.mention)) refuse('someone asked the agent again since; answer the newer question')
      const mention = /(^|\s)@agent\b/i.test(text)
      const ids = store(`space/${space}`, images)
      m = { request, sender: p, text, ...withImages(ids), at_ms: Date.now(), ...(mention ? { mention, reply: { status: 'starting' } } : {}) }
      s.messages.push(m)
      // Like the hosted server, a mention shows as starting until its host opens the reply.
      if (mention) later(() => {
        m.reply = { status: 'running', stage: 'thinking', partial: '' }
        // "@agent ask me …" waits on a question for the sender, which the Worker shows on the running reply (SpaceAgent.settle).
        const asks = text.replace(/@agent\s*/i, '')
        if (/^ask me\b/i.test(asks)) later(() => { if (m.reply.status === 'running') m.reply.question = question(request, asks) })
        else later(() => { if (m.reply.status === 'running') m.reply = { status: 'completed', answer: answerFor(text, m.images) } })
      })
      // Like the hosted first pass: the agent reads every message, and answers only a question nobody else is asked.
      else {
        m.reply = { status: 'considering' }
        later(() => {
          if (!/\?\s*$/.test(text) || /@\w/.test(text)) { m.reply = { status: 'considered' }; return }
          m.reply = { status: 'running', stage: 'thinking', partial: '' }
          later(() => { if (m.reply.status === 'running') m.reply = { status: 'completed', answer: answerFor(text) } })
        })
      }
    }
    const seq = s.messages.indexOf(m) + 1
    return { seq, request, sender: m.sender, text: m.text, at_ms: m.at_ms, ...(m.mention ? { mention: true } : {}) }
  },
  model_roles: (p, { roles }) => {
    if (!MEMBERS[p].owner) refuse('Only the owner picks models.', 403)
    if (roles) {
      if (Object.keys(roles).sort().join() !== 'chat,decision,hand' || Object.values(roles).some(m => !available().includes(m))) refuse('Pick a model the plan serves for each role.', 400)
      state.roles = { ...roles }
    }
    return { available: available(), roles: { ...state.roles }, personal: !!state.relay, providers: ['claude', 'codex'] }
  },
  space_stop: (p, { space, request }) => {
    const m = spaceOf(space, p).messages.find(m => m.request === request && m.reply?.status === 'running') || refuse('This reply is no longer running.')
    m.reply = { status: 'interrupted', reason: 'cancelled', partial: '' }
    return { stop_requested: true, request }
  },
  space_create: (p, { name, goal }) => {
    const id = `${name.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 20)}-${randomUUID().slice(0, 6)}`
    state.spaces.push({ id, name, goal, owner: p, state: 'open', revision: 1, members: [{ principal: p, role: 'contributor' }], messages: [] })
    return { id, revision: 1 }
  },
  space_member: (p, { space, principal, role }) => {
    const s = spaceOf(space, p)
    if (s.owner !== p && !MEMBERS[p].owner) refuse('Only the space owner can change members.')
    if (!MEMBERS[principal]) refuse(`${principal} is not an active member of this organization. Pick someone from the list, or ask the organization owner to add them to the team first.`)
    s.members = s.members.filter(m => m.principal !== principal)
    if (role) s.members.push({ principal, role })
    s.members.sort((a, b) => a.principal.localeCompare(b.principal))
    return { ok: true, revision: ++s.revision }
  },
  // As Organization::archive_space and delete_space: the space owner or the organization owner, at the current revision.
  archive_space: (p, { id, revision, archived }) => {
    const s = managed(p, id, revision)
    s.state = archived ? 'archived' : 'open'
    return { revision: ++s.revision }
  },
  delete_space: (p, { id, revision }) => {
    managed(p, id, revision)
    state.spaces = state.spaces.filter(s => s.id !== id)
    return { deleted: true, revision: revision + 1, sessions: [] }
  },
  // As Organization::set_name: whitespace collapses, empty clears, at most 64 characters.
  profile_set: (p, { name }) => {
    const clean = name.split(/\s+/).filter(Boolean).join(' ')
    if ([...clean].length > 64) refuse('invalid input: a name is at most 64 characters')
    if (clean) state.names[p] = clean; else delete state.names[p]
    return { name: state.names[p] ?? null, revision: 7 }
  },
  organization_work: (p, { before }) => {
    const all = state.checks.filter(check => before == null || check.revision < before)
    const attention = all.slice(0, 5)
    return { entries: [], next: null, attention, next_before: all.length > attention.length ? attention.at(-1).revision : null }
  },
  host_health: () => ({ catalog: { status: 'recorded', pin: { revision: 3, digest: 'a'.repeat(64) },
    accounts: ['operations', 'calendar', 'unavailable'].map(id => ({ id, configuration: 'v1', status: id === 'unavailable' ? 'unavailable' : 'available' })) } }),
  attention: (p, { control }) => {
    if (!MEMBERS[p].owner) refuse('Owner required', 403)
    const data = state.heartbeat, { op, id, revision } = control
    if (op === 'read') {
      for (const action of data.execution?.actions || []) {
        const current = state.drafts?.[p]?.find(d => d.id === action.id)
        if (current) Object.assign(action, { revision: current.revision, status: current.state.status })
      }
      return data
    }
    if (data.revision !== revision || (data.status === 'running' && op !== 'pause')) refuse('The check changed. Refresh first.')
    if (op === 'pause') {
      Object.assign(data, { status: 'paused', grant: null, current: null, alarm_ms: null })
      data.setup.automatic = false
    } else if (op === 'enable' && !data.grant && control.pin.revision === 3) {
      const { feeds, recent_sessions, priorities } = control.policy
      if (feeds?.mode?.kind === 'tasks' && (recent_sessions?.length || priorities || feeds.accounts.some(a => a.drafts) ||
        !Number.isInteger(feeds.mode.limit) || feeds.mode.limit < 1)) refuse('Use read-only accounts for task suggestions')
      Object.assign(data, { status: 'scheduled', grant: { remaining: control.policy.attempts, policy: control.policy }, alarm_ms: Date.now() })
      data.setup.automatic = false
    } else if (op === 'adopt') {
      const task = state.tasks[p].find(t => t.id === id && t.revision === control.task_revision && t.state.status === 'recorded')
      const key = Object.keys(data.suggestions).find(k => data.suggestions[k].id === id && data.suggestions[k].revision === control.task_revision)
      if (!task || !key) refuse('Suggestion changed')
      delete data.suggestions[key]
    } else if (op === 'mute' && data.inbox[id]) { delete data.inbox[id]; data.muted.push(id) }
    else if (op === 'restore' && data.muted.includes(id)) data.muted = data.muted.filter(key => key !== id)
    else if (op === 'dismiss_finding' && data.findings[id]) delete data.findings[id]
    else refuse('No matching item.')
    data.revision++
    return { ...data, work: null }
  },
  workflows: () => ({ now_ms: Date.now(), workflows: state.workflows }),
  // As the server's archive_task: one of the caller's private tasks, or a task of an open space they contribute to.
  archive_task: (p, { space, id, archived }) => {
    if (space) { const s = spaceOf(space, p); if (roleIn(s, p) !== 'contributor' || s.state !== 'open') refuse('access denied') }
    const task = (space ? state.spaceTasks[space] : state.tasks[p])?.find(t => t.id === id)
    if (!task) refuse('not found')
    task.archived = archived
    return { id, archived }
  },
  // As the server's task change: one of the caller's private tasks, at its current revision.
  tasks: (p, { command, images }) => {
    const task = (state.tasks[p] || []).find(t => t.id === command.id) || refuse('not found')
    if (command.command !== 'change') refuse('Only change is mocked.', 400)
    changeTask(p, task, command.revision, command.change, images)
    return { ...task }
  },
  // As the server's space_task_change: a contributor of an open space, on a task at its revision.
  space_task_change: (p, { space, id, revision, change, images }) => {
    const s = spaceOf(space, p)
    if (roleIn(s, p) !== 'contributor' || s.state !== 'open') refuse('access denied')
    const task = (state.spaceTasks[space] || []).find(t => t.id === id) || refuse('not found')
    changeTask(p, task, revision, change, images)
    const { origin, attempt, archived, ...summary } = task
    return { task: { ...summary, account: 'launch' }, worker_admitted: false }
  },
  // As the host's task_conversation: the turns of a task the caller's activity lists, settled ones with their tools.
  task_conversation: (p, { session }) => {
    const visible = [...(state.tasks[p] || []), ...state.spaces.filter(s => s.members.some(m => m.principal === p)).flatMap(s => state.spaceTasks[s.id] || [])]
    if (!visible.some(t => t.session === session)) refuse('Task not found', 404)
    const turns = state.taskTurns[session] || []
    return { revision: turns.at(-1)?.revision, turns: turns.map(t => state.taskSteps[t.request] ? { ...t, steps: state.taskSteps[t.request] } : t) }
  },
  activity: (p) => ({ places: [{ kind: 'private', tasks: state.tasks[p] || [] },
    ...state.spaces.filter(s => s.members.some(m => m.principal === p)).map(s => ({ kind: 'space', name: s.name, role: roleIn(s, p), space: s.id, state: s.state, tasks: state.spaceTasks[s.id] || [] }))] }),
  memory_search: (p, { audience = 'organization' }) => ({ entries: memoryList(p, audience).map(({ document, ...e }) => e), next: null, space: memoryScope(p, audience) }),
  memory_read: (p, { audience = 'organization', id }) => {
    const e = memoryList(p, audience).find(e => e.id === id) || refuse('record not found in the authorized scope')
    return { id, format: 1, revision: e.revision, modified_at_ms: e.modified_at_ms, space: memoryScope(p, audience),
      state: { state: 'active', note: { title: e.title, summary: e.summary, document: e.document, kind: e.kind, provenance: e.provenance } } }
  },
  memory_write: (p, { audience, id, expected, request, at_ms, title, summary, document, kind, review }) => {
    if (audience === undefined) {
      if (kind !== 'preference' && expected != null) refuse('Name the audience of the note to edit')
      audience = kind === 'preference' ? 'personal' : 'organization'
    }
    const list = memoryList(p, audience, true), old = list.find(e => e.id === id)
    if ((old?.revision ?? null) !== (expected ?? null)) refuse('This memory changed since you opened it. Reload to see the newer version.')
    if (audience !== 'personal' && kind === 'preference') refuse('Preferences stay personal.')
    if (audience !== 'personal' && (!review?.evidence?.trim() || !review?.uncertainty?.trim())) refuse('Review the evidence and uncertainty before sharing.')
    const provenance = audience !== 'personal' ? { kind: 'member_review', principal: p, request, ...review } : { kind: 'user_statement', request }
    const entry = { id, title, summary, document, kind, modified_at_ms: at_ms, revision: (old?.revision || 0) + 1, provenance }
    if (old) list.splice(list.indexOf(old), 1, entry); else list.unshift(entry)
    return { id, request, revision: entry.revision, mutation_digest: 'm'.repeat(64), space: memoryScope(p, audience) }
  },
  memory_forget: (p, { audience, id, expected, request }) => {
    const list = memoryList(p, audience, true), old = list.find(e => e.id === id && e.revision === expected) || refuse('This memory changed since you opened it.')
    list.splice(list.indexOf(old), 1)
    return { id, request, revision: expected + 1, mutation_digest: 'm'.repeat(64), space: memoryScope(p, audience) }
  },
  space_learning: (p, { space, command }) => {
    const s = spaceOf(space, p), queue = s.learning ||= { revision: 0, candidates: {}, notes: [] }
    if (s.state !== 'open' || !roleIn(s, p)) refuse('Space unavailable.')
    const scope = { organization: 'personal', space: s.id, visibility: 'space' }
    if (command.op === 'notes') return { entries: queue.notes.map(({ document, ...entry }) => entry), next: null, space: scope }
    if (command.op === 'note') {
      const { id, revision, modified_at_ms, ...note } = queue.notes.find(n => n.id === command.id) || refuse('No note.')
      return { format: 1, id, space: scope, revision, modified_at_ms, state: { state: 'active', note } }
    }
    if (roleIn(s, p) !== 'contributor') refuse('Only contributors of an open space can review its suggestions.')
    if (command.op === 'read') return { revision: queue.revision, candidates: queue.candidates }
    if (command.op !== 'review') refuse('Unsupported space learning command in the mock.')
    if (command.revision !== queue.revision) refuse('revision conflict')
    const d = command.decision, c = queue.candidates[d.id] || refuse('record not found in the authorized scope')
    if (d.op === 'dismiss_learning') c.state = { status: 'dismissed', reason: d.reason }
    else {
      const id = `learn-${c.id}`, request = `learn-${c.id}`, review = { evidence: d.evidence, uncertainty: d.uncertainty }
      if (d.audience === 'organization') handlers.memory_write(p, { audience: 'organization', id, expected: null, request, at_ms: Date.now(), title: d.title, summary: d.summary, document: d.document, kind: 'reference', review })
      else queue.notes.unshift({ id, title: d.title, summary: d.summary, document: d.document, kind: 'reference', modified_at_ms: Date.now(), revision: 1, provenance: { kind: 'member_review', principal: p, request, ...review } })
      c.state = { status: 'saved', receipt: { id, request, revision: 1, mutation_digest: 'm'.repeat(64), space: d.audience === 'organization' ? memoryScope(p, 'organization') : scope } }
    }
    return { revision: ++queue.revision }
  },
  change: (p, { command }) => {
    if (!MEMBERS[p].owner) refuse('Only the server owner decides imported suggestions.')
    if (command.op === 'attention') {
      const item = state.attention[command.id] || refuse('record not found in the authorized scope'), d = command.decision
      item.state = d.kind === 'resolve' ? { status: 'resolved' } : d.kind === 'dismiss' ? { status: 'dismissed', reason: d.reason } : refuse('Unsupported attention decision in the mock.')
      return { ok: true, background_error: null }
    }
    const c = state.candidates[command.id] || refuse('record not found in the authorized scope')
    if (command.op === 'dismiss_learning') c.state = { status: 'dismissed', reason: command.reason }
    else if (command.op.startsWith('accept')) {
      const audience = command.audience || 'personal'
      handlers.memory_write(p, { audience, id: `learn-${c.id}`, expected: null, request: `learn-${c.id}`, at_ms: Date.now(), title: command.title, summary: command.summary, document: command.document,
        kind: 'reference', review: audience === 'personal' ? null : { evidence: command.evidence, uncertainty: command.uncertainty } })
      c.state = { status: 'saved' }
    } else refuse('Unsupported change in the mock.')
    return { ok: true, background_error: null }
  },
  // Worker only (Settings.ts keyed): OpenAI by API key beside the host's plan. The key is checked and never sent back.
  settings_sign_in: (p, { provider, key }) => openai(p, provider, () => {
    if (state.relay) return { state: 'pending', verification_url: 'https://auth.openai.com/codex/device', user_code: 'TEST-ONLY', poll_after_ms: 1500 }
    if (!/^sk-[!-~]{16,500}$/.test(key?.trim() || '')) return { state: 'failed', error: 'Enter an OpenAI API key.' }
    if (key.trim() !== OPENAI_KEY) return { state: 'failed', error: 'OpenAI did not accept this key.' }
    state.openai = true
  }),
  settings_sign_out: (p, { provider }) => openai(p, provider, () => { state.openai = false }),
  // A hosted Worker's Claude plan (Settings.ts control), when a test sets state.hostedPlan.
  settings: (p, { provider }) => provider === 'codex' ? openai(p, provider) : MEMBERS[p].owner && state.hostedPlan !== undefined ? { backend: 'claude', provider: 'claude', method: 'plan', subscription_selected: true,
    account: { state: state.hostedPlan ? 'authenticated' : 'signed_out', signed_in: state.hostedPlan }, credential_file: 'Sealed plan vault on this host', warning: 'Anthropic may not support subscription access through third-party clients, and it can restrict the account.',
    sign_in: { state: 'idle' }, chat_waiting: !state.hostedPlan, chat_error: null } : MEMBERS[p].owner ? { account: { signed_in: false }, backend: 'claude', chat_error: null, chat_waiting: false, credential_file: '/home/owner/.nanocode/claude.json', provider: 'claude',
    sign_in: { state: 'idle' }, subscription_selected: false, warning: 'Anthropic may not support Claude Pro or Max access through third-party clients, and it can restrict the account. Use an API key if that risk is unacceptable.' }
    : refuse('Only the owner manages model sign-in.', 403),
  // Worker only (GitHubPush.ts): the member's own GitHub connection for pushes.
  github: (p) => ({ available: true, login: state.github[p] ?? null }),
  github_disconnect: (p) => { delete state.github[p]; return { available: true, login: null } },
  // Worker only (Worker.ts teamApi): the owner's view of who signed in.
  teammate_sign_ins: (p) => {
    if (!MEMBERS[p].owner) refuse('Only the owner sees teammate sign-ins.', 403)
    const day = d => new Date(Date.now() - d * 86400000).toISOString().slice(0, 10)
    return { observed_since: state.signIns.observed_since, teammates: [
      { email: MEMBERS.maya.email, principal: 'maya', first_seen: day(20), last_seen: day(0) },
      { email: MEMBERS.sam.email, principal: 'sam', first_seen: day(12), last_seen: day(3) },
      { email: MEMBERS.newcomer.email, principal: 'newcomer', first_seen: null, last_seen: null }] }
  },
  // Owner only (team.rs): the starter procedure offer and its approval into organization memory.
  guidance_preview: (p, { id }) => MEMBERS[p].owner ? state.guidance[id] || refuse('record not found in the authorized scope') : refuse('access denied', 401),
  guidance_approve: (p, { approval, review, request, at_ms }) => {
    if (!MEMBERS[p].owner) refuse('access denied', 401)
    const offer = state.guidance[approval.id]
    if (offer?.status !== 'offer' || offer.approval.digest !== approval.digest) refuse('The procedure changed since this offer. Reload to review the new one.')
    const saved = handlers.memory_write(p, { audience: 'organization', id: approval.id, expected: null, request, at_ms, title: offer.proposed.title, summary: offer.proposed.summary,
      document: offer.proposed.document, kind: 'procedure', review })
    state.guidance[approval.id] = { status: 'unchanged' }
    return saved
  },
  // Worker only (Worker.ts teamChat): each private chat's default review. Only the owner's first chat has a proposal here.
  memory_review: (p, { session, command }) => {
    chatOf(p, session)
    const review = state.reviews[session] ||= { revision: 0, cursor: 0, attempts: 0, requests: 0, phase: { status: 'scheduled', due_ms: Date.now() + 900000, waiting: null }, pending: [], last_review: null, alarm_ms: null, group: null }
    if (command.op === 'read') return review
    if (command.revision !== review.revision) refuse('Memory review unavailable or refused. Read the current state before retrying.')
    const proposal = review.pending.find(x => x.id === command.id) || refuse('Memory review unavailable or refused. Read the current state before retrying.')
    if (command.op === 'edit') proposal.publication = { status: 'editing', copy: command.copy }
    else if (command.op === 'approve') {
      const copy = proposal.publication.copy || refuse('Memory review unavailable or refused. Read the current state before retrying.')
      if (copy.target && memoryList(p, copy.audience).find(e => e.id === copy.target.id)?.revision !== copy.target.revision)
        proposal.publication.conflict = true
      else {
        handlers.memory_write(p, { audience: copy.audience, id: copy.target?.id || `review-${proposal.id}`, expected: copy.target?.revision ?? null, request: `review-${proposal.id}`, at_ms: Date.now(), title: copy.title, summary: copy.summary,
          document: copy.document, kind: copy.kind, review: { evidence: copy.evidence, uncertainty: copy.uncertainty } })
        review.pending = review.pending.filter(x => x !== proposal)
      }
    } else if (command.op === 'dismiss') review.pending = review.pending.filter(x => x !== proposal)
    else refuse('Unsupported review command in the mock.')
    review.revision++
    return review
  },
  // Worker only (Worker.ts teamApi): the owner's connection sample; other members have none.
  connection_learning: (p, { control }) => {
    if (control.op === 'permissions') return { accounts: state.grants?.[p] || [], items: 10 }
    if (control.op === 'sample' && control.command.op === 'retain') {
      const accounts = state.grants?.[p] || []
      const index = accounts.findIndex(a => a.account === control.account && a.configuration === control.configuration)
      if (index < 0) refuse('Unknown account')
      accounts.splice(index, 1)
      return { status: 'quiet' }
    }
    const learning = MEMBERS[p].owner ? state.learning : { status: 'idle', revision: 0 }
    if (control.op === 'read') return learning
    if (control.revision !== learning.revision || learning.status !== 'review') refuse('Connection learning refused. Check the reviewed account, source learning switch, policy and revision.')
    if (control.op === 'edit_memory') learning.review.memory = { status: 'editing', copy: control.copy }
    else if (control.op === 'approve_memory') {
      const copy = learning.review.memory.copy || refuse('Connection learning refused. Check the reviewed account, source learning switch, policy and revision.')
      handlers.memory_write(p, { audience: 'personal', id: 'connection-sample', expected: null, request: 'connection-sample', at_ms: Date.now(), title: copy.title, summary: copy.summary,
        document: copy.document, kind: copy.kind, review: null })
      learning.review.memory = { status: 'saved' }
    } else refuse('Unsupported learning control in the mock.')
    learning.revision++
    return learning
  },
}

export async function answer(principal, request) {
  const problem = refusal(ops, request)
  if (problem) { refusals.push({ request, problem }); console.error(`contract: ${problem}`); return [400, { error: 'Invalid operation or fields' }] }
  const fault = faults.find(f => f.op === request.op && f.times !== 0)
  if (fault) { if (fault.times) fault.times--; return [fault.status || 409, { error: fault.error || 'The server refused this operation.' }] }
  const handler = handlers[request.op]
  if (!handler) return [409, { error: `The mock does not implement ${request.op}.` }]
  try { return [200, handler(principal, request)] } catch (error) { if (error instanceof Refused) return [error.status, { error: error.message }]; throw error }
}
export const control = { reset, refusals: () => refusals, edit: f => f(state), fail: f => faults.push({ times: 1, ...f }), deploy: () => { deploys++ } }

// The task changes the UI sends, as the server applies them: start, follow-up, answer, accept and cancel.
// Like the Worker, images ride only on a follow-up or an answer, and stand in for empty text.
function changeTask(p, task, revision, change, urls) {
  if (task.revision !== revision) refuse('revision conflict')
  if (urls?.length && !['followup', 'answer'].includes(change?.command)) refuse('Only a follow-up or an answer carries images.', 400)
  const ids = store(`thread/${task.session}`, urls), filled = ids.length === 1 ? 'Sent an image.' : `Sent ${ids.length} images.`
  if (ids.length && change.command === 'followup' && !change.message?.trim()) change = { ...change, message: filled }
  if (ids.length && change.command === 'answer' && !change.answer?.trim()) change = { ...change, answer: filled }
  const status = task.state.status, turns = state.taskTurns[task.session] ||= []
  // As the host's transcript: the person's own words and who said them, and no words for a start.
  const at = (prompt, s) => turns.push({ request: `t-${task.id}-${turns.length + 1}`, revision: revision + 1, prompt, sender: p, at_ms: Date.now(), state: s, ...withImages(ids) })
  const running = { status: 'running', process: 'p', stage: 'thinking', partial: '', steps: [] }
  if (change?.command === 'start') { if (status !== 'recorded') refuse('invalid input: only recorded tasks start'); task.state = { status: 'running', cause: { kind: 'start', started_by: p } }; at('', running) }
  else if (change?.command === 'followup' && status === 'waiting_for_input') {
    task.details.description += '\n\nAdditional context from ' + p + ' (question still open)\n' + change.message
  } else if (change?.command === 'followup') {
    if (!['running', 'reviewable', 'completed', 'waiting_for_action'].includes(status)) refuse('invalid input: this task takes no follow-up')
    task.state = { status: 'running', cause: { kind: 'user_followup', message: change.message, followed_by: p } }; at(change.message, running)
  } else if (change?.command === 'answer') {
    if (status !== 'waiting_for_input' || change.request !== task.state.request) refuse('invalid input: no such question')
    task.state = { status: 'running', cause: { kind: 'input_answered', question: task.state.question, answer: change.answer, answered_by: p } }; at(change.answer, running)
  } else if (change?.command === 'accept') { if (status !== 'reviewable') refuse('invalid input: only reviewable tasks accept'); task.state = { status: 'completed', summary: task.state.summary, accepted_by: p } }
  else if (change?.command === 'cancel') { if (!change.reason?.trim()) refuse('invalid input: task text cannot be empty'); task.state = { status: 'cancelled', reason: change.reason } }
  else refuse('Unknown task change.', 400)
  task.revision++
}
const json = (response, status, body) => response.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store' }).end(JSON.stringify(body))
const body = request => new Promise(resolve => { let data = ''; request.on('data', c => { data += c }); request.on('end', () => resolve(data)) })

export function serve(port = 0) {
  const server = http.createServer(async (request, response) => {
    const { pathname } = new URL(request.url, 'http://mock')
    if (pathname.startsWith('/__mock/')) {
      if (pathname === '/__mock/refusals') return json(response, 200, refusals)
      const input = JSON.parse((await body(request)) || '{}')
      if (pathname === '/__mock/reset') { reset(); return json(response, 200, { ok: true }) }
      if (pathname === '/__mock/fail') { control.fail(input); return json(response, 200, { ok: true }) }
      return json(response, 404, {})
    }
    if (request.method === 'POST' && pathname === '/api') {
      const token = (request.headers.authorization || '').replace(/^Bearer /, '')
      if (!Object.hasOwn(MEMBERS, token)) return json(response, 401, { error: 'Access expired.' })
      let op; try { op = JSON.parse(await body(request)) } catch (_) { return json(response, 400, { error: 'Invalid operation or fields' }) }
      const [status, reply] = await answer(token, op)
      return json(response, status, reply)
    }
    const image = request.method === 'GET' && images.get(pathname)
    if (image) return response.writeHead(200, { 'content-type': image.type, 'cache-control': 'private, max-age=86400', 'x-content-type-options': 'nosniff' }).end(image.bytes)
    // The Worker serves every top-level .html, .css and .js file in apps/ui by name (host/ui.mjs).
    const name = pathname === '/' ? 'index.html' : pathname.slice(1)
    if (request.method !== 'GET' || !/^[a-z0-9-]+\.(html|css|js)$/.test(name) || !(await readdir(ui)).includes(name)) return response.writeHead(404).end()
    response.writeHead(200, { 'content-type': `${TYPES[name.split('.').pop()]}; charset=utf-8`, 'cache-control': 'no-store', 'x-content-type-options': 'nosniff',
      'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'" })
    const text = (await readFile(new URL(name, ui), 'utf8')).replace('<meta name="commit" content="">', `<meta name="commit" content="${COMMIT}">`)
    response.end(text + (name === 'app.js' && deploys ? `\n// deploy ${deploys}\n` : ''))
  })
  return new Promise(resolve => server.listen(port, '127.0.0.1', () => resolve(server)))
}

if (import.meta.url === `file://${process.argv[1]}`) {
  const server = await serve(Number(process.argv[2] || 8791)), origin = `http://127.0.0.1:${server.address().port}`
  console.log(`Mock server: ${origin}/#token=owner\nAs a member: ${origin}/#token=maya (sam is a viewer, newcomer has nothing yet)`)
}
