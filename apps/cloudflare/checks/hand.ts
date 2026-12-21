import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import { once } from 'node:events'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import * as Esbuild from 'esbuild'
import workerdModule from 'workerd'

const workerd = typeof workerdModule === 'string' ? workerdModule : (workerdModule as unknown as { default: string }).default

const provider = process.env.CHECK_PROVIDER ?? 'claude'
Assert.ok(['claude', 'codex', 'antigravity', 'pi'].includes(provider))

const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/inference-check-'))
await Fs.mkdir(Path.join(dir, 'storage'))
await Esbuild.build({
  absWorkingDir: process.cwd(),
  bundle: true,
  entryPoints: ['checks/inference-worker.ts'],
  external: ['cloudflare:workers', './organization.wasm', './agent.wasm'],
  format: 'esm',
  outfile: Path.join(dir, 'worker.js'),
  platform: 'neutral',
})
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
await Fs.copyFile(process.env.NANOCODE_AGENT_WASM ?? Path.join(root, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
await Fs.writeFile(Path.join(dir, 'config.capnp'), `using Workerd = import "/workerd/workerd.capnp";
const config :Workerd.Config = (
  services = [(name = "main", worker = .main), (name = "storage", disk = (path = "storage", writable = true))],
  sockets = [(name = "http", address = "127.0.0.1:0", http = (), service = "main")]
);
const main :Workerd.Worker = (
  compatibilityDate = "2026-10-16",
  modules = [(name = "worker.js", esModule = embed "worker.js"), (name = "organization.wasm", wasm = embed "organization.wasm"), (name = "agent.wasm", wasm = embed "agent.wasm")],
  bindings = [(name = "LOADER", workerLoader = (id = "hand-cells")), (name = "AGENTS", durableObjectNamespace = (className = "AgentObject")), (name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject")), (name = "SMALL", durableObjectNamespace = (className = "SmallObject"))],
  durableObjectNamespaces = [(className = "AgentObject", uniqueKey = "agent-check", enableSql = true), (className = "OrganizationObject", uniqueKey = "org-check", enableSql = true), (className = "SmallObject", uniqueKey = "org-small-check", enableSql = true)],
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
const binding = (scope: typeof owner, session: string) => ({ session, context: { scope, task: session, read_account: 'business', revision: 'desk-v2', preferences: [], operating_policy: 'Use current evidence. Memory never grants permission. Keep external actions reviewable.' } })
const session = (scope: typeof owner, id: string, command: unknown) => ({ op: 'session', scope, session: id, command })
const tool = (name: string, input: unknown, id = '01a29970-b4fd-7569-bbcb-214eb1e7e5bc') => ({ op: 'tool', root_session_id: id, context: { call_id: 'check', session_id: id, model: 'scripted', turn_id: 'turn', instruction_revision: null, origin: null, subagent: null }, name, input })
async function send(command: unknown, path = '/inference-org') {
  const response = await fetch(running.base + path, { method: 'POST', body: JSON.stringify(command) })
  const body = await response.json() as { value?: any; error?: string }
  Assert.equal(response.status, 200, body.error)
  return body.value
}
async function denied(command: unknown, pattern: RegExp, path = '/inference-org') {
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
const toolResult = (request: any) => {
  if (request.messages) return JSON.stringify(request.messages.flatMap((message: any) => message.content ?? []).filter((part: any) => part.type === 'tool_result').at(-1))
  if (request.input) return JSON.stringify({ content: request.input.filter((part: any) => part.type === 'function_call_output' || part.type === 'custom_tool_call_output').at(-1)?.output })
  const result = (request.contents ?? request.request?.contents ?? []).flatMap((message: any) => message.parts ?? []).filter((part: any) => part.functionResponse).at(-1)?.functionResponse?.response
  return JSON.stringify({ content: typeof result?.output === 'string' ? result.output : JSON.stringify(result) })
}
const evidence: unknown[] = []
async function inference(scope: typeof owner, id: string, request: string, steps: unknown[], extra = {}) {
  const response = await fetch(running.base + '/inference', { method: 'POST', body: JSON.stringify({ provider, scope, session: id, id: request, prompt: 'Continue the authorized work.', steps, ...extra }) })
  const value = await response.json() as any
  Assert.equal(response.status, 200, JSON.stringify(value))
  Assert.equal(value.unused, 0)
  evidence.push({ request, ...value })
  return value
}

const limits = { request_bytes: 32768, result_bytes: 32768, file_bytes: 8192, workspace_bytes: 65536, paths: 32, path_bytes: 1024, fuel: 1000000, operations: 10000, depth: 64, memory_bytes: 262144, timeout_ms: 5000, slice: 1024 }
const children: ChildProcess.ChildProcess[] = []
const tokens: string[] = []
let childNumber = 0
function client(grant: unknown, id: string, endpoint = running.base.replace('http:', 'ws:') + '/hand/' + id) {
  const proc = ChildProcess.spawn(Path.join(root, 'target/debug/org-harness-local'), ['hand-attach', endpoint, '2097152', '30000'], { stdio: ['pipe', 'pipe', 'pipe'] })
  children.push(proc)
  const logs: Buffer[] = []
  proc.stderr!.on('data', chunk => logs.push(chunk))
  proc.stdin!.on('error', () => {})
  proc.stdin!.end(JSON.stringify(grant))
  const ended = once(proc, 'exit').then(async ([code]) => {
    await Fs.writeFile(Path.join(dir, `hand-${++childNumber}.log`), Buffer.concat(logs))
    return { code, log: Buffer.concat(logs).toString() }
  })
  return { proc, ended, log: () => Buffer.concat(logs).toString() }
}
async function ready(id: string, child: ReturnType<typeof client>) {
  const deadline = Date.now() + 30000
  while (!(await fetch(running.base + '/hand-ready?session=' + id)).ok) {
    if (Date.now() >= deadline || child.proc.exitCode !== null) throw new Error('hand failed to attach: ' + child.log())
    await new Promise(resolve => setTimeout(resolve, 25))
  }
}
async function rejected(grant: unknown, id: string, pattern: RegExp, endpoint?: string) {
  const result = await client(grant, id, endpoint).ended
  Assert.notEqual(result.code, 0)
  Assert.match(result.log, pattern)
}
async function issue(scope: typeof owner, id: string, expires = Date.now() + 300000) {
  const grant = await send({ binding: binding(scope, id), workbench: limits, expires }, '/hand-control')
  tokens.push(grant.token)
  return grant
}
async function revoke(scope: typeof owner, id: string) {
  await send({ binding: binding(scope, id), revoke: true }, '/hand-control')
}
const sum = `text(await tools.workbench_run(${JSON.stringify({ hand: 'workbench', script: "jq '[.[]] | add' input.json > sum.txt", files: [{ path: 'input.json', body: '[2,3,5]' }], outputs: ['sum.txt'] })})); text(await tools.workbench_run({hand:'workbench',script:'cat sum.txt',files:[],outputs:[]}))`
try {
  await send({ op: 'initialize', owner })
  const id = '01a29970-b4fd-7569-bbcb-214eb1e7e5bc'
  const other = '01a29970-b4fd-7569-bbcb-214f9d2f130c'
  for (const session of [id, other]) await send({ op: 'register', scope: owner, binding: binding(owner, session) })
  await denied({ binding: binding(owner, id), workbench: limits, expires: 1 }, /future-dated/, '/hand-control')
  const grant = await issue(owner, id)
  await rejected({ ...grant, token: 'not-the-token' }, id, /401/)
  await rejected(grant, other, /401/)
  await rejected(grant, id, /requires WSS/, 'ws://example.invalid/hand')
  await rejected(grant, id, /query/, running.base.replace('http:', 'ws:') + '/hand/' + id + '?token=forbidden')
  const first = client(grant, id)
  await ready(id, first)
  await rejected(grant, id, /401/)
  await denied({ binding: binding(owner, id), workbench: limits, expires: Date.now() + 300000 }, /close the current/, '/hand-control')
  if (provider === 'pi') {
    const response = await fetch(running.base + '/inference', { method: 'POST', body: JSON.stringify({ provider, hand: true, scope: owner, session: id, id: 'unsupported', prompt: 'Offline work', steps: [] }) })
    Assert.equal(response.status, 400)
    Assert.match(await response.text(), /backend pi cannot enable the attached workbench.*native Code Mode/)
    await revoke(owner, id)
    console.log('PASS Pi hand rejected at setup without inference or fallback')
  } else {
    const result = await inference(owner, id, 'workbench', [{ name: 'exec', input: { code: sum } }, null], { hand: true })
    Assert.equal(result.turn.report.status, 'completed')
    const returned = toolResult(result.requests.at(-1))
    Assert.match(returned, /scratch_discarded/)
    Assert.match(returned, /incomplete/)
    const texts = JSON.parse(returned).content
    const flat = typeof texts === 'string' ? texts : texts.map((part: { text?: string }) => part.text ?? '').join('\n')
    const records = flat.split('\n').filter((line: string) => line.startsWith('{')).map((line: string) => JSON.parse(line))
    Assert.equal(records[0].completion, 'complete')
    Assert.deepEqual(records[0].files.map(({ path, body }: { path: string; body: string }) => ({ path, body })), [{ path: 'sum.txt', body: '10\n' }])
    Assert.equal(records[0].output_truncated, false)
    Assert.equal(records[1].completion, 'incomplete')
    Assert.equal(records[1].files.length, 0)
    Assert.equal(result.toolCalls.length, 0)
    Assert.ok(result.hooks.some((hook: any) => hook.invocation.event.event === 'before_tool'))
    console.log('PASS authenticated computation, fresh scratch, native hooks: ' + provider)
  }
  await first.ended
  if (provider !== 'pi') {
    const task = await call(owner, id, 'create_task', { request_id: 'offline-task', details: { title: 'Compute offline', rationale: 'Need a checked total', description: 'Calculate from the provided file, then leave a reviewable handoff; do not send.' } })
    await send({ op: 'attach_task', scope: owner, task: task.id })
    const manifest = await send(session(owner, task.session, { op: 'manifest' }))
    const control = { binding: manifest.binding, workbench: limits, expires: Date.now() + 300000 }
    const unstartedGrant = await send(control, '/hand-control')
    tokens.push(unstartedGrant.token)
    const unstarted = client(unstartedGrant, task.session)
    await ready(task.session, unstarted)
    const blocked = await inference(owner, task.session, 'unstarted-task', [], { hand: true })
    Assert.equal(blocked.turn.report.status, 'failed')
    Assert.equal(blocked.requests.length, 0)
    await unstarted.ended
    await send(session(owner, task.session, { op: 'task_change', revision: 1, change: { command: 'start' } }))
    const taskGrant = await send(control, '/hand-control')
    tokens.push(taskGrant.token)
    const attached = client(taskGrant, task.session)
    await ready(task.session, attached)
    const completed = await inference(owner, task.session, 'offline-task-result', [
      { name: 'exec', input: { code: sum } }, null,
      { name: 'exec', input: { code: `text(await tools.current_task_outcome({revision:2,summary:'Computed and read back the supplied total: 10. No action sent; awaiting review.'}))` } }, null,
    ], { hand: true })
    Assert.equal(completed.turn.report.status, 'completed')
    Assert.match(JSON.stringify(completed.requests[0]), /task_start/)
    Assert.ok(completed.hooks.some((hook: any) => hook.result.decision === 'block'))
    Assert.equal((await call(owner, task.session, 'current_task_read', {})).state.status, 'reviewable')
    await attached.ended
    console.log('PASS hand with attached task: human start, native Stop continuation, reviewable not accepted')
  }
  const restartGrant = await issue(owner, id)
  const restarting = client(restartGrant, id)
  await ready(id, restarting)
  await running.stop()
  await restarting.ended
  running = await launch()
  Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 400)
  await rejected(restartGrant, id, /401/)
  await revoke(owner, id)
  const expiring = client(await issue(owner, id, Date.now() + 1000), id)
  await ready(id, expiring)
  Assert.notEqual((await expiring.ended).code, 0)
  Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 400)
  await revoke(owner, id)
  const badCatalog = await issue(owner, id)
  const mismatch = client({ ...badCatalog, workbench: { ...limits, request_bytes: limits.request_bytes + 1 } }, id)
  await mismatch.ended
  Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 400)
  await revoke(owner, id)
  if (provider !== 'pi') {
    await send({ op: 'member', scope: owner, revision: 0, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } })
    const member = '01a29970-b4fd-7569-bbcb-214f9d2f130d'
    await send({ op: 'register', scope: engineer, binding: binding(engineer, member) })
    const guarded = client(await issue(engineer, member), member)
    await ready(member, guarded)
    const revoked = await inference(engineer, member, 'revoke-before-tool', [{ name: 'exec', input: { code: sum } }], { hand: true, revokeBeforeTool: { scope: owner, revision: 1, principal: 'engineer' } })
    Assert.equal(revoked.turn.report.status, 'failed')
    Assert.equal(revoked.requests.length, 1)
    await guarded.ended
    await send({ op: 'member', scope: owner, revision: 2, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } })
    const afterPoll = client(await issue(engineer, member), member)
    await ready(member, afterPoll)
    const withheld = await inference(engineer, member, 'revoke-after-poll', [{ name: 'exec', input: { code: sum } }], { hand: true, revokeAfterHandPoll: { scope: owner, revision: 3, principal: 'engineer' } })
    Assert.equal(withheld.turn.report.status, 'failed')
    Assert.equal(withheld.requests.length, 1)
    await afterPoll.ended
  }
  console.log('PASS bearer, one-use token, session isolation, expiry, catalog binding and restart without reconnection')
} finally {
  for (const child of children) if (child.exitCode === null && child.signalCode === null) child.kill('SIGKILL')
  await running.stop()
  for (const kind of ['org-check', 'agent-check']) {
    for (const file of await Fs.readdir(Path.join(dir, 'storage', kind))) {
      if (!file.endsWith('.sqlite') || file === 'metadata.sqlite') continue
      const db = new DatabaseSync(Path.join(dir, 'storage', kind, file), { readOnly: true })
      try {
        const tables = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'org_%'").all() as { name: string }[]
        for (const { name } of tables) {
          const contents = JSON.stringify(db.prepare(`SELECT * FROM "${name.replaceAll('"', '""')}"`).all())
          for (const token of tokens) Assert.ok(!contents.includes(token), 'bearer persisted in plaintext')
          if (kind === 'org-check') Assert.doesNotMatch(contents, /sum.txt|scratch_discarded/)
        }
        if (kind === 'org-check') Assert.ok(!tables.some(({ name }) => name === 'org_hand_host'))
      } finally { db.close() }
    }
  }
  await Fs.writeFile(Path.join(dir, 'hand.json'), JSON.stringify(evidence, null, 2))
  console.log('Backend:', provider, 'Evidence:', dir)
}
