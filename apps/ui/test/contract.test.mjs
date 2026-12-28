// Keeps the mock honest. Requests: every op the UI sends, and every nested command, is a variant of the Rust enum that
// parses it. Replies: every mock reply fits the shape recorded from the real local API (record.mjs), turn states match the
// Rust `TurnState`, and the few fields only the hosted Worker adds are named in Worker.ts. Run: node --test.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { WORKER_FIELDS, operations, rustFields, rustOps, workerSource } from './contract.mjs'
import { misfits } from './shapes.mjs'
import { answer, control } from './mock.mjs'

const root = new URL('../../../', import.meta.url), read = path => readFileSync(new URL(path, root), 'utf8')
const shapes = JSON.parse(readFileSync(new URL('recorded-shapes.json', import.meta.url), 'utf8'))
const ops = operations()
// Nested commands the UI sends inside `change`, `memory_review`, `connection_learning`, `space_learning` and `conversation_question`.
const nested = { ...rustOps(read('crates/core/harness/src/records/store/clock.rs'), 'Command'),
  ...rustOps(read('crates/core/harness/src/conversation/queue.rs'), 'QueueCommand'),
  ...rustOps(read('crates/runtime/team/src/api/team/standing.rs'), 'Control'),
  ...rustOps(read('crates/runtime/team/src/api/backend.rs'), 'SpaceWriter'), ...rustOps(read('crates/core/harness/src/records/types.rs'), 'Command'), ...rustOps(read('crates/runtime/harness/src/memory/hosted.rs'), 'Control'),
  ...rustOps(read('crates/runtime/team/src/api/team/attention.rs'), 'Control'),
  ...rustOps(read('crates/runtime/team/src/api/team/learning.rs'), 'Control'), ...rustOps(read('crates/runtime/team/src/api/backend.rs'), 'SpaceLearning'),
  ...rustOps(read('crates/core/harness/src/conversation/questions.rs'), 'Command') }
const conversation = read('crates/core/harness/src/conversation.rs')
const turnStates = rustOps(conversation, 'TurnState'), stopReasons = Object.keys(rustOps(conversation, 'StopReason')), stages = Object.keys(rustOps(conversation, 'Stage'))
const turnFields = rustFields(conversation, 'Turn')
const correctionSource = read('crates/core/harness/src/conversation/corrections.rs')
const correctionFields = rustFields(correctionSource, 'Correction'), correctionStatuses = Object.keys(rustOps(correctionSource, 'CorrectionStatus'))
const refusals = Object.keys(rustOps(read('crates/core/harness/src/spaces.rs'), 'Refusal'))

