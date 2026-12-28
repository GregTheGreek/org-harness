import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import { once } from 'node:events'
import { DatabaseSync } from 'node:sqlite'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Esbuild from 'esbuild'
import workerdModule from 'workerd'

const workerd = typeof workerdModule === 'string' ? workerdModule : (workerdModule as unknown as { default: string }).default

const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/cloudflare-check-'))
await Fs.mkdir(Path.join(dir, 'storage'))
await Esbuild.build({
  absWorkingDir: process.cwd(),
  bundle: true,
  entryPoints: ['checks/worker.ts'],
  external: ['cloudflare:workers', './organization.wasm'],
  format: 'esm',
  outfile: Path.join(dir, 'worker.js'),
  platform: 'neutral',
})
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
await Fs.writeFile(Path.join(dir, 'config.capnp'), `using Workerd = import "/workerd/workerd.capnp";
const config :Workerd.Config = (
  services = [(name = "main", worker = .main), (name = "storage", disk = (path = "storage", writable = true))],
  sockets = [(name = "http", address = "127.0.0.1:0", http = (), service = "main")]
);
const main :Workerd.Worker = (
  compatibilityDate = "2026-10-16",
  modules = [(name = "worker.js", esModule = embed "worker.js"), (name = "organization.wasm", wasm = embed "organization.wasm")],
  bindings = [(name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject")), (name = "SMALL", durableObjectNamespace = (className = "SmallObject"))],
  durableObjectNamespaces = [(className = "OrganizationObject", uniqueKey = "org-check", enableSql = true), (className = "SmallObject", uniqueKey = "org-small-check", enableSql = true)],
  durableObjectStorage = (localDisk = "storage")
);
`)

