import * as Assert from 'node:assert/strict'
import * as Session from '../src/Session.ts'
const scope = { organization: 'org', principal: 'owner', project: 'executive' }
const manifest = { binding: { session: 'session', context: { scope } }, policy_hooks: { turn_start: true, before_tool: true, turn_stop: false }, project_instructions: 'Memory does not grant permission.', tools: [] }
let calls: unknown[] = []
let reply: unknown = manifest
const organization = { async execute(command: unknown): Promise<unknown> { calls.push(command); return reply } }
const connect = () => Session.connect({ organization, scope, session: 'session' })
reply = { ...manifest, policy_hooks: undefined }
await Assert.rejects(connect, /manifest/)
reply = { ...manifest, policy_hooks: {} }
await Assert.rejects(connect, /manifest/)
reply = { ...manifest, policy_hooks: { turn_start: true, before_tool: false, turn_stop: false } }
await Assert.rejects(connect, /manifest/)
reply = { ...manifest, binding: { ...manifest.binding, session: 'another' } }
await Assert.rejects(connect, /authority/)
reply = manifest
const connected = await connect()
Assert.equal(typeof connected.options.loopGuard, 'function')
Assert.equal(connected.options.instructions, manifest.project_instructions)
const before = { root_session_id: 'session', name: 'memory_read', input: { id: 'note' }, context: { session_id: 'session', call_id: 'call', turn_id: 'turn', model: 'scripted', instruction_revision: 3, origin: 'origin', subagent: null } }
const invocation = { session_id: 'session', root_session_id: 'session', turn_id: 'turn', event: { event: 'before_tool' as const, name: before.name, input: JSON.stringify(before.input), call_id: 'call' } }
reply = { decision: 'continue', context: [] }
calls = []
await connected.options.loopGuard!(invocation, new AbortController().signal)
Assert.deepEqual(calls, [{ op: 'session', scope, session: 'session', command: { op: 'guard', invocation } }])
const controller = new AbortController()
controller.abort()
await Assert.rejects(() => connected.options.loopGuard!(invocation, controller.signal), /abort/i)
Assert.equal(calls.length, 1)
reply = { success: false, output: 'approval required' }
calls = []
await Assert.rejects(() => connected.options.tools!.call(before.name, before.input, new AbortController().signal, before.context), /approval required/)
Assert.equal(calls.length, 1)
console.log('PASS session binding: identity, required manifest hooks, metadata, cancellation, failed tool results, no automatic retry')

let bound: unknown
let reads = 0
let readFailure = false
let authorization: unknown = { authorized: true }
let cancelAfterRead: AbortController | undefined
const historyOrganization = {
  async execute(command: any) {
    calls.push(command)
    if (command.command.op === 'manifest') return manifest
    if (command.command.op === 'history_validate') return authorization
    return { history_read: { target_session: 'earlier', read: { opaque: 'rust-plan' } } }
  },
}
const recalled = await Session.connect({ organization: historyOrganization, scope, session: 'session', history: {
  async bind(binding) { bound = binding },
  async read(request) {
    reads++
    Assert.equal(request.target_session, 'earlier')
    if (readFailure) throw new Error('history unavailable')
    cancelAfterRead?.abort()
    return { success: true, output: 'private-history' }
  },
} })
Assert.deepEqual(bound, manifest.binding)
const historyCall = (signal = new AbortController().signal) => recalled.options.tools!.call('history_query', {}, signal, before.context)
calls = []
Assert.equal(await historyCall(), 'private-history')
Assert.deepEqual(calls.map((call: any) => call.command.op), ['tool', 'history_validate'])
Assert.ok(calls.every((call: any) => call.history === true))
authorization = { authorized: false }
await Assert.rejects(historyCall, /authorization was not confirmed/)
authorization = { authorized: true }
readFailure = true
const beforeFailure = reads
await Assert.rejects(historyCall, /history unavailable/)
Assert.equal(reads, beforeFailure + 1)
readFailure = false
cancelAfterRead = new AbortController()
calls = []
await Assert.rejects(() => historyCall(cancelAfterRead!.signal), /abort/i)
Assert.deepEqual(calls.map((call: any) => call.command.op), ['tool'])
console.log('PASS history transport: bound target, final authorization, cancellation, unavailable is not empty, no automatic retries')
