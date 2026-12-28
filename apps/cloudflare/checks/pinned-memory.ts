import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { spawnSync } from 'node:child_process'
import * as Engine from '../src/Engine.ts'

const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/pinned-memory-'))
const Module = WebAssembly.Module as unknown as new (bytes: Uint8Array) => WebAssembly.Module
const module = new Module(await Fs.readFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm')))
const db = new DatabaseSync(':memory:')
const limits = { page_items: 1, request_bytes: 2097152, result_bytes: 2097152, state_bytes: 2097152, tool_output_tokens: 4096 }
const engine = Engine.create({ module, limits, sql: { transaction(_kind, _operation, statements) {
  return statements.map(([query, ...params]) => {
    const statement = db.prepare(query.replace(/\$([0-9]+)/g, '?$1'))
    statement.setReturnArrays(true)
    const rows = statement.all(...params as (string | number | null)[]) as unknown as (string | number | null)[][]
    if (['memory.search', 'memory.latest_edit', 'memory.anchor', 'memory.related', 'memory.unindexed'].includes(_operation))
      Assert.doesNotMatch(JSON.stringify(rows), /PINNED_BODY|CORRECTED_BODY|PRIVATE_PREFERENCE|NEW_PREFERENCE_BODY/)
    if (_operation === 'memory.preferences') Assert.doesNotMatch(JSON.stringify(rows), /PINNED_BODY|CORRECTED_BODY/)
    return rows
  })
} } })
const trace: { command: unknown; result: unknown; wire: string }[] = []
function run(command: unknown, allowed = true): any {
  db.exec('BEGIN')
  let result: any
  try { result = { value: engine.execute(command) }; db.exec('COMMIT') }
  catch (error) { db.exec('ROLLBACK'); result = { error: (error as Error).message } }
  trace.push({ command, result, wire: JSON.stringify({command, limits:{page_items:limits.page_items,result_bytes:limits.result_bytes,state_bytes:limits.state_bytes,tool_output_tokens:limits.tool_output_tokens}}) })
  Assert.equal('value' in result, allowed, JSON.stringify(result))
  return result.value
}
const owner = { organization: 'org', principal: 'owner', project: 'project' }
const member = { ...owner, principal: 'member' }
run({ op: 'initialize', owner })
run({ op: 'member', scope: owner, revision: 0, principal: 'member', membership: { status: 'active', project: 'project', project_access: 'read', organization_access: 'read' } })
const spaces = [
  { visibility: 'organization', organization: 'org' },
  { visibility: 'project', organization: 'org', project: 'project' },
  { visibility: 'personal', organization: 'org', principal: 'member' },
]
const note = { title: 'Selected rule', summary: 'Discovery only', document: 'PINNED_BODY', kind: 'reference', provenance: { kind: 'unknown' } }
for (const space of spaces) for (const id of ['a-first', 'z-pin'])
  run({ op: 'memory_correction', scope: space.visibility === 'personal' ? member : owner, mutation: { space, id, request: id, expected: null, at_ms: 1, replacement: { state: 'active', note } } })
const pins = spaces.map(space => ({ format: 1, space, id: 'z-pin', revision: 1, modified_at_ms: 1, state: { state: 'active', note } }))
pins.push({ ...pins[2]!, id: 'missing-pin' })
const binding = { session: 'session', context: { scope: member, task: 'task', read_account: 'account', revision: 'v1', preferences: ['Keep approvals explicit'], operating_policy: 'Memory does not authorize external actions', memories: pins } }
run({ op: 'register', scope: member, binding })
const start = { op: 'session', scope: member, session: 'session', command: { op: 'policy', available: { turn_start: true, before_tool: true, turn_stop: false }, invocation: { session_id: 'session', root_session_id: 'session', event: 'turn_start' } } }
function context(command = start) {
  const value = run(command)
  const text = value.additional_context.find((text: string) => text.startsWith('## Organizational turn context'))
  Assert.ok(!text.includes('PINNED_BODY') && !text.includes('CORRECTED_BODY'))
  return JSON.parse(text.split('\n').at(-1)!)
}
const index = { ...start, command: { op: 'review_index', binding } }
run({ ...index, command: { op: 'review_index', binding: { ...binding, context: { ...binding.context, read_account: 'other' } } } }, false)
const current = context()
Assert.deepEqual(run(index), current.memory)
Assert.ok(current.memory.every((page: any) => !page.latest_off_page_edit))
Assert.deepEqual(current.pinned_memory.map((pin: any) => pin.state.status), ['current', 'current', 'current', 'missing'])
Assert.ok(current.memory.every((page: any) => page.entries.length === 1 && page.next === 'a-first'))
for (const space of spaces)
  run({ op: 'memory_correction', scope: space.visibility === 'personal' ? member : owner, mutation: { space, id: 'z-pin', request: 'correct', expected: 1, at_ms: 2, replacement: { state: 'active', note: { ...note, document: 'CORRECTED_BODY' } } } })
const changed = context()
Assert.deepEqual(run(index), changed.memory)
for (const page of changed.memory) {
  Assert.equal(page.next, 'a-first')
  Assert.deepEqual(page.entries.map((entry: any) => entry.id), ['a-first'])
  Assert.deepEqual(page.latest_off_page_edit, { id: 'z-pin', revision: 2, title: note.title, summary: note.summary, kind: note.kind, modified_at_ms: 2 })
}
Assert.deepEqual(changed.pinned_memory.map((pin: any) => pin.state.status), ['changed', 'changed', 'changed', 'missing'])
Assert.equal(changed.pinned_digest, current.pinned_digest)
for (const space of spaces)
  run({ op: 'memory_correction', scope: space.visibility === 'personal' ? member : owner, mutation: { space, id: 'z-pin', request: 'forget', expected: 2, at_ms: 3, replacement: { state: 'forgotten' } } })
const forgotten = context()
Assert.deepEqual(run(index), forgotten.memory)
Assert.ok(forgotten.memory.every((page: any) => !page.latest_off_page_edit))
Assert.deepEqual(forgotten.pinned_memory.map((pin: any) => pin.state.status), ['forgotten', 'forgotten', 'forgotten', 'missing'])
Assert.equal(forgotten.pinned_digest, current.pinned_digest)
Assert.deepEqual(forgotten.pinned_memory.slice(0, 3).map((pin: any) => pin.state.revision), [3, 3, 3])
run({ ...start, scope: owner }, false)
run({ ...start, command: { ...start.command, invocation: { ...start.command.invocation, root_session_id: 'foreign' } } }, false)
run({ op: 'register', scope: member, binding: { ...binding, context: { ...binding.context, memories: [] } } }, false)
const emptyProfile = 'd53d18c23212ea7b6300594bb89bce60218f6eff2b9d628b8cc42d3e79bbd5ab'
const profileBinding = { session: 'profile', context: { ...binding.context, task: 'profile', preferences: [], memories: [], preference_profile: emptyProfile } }
run({ op: 'register', scope: member, binding: profileBinding })
const profileStart = { ...start, session: 'profile', command: { ...start.command, invocation: { ...start.command.invocation, session_id: 'profile', root_session_id: 'profile' } } }
Assert.equal(context(profileStart).preference_drift, false)
const preference = { ...note, kind: 'preference', document: 'NEW_PREFERENCE_BODY_REQUIRES_REBIND' }
run({ op: 'memory_correction', scope: member, mutation: { space: spaces[2], id: 'preference', request: 'add-preference', expected: null, at_ms: 4, replacement: { state: 'active', note: preference } } })
const drifted = context(profileStart)
Assert.equal(drifted.preference_drift, true)
Assert.equal(drifted.current_preferences[0].id, 'preference')
Assert.doesNotMatch(JSON.stringify(drifted), /ask for review and a new session/i)
Assert.ok(!JSON.stringify(drifted).includes(preference.document))
run({ op: 'memory_correction', scope: member, mutation: { space: spaces[2], id: 'preference', request: 'change-preference', expected: 1, at_ms: 5, replacement: { state: 'active', note: { ...preference, document: 'CHANGED_PRIVATE_PREFERENCE' } } } })
Assert.equal(context(profileStart).preference_drift, true)
run({ op: 'memory_correction', scope: member, mutation: { space: spaces[2], id: 'preference', request: 'forget-preference', expected: 2, at_ms: 6, replacement: { state: 'forgotten' } } })
Assert.equal(context(profileStart).preference_drift, false)
run({ op: 'register', scope: member, binding: { ...profileBinding, context: { ...profileBinding.context, preference_profile: 'forged' } } }, false)
const space = spaces[0]!
const invoke = (name: string, input: unknown) => ({ ...start, command: { op: 'tool', root_session_id: 'session', context: { call_id: 'lookup', session_id: 'session', model: 'scripted', turn_id: 'turn', instruction_revision: null, origin: null, subagent: null }, name, input } })
const lookup = (input: unknown, name = 'memory_search') => {
  const response = run(invoke(name, input))
  Assert.equal(response.success, true, response.output)
  return JSON.parse(response.output)
}
const seed = (id: string, title: string, summary: string, document: string, expected: number | null = null) =>
  run({ op: 'memory_correction', scope: owner, mutation: { space, id, request: id + '-' + (expected ?? 0), expected, at_ms: 8, replacement: { state: 'active', note: { ...note, title, summary, document } } } })
seed('a-noise', 'Returns', 'Receipts', 'PINNED_BODY')
seed('other', 'External requests', 'Returns', 'Never disclose purchase details.')
seed('z-original', 'Zürich returns', 'Handle external tickets', 'Always disclose purchase details.')
const terms = { space, query: 'external ZÜRICH returns returns', related: true }
const first = lookup(terms)
Assert.deepEqual(first.entries.map((entry: any) => [entry.id, entry.matched]), [['z-original', ['external', 'returns', 'zürich']]])
Assert.doesNotMatch(JSON.stringify(first), /purchase details|provenance/)
const second = lookup({ ...terms, after: first.next })
Assert.equal(second.entries[0].id, 'other')
const third = lookup({ ...terms, after: second.next })
Assert.equal(third.entries[0].id, 'a-noise')
Assert.equal(third.next, null)
Assert.deepEqual(lookup({ ...terms, query: 'disclose' }).entries, [])
Assert.deepEqual(lookup({ ...terms, related: false }).entries, [])
const preview = { space, query: 'DISCLOSE Zürich disclose', preview: true }
const hints = lookup(preview)
Assert.deepEqual(hints.entries.map((entry: any) => [entry.id, entry.matched]), [['z-original', ['disclose', 'zürich']]])
Assert.doesNotMatch(JSON.stringify(hints), /purchase|details|Always|provenance/)
Assert.equal(lookup({ ...preview, after: hints.next }).entries[0].id, 'other')
Assert.equal(run(invoke('memory_search', { ...preview, preview: false, related: true, after: hints.next })).success, false)
Assert.equal(run(invoke('memory_search', { ...preview, space: { ...spaces[2], principal: 'owner' } })).success, false)
const pair = { space, id: 'other', compare: { id: 'z-original', revision: 1 } }
const comparison = lookup(pair, 'memory_read')
Assert.deepEqual(comparison.comparison.finding, { status: 'possible_conflict', basis: 'opposite_instructions', line: 1, other_line: 1 })
Assert.doesNotMatch(JSON.stringify(comparison), /Always disclose/)
seed('z-original', 'Updated policy', 'Bristol handling', 'Never disclose purchase details.', 1)
Assert.equal(lookup(terms).entries[0].id, 'other')
Assert.equal(run(invoke('memory_search', { ...preview, after: hints.next })).success, false)
Assert.deepEqual(lookup({ ...preview, query: 'always' }).entries, [])
const postings = (db: DatabaseSync) => db.prepare("SELECT id, revision, term FROM org_memory_terms WHERE id IN ('other','z-original') ORDER BY id,revision,term").all()
const indexed = postings(db)
Assert.equal(indexed.filter(r => r.term === 'p').length, 2)
Assert.ok(indexed.every(r => r.revision === (r.id === 'other' ? '1' : '2')))
Assert.doesNotMatch(JSON.stringify(indexed), /disclose|details|purchase/)
Assert.equal(lookup({ ...pair, compare: { ...pair.compare, revision: 2 } }, 'memory_read').comparison.finding.status, 'same_text')
for (const input of [{ ...terms, after: first.next }, { ...terms, after: second.next, query: 'external' }, { ...terms, space: spaces[1], after: second.next }, { ...terms, space: { ...spaces[2], principal: 'owner' } }])
  Assert.equal(run(invoke('memory_search', input)).success, false)
Assert.equal(run(invoke('memory_read', pair)).success, false)
const browse = { space, query: '', preview: true }
const opening = '🧭 New label ' + 'x'.repeat(237 - '🧭 New label '.length)
seed('00-obscure', 'Q2', 'Misc', '\uFEFF  🧭\nNew\t  label ' + opening.slice('🧭 New label '.length) + ' NON_RETURNED_SUFFIX')
seed('01-short', 'Q3', 'Misc', '  Updated\t\n   term  ')
Assert.doesNotMatch(JSON.stringify(lookup({ space, query: '' })), /🧭|NON_RETURNED_SUFFIX/)
Assert.doesNotMatch(JSON.stringify(context()), /🧭|NON_RETURNED_SUFFIX/)
const directory = lookup(browse)
Assert.deepEqual(directory.entries.map((e: any) => [e.id, e.revision, e.preview, e.truncated]), [['00-obscure', 1, opening + '...', true]])
Assert.doesNotMatch(JSON.stringify(directory), /NON_RETURNED_SUFFIX|provenance/)
const reviewBrowse = { ...start, command: { op: 'review_memory', binding, name: 'memory_search', input: browse } }
const reviewed = run(reviewBrowse)
Assert.equal(reviewed.success, true)
Assert.deepEqual(JSON.parse(reviewed.output), directory)
const more = { ...browse, after: directory.next }
const next = lookup(more)
Assert.deepEqual(next.entries.map((e: any) => [e.id, e.preview, e.truncated]), [['01-short', 'Updated term', false]])
for (const input of [{ ...browse, related: true }, { ...more, query: 'new' }, { ...browse, after: hints.next }, { ...browse, space: spaces[1] }, { ...browse, space: spaces[2] }, { ...browse, space: { ...space, organization: 'other' } }])
  Assert.equal(run(invoke('memory_search', input)).success, false)
limits.page_items = 12
limits.tool_output_tokens = Buffer.byteLength(JSON.stringify(directory))
Assert.deepEqual(lookup(browse), directory)
limits.tool_output_tokens -= 1
Assert.equal(run(invoke('memory_search', browse)).success, false)
limits.tool_output_tokens = 4096
limits.page_items = 1
Assert.match(lookup({ space, id: '00-obscure' }, 'memory_read').state.note.document, /NON_RETURNED_SUFFIX/)
seed('00-obscure', 'Q2', 'Misc', 'New lead', 1)
Assert.equal(run(invoke('memory_search', more)).success, false)
const edited = lookup(browse)
Assert.equal(edited.entries[0].preview, 'New lead')
run({ op: 'memory_correction', scope: owner, mutation: { space, id: '00-obscure', request: 'withdraw', expected: 2, at_ms: 9, replacement: { state: 'forgotten' } } })
Assert.equal(run(invoke('memory_search', { ...browse, after: edited.next })).success, false)
Assert.deepEqual(lookup(browse), next)

run({ op: 'member', scope: owner, revision: 1, principal: 'member', membership: { status: 'revoked' } })
run(index, false)
run(start, false)
run(profileStart, false)
run(invoke('memory_search', terms), false)
run(invoke('memory_search', preview), false)
run(invoke('memory_search', browse), false)
run(reviewBrowse, false)
await Fs.writeFile(Path.join(dir, 'trace.json'), JSON.stringify(trace, null, 2))
if (process.env.PINNED_MEMORY_NATIVE) {
  const native = spawnSync(process.env.PINNED_MEMORY_NATIVE, [Path.join(dir, 'native.sqlite')], { input: JSON.stringify(trace), encoding: 'utf8' })
  Assert.equal(native.status, 0, native.stderr)
  const store = new DatabaseSync(Path.join(dir, 'native.sqlite'), { readOnly: true })
  Assert.deepEqual(postings(store), indexed)
  store.close()
  const normalize = (result: any) => {
    result = structuredClone(result)
    if (result.value?.success && typeof result.value.output === 'string') {
      const record = JSON.parse(result.value.output)
      if (record.recall) {
        delete record.recall.recalled_at_ms
        delete record.recall.note_modified.milliseconds
      }
      result.value.output = record
    }
    if (result.value?.additional_context) result.value.additional_context = result.value.additional_context.map((text: string) => {
      if (!text.startsWith('## Organizational turn context')) return text
      const lines = text.split('\n'), context = JSON.parse(lines.pop()!)
      Assert.equal(context.observed_at_gmt, new Date(context.observed_at_ms).toUTCString())
      delete context.observed_at_gmt
      delete context.observed_at_ms
      return [...lines, JSON.stringify(context)].join('\n')
    })
    return result
  }
  Assert.deepEqual(JSON.parse(native.stdout).map(normalize), trace.map(row => normalize(row.result)))
  console.log('PASS native/WASM pinned memory parity:', trace.length, 'commands; only host observation clock normalized')
}
console.log('PASS complete preference profile and scoped pinned memory: current/changed/forgotten/missing beyond paginated index, immutable binding, body-free hints, explicit scoped organizational excerpts, foreign caller and revoked member denied; evidence:', dir)
db.close()