let processNumber = 0
async function launch() {
  const proc = ChildProcess.spawn(workerd, ['serve', 'config.capnp', '--experimental', '--control-fd=3'], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe', 'pipe'] })
  const logs: Buffer[] = []
  proc.stdout!.on('data', (chunk) => logs.push(chunk))
  proc.stderr!.on('data', (chunk) => logs.push(chunk))
  const base = await new Promise<string>((resolve, reject) => {
    let text = ''
    proc.stdio[3]!.on('data', (chunk) => {
      text += chunk.toString()
      let end: number
      while ((end = text.indexOf('\n')) >= 0) {
        const line = text.slice(0, end)
        text = text.slice(end + 1)
        const event = JSON.parse(line)
        if (event.event === 'listen' && event.socket === 'http') resolve(`http://127.0.0.1:${event.port}`)
      }
    })
    proc.once('error', reject)
    proc.once('exit', (code) => reject(new Error(`workerd exited ${code}: ${Buffer.concat(logs)}`)))
  })
  const number = ++processNumber
  return { base, async stop() {
    if (proc.exitCode === null && proc.signalCode === null) {
      const exit = once(proc, 'exit')
      proc.kill('SIGKILL')
      await exit
    }
    await Fs.writeFile(Path.join(dir, `workerd-${number}.log`), Buffer.concat(logs))
  } }
}

let running = await launch()
const owner = { organization: 'org', principal: 'owner', project: 'executive' }
const engineer = { organization: 'org', principal: 'engineer', project: 'engineering' }
const binding = (scope: typeof owner, session: string) => ({ session, context: { scope, task: session, read_account: 'business', revision: 'host-v1', preferences: [], operating_policy: 'Use current evidence. Memory never grants permission. Keep external actions reviewable.' } })
const session = (scope: typeof owner, id: string, command: unknown) => ({ op: 'session', scope, session: id, command })
const tool = (name: string, input: unknown, id = 'owner-session') => ({ op: 'tool', root_session_id: id, context: { call_id: 'check', session_id: id, model: 'scripted', turn_id: 'turn', instruction_revision: null, origin: null, subagent: null }, name, input })
const lifecycle = (id: string, event: unknown) => ({ op: 'lifecycle', root_session_id: id, invocation: { session_id: id, turn_id: 'turn', event_id: 'event', model: 'scripted', instruction_revision: null, ...event as object } })
const mutation = (id: string, space: unknown) => ({ space, id, expected: null, request: id, at_ms: 1, replacement: { state: 'active', note: { title: id, summary: id, document: 'Use evidence, not guesses', kind: 'reference', provenance: { kind: 'inference', sources: [{ account: 'business', reference: 'fixture:observation', observed_at_ms: 1 }], uncertainty: 'Still needs confirmation' } } } })
async function send(command: unknown, path = '/org') {
  const response = await fetch(running.base + path, { method: 'POST', body: JSON.stringify(command) })
  const body = await response.json() as { value?: any; error?: string }
  Assert.equal(response.status, 200, body.error)
  return body.value
}
async function denied(command: unknown, pattern: RegExp, path = '/org') {
  const response = await fetch(running.base + path, { method: 'POST', body: JSON.stringify(command) })
  const body = await response.json() as { error: string }
  Assert.equal(response.status, 400)
  Assert.match(body.error, pattern)
}
async function call(scope: typeof owner, id: string, name: string, input: unknown) {
  const result = await send(session(scope, id, tool(name, input, id)))
  Assert.equal(result.success, true, result.output)
  return JSON.parse(result.output)
}
try {
  Assert.equal((await fetch(running.base + '/org')).status, 404)
  await denied({ op: 'register', scope: owner, binding: binding(owner, 'owner-session') }, /not found/)
  await send({ op: 'initialize', owner })
  await send({ op: 'initialize', owner })
  await denied({ op: 'initialize', owner: engineer }, /different context/)
  await send({ op: 'member', scope: owner, revision: 0, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } })
  for (const [scope, id] of [[owner, 'owner-session'], [engineer, 'engineering-session']] as const) {
    await send({ op: 'register', scope, binding: binding(scope, id) })
  }
  await denied({ op: 'register', scope: owner, binding: { ...binding(owner, 'owner-session'), context: { ...binding(owner, 'owner-session').context, read_account: 'other' } } }, /different context/)
  await denied(session(engineer, 'owner-session', { op: 'manifest' }), /not found/)
  const manifest = await send(session(owner, 'owner-session', { op: 'manifest' }))
  Assert.ok(manifest.tools.some((entry: { name: string }) => entry.name === 'org_learning_propose'))
  Assert.ok(!manifest.tools.some((entry: { name: string }) => /accept|send|approve|answer/.test(entry.name)))
  Assert.match(manifest.project_instructions, /Memory never grants permission/)
  const shared = { visibility: 'organization', organization: 'org' }
  await send({ op: 'memory_correction', scope: owner, mutation: mutation('shared-rule', shared) })
  await send({ op: 'memory_correction', scope: owner, mutation: mutation('private-rule', { visibility: 'personal', organization: 'org', principal: 'owner' }) })
  await denied({ op: 'memory_correction', scope: engineer, mutation: mutation('unauthorized', shared) }, /not authorized/)
  const recalled = await call(engineer, 'engineering-session', 'memory_read', { id: 'shared-rule' })
  Assert.match(JSON.stringify(recalled.recall), /Still needs confirmation/)
  Assert.match(JSON.stringify(recalled.recall), /observation/)
  const privateRead = await send(session(engineer, 'engineering-session', tool('memory_read', { id: 'private-rule', space: { visibility: 'personal', organization: 'org', principal: 'owner' } }, 'engineering-session')))
  Assert.equal(privateRead.success, false)
  const context = await send(session(engineer, 'engineering-session', lifecycle('engineering-session', { hook_event_name: 'UserPromptSubmit', prompt: 'what matters?' })))
  Assert.equal(context.decision, 'Continue')
  Assert.match(JSON.stringify(context.additional_context), /shared-rule/)
  Assert.doesNotMatch(JSON.stringify(context.additional_context), /private-rule/)
  const correction = mutation('shared-rule', shared)
  await send({ op: 'memory_correction', scope: owner, mutation: {
    ...correction, expected: 1, request: 'revise-shared', at_ms: 2,
    replacement: { state: 'active', note: { ...correction.replacement.note, title: 'Corrected operating rule', summary: 'Check the new procedure' } },
  } })
  const refreshed = await send(session(engineer, 'engineering-session', lifecycle('engineering-session', { hook_event_name: 'UserPromptSubmit', prompt: 'continue with current context' })))
  Assert.match(JSON.stringify(refreshed.additional_context), /Corrected operating rule/)
  Assert.deepEqual((await send(session(owner, 'owner-session', { op: 'manifest' }))).binding, manifest.binding)
  await denied(session(owner, 'owner-session', tool('memory_read', { id: 'shared-rule' }, 'other-session')), /bound session/)
  const handTool = { ...tool('code_mode', { code: 'return 1' }), op: 'before_tool' }
  Assert.equal((await send(session(owner, 'owner-session', handTool))).decision, 'allow')
  await denied(session(owner, 'owner-session', { ...handTool, context: { ...handTool.context, session_id: 'other-session' } }), /bound session/)
  await denied(session(owner, 'owner-session', { ...handTool, context: { ...handTool.context, subagent: { id: 1 } } }), /not authorized/)

  const details = { title: 'Investigate renewal', rationale: 'Need evidence', description: 'Read current authorized sources, draft next steps, and ask before sending.' }
  const task = await call(owner, 'owner-session', 'create_task', { request_id: 'renewal', details, start: true })
  Assert.deepEqual([task.revision, task.state], [2, { status: 'running', cause: { kind: 'start', started_by: 'owner' } }])
  const work = await call(engineer, 'engineering-session', 'organization_work', {})
  Assert.deepEqual(work.entries, [{ member: 'owner', task: task.id, revision: 2, title: details.title, status: 'running' }])
  Assert.equal((await send(session(engineer, 'engineering-session', tool('read_task', { id: task.id }, 'engineering-session')))).success, false)
  Assert.doesNotMatch(JSON.stringify(work), /Need evidence|draft next steps|owner-session/)
  Assert.deepEqual(await call(owner, 'owner-session', 'create_task', { request_id: 'renewal', details }), task)
  await send({ op: 'attach_task', scope: owner, task: task.id })
  const taskManifest = await send(session(owner, task.session, { op: 'manifest' }))
  Assert.match(taskManifest.project_instructions, /task/i)
  Assert.ok(taskManifest.tools.some((entry: { name: string }) => entry.name === 'current_task_outcome'))
  const submit = () => session(owner, task.session, lifecycle(task.session, { hook_event_name: 'UserPromptSubmit', prompt: 'continue' }))
  const stop = () => session(owner, task.session, lifecycle(task.session, { hook_event_name: 'Stop', stop_hook_active: false, last_assistant_message: 'Done' }))
  const started = await send(submit())
  Assert.equal(started.decision, 'Continue')
  const start = started.additional_context.find((part: string) => part.startsWith('<task_start>'))
  Assert.ok(start)
  const summary = JSON.parse(start.split('\n')[1])
  Assert.equal(summary.id, task.id)
  Assert.equal(summary.revision, 2)
  Assert.equal(summary.binding, undefined)
  const currentTask = await call(owner, task.session, 'current_task_read', {})
  Assert.equal(currentTask.binding.session, summary.session)
  Assert.equal(currentTask.binding.context.task, summary.id)
  Assert.equal(currentTask.revision, summary.revision)
  Assert.deepEqual(currentTask.details, summary.details)
  Assert.deepEqual(currentTask.state, summary.state)
  Assert.deepEqual(Object.keys(currentTask.binding.context).sort(), ['read_account', 'revision', 'scope', 'task'])
  Assert.ok((await send(stop())).decision.Block)
  const question = await call(owner, task.session, 'request_current_task_input_from_user', { revision: 2, message: 'Which renewal date is correct?' })
  Assert.equal((await send(stop())).decision, 'Continue')
  const waiting = await call(owner, task.session, 'current_task_read', {})
  Assert.deepEqual(question, waiting)
  Assert.deepEqual(waiting.binding, currentTask.binding)
  Assert.equal(waiting.state.status, 'waiting_for_input')

  await running.stop()
  // Restart from the previous schema with a pending question and shared memory.
  const storage = Path.join(dir, 'storage')
  let upgraded = 0
  for (const file of await Fs.readdir(storage, { recursive: true })) {
    if (!file.endsWith('.sqlite')) continue
    const db = new DatabaseSync(Path.join(storage, file))
    try {
      if (!db.prepare("SELECT 1 FROM sqlite_master WHERE name='org_session_bindings'").get()) continue
      db.exec('ALTER TABLE org_session_bindings RENAME TO org_harness_sessions')
      db.exec('ALTER TABLE org_scope_records RENAME TO org_desk')
      db.exec('ALTER TABLE org_retired_sessions RENAME TO org_retired_space_sessions')
      db.prepare('INSERT INTO org_retired_space_sessions VALUES (?,?)').run('deleted-thread', JSON.stringify(owner))
      upgraded++
    } finally { db.close() }
  }
  Assert.equal(upgraded, 1)
  running = await launch()
  await denied({ op: 'register', scope: owner, binding: binding(owner, 'deleted-thread') }, /malformed persisted record/)
  Assert.deepEqual(await call(owner, task.session, 'current_task_read', {}), waiting)
  Assert.equal((await call(engineer, 'engineering-session', 'memory_read', { id: 'shared-rule' })).revision, 2)
  await denied(session(owner, task.session, { op: 'task_change', revision: 2, change: { command: 'answer', request: waiting.state.request, answer: 'January' } }), /revision conflict/)
  await send(session(owner, task.session, { op: 'task_change', revision: 3, change: { command: 'answer', request: waiting.state.request, answer: 'January' } }))
  Assert.match(JSON.stringify((await send(submit())).additional_context), /January/)
  await call(owner, task.session, 'current_task_outcome', { revision: 4, summary: 'Renewal is January. Draft only; user approval still required.' })
  Assert.equal((await send(stop())).decision, 'Continue')
  const reviewable = await call(owner, task.session, 'current_task_read', {})
  Assert.equal(reviewable.state.status, 'reviewable')
  Assert.deepEqual(reviewable.details, currentTask.details)
  Assert.equal(reviewable.prior_user_updates.more, false)
  Assert.equal(reviewable.prior_user_updates.entries.length, 1)
  Assert.equal(reviewable.prior_user_updates.entries[0].revision, 4)
  Assert.equal(reviewable.prior_user_updates.entries[0].cause.question, waiting.state.question)
  Assert.equal(reviewable.prior_user_updates.entries[0].cause.answer, 'January')
  Assert.equal((await call(owner, task.session, 'current_task_read', { current_only: true })).prior_user_updates, undefined)
  await denied(session(owner, task.session, tool('accept_task', {}, task.session)), /not authorized/)
  await send(session(owner, task.session, { op: 'task_change', revision: 5, change: { command: 'accept' } }))
  await denied(session(owner, task.session, tool('current_task_read', {}, task.session)), /terminal/)

  for (const intent of [{ request_id: 'log' }, { request_id: 'defer', start: false }]) {
    const recorded = await call(owner, 'owner-session', 'create_task', { ...intent, details })
    Assert.deepEqual([recorded.revision, recorded.state], [1, { status: 'recorded' }])
    Assert.deepEqual(await call(owner, 'owner-session', 'create_task', { ...intent, details, start: true }), recorded)
  }

  await send({ op: 'initialize', owner }, '/small?small')
  await denied({ op: 'member', scope: owner, revision: 0, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } }, /response exceeds/, '/small?small')
  await denied({ op: 'member', scope: owner, revision: 0, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } }, /response exceeds/, '/small?small')
  await denied({ op: 'register', scope: engineer, binding: binding(engineer, 'small-session') }, /not authorized/, '/small?small')
  Assert.equal((await send({ op: 'member', scope: owner, revision: 0, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } }, '/small?small&response=2000')).revision, 1)
  await denied({ op: 'initialize', owner }, /invalid result_bytes/, '/small?small&response=0')
  await send({ op: 'member', scope: owner, revision: 1, principal: 'engineer', membership: { status: 'revoked' } })
  await denied(session(engineer, 'engineering-session', { op: 'manifest' }), /not authorized/)
  await denied(session(engineer, 'engineering-session', lifecycle('engineering-session', { hook_event_name: 'UserPromptSubmit', prompt: 'what matters?' })), /not authorized/)
  await denied(session(engineer, 'engineering-session', tool('memory_search', { query: '' }, 'engineering-session')), /not authorized/)
  await denied(session(owner, 'owner-session', { op: 'manifest' }), /not found/, '/other-org')
  await denied({ op: 'initialize', owner, padding: 'x'.repeat(100_001) }, /request exceeds/)
  console.log(`Cloudflare organization checks passed; two workerd processes; network service absent; ${dir}`)
} finally {
  await running.stop()
}