// Fields the credential-free local server cannot produce, with the source line that adds each.
const HOSTED = {
  'activity.places[].tasks[].origin': ['null|string', 'crates/runtime/team/src/api/activity.rs', '"origin":origins.get(&summary.id)'],
  'snapshot.member.email': ['string', 'apps/cloudflare/host/Worker.ts', 'snapshot.member.email = who.email'],
  'snapshot.foreground.backend': ['string', 'apps/cloudflare/host/Worker.ts', 'foreground = { enabled: true, backend'],
  'snapshot.foreground.model': ['string', 'apps/cloudflare/host/Worker.ts', 'foreground = { enabled: true, backend: Model.providerOf(roles.chat), model'],
  'conversation.host.backend': ['string', 'apps/cloudflare/host/Worker.ts', 'enabled: true, backend: setup.provider, model: (result.host.routing as { model: string } | undefined)?.model ?? setup.model,'],
  'conversation.host.model': ['string', 'apps/cloudflare/host/Worker.ts', 'enabled: true, backend: setup.provider, model: (result.host.routing as { model: string } | undefined)?.model ?? setup.model,'],
  'snapshot.models': ['object', 'apps/cloudflare/host/Worker.ts', 'snapshot.models = { available: await Model.available('],
  'snapshot.models.available': ['array', 'apps/cloudflare/host/Worker.ts', "snapshot.models = { available: await Model.available(env, who.principal === 'owner')"],
  'snapshot.models.personal': ['boolean', 'apps/cloudflare/host/Worker.ts', 'env.CHATGPT_RELAY && { personal: true }'],
  'snapshot.models.providers': ['array', 'apps/cloudflare/host/Worker.ts', 'roles, providers: Model.providers(env) }'],
  'snapshot.models.providers[]': ['string', 'apps/cloudflare/host/Model.ts', "export function providers(env: Env): PlanTransport.Route['provider'][]"],
  'snapshot.models.available[]': ['string', 'apps/cloudflare/host/Model.ts', 'export async function available(env: Env, owner: boolean): Promise<string[]>'],
  'snapshot.models.roles': ['object', 'apps/cloudflare/host/Model.ts', 'export type Roles = { chat: string; decision: string; hand: string }'],
  'snapshot.models.roles.chat': ['string', 'apps/cloudflare/host/Model.ts', 'export type Roles = { chat: string; decision: string; hand: string }'],
  'snapshot.models.roles.decision': ['string', 'apps/cloudflare/host/Model.ts', 'export type Roles = { chat: string; decision: string; hand: string }'],
  'snapshot.models.roles.hand': ['string', 'apps/cloudflare/host/Model.ts', 'export type Roles = { chat: string; decision: string; hand: string }'],
  'space_messages.messages[].images': ['array?', 'apps/cloudflare/host/Worker.ts', 'Images.label((reply.ok as { messages: { request: string }[] }).messages'],
  'space_messages.messages[].images[]': ['string', 'apps/cloudflare/host/Images.ts', 'export function label(messages: { request: string; images?: string[] }[]'],
  'conversation.host.turns_remaining': ['number', 'apps/cloudflare/host/Worker.ts', 'turns_remaining: Math.max'],
  'conversation.host.active': ['null|object', 'apps/local/src/service/conversation.rs', '"active":self.active'],
  'conversation_send': ['object', 'apps/cloudflare/host/Worker.ts', "json(200, { request, accepted: true, replayed: false })"],
  'conversation_send.request': ['string', 'apps/cloudflare/host/Worker.ts', "json(200, { request, accepted: true, replayed: false })"],
  'conversation_send.accepted': ['boolean', 'apps/cloudflare/host/Worker.ts', "json(200, { request, accepted: true, replayed: false })"],
  'conversation_send.replayed': ['boolean', 'apps/cloudflare/host/Worker.ts', "json(200, { request, accepted: true, replayed: false })"],
  'teammate_sign_ins': ['object', 'apps/cloudflare/host/Worker.ts', "op === 'teammate_sign_ins'"],
  'teammate_sign_ins.observed_since': ['string', 'apps/cloudflare/host/Worker.ts', 'observed_since: since'],
  'teammate_sign_ins.teammates': ['array', 'apps/cloudflare/host/Worker.ts', 'teammates: teammates(env)'],
  'teammate_sign_ins.teammates[]': ['object', 'apps/cloudflare/host/Worker.ts', '({ email, principal, first_seen'],
  'teammate_sign_ins.teammates[].email': ['string', 'apps/cloudflare/host/Worker.ts', '({ email, principal, first_seen'],
  'teammate_sign_ins.teammates[].principal': ['string', 'apps/cloudflare/host/Worker.ts', '({ email, principal, first_seen'],
  'teammate_sign_ins.teammates[].first_seen': ['null|string', 'apps/cloudflare/host/Worker.ts', 'first_seen: days[email]?.first ?? null'],
  'teammate_sign_ins.teammates[].last_seen': ['null|string', 'apps/cloudflare/host/Worker.ts', 'last_seen: days[email]?.last ?? null'],
}
// Legacy suggestions can carry a model inference which the credential-free local server cannot produce.
for (const [field, types] of [['', 'object'], ['.summary', 'string'], ['.document', 'string'], ['.uncertainty', 'string']])
  HOSTED[`space_learning.candidates.*.inference${field}`] = [types, 'crates/core/harness/src/records/types.rs', field ? `pub ${field.slice(1)}: String,` : 'pub inference: Option<LearningInference>,']
