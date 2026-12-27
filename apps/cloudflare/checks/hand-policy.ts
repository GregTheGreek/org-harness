import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { spawnSync } from 'node:child_process'
import * as Engine from '../src/Engine.ts'

const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/hand-policy-'))
const Module = WebAssembly.Module as unknown as new (bytes: Uint8Array) => WebAssembly.Module
const module = new Module(await Fs.readFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm')))
const db = new DatabaseSync(':memory:')
const limits = { page_items: 10, request_bytes: 2097152, result_bytes: 2097152, state_bytes: 2097152, tool_output_tokens: 4096 }
const engine = Engine.create({ module, hand: true, limits, sql: { transaction(_kind, _operation, statements) {
  return statements.map(([query, ...params]) => {
    const statement = db.prepare(query.replace(/\$[0-9]+/g, '?'))
    statement.setReturnArrays(true)
    return statement.all(...params as (string | number | null)[]) as unknown as (string | number | null)[][]
  })
} } })
const trace: unknown[] = []
const state = () => {
  try { return (db.prepare('SELECT state FROM org_hand_host WHERE id = 1').get() as { state?: string } | undefined)?.state ?? null }
  catch { return null }
}
function run(command: unknown, allowed = true, pattern?: RegExp): any {
  const before = state()
  db.exec('BEGIN')
  let result: unknown
  try { result = { value: engine.execute(command) }; db.exec('COMMIT') }
  catch (error) { db.exec('ROLLBACK'); result = { error: (error as Error).message } }
  trace.push({ state: before, command, result })
  if (allowed) { Assert.ok('value' in (result as object), JSON.stringify(result)); return (result as { value: unknown }).value }
  Assert.ok('error' in (result as object), JSON.stringify(result))
  if (pattern) Assert.match((result as { error: string }).error, pattern)
  Assert.equal(state(), before, 'denied operation changed state')
}
const binding = { session: 'session', context: { scope: { organization: 'org', principal: 'member', project: 'project' }, task: 'task', read_account: 'account', revision: 'v1', preferences: [], operating_policy: 'Keep private inputs private' } }
const workbench = { request_bytes: 32768, result_bytes: 32768, file_bytes: 8192, workspace_bytes: 65536, paths: 32, path_bytes: 1024, fuel: 1000000, operations: 10000, depth: 64, memory_bytes: 262144, timeout_ms: 5000, slice: 1024 }
const write = (value: unknown) => db.prepare('UPDATE org_hand_host SET state = ? WHERE id = 1').run(JSON.stringify(value))
run({ op: 'check', connection: 'missing' }, false)
run({ op: 'bind', binding })
run({ op: 'bind', binding })
run({ op: 'bind', binding: { ...binding, session: 'foreign' } }, false)
run({ op: 'issue', expires_at_ms: 1, workbench }, false)
const grant = run({ op: 'issue', expires_at_ms: Date.now() + 3600000, workbench })
Assert.equal(grant.token.length, 64)
Assert.ok(!state()!.includes(grant.token))
run({ op: 'issue', expires_at_ms: Date.now() + 3600000, workbench }, false)
run({ op: 'redeem', token: 'wrong' }, false)
const { connection } = run({ op: 'redeem', token: grant.token })
run({ op: 'redeem', token: grant.token }, false)
run({ op: 'check', connection: 'foreign' }, false)
run({ op: 'configuration', connection, provider: 'claude' }, false)
run({ op: 'send', connection, frames: [] }, false)
const connected = JSON.parse(state()!)
write({ ...connected, attachment: { ...connected.attachment, phase: 'ready', catalog: '{}' } })
const configured = run({ op: 'configuration', connection, provider: 'claude' })
const definition = { type: 'function', ...configured.tools[0], strict: false }
delete definition.effect
write(connected)
const catalog = { type: 'catalog', definitions: [definition], tools_only: true, tool_selection: true, resumable: true, capabilities: [], environment: { platform: 'private-host' }, workspace: '/private' }
run({ op: 'offer', connection, catalog: JSON.stringify({ ...catalog, tools_only: false }) }, false)
run({ op: 'offer', connection, catalog: JSON.stringify({ ...catalog, definitions: [...catalog.definitions, definition] }) }, false)
run({ op: 'offer', connection, catalog: JSON.stringify({ ...catalog, definitions: [{ ...definition, description: 'changed' }] }) }, false)
const offered = JSON.parse(run({ op: 'offer', connection, catalog: JSON.stringify(catalog) }).catalog)
Assert.equal(offered.resumable ?? false, false)
Assert.ok(!offered.workspace && !offered.environment && !offered.host)
run({ op: 'configuration', connection, provider: 'pi' }, false, /cannot enable/)
run({ op: 'configuration', connection, provider: 'unknown' }, false)
for (const provider of ['claude', 'codex', 'antigravity']) run({ op: 'configuration', connection, provider })
const context = { model: 'fixture', session_id: 'session', root_session_id: 'session', call_id: 'call', turn_id: 'turn', output_token_budget: 4096, instruction_revision: null, host_context: null }
const call = { Call: { name: 'workbench_run', input: { script: 'true', files: [], outputs: [] }, context } }
const frame = (operation: unknown) => JSON.stringify({ type: 'request', id: 1, operation, resumable: true })
const sent = run({ op: 'send', connection, frames: [frame(call)] })
const rewritten = JSON.parse(sent.frames[0])
Assert.equal(rewritten.resumable ?? false, false)
Assert.deepEqual(rewritten.operation.Call.selected_tools, ['workbench_run'])
for (const change of [{ session_id: 'foreign' }, { root_session_id: 'foreign' }, { call_id: '' }, { turn_id: null }])
  run({ op: 'send', connection, frames: [frame({ Call: { ...call.Call, context: { ...context, ...change } } })] }, false)
for (const operation of [{ Call: { ...call.Call, name: 'shell' } }, { BeginTurn: { session_id: 'foreign' } }, 'Capabilities', 'HostInfo', { Peer: { operation: { op: 'read', path: '/etc/passwd', offset: 0, length: 100 } } }, { RequestCapability: { name: 'network', reason: 'please' } }, { Execute: { source: 'text(1)', context, local_tools: [] } }, { Wait: { input: '1', context } }])
  run({ op: 'send', connection, frames: [frame(operation)] }, false)
run({ op: 'send', connection, frames: [frame({ BeginTurn: { session_id: 'session' } })] })
run({ op: 'receive', connection, frames: [JSON.stringify({ type: 'reply', id: 1, result: { Ok: { secret: 'private-result' } } })] })
for (const denied of [{ type: 'callback', id: 1, name: 'actions_send', input: {}, freeform: false, context }, { type: 'resume', pending: [1] }, { type: 'update', id: 1, update: {} }, { type: 'move' }])
  run({ op: 'receive', connection, frames: [JSON.stringify(denied)] }, false)
const active = JSON.parse(state()!)
write({ ...active, attachment: { ...active.attachment, lease: { ...active.attachment.lease, expires_at_ms: 1 } } })
run({ op: 'check', connection }, false)
run({ op: 'send', connection, frames: [frame(call)] }, false)
run({ op: 'receive', connection, frames: [] }, false)
write(active)
run({ op: 'close', connection: 'foreign' }, false)
run({ op: 'close', connection })
run({ op: 'check', connection }, false)
run({ op: 'redeem', token: grant.token }, false)
run({ op: 'revoke' })
const identity = { scope: binding.context.scope, session: binding.session }
const policy = { provider: 'codex', workbench, max_lease_ms: 3600000 }
const control = (command: unknown, change = {}, ok = true) => run({ op: 'control', identity, policy, command, ...change }, ok)
run({ op: 'control_authorization', identity })
for (const changed of [{ ...identity, session: 'foreign' }, { ...identity, scope: { ...identity.scope, principal: 'foreign' } }, { ...identity, scope: { ...identity.scope, project: 'foreign' } }, { ...identity, scope: { ...identity.scope, organization: 'foreign' } }]) {
  run({ op: 'control_authorization', identity: changed }, false)
  control({ op: 'inspect' }, { identity: changed }, false)
}
const initial = control({ op: 'inspect' })
Assert.equal(initial.grant, null)
Assert.equal(initial.view.available, true)
control({ op: 'issue', review: 'stale', expires_at_ms: Date.now() + 600000 }, {}, false)
control({ op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 7200000 }, {}, false)
control({ op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 600000 }, { policy: { ...policy, max_lease_ms: 600000 } }, false)
const pi = control({ op: 'inspect' }, { policy: { ...policy, provider: 'pi' } })
Assert.equal(pi.view.available, false)
control({ op: 'issue', review: pi.view.review, expires_at_ms: Date.now() + 600000 }, { policy: { ...policy, provider: 'pi' } }, false)
const issued = control({ op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 600000 })
Assert.equal(issued.view.revision, initial.view.revision + 1)
Assert.ok(!state()!.includes(issued.grant.token))
control({ op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 600000 }, {}, false)
control({ op: 'revoke', review: initial.view.review }, {}, false)
const inspected = control({ op: 'inspect' })
Assert.equal(inspected.grant, null)
Assert.equal(inspected.view.lease.phase, 'issued')
control({ op: 'revoke', review: inspected.view.review })
run({ op: 'redeem', token: issued.grant.token }, false)
control({ op: 'revoke', review: inspected.view.review }, {}, false)
const stored = JSON.parse(state()!)
stored.binding.context.task = binding.session
stored.binding.recovery = { evidence: { source: 'previous', revision: 2, source_digest: 'previous-digest', omitted_turns: 0,
  recent: [{ request: 'old', at_ms: 1, text: 'PRIVATE_PRIOR_MESSAGE', omitted_chars: 0 }] }, omitted_attachments: 0, artifacts: [] }
write(stored)
const clean = control({ op: 'inspect' })
Assert.deepEqual(run({ op: 'control_authorization', identity }).command.binding, stored.binding)
const next = control({ op: 'issue', review: clean.view.review, expires_at_ms: Date.now() + 600000 })
Assert.doesNotMatch(JSON.stringify([clean, next]), /PRIVATE_PRIOR_MESSAGE|recovery/)
Assert.deepEqual(next.grant.binding, { session: binding.session, context: stored.binding.context })
Assert.deepEqual(next.view.binding, next.grant.binding)
Assert.deepEqual(JSON.parse(state()!).binding, stored.binding)
await Fs.writeFile(Path.join(dir, 'trace.json'), JSON.stringify(trace, null, 2))
if (process.env.HAND_POLICY_NATIVE) {
  const native = spawnSync(process.env.HAND_POLICY_NATIVE, [Path.join(dir, 'native.sqlite')], { input: JSON.stringify(trace), encoding: 'utf8' })
  Assert.equal(native.status, 0, native.stderr)
  const observed = JSON.parse(native.stdout)
  const normalize = (command: any, value: any) => {
    value = structuredClone(value)
    if (command.op === 'issue' && value.value) value.value.token = '<generated>'
    if (command.op === 'control' && value.value?.grant) value.value.grant.token = '<generated>'
    if (command.op === 'redeem' && value.value) value.value.connection = '<generated>'
    return value
  }
  Assert.deepEqual(observed.map((value: any, i: number) => normalize((trace[i] as any).command, value)), trace.map((row: any) => normalize(row.command, row.result)))
  console.log('PASS exact native/WASM hand protocol parity:', trace.length, 'commands')
}
console.log('PASS Rust hand policy:', trace.length, 'commands; evidence:', dir)
db.close()
