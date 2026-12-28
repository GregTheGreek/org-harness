import * as Assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import * as ChildProcess from 'node:child_process'
import { once } from 'node:events'
import { createServer, type Socket } from 'node:net'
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
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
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
  const proc = ChildProcess.spawn(Path.join(root, 'target/debug/remorse-local'), ['hand-attach', endpoint, '2097152', '30000'], { stdio: ['pipe', 'pipe', 'pipe'] })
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

async function localAttachmentCheck(id: string) {
  const stateDir = Path.join(dir, 'server')
  const logs: Buffer[] = []
  let server: ChildProcess.ChildProcess | undefined
  let base = '', ownerToken = ''
  async function start() {
    await Fs.mkdir(stateDir, { recursive: true })
    await Fs.rm(Path.join(stateDir, 'local-url.txt'), { force: true })
    server = ChildProcess.spawn(Path.join(root, 'target/debug/remorse-local'), ['serve', stateDir], { stdio: ['ignore', 'pipe', 'pipe'] })
    children.push(server)
    server.stdout!.on('data', () => {})
    server.stderr!.on('data', chunk => logs.push(chunk))
    const deadline = Date.now() + 30000
    for (;;) {
      try {
        const url = new URL((await Fs.readFile(Path.join(stateDir, 'local-url.txt'), 'utf8')).trim())
        base = url.origin
        ownerToken = new URLSearchParams(url.hash.slice(1)).get('token')!
        break
      } catch {
        Assert.ok(Date.now() < deadline && server.exitCode === null, 'server startup failed')
        await new Promise(resolve => setTimeout(resolve, 25))
      }
    }
  }
  async function stop() {
    if (server?.exitCode === null && server.signalCode === null) {
      const exit = once(server, 'exit')
      server.kill('SIGTERM')
      await exit
    }
  }
  async function api(op: unknown, token = ownerToken, status = 200, origin = base) {
    const response = await fetch(base + '/api', { method: 'POST', headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json', Origin: origin }, body: JSON.stringify(op) })
    const value = await response.json() as any
    Assert.equal(response.status, status, JSON.stringify(value))
    for (const token of tokens) Assert.ok(!JSON.stringify(value).includes(token), 'server leaked bearer')
    return value
  }
  async function phase(expected: string, token = ownerToken) {
    const deadline = Date.now() + 30000
    for (;;) {
      const value = await api({ op: 'snapshot', format: 'records' }, token)
      if (value.hand?.connection.status === expected) return value.hand
      Assert.ok(Date.now() < deadline, `hand did not become ${expected}: ${JSON.stringify(value.hand)}`)
      await new Promise(resolve => setTimeout(resolve, 25))
    }
  }
  const endpoint = running.base.replace('http:', 'ws:') + '/hand/' + id
  const attach = (grant: any, token = ownerToken) => api({ op: 'hand_attach', endpoint, grant }, token)
  await start()
  try {
    const original = await api({ op: 'snapshot', format: 'records' })
    Assert.equal(original.hand, null)
    const health = () => api({ op: 'host_health' })
    Assert.equal((await health()).hand.status, 'detached')
    for(const asset of ['/', '/app.js', '/style.css']) Assert.equal((await fetch(base + asset)).status,404)
    let grant = await issue(owner, id)
    await api({ op: 'hand_attach', endpoint, grant }, 'invalid', 401)
    await api({ op: 'hand_attach', endpoint, grant }, ownerToken, 403, 'https://untrusted.example')
    for (const bad of ['ws://remote.example/hand', endpoint + '?token=secret', endpoint + '#secret', 'wss://name:secret@example.test/hand']) {
      await api({ op: 'hand_attach', endpoint: bad, grant }, ownerToken, 409)
    }
    await api({ op: 'hand_attach', endpoint, grant: { ...grant, expires_at_ms: 1 } }, ownerToken, 409)
    await api({ op: 'hand_attach', endpoint, grant: { ...grant, workbench: { ...limits, memory_bytes: Number.MAX_SAFE_INTEGER } } }, ownerToken, 409)
    const sockets = new Set<Socket>()
    const silent = createServer(socket => { sockets.add(socket); socket.on('data', () => {}); socket.on('close', () => sockets.delete(socket)) })
    silent.listen(0, '127.0.0.1')
    await once(silent, 'listening')
    try {
      const address = silent.address()
      Assert.ok(address && typeof address !== 'string')
      const pending = await api({ op: 'hand_attach', endpoint: `ws://127.0.0.1:${address.port}/hand`, grant })
      Assert.equal(pending.connection.status, 'connecting')
      await api({ op: 'hand_disconnect', id: pending.id })
      Assert.match((await phase('stopped')).connection.reason, /Disconnected locally/)
    } finally {
      for (const socket of sockets) socket.destroy()
      await new Promise<void>((resolve, reject) => silent.close(error => error ? reject(error) : resolve()))
    }
    const connected = await attach(grant)
    Assert.equal(connected.connection.status, 'connecting')
    await phase('connected')
    const attached = (await health()).hand
    Assert.equal(attached.connection.status, 'connected')
    Assert.equal(attached.id, connected.id)
    Assert.equal(attached.account, grant.binding.context.read_account)
    Assert.equal(attached.session, grant.binding.session)
    Assert.doesNotMatch(JSON.stringify(attached), /ws:|endpoint|operating_policy|preferences|token/)
    await api({ op: 'hand_attach', endpoint, grant }, ownerToken, 409)
    await api({ op: 'hand_disconnect', id: 'stale-connection' }, ownerToken, 409)
    const membership = { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' }
    await api({ op: 'team_set', revision: (await api({ op: 'team' })).revision, principal: 'engineer', membership })
    const invite = await api({ op: 'team_invite', revision: (await api({ op: 'team' })).revision, principal: 'engineer' })
    let memberToken = invite.token
    Assert.equal((await api({ op: 'snapshot', format: 'records' }, memberToken)).hand, null)
    Assert.equal((await api({ op: 'host_health' }, memberToken)).hand.status, 'detached')
    await api({ op: 'hand_disconnect', id: connected.id }, memberToken, 409)
    if (provider !== 'pi') {
      const computed = await inference(owner, id, 'local-connected-computation', [{ name: 'exec', input: { code: sum } }, null], { hand: true })
      Assert.equal(computed.turn.report.status, 'completed')
      const result = toolResult(computed.requests.at(-1))
      Assert.match(result, /sum.txt/)
      const texts = JSON.parse(result).content
      const flat = typeof texts === 'string' ? texts : texts.map((part: { text?: string }) => part.text ?? '').join('\n')
      const records = flat.split('\n').filter((line: string) => line.startsWith('{')).map((line: string) => JSON.parse(line))
      Assert.deepEqual(records[0].files.map(({ path, body }: { path: string; body: string }) => ({ path, body })), [{ path: 'sum.txt', body: '10\n' }])
      Assert.equal(records[0].completion, 'complete')
      Assert.equal(records[0].output_truncated, false)
      Assert.equal(records[1].completion, 'incomplete')
      Assert.equal(records[1].files.length, 0)
      await phase('stopped')
    } else {
      await api({ op: 'hand_disconnect', id: connected.id })
    }
    await revoke(owner, id)
    grant = await issue(owner, id)
    const removable = await attach(grant)
    await phase('connected')
    await api({ op: 'hand_disconnect', id: removable.id })
    const stopped = await phase('stopped')
    Assert.match(stopped.connection.reason, /Disconnected locally/)
    await api({ op: 'hand_disconnect', id: connected.id }, ownerToken, 409)
    await attach(grant)
    await phase('stopped')
    await revoke(owner, id)
    grant = await issue(owner, id)
    await attach({ ...grant, workbench: { ...limits, request_bytes: limits.request_bytes + 1 } })
    const deadline = Date.now() + 30000
    for (;;) {
      const hand = (await api({ op: 'snapshot', format: 'records' })).hand
      Assert.notEqual(hand.connection.status, 'connected', 'catalog rejection was shown as connected')
      if (hand.connection.status === 'stopped') break
      Assert.ok(Date.now() < deadline)
      await new Promise(resolve => setTimeout(resolve, 25))
    }
    const failedAttachment = (await health()).hand
    Assert.equal(failedAttachment.connection.status, 'stopped')
    Assert.equal(failedAttachment.workbench.request_bytes, limits.request_bytes + 1)
    Assert.equal(failedAttachment.session, id)
    Assert.doesNotMatch(JSON.stringify(failedAttachment), /ws:|endpoint":|operating_policy|preferences|token/)
    Assert.deepEqual((await health()).hand, failedAttachment)
    await revoke(owner, id)
    await attach(await issue(owner, id, Date.now() + 1000))
    await phase('connected')
    Assert.match((await phase('stopped')).connection.reason, /expired/)
    await revoke(owner, id)
    await attach(await issue(owner, id), memberToken)
    await phase('connected', memberToken)
    Assert.equal((await api({ op: 'snapshot', format: 'records' })).hand.connection.status, 'stopped')
    await api({ op: 'team_set', revision: (await api({ op: 'team' })).revision, principal: 'engineer', membership: { status: 'revoked' } })
    await api({ op: 'snapshot', format: 'records' }, memberToken, 401)
    Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 400)
    await api({ op: 'team_set', revision: (await api({ op: 'team' })).revision, principal: 'engineer', membership })
    memberToken = (await api({ op: 'team_invite', revision: (await api({ op: 'team' })).revision, principal: 'engineer' })).token
    await revoke(owner, id)
    await attach(await issue(owner, id), memberToken)
    await phase('connected', memberToken)
    const oldToken = memberToken
    memberToken = (await api({ op: 'team_invite', revision: (await api({ op: 'team' })).revision, principal: 'engineer' })).token
    await api({ op: 'snapshot', format: 'records' }, oldToken, 401)
    Assert.equal((await api({ op: 'snapshot', format: 'records' }, memberToken)).hand, null)
    Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 400)
    await revoke(owner, id)
    await attach(await issue(owner, id))
    await phase('connected')
    await stop()
    await start()
    const reopened = await api({ op: 'snapshot', format: 'records' })
    Assert.equal(reopened.hand, null)
    Assert.deepEqual(reopened.records.sources, original.records.sources)
    Assert.deepEqual(reopened.records.candidates, original.records.candidates)
    Assert.deepEqual(reopened.actions, original.actions)
    Assert.deepEqual(reopened.tasks, original.tasks)
    Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 400)
    await revoke(owner, id)
    const hostPolicy = { provider, workbench: limits, max_lease_ms: 300000 }
    await send({ binding: binding(owner, id), policy: hostPolicy }, '/configure-hand-control')
    let controlEndpoint = running.base + '/authenticated-hand-control/' + id
    const credential = 'fixture-owner-control'
    async function control(command: unknown, status = 200, auth = credential, extraHeaders = {}) {
      const response = await fetch(controlEndpoint, { method: 'POST', headers: { 'content-type': 'application/json', authorization: 'Bearer ' + auth, ...extraHeaders }, body: JSON.stringify(command) })
      Assert.equal(response.status, status)
      const body = await response.json() as any
      Assert.ok(!JSON.stringify(body).includes(credential))
      if (body.grant) tokens.push(body.grant.token)
      return body
    }
    await control({ op: 'inspect' }, 401, 'invalid')
    await control({ op: 'inspect' }, 409, 'fixture-engineer-control')
    await control({ op: 'inspect' }, 403, credential, { origin: running.base })
    await control({ op: 'inspect' }, 403, credential, { cookie: 'session=ignored' })
    await control({ op: 'issue', review: 'guessed', expires_at_ms: Date.now() + 60000 }, 409)
    await control({ op: 'inspect', scope: owner }, 409)
    const initial = await control({ op: 'inspect' })
    Assert.equal(initial.grant, null)
    Assert.equal(initial.view.available, provider !== 'pi')
    await control({ op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 600000 }, 409)
    const hostConnected = await api({ op: 'hand_host_connect', endpoint: controlEndpoint, credential })
    Assert.equal(hostConnected.state.status, 'ready')
    Assert.ok(!JSON.stringify(hostConnected).includes(credential))
    Assert.equal((await api({ op: 'snapshot', format: 'records' }, memberToken, 401)).hand_host, undefined)
    memberToken = (await api({ op: 'team_invite', revision: (await api({ op: 'team' })).revision, principal: 'engineer' })).token
    Assert.equal((await api({ op: 'snapshot', format: 'records' }, memberToken)).hand_host, null)
    await api({ op: 'hand_host_command', id: hostConnected.id, command: { op: 'revoke', review: initial.view.review } }, memberToken, 409)
    async function hostCommand(host: any, command: unknown, status = 200) {
      return api({ op: 'hand_host_command', id: host.id, command }, ownerToken, status)
    }
    if (provider === 'pi') {
      await hostCommand(hostConnected, { op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 60000 }, 409)
      Assert.equal((await control({ op: 'inspect' })).view.lease.phase, 'closed')
    } else {
      const issued = await hostCommand(hostConnected, { op: 'issue', review: initial.view.review, expires_at_ms: Date.now() + 60000 })
      Assert.ok(!JSON.stringify(issued).includes('"token"'))
      const liveHand = await phase('connected')
      await control({ op: 'revoke', review: initial.view.review }, 409)
      Assert.equal((await fetch(running.base + '/hand-ready?session=' + id)).status, 200)
      const current = await hostCommand(hostConnected, { op: 'inspect' })
      Assert.equal(current.state.view.lease.phase, 'ready')
      await send({ binding: binding(owner, id), policy: { ...hostPolicy, workbench: { ...limits, memory_bytes: limits.memory_bytes * 2 } } }, '/configure-hand-control')
      const changed = await hostCommand(hostConnected, { op: 'inspect' })
      Assert.equal(changed.state.view.policy.workbench.memory_bytes, limits.memory_bytes * 2)
      Assert.equal(changed.state.view.lease.workbench.memory_bytes, limits.memory_bytes)
      await hostCommand(hostConnected, { op: 'revoke', review: changed.state.view.review })
      await send({ binding: binding(owner, id), policy: hostPolicy }, '/configure-hand-control')
      await phase('stopped')
      Assert.equal((await control({ op: 'inspect' })).view.lease.phase, 'closed')
      const stalePolicy = (await hostCommand(hostConnected, { op: 'inspect' })).state.view.review
      await send({ binding: binding(owner, id), policy: { ...hostPolicy, max_lease_ms: 120000 } }, '/configure-hand-control')
      await hostCommand(hostConnected, { op: 'issue', review: stalePolicy, expires_at_ms: Date.now() + 60000 }, 409)
      Assert.equal((await api({ op: 'snapshot', format: 'records' })).hand_host.state.status, 'uncertain')
      const fresh = await hostCommand(hostConnected, { op: 'inspect' })
      Assert.notEqual(fresh.state.view.review, stalePolicy)
      const unused = await control({ op: 'issue', review: fresh.state.view.review, expires_at_ms: Date.now() + 60000 })
      const refresh = await hostCommand(hostConnected, { op: 'inspect' })
      Assert.equal(refresh.state.view.lease.phase, 'issued')
      await hostCommand(hostConnected, { op: 'revoke', review: refresh.state.view.review })
      await rejected(unused.grant, id, /401/)
      await api({ op: 'hand_disconnect', id: liveHand.id })
      await api({ op: 'hand_host_connect', endpoint: running.base + '/control-redirect/' + id, credential }, ownerToken, 409)
      const loss = await api({ op: 'hand_host_connect', endpoint: running.base + '/control-loss/' + id, credential })
      await hostCommand(loss, { op: 'issue', review: loss.state.view.review, expires_at_ms: Date.now() + 60000 }, 409)
      Assert.equal((await api({ op: 'snapshot', format: 'records' })).hand_host.state.status, 'uncertain')
      await hostCommand(loss, { op: 'issue', review: loss.state.view.review, expires_at_ms: Date.now() + 60000 }, 409)
      const reconciled = await hostCommand(loss, { op: 'inspect' })
      Assert.equal(reconciled.state.view.lease.phase, 'issued')
      Assert.equal(reconciled.state.view.revision, loss.state.view.revision + 1)
      await hostCommand(loss, { op: 'revoke', review: reconciled.state.view.review })
    }
    const lastHost = (await api({ op: 'snapshot', format: 'records' })).hand_host
    await api({ op: 'hand_host_forget', id: 'stale' }, ownerToken, 409)
    await api({ op: 'hand_host_forget', id: lastHost.id })
    Assert.equal((await api({ op: 'snapshot', format: 'records' })).hand_host, null)
    await api({ op: 'hand_host_connect', endpoint: controlEndpoint, credential })
    await stop()
    await start()
    Assert.equal((await api({ op: 'snapshot', format: 'records' })).hand_host, null)
    await stop()
    const localDb = new DatabaseSync(Path.join(stateDir, 'remorse.sqlite'), { readOnly: true })
    try {
      for (const row of localDb.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as { name: string }[]) {
        const data = JSON.stringify(localDb.prepare(`SELECT * FROM "${row.name.replaceAll('"','""')}"`).all())
        Assert.ok(!data.includes(credential), 'host credential stored in server')
      }
    } finally { localDb.close() }
    Assert.ok(!Buffer.concat(logs).toString().includes(credential), 'host credential logged')
    console.log('PASS authenticated cloud grant controls: exact scope, review CAS, policy drift, issue/attach/revoke, unused bearer revocation, uncertain response reconciliation, no redirect, no persisted credential')

    console.log(`PASS server hand (${provider === 'pi' ? 'transport only; Pi inference refused' : 'native computation'}): member isolation, origin checks, limits, cancel while connecting, stale disconnect, rejection, expiry, revoke/reissue, restart without reconnect`)
  } finally {
    await stop()
    await revoke(owner, id)
    const db = new DatabaseSync(Path.join(stateDir, 'remorse.sqlite'), { readOnly: true })
    try {
      const tables = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'org_%'").all() as { name: string }[]
      for (const { name } of tables) {
        const rows = JSON.stringify(db.prepare(`SELECT * FROM "${name.replaceAll('"', '""')}"`).all())
        for (const token of tokens) Assert.ok(!rows.includes(token), 'server persisted bearer')
        Assert.doesNotMatch(rows, /sum.txt|scratch_discarded/)
      }
    } finally { db.close() }
    const log = Buffer.concat(logs).toString()
    for (const token of tokens) Assert.ok(!log.includes(token), 'server logged bearer')
    await Fs.writeFile(Path.join(dir, 'local-hand.log'), log)
  }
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
    const document = { kind: 'json', title: 'Input', summary: 'Exact rows', evidence: 'Fixture', uncertainty: 'Synthetic' }
    for (const [expected, body] of [[null, '[7123400051,5]'], [1, '[7812300051,9]']])
      await call(owner, other, 'artifacts_write', { id: 'input-rows', expected, document: { ...document, body } })
    const transform = {
      hand: 'workbench', script: "jq 'add' rows.json > total.json", files: [{ path: 'rows.json', artifact: { id: 'input-rows', revision: 1 } }],
      outputs: ['total.json'], save: { ...document, path: 'total.json', id: 'subtotal', expected: null },
    }
    const opaque = { hand: 'workbench', script: "printf '\\000\\377\\200A' > raw", files: [], outputs: ['raw'],
      save: { ...document, id: 'opaque', kind: 'binary', expected: null, path: 'raw' } }
    const code = sum + [transform, opaque].map(input => ';text(await tools.workbench_run(' + JSON.stringify(input) + '))').join('')
    const result = await inference(owner, id, 'workbench', [{ name: 'exec', input: { code } }, null], { hand: true })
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
    Assert.equal(records[2]?.saved?.id, 'subtotal', returned)
    Assert.equal(records[2].saved.revision, 1)
    Assert.equal(records[2].files[0].body, undefined)
    Assert.equal(records[3]?.saved?.bytes, 4, returned)
    Assert.equal(records[3].files[0].sha256, createHash('sha256').update(Buffer.from([0,255,128,65])).digest('hex'))
    Assert.doesNotMatch(JSON.stringify(result.requests), /AP\+AQQ==/)
    Assert.doesNotMatch(JSON.stringify(result.requests), /\[7123400051,5\]|\[7812300051,9\]|7123400056/)
    Assert.equal(result.toolCalls.length, 0)
    Assert.ok(result.hooks.some((hook: any) => hook.invocation.event.event === 'before_tool'))
    console.log('PASS authenticated computation, fresh scratch, native hooks: ' + provider)
  }
  await first.ended
  if (provider !== 'pi') {
    const task = await call(owner, id, 'create_task', { request_id: 'offline-task', start: true, details: { title: 'Compute offline', rationale: 'Need a checked total', description: 'Calculate from the provided file, then leave a reviewable handoff; do not send.' } })
    await send({ op: 'attach_task', scope: owner, task: task.id })
    const manifest = await send(session(owner, task.session, { op: 'manifest' }))
    const control = { binding: manifest.binding, workbench: limits, expires: Date.now() + 300000 }
    // A task someone asks for starts at once, so its turn runs with the hand without a separate start.
    Assert.equal(task.state.status, 'running')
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
    await send({ binding: manifest.binding, policy: { provider, workbench: limits, max_lease_ms: 300000 } }, '/configure-hand-control')
    async function taskControl(command: unknown, status = 200) {
      const response = await fetch(running.base + '/authenticated-hand-control/' + task.session, { method: 'POST', headers: { 'content-type': 'application/json', authorization: 'Bearer fixture-owner-control' }, body: JSON.stringify(command) })
      Assert.equal(response.status, status)
      const value = await response.json() as any
      if (value.grant) tokens.push(value.grant.token)
      return value
    }
    const reviewed = await taskControl({ op: 'inspect' })
    const lease = await taskControl({ op: 'issue', review: reviewed.view.review, expires_at_ms: Date.now() + 60000 })
    const outcome = await call(owner, task.session, 'current_task_read', {})
    await send(session(owner, task.session, { op: 'task_change', revision: outcome.revision, change: { command: 'accept' } }))
    await taskControl({ op: 'revoke', review: lease.view.review })
    const terminal = await taskControl({ op: 'inspect' })
    Assert.equal(terminal.view.lease.phase, 'closed')
    await taskControl({ op: 'issue', review: terminal.view.review, expires_at_ms: Date.now() + 60000 }, 409)
    await rejected(lease.grant, task.session, /401/)
    console.log('PASS hand with attached task: human start, native Stop continuation, reviewable not accepted; terminal task permits revocation but not issuance')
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
    const resumed = client(await issue(owner, id), id)
    await ready(id, resumed)
    const again = { hand: 'workbench', script: "jq '. + 1' total > revised", files: [{ path: 'total', artifact: { id: 'subtotal', revision: 1 } }], outputs: ['revised'],
      save: { id: 'subtotal', expected: 1, path: 'revised', kind: 'json', title: 'Updated', summary: 'Adjusted', evidence: 'subtotal r1', uncertainty: 'Fixture' } }
    const copy = { hand: 'workbench', script: 'cat original > copy', files: [{ path: 'original', artifact: { id: 'opaque', revision: 1 } }], outputs: ['copy'],
      save: { ...again.save, id: 'opaque-copy', kind: 'binary', expected: null, path: 'copy' } }
    const code = [again, copy].map(input => 'text(await tools.workbench_run(' + JSON.stringify(input) + '))').join(';')
    const next = await inference(owner, id, 'artifact-resume', [{ name: 'exec', input: { code } }, null], { hand: true })
    Assert.match(toolResult(next.requests.at(-1)), /subtotal/)
    Assert.doesNotMatch(JSON.stringify(next.requests), /7123400056|7123400057/)
    Assert.doesNotMatch(JSON.stringify(next.requests), /AP\+AQQ==/)
    await resumed.ended
    const original = await call(owner, other, 'artifacts_read', { id: 'opaque', revision: 1 })
    const copied = await call(owner, other, 'artifacts_read', { id: 'opaque-copy', revision: 1 })
    Assert.equal(copied.info.bytes, 4)
    Assert.equal(copied.info.body_digest, original.info.body_digest)
    Assert.equal(copied.document, undefined)
    for (const revision of [1,2]) {
      const read = await call(owner, other, 'artifacts_read', { id: 'subtotal', revision })
      Assert.equal(JSON.parse(read.document.body), revision === 1 ? 7123400056 : 7123400057)
    }
    console.log('PASS exact private artifact hand input, receipt, restart and revision readback: ' + provider)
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
    await send({ op: 'member', scope: owner, revision: 4, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } })
    const blockedSave = { hand: 'workbench', script: 'echo 42 > revised', files: [], outputs: ['revised'], save: { ...again.save, id: 'denied-output', expected: null } }
    const saving = client(await issue(engineer, member), member)
    await ready(member, saving)
    const deniedSave = await inference(engineer, member, 'revoke-before-save', [{ name: 'exec', input: { code: 'text(await tools.workbench_run(' + JSON.stringify(blockedSave) + '))' } }], { hand: true, revokeBeforeSave: { scope: owner, revision: 5, principal: 'engineer' } })
    if (deniedSave.interrupted) Assert.deepEqual(deniedSave.interrupted, { request_id: 'revoke-before-save', retry: true })
    else Assert.equal(deniedSave.turn.report.status, 'failed')
    Assert.equal(deniedSave.requests.length, 1)
    await saving.ended
    await send({ op: 'member', scope: owner, revision: 6, principal: 'engineer', membership: { status: 'active', project: 'engineering', project_access: 'read', organization_access: 'read' } })
    const privateFiles = await call(engineer, member, 'artifacts_list', {})
    Assert.deepEqual(privateFiles.entries, [])
  }
  await localAttachmentCheck(other)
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