for (const op of ['github', 'github_disconnect'])
  Object.assign(HOSTED, { [op]: ['object', 'apps/cloudflare/host/GitHubPush.ts', 'return { available: true, login: null }'],
    [`${op}.available`]: ['boolean', 'apps/cloudflare/host/GitHubPush.ts', 'return { available: true, login: null }'],
    [`${op}.login`]: ['null|string', 'apps/cloudflare/host/GitHubPush.ts', 'login: (await read(principal))?.login ?? null'] })
for (const op of ['conversation_stop', 'space_stop'])
  Object.assign(HOSTED, { [op]: ['object', 'apps/cloudflare/host/Worker.ts', 'json(200, { stop_requested: true, request })'],
    [`${op}.stop_requested`]: ['boolean', 'apps/cloudflare/host/Worker.ts', 'json(200, { stop_requested: true, request })'],
    [`${op}.request`]: ['string', 'apps/cloudflare/host/Worker.ts', 'json(200, { stop_requested: true, request })'] })
const PIXEL = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAACAQMAAACnuvRZAAAAA1BMVEUiqmZsij9aAAAADElEQVQI12NgYGAAAAAEAAEnNCcKAAAAAElFTkSuQmCC'
const expected = { ...shapes, ...Object.fromEntries(Object.entries(HOSTED).map(([path, [types]]) => [path, types])) }

