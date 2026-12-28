// Records the shape of each API reply the UI reads, from the local server, into recorded-shapes.json.
// Usage: node apps/ui/test/record.mjs [--check]. Needs target/debug/remorse-local (scripts/serve or scripts/check builds it).
// --check fails when the server's replies no longer match the committed file, so `scripts/check` catches drift.
// The server runs without model credentials, so it records no agent reply text; see docs/CLIENT.md#test-the-ui-without-rust.
import { spawn } from 'node:child_process'
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, existsSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { collect, finish } from './shapes.mjs'

const root = new URL('../../../', import.meta.url).pathname, out = new URL('recorded-shapes.json', import.meta.url)
const check = process.argv.includes('--check')
mkdirSync(join(root, 'output'), { recursive: true })
const state = mkdtempSync(join(root, 'output', 'ui-record-'))
const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('REMORSE_CHAT_') && !['ANTHROPIC_API_KEY', 'LIVE_AUTHORIZE'].includes(k)))
const server = spawn(join(root, 'target/debug/remorse-local'), ['serve', state], { env, stdio: 'ignore' })
const sleep = ms => new Promise(r => setTimeout(r, ms))
for (let i = 0; !existsSync(join(state, 'local-url.txt')); i++) { if (i > 600 || server.exitCode !== null) throw new Error('local server did not start'); await sleep(50) }
const url = new URL(readFileSync(join(state, 'local-url.txt'), 'utf8').trim()), owner = new URLSearchParams(url.hash.slice(1)).get('token')

