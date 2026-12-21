import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { spawnSync } from 'node:child_process'
import * as Engine from '../src/Engine.ts'

const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/pinned-memory-'))
const Module = WebAssembly.Module as unknown as new (bytes: Uint8Array) => WebAssembly.Module
const module = new Module(await Fs.readFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm')))
const db = new DatabaseSync(':memory:')
const limits = { page_items: 1, request_bytes: 2097152, result_bytes: 2097152, state_bytes: 2097152, tool_output_tokens: 4096 }
const engine = Engine.create({ module, limits, sql: { transaction(_kind, _operation, statements) {
  return statements.map(([query, ...params]) => {
    const statement = db.prepare(query.replace(/\$([0-9]+)/g, '?$1'))
    statement.setReturnArrays(true)
    return statement.all(...params as (string | number | null)[]) as unknown as (string | number | null)[][]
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
const current = context()
Assert.deepEqual(current.pinned_memory.map((pin: any) => pin.state.status), ['current', 'current', 'current', 'missing'])
Assert.ok(current.memory.every((page: any) => page.entries.length === 1 && page.next === 'a-first'))
for (const space of spaces)
  run({ op: 'memory_correction', scope: space.visibility === 'personal' ? member : owner, mutation: { space, id: 'z-pin', request: 'correct', expected: 1, at_ms: 2, replacement: { state: 'active', note: { ...note, document: 'CORRECTED_BODY' } } } })
const changed = context()
Assert.deepEqual(changed.pinned_memory.map((pin: any) => pin.state.status), ['changed', 'changed', 'changed', 'missing'])
Assert.equal(changed.pinned_digest, current.pinned_digest)
for (const space of spaces)
  run({ op: 'memory_correction', scope: space.visibility === 'personal' ? member : owner, mutation: { space, id: 'z-pin', request: 'forget', expected: 2, at_ms: 3, replacement: { state: 'forgotten' } } })
const forgotten = context()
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
Assert.ok(!JSON.stringify(drifted).includes(preference.document))
run({ op: 'memory_correction', scope: member, mutation: { space: spaces[2], id: 'preference', request: 'change-preference', expected: 1, at_ms: 5, replacement: { state: 'active', note: { ...preference, document: 'CHANGED_PRIVATE_PREFERENCE' } } } })
Assert.equal(context(profileStart).preference_drift, true)
run({ op: 'memory_correction', scope: member, mutation: { space: spaces[2], id: 'preference', request: 'forget-preference', expected: 2, at_ms: 6, replacement: { state: 'forgotten' } } })
Assert.equal(context(profileStart).preference_drift, false)
run({ op: 'register', scope: member, binding: { ...profileBinding, context: { ...profileBinding.context, preference_profile: 'forged' } } }, false)
run({ op: 'member', scope: owner, revision: 1, principal: 'member', membership: { status: 'revoked' } })
run(start, false)
run(profileStart, false)
await Fs.writeFile(Path.join(dir, 'trace.json'), JSON.stringify(trace, null, 2))
if (process.env.PINNED_MEMORY_NATIVE) {
  const native = spawnSync(process.env.PINNED_MEMORY_NATIVE, [Path.join(dir, 'native.sqlite')], { input: JSON.stringify(trace), encoding: 'utf8' })
  Assert.equal(native.status, 0, native.stderr)
  const normalize = (result: any) => {
    result = structuredClone(result)
    if (result.value?.additional_context) result.value.additional_context = result.value.additional_context.map((text: string) => {
      if (!text.startsWith('## Organizational turn context')) return text
      const lines = text.split('\n'), context = JSON.parse(lines.pop()!)
      delete context.observed_at_ms
      return [...lines, JSON.stringify(context)].join('\n')
    })
    return result
  }
  Assert.deepEqual(JSON.parse(native.stdout).map(normalize), trace.map(row => normalize(row.result)))
  console.log('PASS native/WASM pinned memory parity:', trace.length, 'commands; only host observation clock normalized')
}
console.log('PASS complete preference profile and scoped pinned memory: current/changed/forgotten/missing beyond paginated index, immutable binding, no bodies, foreign caller and revoked member denied; evidence:', dir)
db.close()