test('every op and nested command the UI sends exists in the Rust enums', () => {
  const sent = new Set()
  for (const file of readdirSync(new URL('../', import.meta.url)).filter(f => f.endsWith('.js')))
    for (const [, op] of read(`apps/ui/${file}`).matchAll(/\{\s*op:\s*'(\w+)'/g)) sent.add(op)
  const connection = read('apps/cloudflare/host/DirectoryObject.ts')
  const learning = ['sample', 'permissions', 'retain']
  for (const op of learning) assert.ok(connection.includes("op === '" + op + "'"))
  const unknown = [...sent].filter(op => !ops[op] && !nested[op] && !learning.includes(op))
  assert.deepEqual(unknown, [], `ops the server would refuse: ${unknown.join(', ')}`)
  for (const op of ['standing', 'standing_list', 'teammate_sign_ins', 'attention', 'connection_learning', 'memory_review', 'model_roles', 'github', 'github_disconnect', 'conversation_question', 'conversation_steer', 'conversation_promote_now', 'conversation_queue', 'space_question']) assert.match(workerSource(), new RegExp(`op === '${op}'`), `${op} left Worker.ts`)
})

test('private continuation previews and bindings carry the Rust source evidence', async () => {
  control.reset()
  const branch = read('crates/core/harness/src/conversation/branch.rs'), recovery = read('crates/core/harness/src/conversation/recovery.rs')
  const check = (value, source, name) => assert.deepEqual(Object.keys(value).sort(), rustFields(source, name).required.sort())
  const call = async request => { const [status, value] = await answer('owner', request); assert.equal(status, 200); return value }
  const { session, role } = (await call({ op: 'sessions' })).entries[0]
  control.edit(s => {
    const turns = s.chats.owner[0].turns
    turns[0].corrections[0].status = 'model_input'
    turns.at(-1).state = { status: 'interrupted', partial: '', reason: 'request_too_large' }
  })
  const { conversation: { turns, revision } } = await call({ op: 'conversation', session })
  for (const op of ['conversation_branch', 'conversation_recovery']) {
    assert.ok(workerSource().includes("op === '" + op + "'"))
    const { session: destination } = await call({ op: 'session_new', role, previous: session })
    const command = op === 'conversation_branch' ? { destination, revision, request: turns[0].request }
      : { destination, revision, request: turns.at(-1).request, attachments: [], artifacts: [] }
    const preview = await call({ op, session, command })
    await call({ op, session, command: { ...command, digest: preview.digest } })
    const { conversation: { binding, turns: child } } = await call({ op: 'conversation', session: destination })
    assert.deepEqual(child, [])
    if (op === 'conversation_branch') {
      const { transcript, ...point } = preview.branch
      check(point, branch, 'Branch')
      assert.deepEqual(binding.branch, point)
      assert.equal(transcript.at(-1).content, turns[0].state.answer)
    } else {
      check(preview.recovery, recovery, 'CleanHandoff')
      check(preview.recovery.evidence, recovery, 'RecoveryEvidence')
      check(preview.recovery.evidence.recent.at(-1), recovery, 'Excerpt')
      assert.deepEqual(binding.recovery, preview.recovery)
    }
  }
})

test('fields only the hosted Worker adds or takes are still in its source', () => {
  for (const [path, [, file, snippet]] of Object.entries(HOSTED)) assert.ok(read(file).includes(snippet), `${path}: "${snippet}" is no longer in ${file}`)
  for (const [op, fields] of Object.entries(WORKER_FIELDS))
    for (const [field, snippet] of fields) assert.ok(workerSource().includes(snippet), `${op}.${field}: "${snippet}" is no longer in Worker.ts`)
})

// One turn or space reply against the Rust types. Returns problems.
function turnState(state, where, reply = false) {
  // A mention its host has not opened yet, one waiting for the reply before it, and a message the agent has yet to read,
  // is still considering or chose to stay quiet about carry no fields (api/spaces.rs).
  if (reply && ['starting', 'queued', 'pending', 'considering', 'considered'].includes(state.status)) return Object.keys(state).length === 1 ? [] : [`${where}: ${JSON.stringify(state)}`]
  if (reply && state.status === 'unavailable') return Object.keys(state).every(k => ['status', 'reason'].includes(k)) && refusals.includes(state.reason) ? [] : [`${where}: ${JSON.stringify(state)}`]
  // A running space reply carries its stage and partial text (api/spaces.rs), and the Worker adds any pending question (SpaceAgent.settle).
  const variant = turnStates[state.status], fields = reply && state.status === 'running' ? ['stage', 'partial', 'question'] : variant ? [...variant.required, ...variant.optional] : null
  if (!fields) return [`${where}: unknown status ${state.status}`]
  const keys = Object.keys(state).filter(k => k !== 'status').sort()
  // Rust leaves out an empty optional field, such as `suggestions`.
  const required = reply && state.status === 'running' ? ['stage', 'partial'] : variant.required
  const problems = required.every(k => keys.includes(k)) && keys.every(k => fields.includes(k)) ? [] : [`${where}: ${state.status} has ${keys}, Rust has ${fields}`]
  if (state.reason && !stopReasons.includes(state.reason)) problems.push(`${where}: reason ${state.reason}`)
  if (state.stage && !stages.includes(state.stage)) problems.push(`${where}: stage ${state.stage}`)
  return problems
}

test('heartbeat history and owner state use the Rust receipt fields', async () => {
  control.reset()
  const work = read('crates/core/harness/src/organization/store/work.rs')
  const result = rustFields(work, 'AttentionResult'), outcomes = rustOps(work, 'Outcome')
  const [status, page] = await answer('maya', { op: 'organization_work', before: null })
  assert.equal(status, 200)
  assert.deepEqual(Object.keys(page).sort(), rustFields(work, 'WorkPage').required.sort())
  assert.ok(page.attention.length)
  for (const check of page.attention) {
    assert.deepEqual(Object.keys(check).sort(), result.required.sort())
    assert.ok(outcomes[check.outcome])
  }
  const [code, state] = await answer('owner', { op: 'attention', control: { op: 'read' } })
  assert.equal(code, 200)
  const source = read('crates/runtime/team/src/api/team/attention.rs')
  const body = source.slice(source.indexOf('fn status(&self)'), source.indexOf('fn dismiss_findings('))
  const { setup, ...receipt } = state
  for (const field of Object.keys(receipt)) assert.ok(body.includes(`"${field}":`), field)
  assert.ok(read('apps/cloudflare/host/DirectoryObject.ts').includes('setup: await Attention.setup('))
  assert.deepEqual(Object.keys(setup).sort(), ['automatic', 'defaults', 'model', 'source'])
  const policy = read('apps/cloudflare/host/Host.ts').match(/export const attentionPolicy = (.*)/)[1]
  for (const key of Object.keys(setup.defaults)) assert.ok(policy.includes(`${key}:`), key)
  assert.equal(state.last.at_ms, page.attention[0].at_ms)
  assert.equal(state.last.outcome, page.attention[0].outcome)
})

test('mock replies fit the real server', async () => {
  control.reset()
  const problems = [], replies = []
  const call = async (member, op) => { const [status, body] = await answer(member, op); replies.push([status === 200 ? op.op : 'error', structuredClone(body)]); return body }
  const spacesOf = async m => (await call(m, { op: 'snapshot' })).spaces
  for (const member of ['owner', 'maya', 'sam', 'newcomer']) {
    for (const space of await spacesOf(member)) {
      await call(member, { op: 'space_send', space: space.id, request: `${member}-${space.id}`, text: '@agent check the plan', images: [PIXEL] })
      await call(member, { op: 'space_messages', space: space.id, after: null })
    }
    const fresh = await call(member, { op: 'session_new', role: 'executive', previous: null })
    await call(member, { op: 'session_create', session: fresh.session, role: 'executive', previous: null, digest: fresh.digest })
    await call(member, { op: 'conversation_send', session: fresh.session, request: `${member}-r`, prompt: 'hello', after: null, acknowledge: null, images: [PIXEL] })
    for (const { session } of (await call(member, { op: 'sessions' })).entries) await call(member, { op: 'conversation', session })
    await call(member, { op: 'conversation_stop', session: fresh.session, request: `${member}-r` })
    for (const op of ['workflows', 'activity', 'settings', 'teammate_sign_ins', 'github', 'github_disconnect']) await call(member, { op })
    for (const audience of ['personal', 'organization']) {
      const page = await call(member, { op: 'memory_search', audience, query: '', after: null })
      for (const e of page.entries || []) await call(member, { op: 'memory_read', audience, id: e.id })
    }
  }
  const space = (await spacesOf('owner'))[0]
  await call('owner', { op: 'space_stop', space: space.id, request: `owner-${space.id}` })
  await call('owner', { op: 'space_create', name: 'Ops', goal: 'Keep the lights on' })
  await call('owner', { op: 'space_member', space: space.id, principal: 'newcomer', role: 'viewer' })
  const owned = (await call('owner', { op: 'sessions' })).entries[0].session
  await call('owner', { op: 'archive_session', session: owned, archived: true })
  await call('owner', { op: 'archive_task', id: 'vendor-list', archived: true })
  await call('maya', { op: 'archive_task', space: space.id, id: 'venue', archived: true })
  await call('owner', { op: 'delete_session', session: owned })
  const board = (await spacesOf('owner')).find(s => s.id !== space.id)
  const archived = await call('owner', { op: 'archive_space', id: board.id, revision: board.revision, archived: true })
  await call('owner', { op: 'delete_space', id: board.id, revision: archived.revision })
  const written = await call('owner', { op: 'memory_write', audience: 'personal', id: 'n1', expected: null, request: 'n1', at_ms: 1, title: 'T', summary: 'S', document: 'D', kind: 'reference', review: null })
  await call('owner', { op: 'memory_forget', audience: 'personal', id: 'n1', expected: written.revision, request: 'n1-f', at_ms: 2 })
  await call('owner', { op: 'change', revision: 5, command: { op: 'accept_learning', id: 'c-handbook-1', title: 'T', summary: 'S', document: 'D' } })
  const queue = await call('maya', { op: 'space_learning', space: space.id, command: { op: 'read' } })
  for (const c of Object.values(queue.candidates)) await call('maya', { op: 'space_learning', space: space.id, command: { op: 'review', revision: queue.revision,
    decision: { op: 'accept_shared_learning', id: c.id, audience: 'space', title: 'T', summary: 'S', document: 'D', evidence: 'E', uncertainty: 'U' } } })
  await call('maya', { op: 'space_learning', space: space.id, command: { op: 'read' } })
  const notes = await call('maya', { op: 'space_learning', space: space.id, command: { op: 'notes', after: null } })
  await call('sam', { op: 'space_learning', space: space.id, command: { op: 'note', id: notes.entries[0].id } })
  await call('owner', { op: 'nonexistent' })

  for (const [op, body] of replies) {
    for (const [i, t] of (body.conversation?.turns || []).entries()) {
      // The Worker adds `images` to a turn that has any (Images.label in Worker.ts).
      if (t.images && !(Array.isArray(t.images) && t.images.every(id => typeof id === 'string'))) problems.push(`conversation turn ${i}: images ${JSON.stringify(t.images)}`)
      const keys = Object.keys(t).filter(k => k !== 'images')
      if (!turnFields.required.every(k => keys.includes(k)) || !keys.every(k => turnFields.required.includes(k) || turnFields.optional.includes(k)))
        problems.push(`conversation turn ${i}: ${keys}, Rust Turn has ${turnFields.required} and optional ${turnFields.optional}`)
      // Rust leaves out an empty list, so a turn never carries `corrections: []`.
      if ('corrections' in t && !(Array.isArray(t.corrections) && t.corrections.length)) problems.push(`conversation turn ${i}: corrections ${JSON.stringify(t.corrections)}`)
      for (const c of t.corrections || [])
        if (Object.keys(c).sort().join() !== [...correctionFields.required].sort().join() || !correctionStatuses.includes(c.status))
          problems.push(`conversation turn ${i}: correction ${JSON.stringify(c)}, Rust Correction has ${correctionFields.required}`)
      problems.push(...turnState(t.state, `conversation turn ${i}`))
    }
    if (body.conversation) body.conversation.turns = []
    for (const m of body.messages || []) if (m.reply) { problems.push(...turnState(m.reply, `space reply ${m.request}`, true)); delete m.reply }
    problems.push(...misfits(expected, body, op))
  }
  control.reset()
  assert.deepEqual([...new Set(problems)], [])
  assert.ok(replies.some(([op]) => op === 'error'), 'refusals were exercised')
})

test('the mock refuses what the server refuses', async () => {
  for (const op of [{ op: 'snapshot', principal: 'owner' }, { op: 'space_send', space: 'x', text: 'hi' }, { op: 'made_up' }]) {
    const [status, body] = await answer('owner', op)
    assert.deepEqual([status, body], [400, { error: 'Invalid operation or fields' }], JSON.stringify(op))
  }
  assert.equal(control.refusals().length, 3)
  control.reset()
})

test('memory defaults and shared review match the team API', async () => {
  control.reset()
  try {
    const note = { op: 'memory_write', id: 'scope-check', expected: null, request: 'note', at_ms: 1, title: 'T', summary: 'S', document: 'D', kind: 'reference' }
    assert.equal((await answer('owner', { ...note, audience: null }))[0], 400)
    assert.equal((await answer('owner', note))[0], 409)
    const reviewed = { ...note, review: { evidence: 'Reviewed', uncertainty: 'Recheck' } }
    assert.equal((await answer('maya', reviewed))[0], 409)
    assert.equal((await answer('owner', reviewed))[1].space.visibility, 'organization')
    assert.equal((await answer('owner', { ...reviewed, expected: 1, request: 'edit' }))[0], 409)
    assert.equal((await answer('owner', { ...note, request: 'preference', kind: 'preference' }))[1].space.visibility, 'personal')
    assert.equal((await answer('maya', { op: 'memory_read', id: note.id }))[1].space.visibility, 'organization')
  } finally {
    control.reset()
  }
})