const collected = {}
async function api(token, op, { record = true, status = 200 } = {}) {
  const response = await fetch(new URL('/api', url), { method: 'POST', headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', origin: url.origin }, body: JSON.stringify(op) })
  const body = await response.json()
  if (response.status !== status) throw new Error(`${op.op}: ${response.status} ${JSON.stringify(body).slice(0, 300)}`)
  if (record) collect(collected, body, status === 200 ? op.op : 'error')
  return body
}

try {
  const as = { owner }
  // A member besides the owner, as on a shared host.
  let team = await api(owner, { op: 'team' })
  await api(owner, { op: 'team_set', revision: team.revision, principal: 'maya', membership: { status: 'active', project: 'executive', project_access: 'write', organization_access: 'read' } })
  team = await api(owner, { op: 'team' })
  // Active but in no space, so space managers see them as someone to add.
  await api(owner, { op: 'team_set', revision: team.revision, principal: 'lee', membership: { status: 'active', project: 'executive', project_access: 'read', organization_access: 'read' } })
  team = await api(owner, { op: 'team' })
  as.maya = (await api(owner, { op: 'team_invite', revision: team.revision, principal: 'maya' }, { record: false })).token
  // Display names: the owner keeps one; maya sets one and clears it.
  await api(owner, { op: 'profile_set', name: 'Olivia Park' })
  await api(as.maya, { op: 'profile_set', name: 'Maya' })
  await api(as.maya, { op: 'profile_set', name: ' ' })

  // A document whose import suggests a memory, then saved memories in two audiences.
  const snap = await api(owner, { op: 'snapshot', format: 'records' })
  await api(owner, { op: 'change', revision: snap.records.revision, command: { op: 'import', id: 'handbook', title: 'Handbook', content: '# Review procedure\nCheck current records before changing them.\n- [ ] Review the latest record' } })
  const note = (audience, id, kind) => ({ op: 'memory_write', audience, id, expected: null, request: `${id}-write`, at_ms: 1700000000000, title: id, summary: 'Reusable operating knowledge', document: 'Details', kind,
    review: audience === 'personal' ? null : { evidence: 'Reviewed operating procedure', uncertainty: 'Point in time' } })
  await api(owner, note('personal', 'tone', 'preference'))
  await api(owner, note('organization', 'release-rule', 'procedure'))
  for (const audience of ['personal', 'organization']) await api(owner, { op: 'memory_search', audience, query: '', after: null })
  await api(as.maya, { op: 'memory_search', audience: 'project', query: '', after: null })
  await api(as.maya, note('project', 'checklist', 'procedure'))
  for (const [audience, id] of [['personal', 'tone'], ['organization', 'release-rule'], ['project', 'checklist']]) await api(owner, { op: 'memory_read', audience, id })
  await api(owner, note('personal', 'scratch', 'reference'))
  await api(owner, { op: 'memory_forget', audience: 'personal', id: 'scratch', expected: 1, request: 'scratch-forget', at_ms: 1700000000001 })

  // A space with a member, people's messages and an @agent mention the server cannot answer without a model.
  const space = await api(owner, { op: 'space_create', name: 'Launch', goal: 'Ship the launch' })
  await api(owner, { op: 'space_member', space: space.id, principal: 'maya', role: 'contributor' })
  await api(owner, { op: 'space_send', space: space.id, request: 'r1', text: 'Morning @maya' })
  await api(as.maya, { op: 'space_send', space: space.id, request: 'r2', text: 'On it @owner' })
  await api(as.maya, { op: 'space_send', space: space.id, request: 'r3', text: '@agent summarize the plan' })
  for (const token of [owner, as.maya]) await api(token, { op: 'space_messages', space: space.id, after: null })
  await api(owner, { op: 'space_messages', space: space.id, after: 1 })
  // Space suggestions: two selected posts, one saved to the space's notes and one left to review.
  const learn = (token, command) => api(token, { op: 'space_learning', space: space.id, command })
  for (const [seq, request] of [[1, 'r1'], [2, 'r2']]) await learn(owner, { op: 'propose', revision: (await learn(owner, { op: 'read' })).revision, seq, request })
  const queue = await learn(as.maya, { op: 'read' })
  const picked = Object.values(queue.candidates).find(c => c.source.startsWith('message-2-'))
  await learn(as.maya, { op: 'review', revision: queue.revision, decision: { op: 'accept_shared_learning', id: picked.id, audience: 'project', title: 'Press list',
    summary: 'Maya owns the press list', document: picked.excerpt, evidence: 'Said in Launch', uncertainty: 'Point in time' } })
  for (const token of [owner, as.maya]) { await learn(token, { op: 'read' }); await learn(token, { op: 'notes', after: null }) }
  const viewing = await api(owner, { op: 'space_create', name: 'Board', goal: 'Read only' })
  await api(owner, { op: 'space_member', space: viewing.id, principal: 'maya', role: 'viewer' })

  // A private chat. Without a model the server records no turns, but the chat and its reply envelope are real.
  for (const token of [owner, as.maya]) {
    const review = await api(token, { op: 'session_new', role: 'executive', previous: null })
    await api(token, { op: 'session_create', session: review.session, role: 'executive', previous: null, digest: review.digest })
    await api(token, { op: 'conversation', session: review.session })
    await api(token, { op: 'archive_session', session: review.session, archived: true })
    await api(token, { op: 'sessions' })
  }
  // Archive and delete: a private chat, and a space its owner archives, reopens and deletes.
  const doomed = await api(owner, { op: 'session_new', role: 'executive', previous: null }, { record: false })
  await api(owner, { op: 'session_create', session: doomed.session, role: 'executive', previous: null, digest: doomed.digest }, { record: false })
  await api(owner, { op: 'delete_session', session: doomed.session })
  const scratch = await api(owner, { op: 'space_create', name: 'Scratch', goal: 'Deleted' }, { record: false })
  const archived = await api(owner, { op: 'archive_space', id: scratch.id, revision: scratch.revision, archived: true })
  const reopened = await api(owner, { op: 'archive_space', id: scratch.id, revision: archived.revision, archived: false })
  await api(owner, { op: 'delete_space', id: scratch.id, revision: reopened.revision })

  // Private tasks in several lifecycle states, for Activity.
  const task = (token, command) => api(token, { op: 'tasks', command }, { record: false })
  const step = async (id, change) => task(owner, { command: 'change', id, revision: (await task(owner, { command: 'read', id })).revision, change })
  for (const id of ['recorded', 'asking', 'review', 'done', 'cancelled'])
    await task(owner, { command: 'create', id, role: 'executive', details: { title: id, rationale: 'Why it matters', description: 'Imported evidence only.' } })
  for (const id of ['asking', 'review', 'done']) await step(id, { command: 'start' })
  await step('asking', { command: 'request_input', request: 'q1', message: 'Which date?' })
  for (const id of ['review', 'done']) await step(id, { command: 'outcome', summary: 'Drafted the brief' })
  await step('done', { command: 'accept' })
  await step('cancelled', { command: 'cancel', reason: 'Folded into another task' })
  await api(owner, { op: 'archive_task', id: 'done', archived: true })
  await api(owner, { op: 'sweep' }, { record: false })

  const flows = await api(owner, { op: 'workflows' })
  const toggle = flows.workflows.find(w => w.control.kind === 'toggle')
  if (toggle) await api(owner, { op: 'workflow_set', id: toggle.id, enabled: !toggle.control.enabled, revision: toggle.control.revision })
  await api(owner, { op: 'workflows' })
  await api(owner, { op: 'organization_work', before: null })
  for (const token of [owner, as.maya]) { await api(token, { op: 'activity' }); await api(token, { op: 'snapshot', format: 'records' }) }
  await api(owner, { op: 'settings' }, { status: 200 }).catch(() => null)

  // Refusals: the UI shows `error`.
  await api(owner, { op: 'conversation_send', session: 'not-a-chat', request: 'x', prompt: 'hi', after: null, acknowledge: null }, { status: 409 })
  await api(owner, { op: 'nonexistent' }, { status: 400 })
} finally { server.kill() }
rmSync(state, { recursive: true, force: true })

const shapes = finish(collected), text = `${JSON.stringify(shapes, null, 1)}\n`
if (!check) { writeFileSync(out, text); console.log(`Recorded ${Object.keys(shapes).length} field paths to ${out.pathname}`) }
else if (readFileSync(out, 'utf8') !== text) {
  const before = JSON.parse(readFileSync(out, 'utf8')), lines = []
  for (const k of new Set([...Object.keys(before), ...Object.keys(shapes)])) if (before[k] !== shapes[k]) lines.push(`${k}: ${before[k] ?? 'absent'} -> ${shapes[k] ?? 'absent'}`)
  console.error(`The local API replies changed shape. Run node apps/ui/test/record.mjs, then update the mock fixtures:\n${lines.join('\n')}`)
  process.exit(1)
} else console.log('Local API replies match apps/ui/test/recorded-shapes.json')
