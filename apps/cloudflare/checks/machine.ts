// The development hand through the real host Worker, against a local grpc-web stub of boxd that runs the real hand client.
// Chats and spaces hand shell work to tasks; each task runs in its own session on its own machine, deleted when the task ends.
// No boxd service, machine or credential is used.
import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import * as Crypto from 'node:crypto'
import { once } from 'node:events'
import * as Fs from 'node:fs/promises'
import * as Http from 'node:http'
import * as Path from 'node:path'
import * as Url from 'node:url'
import * as Esbuild from 'esbuild'
import * as Ui from '../host/ui.mjs'
import workerdModule from 'workerd'

const workerd = typeof workerdModule === 'string' ? workerdModule : (workerdModule as unknown as { default: string }).default
const root = Path.resolve('../..')
const hand = Path.join(root, 'target/debug/remorse-local')
const dir = await Fs.mkdtemp(Path.join(root, 'output/machine-check-'))

// boxd's own message definitions, so the stub speaks the wire format the pinned SDK sends.
type Message = { encode(value: unknown): { finish(): Uint8Array }; decode(bytes: Uint8Array): Record<string, any>; fromPartial(value: unknown): unknown }
type Method = { name: string; requestType: Message; responseType: Message }
const definitions = await import(Url.pathToFileURL(Path.resolve('node_modules/@boxd-sh/sdk/dist/_generated/definitions.js')).href) as { BoxdApiDefinition: { fullName: string; methods: Record<string, Method> } }
const methods = new Map(Object.values(definitions.BoxdApiDefinition.methods).map(method => [`/${definitions.BoxdApiDefinition.fullName}/${method.name}`, method]))

const machineId = 'vm-fixture'
/** Every file the host wrote to the machine. No reply to a client may carry one. */
const granted: { path: string; text: string; mode: number }[] = []
const apiKey = 'bxd_synthetic_fixture_key'
type Vm = { status: string; files: Map<string, { text: string; mode: number }>; child: ChildProcess.ChildProcess | undefined }
const stub = {
  status: 'hibernated', calls: [] as string[], files: new Map<string, { text: string; mode: number }>(),
  child: undefined as ChildProcess.ChildProcess | undefined, logs: [] as Buffer[],
  /** Fresh machines restored from the template, their calls in order, and the ones boxd deleted. */
  locked: new Map<string, { auth?: string; ssh?: boolean; hibernate?: number }>(), created: false, forks: new Map<string, Vm>(), forkCalls: [] as string[], gone: new Set<string>(), lastFork: undefined as ChildProcess.ChildProcess | undefined,
  /** The task session each copy was made for, from its `session` label, and the copies the host deleted. */
  sessions: new Map<string, string>(), destroyed: [] as string[],
  /** One call to answer by dropping the connection after its effect, or before it when `before` is set. */
  drop: undefined as { call: string; before?: boolean } | undefined,
  startExit: undefined as number | undefined,
  stopExit: undefined as number | undefined,
  /** Whether the agent user has a process running, as the host's `pgrep -u agent` sees it. */
  agentBusy: false,
}
const frame = (flag: number, payload: Uint8Array) => {
  const out = Buffer.alloc(5 + payload.length)
  out[0] = flag
  out.writeUInt32BE(payload.length, 1)
  out.set(payload, 5)
  return out
}
function frames(body: Buffer) {
  const out: Uint8Array[] = []
  for (let at = 0; at < body.length;) {
    const length = body.readUInt32BE(at + 1)
    out.push(body.subarray(at + 5, at + 5 + length))
    at += 5 + length
  }
  return out
}
const words = (line: string) => [...line.matchAll(/'([^']*)'|(\S+)/g)].map(match => match[1] ?? match[2]!)
const alive = (child: ChildProcess.ChildProcess | undefined) => child !== undefined && child.exitCode === null && child.signalCode === null
/** Every push the host ran on a machine, as the script's arguments: URL and branch. */
const pushes: string[][] = []
/** Receive-packs the forwarder must refuse with the push's live grant, tried before each push runs, with the status each gets. */
const refusals: [string, number][] = []
const pkt = (line: string) => (line.length + 4).toString(16).padStart(4, '0') + line
async function probe(url: string, ref: string) {
  const path = new URL(url).pathname, zero = '0'.repeat(40), a = 'a'.repeat(40), b = 'b'.repeat(40)
  for (const [target, line] of [[path, `${a} ${b} refs/heads/master\0report-status\n`], [path, `${zero} ${b} refs/heads/master\0report-status\n`],
    [path, `${zero} ${b} refs/heads/other\0report-status\n`], [path, `${a} ${b} refs/heads/${ref}\0report-status\n`], [path, `${a} ${zero} refs/heads/${ref}\0report-status\n`],
    [path, `${zero} ${b} refs/heads/${ref}\0report-status\n${zero} ${b} refs/heads/master\n`], [path.replace('/remorse.git', '/other.git'), `${zero} ${b} refs/heads/${ref}\0report-status\n`]] as [string, string][])
    refusals.push([line.split('\0')[0]! + (target === path ? '' : ' (other repository)'), (await fetch(base + target + '/git-receive-pack', { method: 'POST',
      headers: { 'content-type': 'application/x-git-receive-pack-request' }, body: line.split(/(?<=\n)/).map(pkt).join('') + '0000PACK' })).status])
}
async function run(vm: Vm, argv: string[]): Promise<{ exitCode: number; stdout: string }> {
  if (argv[0] === 'pgrep') {
    Assert.deepEqual(argv, ['pgrep', '-u', 'agent'])
    return stub.agentBusy ? { exitCode: 0, stdout: '4242\n' } : { exitCode: 1, stdout: '' }
  }
  // A push runs the host's script as the agent; here it runs as this user with the fixture's agent home.
  if (argv[2] === '-u') {
    Assert.deepEqual(argv.slice(0, 8), ['sudo', '-n', '-u', 'agent', '-H', '--', 'sh', '-c'])
    if (argv[9] === 'push') { pushes.push(argv.slice(10)); await probe(argv[10]!, argv[11]!) }
    return await new Promise(resolve => ChildProcess.execFile('sh', argv.slice(7), { env: { ...process.env, HOME: agentHome } },
      (error, stdout, stderr) => resolve({ exitCode: error ? Number((error as { code?: unknown }).code ?? 1) : 0, stdout: stdout + stderr })))
  }
  const [sudo, flag, script, ...args] = argv
  Assert.deepEqual([sudo, flag], ['sudo', '-n'])
  const running = alive(vm.child)
  if (script === '/opt/harness/hand/status') return { exitCode: 0, stdout: running ? 'active\n' : 'inactive\n' }
  if (script === '/opt/harness/hand/stop') {
    if (stub.stopExit !== undefined) return { exitCode: stub.stopExit, stdout: '' }
    vm.child?.kill('SIGTERM')
    return { exitCode: 0, stdout: '' }
  }
  Assert.equal(script, '/opt/harness/hand/start')
  if (stub.startExit !== undefined) return { exitCode: stub.startExit, stdout: '' }
  if (args.length !== 3) return { exitCode: 2, stdout: '' }
  if (running) return { exitCode: 3, stdout: '' }
  const grant = vm.files.get('/run/harness/grant.json')
  if (!grant) return { exitCode: 4, stdout: '' }
  vm.files.delete('/run/harness/grant.json')
  // The machine's as-agent wrapper does not exist here: the shell runs under /usr (BOXD_MACHINE.root) as this user.
  Assert.deepEqual(JSON.parse(grant.text).development, { root: '/usr', max_sessions: 4, output_bytes: 65536, max_yield_ms: 30000 })
  const child = ChildProcess.spawn(hand, ['hand-attach', ...args], { stdio: ['pipe', 'ignore', 'pipe'], env: { ...process.env, REMORSE_DEV_WRAPPER: '/usr/bin/env' } })
  child.stderr!.on('data', chunk => stub.logs.push(chunk))
  child.stdin!.on('error', () => {})
  child.stdin!.end(grant.text)
  vm.child = child
  if (vm === stub) stub.child = child
  else stub.lastFork = child
  return { exitCode: 0, stdout: '' }
}
async function answer(name: string, request: Record<string, any>[]): Promise<unknown[]> {
  if (name === 'Whoami') return [{ userId: 'fixture', displayName: 'fixture' }]
  if (name === 'CreateVmFromSnapshot') {
    Assert.equal(request[0]!.snapshot, 'remorse-template')
    Assert.equal(request[0]!.isolated, true)
    // Named and labelled for the owner (owner@example.test) and the task, so the boxd dashboard shows whom each machine serves.
    Assert.match(request[0]!.name, /^owner-[0-9a-f]{6}$/)
    const { session, ...labels } = request[0]!.labels as Record<string, string>
    Assert.deepEqual(labels, { harness: 'fork', user: 'owner' })
    Assert.ok(session && request[0]!.name.endsWith(session.replace(/-/g, '').slice(-6)), JSON.stringify(request[0]!.labels))
    // The first copy is `stub` itself, whose calls the earlier cases count in stub.calls.
    const first = !stub.created
    stub.created = true
    const id = first ? machineId : `vm-fork-${stub.forks.size + 1}`
    if (first) stub.status = 'running'
    else stub.forks.set(id, { status: 'running', files: new Map(), child: undefined })
    stub.sessions.set(id, session!)
    return [{ machine: { vmId: id, name: request[0]!.name, status: 'running', os: 'linux', deleteAtMs: Date.now() + request[0]!.deleteAfterSecs * 1000, deleteAfterCron: '' } }]
  }
  // After a not-found answer the SDK asks whether the machine is in another region; it is nowhere.
  if (name === 'FindElsewhere') return [{}]
  const id = (request[0]!.vmId ?? request[0]!.vm) as string
  // The lockdown every copy gets before its first attach, by machine.
  if (name === 'SetProxyAuth' || name === 'SetSsh' || name === 'SetAutoHibernateTimeout') {
    const set = stub.locked.get(id) ?? {}
    if (name === 'SetProxyAuth') set.auth = request[0]!.auth
    if (name === 'SetSsh') set.ssh = request[0]!.enabled
    if (name === 'SetAutoHibernateTimeout') set.hibernate = request[0]!.timeoutSecs
    stub.locked.set(id, set)
    return [name === 'SetProxyAuth' ? { auth: request[0]!.auth } : {}]
  }
  if (stub.gone.has(id)) throw Object.assign(new Error('gone'), { grpc: 5 })
  const vm: Vm = id === machineId ? stub : stub.forks.get(id)!
  Assert.ok(vm, `${name} on unknown machine ${id}`)
  if (name === 'GetVm') return [{ vmId: id, name: 'fixture', status: vm.status, os: 'linux' }]
  if (name === 'DestroyVm') {
    vm.child?.kill('SIGKILL')
    stub.gone.add(id)
    stub.destroyed.push(id)
    return [{}]
  }
  if (name === 'SetDeleteAfter') return [{ deleteAtMs: Date.now() + request[0]!.deleteAfterSecs * 1000 }]
  if (name === 'WakeVm') { vm.status = 'running'; return [{}] }
  if (name === 'HibernateVm') { vm.status = 'hibernated'; return [{}] }
  Assert.equal(vm.status, 'running', `${name} on a ${vm.status} machine`)
  if (name === 'FsWrite') {
    const path = new TextDecoder().decode(request[0]!.path)
    const text = Buffer.concat(request.map(chunk => chunk.data as Uint8Array)).toString()
    vm.files.set(path, { text, mode: request[0]!.mode })
    granted.push({ path, text, mode: request[0]!.mode })
    return [{ bytesWritten: text.length, entry: { path: request[0]!.path, name: Buffer.from('grant.json'), size: text.length, mode: request[0]!.mode } }]
  }
  Assert.equal(name, 'Exec')
  const { exitCode, stdout } = await run(vm, words(request[0]!.command))
  return [...(stdout ? [{ data: Buffer.from(stdout) }] : []), { exitCode }]
}
const server = Http.createServer(async (request, response) => {
  const chunks: Buffer[] = []
  for await (const chunk of request) chunks.push(chunk)
  const body = Buffer.concat(chunks)
  const method = methods.get(request.url!)
  Assert.ok(method, `unexpected boxd call ${request.url}`)
  Assert.equal(request.headers.authorization, `Bearer ${apiKey}`)
  const name = method.name
  const decoded = frames(body).map(payload => method.requestType.decode(payload))
  // The warm machine's calls go to stub.calls, a fresh machine's to stub.forkCalls.
  const argv = name === 'Exec' ? words(decoded[0]!.command) : []
  const label = name === 'Exec' ? 'Exec ' + (argv[0] === 'pgrep' ? 'pgrep' : argv[2] === '-u' ? 'push' : Path.basename(argv[2]!)) : name
  const lockdown = name === 'SetProxyAuth' || name === 'SetSsh' || name === 'SetAutoHibernateTimeout'
  if (name !== 'Whoami' && name !== 'FindElsewhere' && !lockdown) ((name === 'CreateVmFromSnapshot' ? stub.created : decoded[0]?.vmId !== machineId) ? stub.forkCalls : stub.calls).push(label)
  const dropped = stub.drop?.call === stub.calls.at(-1) ? stub.drop : undefined
  if (dropped) stub.drop = undefined
  if (dropped?.before) { request.socket.destroy(); return }
  let replies: unknown[]
  try { replies = await answer(name, decoded) }
  catch (error) {
    if (!(error as { grpc?: number }).grpc) throw error
    response.writeHead(200, { 'content-type': 'application/grpc-web+proto' })
    response.end(frame(0x80, Buffer.from(`grpc-status:${(error as { grpc: number }).grpc}\r\ngrpc-message:not%20found\r\n`)))
    return
  }
  if (dropped) { request.socket.destroy(); return }
  response.writeHead(200, { 'content-type': 'application/grpc-web+proto' })
  for (const reply of replies) response.write(frame(0, method.responseType.encode(method.responseType.fromPartial(reply)).finish()))
  response.end(frame(0x80, Buffer.from('grpc-status:0\r\n')))
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
const boxd = `http://127.0.0.1:${(server.address() as { port: number }).port}`

// GitHub for the push: a bare repository behind `git http-backend`, the agent's checkout of it, and every authorization it saw.
const git = (args: string, cwd: string) => ChildProcess.execSync(`git ${args}`, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim()
const githubRoot = Path.join(dir, 'github'), upstream = Path.join(githubRoot, 'odyslam/remorse.git')
const agentHome = Path.join(dir, 'agent'), checkout = Path.join(agentHome, 'work/remorse')
await Fs.mkdir(Path.dirname(upstream), { recursive: true })
await Fs.mkdir(Path.dirname(checkout), { recursive: true })
git(`init -q --bare -b master ${upstream}`, dir)
git('config http.receivepack true', upstream)
git(`clone -q ${upstream} ${checkout}`, dir)
git('config user.name Machine', checkout)
git('config user.email machine@harness.test', checkout)
git('config commit.gpgsign false', checkout)
git('config core.hooksPath /dev/null', checkout)
git('commit -q --allow-empty -m base', checkout)
git('push -q origin master', checkout)
const githubAuthorizations: string[] = []
// The App's key, as GitHub issues it (PKCS #1), and the REST calls the host made as the App or the member.
const appKey = Crypto.generateKeyPairSync('rsa', { modulusLength: 2048 })
const githubCalls: string[] = []
const bot = { name: 'remorse-harness[bot]', email: '9+remorse-harness[bot]@users.noreply.github.com' }
function appJwt(header: string | undefined) {
  const [head, payload, signature] = (header ?? '').replace(/^Bearer /, '').split('.')
  if (!head || !payload || !signature || !Crypto.verify('RSA-SHA256', Buffer.from(`${head}.${payload}`), appKey.publicKey, Buffer.from(signature, 'base64url'))) return false
  const claims = JSON.parse(Buffer.from(payload, 'base64url').toString()) as { iss: string; exp: number }
  return claims.iss === 'Iv-fixture' && claims.exp > Date.now() / 1000
}
async function githubRest(request: Http.IncomingMessage, path: string): Promise<[number, unknown]> {
  const chunks: Buffer[] = []
  for await (const chunk of request) chunks.push(chunk)
  const body = chunks.length ? JSON.parse(Buffer.concat(chunks).toString()) : undefined
  const auth = request.headers.authorization, asBot = auth === 'Bearer ghs_bot_1', asMember = auth === 'Bearer ghu_owner_1'
  githubCalls.push(`${request.method} ${path.replace(/^\/repos\/odyslam\/remorse/, '')} ${asBot ? 'bot' : asMember ? 'member' : appJwt(auth) ? 'app' : 'anonymous'}`)
  const repo = '/repos/odyslam/remorse'
  if (request.method === 'GET' && path === repo + '/installation') return appJwt(auth) ? [200, { id: 7 }] : [401, { message: 'Bad credentials' }]
  if (request.method === 'POST' && path === '/app/installations/7/access_tokens') {
    if (!appJwt(auth)) return [401, { message: 'Bad credentials' }]
    Assert.deepEqual(body, { repositories: ['remorse'], permissions: { contents: 'write' } })
    return [201, { token: 'ghs_bot_1' }]
  }
  const compare = /^\/repos\/odyslam\/remorse\/compare\/master\.\.\.(.+)$/.exec(path)
  if (request.method === 'GET' && compare && asBot) {
    const ref = decodeURIComponent(compare[1]!)
    const shas = git(`rev-list --reverse master..${ref}`, upstream).split('\n').filter(Boolean)
    return [200, { behind_by: Number(git(`rev-list --count ${ref}..master`, upstream)), total_commits: shas.length, merge_base_commit: { sha: git(`merge-base master ${ref}`, upstream) },
      commits: shas.map(sha => ({ sha, commit: { message: git(`log -1 --format=%B ${sha}`, upstream) + '\n', tree: { sha: git(`rev-parse ${sha}^{tree}`, upstream) } } })) }]
  }
  if (request.method === 'POST' && path === repo + '/git/commits' && asBot) {
    Assert.deepEqual(Object.keys(body).sort(), ['message', 'parents', 'tree'])
    const sha = ChildProcess.execFileSync('git', ['commit-tree', body.tree, '-p', body.parents[0]], { cwd: upstream, input: body.message, encoding: 'utf8',
      env: { ...process.env, GIT_AUTHOR_NAME: bot.name, GIT_AUTHOR_EMAIL: bot.email, GIT_COMMITTER_NAME: 'GitHub', GIT_COMMITTER_EMAIL: 'noreply@github.com' } }).trim()
    return [201, { sha }]
  }
  if (request.method === 'PATCH' && path === repo + '/git/refs/heads/master' && asMember) {
    Assert.equal(body.force, false)
    try { git(`merge-base --is-ancestor master ${body.sha}`, upstream) } catch { return [422, { message: 'Update is not a fast forward' }] }
    git(`update-ref refs/heads/master ${body.sha}`, upstream)
    return [200, { object: { sha: body.sha } }]
  }
  const branch = /^\/repos\/odyslam\/remorse\/git\/refs\/heads\/(remorse-agent\/push-[A-Za-z0-9_-]{12})$/.exec(path)
  if (request.method === 'DELETE' && branch && asBot) { git(`update-ref -d refs/heads/${branch[1]}`, upstream); return [204, null] }
  return [404, { message: 'Not Found' }]
}
const githubServer = Http.createServer(async (request, response) => {
  const url = new URL(request.url!, 'http://github.invalid')
  if (url.pathname.startsWith('/api/')) {
    const [status, value] = await githubRest(request, url.pathname.slice(4) + url.search).catch(error => [500, { message: String(error) }] as [number, unknown])
    response.writeHead(status, { 'content-type': 'application/json' }).end(status === 204 ? undefined : JSON.stringify(value))
    return
  }
  githubAuthorizations.push(String(request.headers.authorization))
  const child = ChildProcess.spawn('git', ['http-backend'], { env: { ...process.env, GIT_PROJECT_ROOT: githubRoot, GIT_HTTP_EXPORT_ALL: '1', REMOTE_USER: 'x-access-token',
    REQUEST_METHOD: request.method!, PATH_INFO: url.pathname, QUERY_STRING: url.search.slice(1), CONTENT_TYPE: request.headers['content-type'] ?? '' } })
  request.pipe(child.stdin)
  const chunks: Buffer[] = []
  for await (const chunk of child.stdout) chunks.push(chunk)
  const out = Buffer.concat(chunks), split = out.indexOf('\r\n\r\n')
  const headers: Record<string, string> = {}
  let status = 200
  for (const line of out.subarray(0, split).toString().split('\r\n')) {
    const at = line.indexOf(':'), name = line.slice(0, at).toLowerCase(), value = line.slice(at + 1).trim()
    if (name === 'status') status = Number.parseInt(value)
    else headers[name] = value
  }
  response.writeHead(status, headers).end(out.subarray(split + 4))
})
githubServer.listen(0, '127.0.0.1')
await once(githubServer, 'listening')
const githubGit = `http://127.0.0.1:${(githubServer.address() as { port: number }).port}`

const { privateKey, publicKey } = Crypto.generateKeyPairSync('rsa', { modulusLength: 2048 })
const jwks = { keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'ephemeral-local-check', alg: 'RS256', use: 'sig' }] }
const issuer = 'https://fixture-access.invalid', audience = 'fixture-machine-check'
const encode = (value: unknown) => Buffer.from(JSON.stringify(value)).toString('base64url')
function token(email: string) {
  const payload = encode({ alg: 'RS256', kid: 'ephemeral-local-check' }) + '.' + encode({ iss: issuer, aud: [audience], email, sub: email, exp: Math.floor(Date.now() / 1000) + 600 })
  return payload + '.' + Crypto.sign('RSA-SHA256', Buffer.from(payload), privateKey).toString('base64url')
}
const owner = token('owner@example.test'), member = token('member@example.test')

await Fs.mkdir(Path.join(dir, 'storage'))
await Esbuild.build({ absWorkingDir: process.cwd(), bundle: true, entryPoints: ['checks/machine-worker.ts'],
  external: ['cloudflare:workers', './organization.wasm', './agent.wasm'], format: 'esm', outfile: Path.join(dir, 'worker.js'), platform: 'neutral', plugins: [Ui.plugin] })
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
await Fs.copyFile(process.env.NANOCODE_AGENT_WASM ?? Path.join(root, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
const text = (name: string, value: string) => `(name = ${JSON.stringify(name)}, text = ${JSON.stringify(value)})`
await Fs.writeFile(Path.join(dir, 'config.capnp'), `using Workerd = import "/workerd/workerd.capnp";
const config :Workerd.Config = (
  services = [(name = "main", worker = .main), (name = "storage", disk = (path = "storage", writable = true)),
    (name = "loopback", network = (allow = ["local"]))],
  sockets = [(name = "http", address = "127.0.0.1:0", http = (), service = "main")]
);
const main :Workerd.Worker = (
  compatibilityDate = "2026-10-16",
  globalOutbound = "loopback",
  modules = [(name = "worker.js", esModule = embed "worker.js"), (name = "organization.wasm", wasm = embed "organization.wasm"), (name = "agent.wasm", wasm = embed "agent.wasm")],
  bindings = [${[
    text('PLAN_SECRET', 'synthetic-fixture-not-a-credential'), text('ACCESS_ISSUER', issuer), text('ACCESS_AUDIENCE', audience),
    text('OWNER_EMAIL', 'owner@example.test'), text('ORGANIZATION', 'org'), text('OWNER_PROJECT', 'executive'), text('READ_ACCOUNT', 'business'),
    text('CONTEXT_REVISION', 'machine-check-v1'), text('OPERATING_POLICY', 'Memory never grants permission. Drafts require review.'),
    text('MODEL_PROVIDER', 'claude'), text('MODEL', 'claude-haiku-5-5'), text('FIXTURE_JWKS', JSON.stringify(jwks)), text('FIXTURE_BOXD', boxd), text('FIXTURE_GIT', githubGit),
    text('GITHUB_APP', JSON.stringify({ client_id: 'Iv-fixture', repository: 'odyslam/remorse' })), text('GITHUB_APP_SECRET', 'synthetic-app-secret'),
    text('GITHUB_APP_PRIVATE_KEY', appKey.privateKey.export({ type: 'pkcs1', format: 'pem' }) as string),
    text('MEMBERS', JSON.stringify({ 'member@example.test': { principal: 'member', project: 'engineering' } })),
    text('BOXD_API_KEY', apiKey), text('BOXD_MACHINE', JSON.stringify({ endpoint: boxd, root: '/usr', lease_minutes: 10, idle_seconds: 5, max_machines: 3 })),
    '(name = "LOADER", workerLoader = (id = "machine-cells"))',
    '(name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject"))',
    '(name = "SESSIONS", durableObjectNamespace = (className = "SessionObject"))',
    '(name = "DIRECTORY", durableObjectNamespace = (className = "DirectoryObject"))',
    '(name = "PLANS", durableObjectNamespace = (className = "MockPlans"))',
  ].join(',\n')}],
  durableObjectNamespaces = [(className = "OrganizationObject", uniqueKey = "machine-org-check", enableSql = true), (className = "SessionObject", uniqueKey = "machine-session-check", enableSql = true), (className = "DirectoryObject", uniqueKey = "machine-directory-check", enableSql = true), (className = "MockPlans", uniqueKey = "machine-plans-check", enableSql = true)],
  durableObjectStorage = (localDisk = "storage")
);
`)
const proc = ChildProcess.spawn(workerd, ['serve', 'config.capnp', '--experimental', '--control-fd=3'], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe', 'pipe'] })
const logs: Buffer[] = []
proc.stdout!.on('data', chunk => logs.push(chunk))
proc.stderr!.on('data', chunk => logs.push(chunk))
const base = await new Promise<string>((resolve, reject) => {
  let pending = ''
  proc.stdio[3]!.on('data', chunk => {
    pending += chunk.toString()
    let end: number
    while ((end = pending.indexOf('\n')) >= 0) {
      const event = JSON.parse(pending.slice(0, end))
      pending = pending.slice(end + 1)
      if (event.event === 'listen' && event.socket === 'http') resolve(`http://127.0.0.1:${event.port}`)
    }
  })
  proc.once('exit', code => reject(new Error(`workerd exited ${code}: ${Buffer.concat(logs)}`)))
})

async function api(command: unknown, status = 200, identity = owner, path = '/api') {
  const response = await fetch(base + path, { method: 'POST', headers: { 'content-type': 'application/json', origin: base, 'cf-access-jwt-assertion': identity }, body: JSON.stringify(command) })
  const body = await response.text()
  Assert.equal(response.status, status, body)
  for (const { text } of granted) Assert.ok(!body.includes(JSON.parse(text).token), 'a reply carried the grant')
  return JSON.parse(body)
}
const hand_ = (action: string, fields = {}) => ({ op: 'development_hand', action, ...fields })
const attach = (session: string, status = 200) => api(hand_('enable', { session }), status)
/** The status a WebSocket upgrade to `path` gets. Node's fetch refuses upgrade headers. */
async function upgrade(path: string, bearer: string) {
  const request = Http.request(base + path, { headers: { connection: 'Upgrade', upgrade: 'websocket', 'sec-websocket-version': '13',
    'sec-websocket-key': Crypto.randomBytes(16).toString('base64'), authorization: 'Bearer ' + bearer } })
  request.end()
  const [response] = await Promise.race([once(request, 'response'), once(request, 'upgrade')]) as [Http.IncomingMessage]
  response.socket.destroy()
  return response.statusCode
}
const handRoute = (session: string, bearer: string) => upgrade('/hand/' + session, bearer)
async function turn(session: string, request: string, steps: unknown[], after: string | null = null) {
  await fetch(base + '/__fixture/script', { method: 'POST', body: JSON.stringify(steps) })
  await api({ op: 'conversation_send', session, request, prompt: 'Change the code on the development machine.', after })
  const deadline = Date.now() + 30_000
  for (;;) {
    const state = (await api({ op: 'conversation', session })).conversation.turns.find((turn: { request: string }) => turn.request === request)?.state
    if (state?.status === 'completed' || state?.status === 'interrupted') return { state, ...await requests() }
    Assert.ok(Date.now() < deadline, 'turn timeout')
    await new Promise(resolve => setTimeout(resolve, 50))
  }
}
/** Every model request since the script was set, and how many scripted answers are left. */
const requests = async () => await (await fetch(base + '/__fixture/requests')).json() as { requests: string[]; unused: number; blocked: number }
const calls = () => stub.calls.splice(0)
/** The machine's calls without status reads and delete-timer renewals, which every attach of a copy makes. */
const ops = () => calls().filter(call => call !== 'GetVm' && call !== 'SetDeleteAfter')
const handExited = async () => {
  for (const child of [stub.child, ...[...stub.forks.values()].map(vm => vm.child)]) if (child && alive(child)) await once(child, 'exit')
}
const forkCalls = () => stub.forkCalls.splice(0)
const newSession = async () => {
  const created = await api({ op: 'session_new', role: 'executive' })
  await api({ op: 'session_create', session: created.session, role: 'executive', digest: created.digest })
  return created.session as string
}
type Task = { id: string; session: string; revision: number; details: { title: string }; state: { status: string; cause?: Record<string, unknown> }; attempt?: { revision: number; state: { status: string } }; archived: boolean }
/** The task titled `title` once a turn for a revision after `revision` settled, as `identity` reads it in Activity. */
async function task(title: string, revision = 0, identity = owner): Promise<Task> {
  const deadline = Date.now() + 90_000
  for (;;) {
    const found = ((await api({ op: 'activity' }, 200, identity)).places as { tasks: Task[] }[]).flatMap(place => place.tasks).find(t => t.details.title === title)
    if (found && found.attempt && found.attempt.revision > revision && ['finished', 'failed'].includes(found.attempt.state.status)) return found
    Assert.ok(Date.now() < deadline, `task ${title} did not settle: ${JSON.stringify(found)}`)
    await new Promise(resolve => setTimeout(resolve, 100))
  }
}
const details = (title: string) => ({ title, rationale: 'Someone asked for it.', description: `${title}. Make the change on the development machine and report what the commands printed.` })
const create = (title: string, request: string) => ({ name: 'create_task', input: { request_id: request, details: details(title), start: true } })
/** A task turn ends with its reviewable outcome at `revision`, through Code Mode while a hand is attached. */
const done = (revision: number, hand = true) => hand ? { name: 'exec', input: { code: `text(await tools.current_task_outcome(${JSON.stringify({ revision, summary: 'Done.' })}))` } }
  : { name: 'current_task_outcome', input: { revision, summary: 'Done.' } }
/** Whether any model request since the script was set carries `pattern`, such as a command's output in its tool result. */
const seen = async (pattern: RegExp) => (await requests()).requests.some(request => pattern.test(request))
const tools = (request: string) => (JSON.parse(request).tools as { name: string }[]).map(tool => tool.name)
const held = async () => ((await api(hand_('inspect'))).machines as { id: string; task_session: string | null; state: string }[]).map(machine => [machine.id, machine.task_session, machine.state])
const shell = { name: 'exec', input: { code: "text(await tools.dev_exec_command({hand:'workbench',cmd:'echo auto-$((4*4))',workdir:'/usr'}))" } }
const forkShell = { name: 'exec', input: { code: "text(await tools.dev_exec_command({hand:'workbench',cmd:'echo fork-$((3*3))',workdir:'/usr'}))" } }

try {
  // Without the vendor key the operation and the route are off, and nothing reaches the vendor.
  Assert.match((await api(hand_('inspect'), 409, owner, '/__fixture/inert/api')).error, /not configured/)
  Assert.equal(await upgrade('/__fixture/inert/hand/s', 'x'), 404)
  Assert.equal((await api(hand_('inspect'), 403, member)).error, 'Only the owner manages the development hand.')
  for (const invalid of [hand_('enable'), hand_('inspect', { session: 'x' }), hand_('start', { session: 'x' }), { ...hand_('revoke'), extra: 1 }]) await api(invalid, 400)
  Assert.deepEqual(calls(), [])
  console.log('PASS development hand stays off without its settings and refuses members and malformed requests')

  const chat = await newSession()
  // The hand route skips Access sign-in, so it answers only for the session that is attaching or attached.
  Assert.equal(await handRoute(chat, 'forged'), 404)
  const idle = await api(hand_('inspect'))
  Assert.equal(idle.machine.state, 'Hibernated')
  Assert.deepEqual(idle.machines, [])
  // A chat holds no machine, so the console cannot attach one to it.
  Assert.match((await attach(chat, 403)).error, /open task/)

  // A chat's reply hands the work to a new task and ends; the task runs in its own session and gets a fresh machine.
  const ui = 'Make the save button green'
  const started = await turn(chat, 'ui', [create(ui, 'ui'), `Started a new thread, "${ui}".`, 'YES', shell, done(2), null])
  Assert.equal(started.state.status, 'completed', JSON.stringify(started.state))
  Assert.ok(!['dev_machine_attach', 'dev_machine_exec', 'github_push', 'exec'].some(name => tools(started.requests[0]!).includes(name)), tools(started.requests[0]!).join())
  Assert.ok(['list_tasks', 'create_task', 'follow_up_task'].every(name => tools(started.requests[0]!).includes(name)))
  Assert.match(started.requests[0]!, /never runs shell work itself/)
  Assert.ok(!tools(started.requests[0]!).includes('Bash'), 'a chat reply has no virtual filesystem')
  const first = await task(ui)
  Assert.equal(first.attempt!.state.status, 'finished', JSON.stringify(first) + Buffer.concat(stub.logs))
  Assert.notEqual(first.session, chat)
  const firstRun = await requests()
  Assert.equal(firstRun.unused, 0)
  Assert.match(firstRun.requests[2]!, /YES or NO/)
  // The task's turn has its machine's shell: an attached hand switches the turn to Code Mode.
  Assert.deepEqual(tools(firstRun.requests[3]!), ['exec', 'wait'])
  Assert.match(firstRun.requests[3]!, /This `workbench` hand is the organization's remote development machine/)
  Assert.match(firstRun.requests[3]!, /never ask a person to run commands, run the app locally or send screenshots[^"]*Commit without asking/)
  Assert.match(firstRun.requests[4]!, /auto-16/)
  Assert.equal(first.state.status, 'reviewable')
  Assert.deepEqual(ops(), ['CreateVmFromSnapshot', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal(stub.sessions.get(machineId), first.session)
  Assert.deepEqual(stub.locked.get(machineId), { auth: 'on', ssh: false, hibernate: 600 })
  const [grant] = granted
  Assert.equal(granted.length, 1)
  Assert.equal(grant!.path, '/run/harness/grant.json')
  Assert.equal(grant!.mode, 0o600)
  const parsed = JSON.parse(grant!.text)
  Assert.deepEqual(Object.keys(parsed).sort(), ['binding', 'development', 'expires_at_ms', 'token', 'workbench'])
  Assert.equal(parsed.binding.session, first.session)
  Assert.ok(parsed.expires_at_ms > Date.now() && parsed.expires_at_ms <= Date.now() + 10 * 60_000)
  Assert.ok(!stub.files.has('/run/harness/grant.json'), 'the start consumes the grant file')
  Assert.deepEqual((await held()).map(([id, owned]) => [id, owned]), [[machineId, first.session]])
  // The one-use grant cannot connect again.
  const replay = ChildProcess.spawn(hand, ['hand-attach', base.replace('http:', 'ws:') + '/hand/' + first.session, String(2 ** 21), '30000'], { stdio: ['pipe', 'ignore', 'ignore'] })
  replay.stdin!.end(grant!.text)
  Assert.notEqual((await once(replay, 'exit'))[0], 0)
  Assert.equal(firstRun.blocked, 0)
  console.log('PASS a chat reply hands the work to a new task and ends; the task gets a fresh locked-down machine: wake, grant file 0600, detached start, grant used once')

  // A follow-up that ships with the open task joins it: the chat steers the task, which runs on the same machine.
  const more = await turn(chat, 'ui-more', [{ name: 'follow_up_task', input: { id: first.id, message: 'Also make the cancel button grey.' } }, `Added this to the open thread "${ui}".`, shell, done(first.revision + 1), null], 'ui')
  Assert.equal(more.state.status, 'completed', JSON.stringify(more.state))
  const second = await task(ui, first.revision)
  Assert.deepEqual([second.session, second.state.status, second.attempt!.state.status], [first.session, 'reviewable', 'finished'])
  // The task's thread reads back both turns, each with the tools it called; a member outside the private chat reads nothing.
  const thread = (await api({ op: 'task_conversation', session: first.session })).turns as { prompt: string; state: { status: string }; steps?: string[] }[]
  Assert.equal(thread.length, 2, JSON.stringify(thread))
  Assert.ok(thread.every(turn => turn.state.status !== 'running' && turn.steps?.includes('exec')), JSON.stringify(thread))
  Assert.match(thread[1]!.prompt, /cancel button grey/)
  await api({ op: 'task_conversation', session: first.session }, 404, member)
  const moreRun = await requests()
  Assert.equal(moreRun.unused, 0)
  // The task already has its machine, so no decision pass runs and no copy is made.
  Assert.ok(!moreRun.requests.some(request => /YES or NO/.test(request)))
  Assert.ok(await seen(/auto-16/))
  Assert.ok(!ops().includes('CreateVmFromSnapshot'))
  // Separate work gets its own task, session and fresh machine.
  const auth = 'Change the auth scheme'
  const separate = await turn(chat, 'auth', [create(auth, 'auth'), `Started a new thread, "${auth}".`, 'YES', forkShell, done(2), null], 'ui-more')
  Assert.equal(separate.state.status, 'completed', JSON.stringify(separate.state))
  const other = await task(auth)
  Assert.ok(other.session !== first.session && other.session !== chat)
  Assert.match((await requests()).requests[4]!, /fork-9/)
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['CreateVmFromSnapshot', 'SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.deepEqual((await held()).map(([id, owned]) => [id, owned]), [[machineId, first.session], ['vm-fork-1', other.session]])
  // The chat's own sessions never held a machine.
  Assert.ok((await held()).every(([, owned]) => owned !== chat))
  console.log('PASS a follow-up joins its open task on the same machine and its thread reads back with tools; separate work gets its own task and machine; the chat holds none')

  const released = await api(hand_('revoke'))
  Assert.equal(released.machine.state, 'Hibernated')
  Assert.ok(calls().includes('HibernateVm'))
  forkCalls()
  Assert.equal(stub.status, 'hibernated')
  await handExited()
  Assert.equal(await handRoute(first.session, parsed.token), 404)
  // Machines asleep stay with their tasks.
  Assert.deepEqual((await held()).map(([id, owned, state]) => [id, owned, state]), [[machineId, first.session, 'Hibernated'], ['vm-fork-1', other.session, 'Hibernated']])

  // A lost reply to the start is never sent again: the state is Uncertain until a status read.
  stub.drop = { call: 'Exec start' }
  Assert.match((await attach(first.session, 409)).error, /outcome is unknown/)
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('inspect'))).machine.state, 'Uncertain')
  Assert.match((await attach(first.session, 409)).error, /Uncertain/)
  Assert.deepEqual(calls(), [])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  const recovery = calls()
  Assert.equal(recovery[0], 'GetVm', 'status is read before any release call')
  Assert.deepEqual(recovery.filter(call => call !== 'GetVm'), ['Exec stop', 'HibernateVm'])
  Assert.ok(!recovery.includes('Exec start'))
  await handExited()

  // A lost wake that never took effect: the status read finds the machine asleep and nothing else is sent.
  stub.drop = { call: 'WakeVm', before: true }
  await attach(first.session, 409)
  // Before the wake, a copy's attach reads that boxd still has it and renews its delete timer.
  Assert.deepEqual(calls(), ['GetVm', 'SetDeleteAfter', 'WakeVm'])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  Assert.deepEqual(calls(), ['GetVm'])

  // A start the machine refuses leaves Failed; release reads status, stops and hibernates.
  stub.startExit = 3
  Assert.match((await attach(first.session, 409)).error, /already running/)
  stub.startExit = undefined
  Assert.equal((await api(hand_('inspect'))).machine.state, 'Failed')
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start', 'Exec stop', 'HibernateVm'])
  Assert.equal(stub.status, 'hibernated')

  // A hand that does not stop keeps the machine awake: hibernation would keep the process.
  await attach(first.session)
  calls()
  stub.stopExit = 1
  Assert.match((await api(hand_('revoke'), 409)).error, /did not stop/)
  Assert.deepEqual(ops(), ['Exec stop'])
  Assert.equal(stub.status, 'running')
  stub.stopExit = undefined
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  Assert.deepEqual(ops(), ['Exec stop', 'HibernateVm'])
  await handExited()
  console.log('PASS lost replies are not replayed: Uncertain or Failed until a status read, then release; a hand that will not stop is not hibernated')

  // A follow-up wakes the task's sleeping machine; a hand that dropped, as when a release restarts the host, reconnects at the next turn.
  const woke = await turn(chat, 'ui-wake', [{ name: 'follow_up_task', input: { id: first.id, message: 'Run the checks again.' } }, 'Added it.', shell, done(second.revision + 1), null], 'auth')
  Assert.equal(woke.state.status, 'completed', JSON.stringify(woke.state))
  const third = await task(ui, second.revision)
  Assert.ok(await seen(/auto-16/))
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  stub.child!.kill('SIGKILL')
  await handExited()
  await turn(chat, 'ui-drop', [{ name: 'follow_up_task', input: { id: first.id, message: 'And once more.' } }, 'Added it.', shell, done(third.revision + 1), null], 'ui-wake')
  const fourth = await task(ui, third.revision)
  Assert.equal(fourth.attempt!.state.status, 'finished', JSON.stringify(fourth) + Buffer.concat(stub.logs))
  Assert.ok(await seen(/auto-16/))
  Assert.deepEqual(ops(), ['Exec stop', 'HibernateVm', 'WakeVm', 'FsWrite', 'Exec start'])
  // A process the agent left running, such as a build, keeps the machine awake past the idle period with no turn.
  stub.agentBusy = true
  const checked = Date.now() + 20_000
  while (!stub.calls.includes('Exec pgrep')) {
    Assert.ok(Date.now() < checked, 'the idle alarm never checked for agent processes')
    await new Promise(resolve => setTimeout(resolve, 250))
  }
  await new Promise(resolve => setTimeout(resolve, 7_000))
  Assert.equal((await held())[0]![2], 'Attached')
  Assert.ok(alive(stub.child), 'the hand stopped while the agent still had a process running')
  const checks = ops()
  Assert.ok(checks.length >= 2 && checks.every(call => call === 'Exec pgrep'), checks.join())
  // Once nothing of the agent runs, the machine sleeps by itself at the next idle check and stays with its task.
  stub.agentBusy = false
  const deadline = Date.now() + 20_000
  while ((await held())[0]![2] !== 'Hibernated') {
    Assert.ok(Date.now() < deadline, 'the idle machine did not hibernate')
    await new Promise(resolve => setTimeout(resolve, 250))
  }
  Assert.deepEqual(ops(), ['Exec pgrep', 'Exec stop', 'HibernateVm'])
  Assert.deepEqual((await held())[0]!.slice(0, 2), [machineId, first.session])
  await handExited()
  console.log('PASS a follow-up wakes the task\'s own machine, a dropped hand reconnects at the next turn, a machine still running an agent process stays awake, and an idle machine sleeps and stays with its task')

  // A thread without a machine works in its in-process virtual filesystem; it attaches its machine mid-turn and runs commands in that same turn.
  const build = 'Run the build'
  const vfs = { name: 'Bash', input: { command: "printf '[2,3,5]' > in.json && jq add in.json && pwd" } }
  await turn(chat, 'build', [create(build, 'build'), 'Started.', 'NO', vfs, { name: 'dev_machine_attach', input: {} }, { name: 'dev_machine_exec', input: { cmd: 'echo task-$((5*5)) && pwd && exit 3', workdir: '/usr' } }, done(2, false), null], 'ui-drop')
  const built = await task(build)
  Assert.equal(built.attempt!.state.status, 'finished', JSON.stringify(built))
  const buildRun = await requests()
  Assert.equal(buildRun.unused, 0)
  Assert.ok(['Bash', 'Read', 'Write', 'dev_machine_attach', 'dev_machine_exec'].every(name => tools(buildRun.requests[3]!).includes(name)))
  Assert.match(buildRun.requests[4]!, /stdout[^,]*"10[^,]*\/workspace/)
  Assert.match(buildRun.requests[5]!, /This thread's development machine owner-[0-9a-f]{6} is attached[^"]*dev_machine_exec/)
  Assert.match(buildRun.requests[6]!, /exit 3\\ntask-25\\n\/usr/)
  Assert.equal(stub.sessions.get('vm-fork-2'), built.session)
  Assert.equal(pushes.length, 0)
  console.log('PASS a thread without a machine computes in its in-process virtual filesystem, then attaches its own machine mid-turn and runs commands in that turn')

  // Spaces: a contributor's request starts a task with its own machine; another contributor's follow-up joins it and runs as them.
  async function said(room: string, request: string, steps: unknown[], identity = owner) {
    await fetch(base + '/__fixture/script', { method: 'POST', body: JSON.stringify(steps) })
    Assert.equal((await api({ op: 'space_send', space: room, request, text: '@agent change the API routes' }, 200, identity)).mention, true)
    const deadline = Date.now() + 30_000
    for (;;) {
      const reply = ((await api({ op: 'space_messages', space: room })).messages as { request: string; reply?: { status: string } }[]).find(m => m.request === request)?.reply
      if (reply && reply.status !== 'running') return { reply, ...await requests() }
      Assert.ok(Date.now() < deadline, 'space reply timeout')
      await new Promise(resolve => setTimeout(resolve, 50))
    }
  }
  forkCalls()
  const room = (await api({ op: 'space_create', name: 'Dev room', goal: 'Ship the API' })).id as string
  await api({ op: 'space_member', space: room, principal: 'member', role: 'contributor' })
  const routes = 'Add the projects API route'
  const asked = await said(room, 'm1', [create(routes, 'routes'), `Started a new thread, "${routes}".`, 'YES', shell, done(2), null], member)
  Assert.equal(asked.reply.status, 'completed', JSON.stringify(asked.reply))
  Assert.ok(!['dev_machine_attach', 'dev_machine_exec', 'exec'].some(name => tools(asked.requests[0]!).includes(name)))
  Assert.match(asked.requests[0]!, /never runs shell work itself/)
  const spaceTask = await task(routes, 0, member)
  Assert.equal(spaceTask.attempt!.state.status, 'finished', JSON.stringify(spaceTask) + Buffer.concat(stub.logs))
  Assert.equal(spaceTask.state.status, 'reviewable')
  Assert.ok(await seen(/auto-16/))
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['CreateVmFromSnapshot', 'SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal(stub.sessions.get('vm-fork-3'), spaceTask.session)
  const steered = await said(room, 'm2', [{ name: 'follow_up_task', input: { id: spaceTask.id, message: 'Also change the parameters of the xyz route.' } }, `Added this to the open thread "${routes}".`, shell, done(spaceTask.revision + 1), null])
  Assert.equal(steered.reply.status, 'completed', JSON.stringify(steered.reply))
  const steeredTask = await task(routes, spaceTask.revision, member)
  Assert.equal(steeredTask.session, spaceTask.session)
  Assert.equal(steeredTask.attempt!.state.status, 'finished', JSON.stringify(steeredTask))
  Assert.ok(!forkCalls().includes('CreateVmFromSnapshot'))
  // A space member reads the space task's thread through the same op.
  Assert.equal(((await api({ op: 'task_conversation', session: spaceTask.session }, 200, member)).turns as unknown[]).length, 2)
  // Someone other than the thread's starter comments in the thread itself and steers it; its next turn runs as them.
  await fetch(base + '/__fixture/script', { method: 'POST', body: JSON.stringify([shell, done(steeredTask.revision + 1), null]) })
  // The comment carries an image, as a chat message can; an image on a change that is not a follow-up or answer is refused.
  const png = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAACAQMAAACnuvRZAAAAA1BMVEUiqmZsij9aAAAADElEQVQI12NgYGAAAAAEAAEnNCcKAAAAAElFTkSuQmCC'
  const pngId = Crypto.createHash('sha256').update(Buffer.from(png.split(',')[1]!, 'base64')).digest('hex')
  await api({ op: 'space_task_change', space: room, id: steeredTask.id, revision: steeredTask.revision, change: { command: 'accept' }, images: [png] }, 400)
  const commented = await api({ op: 'space_task_change', space: room, id: steeredTask.id, revision: steeredTask.revision, change: { command: 'followup', message: 'Rename the route to /v2/projects.' }, images: [png] })
  Assert.equal(commented.task.state.cause.followed_by, 'owner', JSON.stringify(commented))
  const commentedTask = await task(routes, steeredTask.revision, member)
  Assert.equal(commentedTask.session, spaceTask.session)
  Assert.equal(commentedTask.attempt!.state.status, 'finished', JSON.stringify(commentedTask))
  Assert.ok((await requests()).requests.some(request => request.includes('Rename the route') && request.includes('iVBORw0KGgoAAAANSUhEUgAAAAM')), 'the thread turn reads the image')
  // The thread shows what each person typed, never the host's wrapper for the model; its start turn has no message.
  const typed = ((await api({ op: 'task_conversation', session: spaceTask.session }, 200, member)).turns as { prompt: string }[]).map(turn => turn.prompt)
  Assert.deepEqual(typed, ['', 'Also change the parameters of the xyz route.', 'Rename the route to /v2/projects.'])
  Assert.deepEqual(((await api({ op: 'task_conversation', session: spaceTask.session }, 200, member)).turns as { images?: string[] }[]).map(turn => turn.images ?? []), [[], [], [pngId]])
  const picture = async (id: string, identity = member) => {
    const response = await fetch(`${base}/images/thread/${spaceTask.session}/${id}`, { headers: { 'cf-access-jwt-assertion': identity } })
    return [response.status, Buffer.from(await response.arrayBuffer()).toString('base64')]
  }
  Assert.deepEqual(await picture(pngId), [200, png.split(',')[1]])
  Assert.equal((await picture('0'.repeat(64)))[0], 404)

  // A release resets the session mid-turn: the attempt fails, the thread shows that turn ended, and a rerun runs.
  const transcript = () => api({ op: 'task_conversation', session: spaceTask.session }, 200, member)
  await fetch(base + '/__fixture/script', { method: 'POST', body: JSON.stringify([shell, { hang: true }]) })
  await api({ op: 'space_task_change', space: room, id: commentedTask.id, revision: commentedTask.revision, change: { command: 'followup', message: 'Rename it again.' } })
  for (const deadline = Date.now() + 30_000; (await requests()).unused; ) {
    Assert.ok(Date.now() < deadline, 'the turn did not reach its hanging request')
    await new Promise(resolve => setTimeout(resolve, 100))
  }
  const runningTurn = (await transcript()).turns.at(-1)
  Assert.equal(runningTurn.state.status, 'running')
  Assert.ok(runningTurn.state.steps.includes('exec'))
  Assert.ok((await fetch(base + '/__fixture/reset/' + spaceTask.session, { method: 'POST' })).ok)
  const lost = await task(routes, commentedTask.revision, member)
  Assert.equal(lost.attempt!.state.status, 'failed', JSON.stringify(lost))
  const history = await transcript(), lostTurn = history.turns.at(-1)
  Assert.equal(history.revision, lost.attempt!.revision)
  Assert.equal(lostTurn.request, runningTurn.request)
  Assert.deepEqual(lostTurn.steps, runningTurn.state.steps)
  Assert.deepEqual([lostTurn.state.status, lostTurn.state.reason], ['interrupted', 'host_restarted'])
  Assert.equal((await requests()).requests.length, 2, 'no model replay after reset')
  await fetch(base + '/__fixture/script', { method: 'POST', body: JSON.stringify([shell, done(lost.revision + 1), null]) })
  await api({ op: 'space_task_change', space: room, id: lost.id, revision: lost.revision, change: { command: 'followup', message: 'rerun' } })
  const rerun = await task(routes, lost.revision, member)
  Assert.equal(rerun.attempt!.state.status, 'finished', JSON.stringify(rerun))
  Assert.equal((await transcript()).turns.at(-1).state.status, 'completed')
  console.log('PASS in a space, a contributor\'s request starts a task on its own machine, another contributor\'s follow-up joins it on that machine, someone other than its starter steers it from the thread itself with an image, and members read its thread and image')

  // At most three machines are awake. Held ones are never put to sleep, so a fourth task runs without a machine.
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  for (const session of [first.session, other.session, built.session]) Assert.equal((await attach(session)).machine.state, 'Attached')
  calls(); forkCalls()
  const capped = 'Profile the build'
  await turn(chat, 'capped', [create(capped, 'capped'), 'Started.', 'YES', done(2, false), null], 'build')
  const cappedTask = await task(capped)
  Assert.ok(!tools((await requests()).requests.at(-1)!).includes('exec'))
  Assert.equal(cappedTask.attempt!.state.status, 'finished', JSON.stringify(cappedTask))
  Assert.ok(!forkCalls().includes('CreateVmFromSnapshot'), 'the cap stops a fourth awake machine')
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  calls(); forkCalls()
  // A machine boxd deleted by its own timer leaves the pool, and its task gets a fresh one at its next turn.
  stub.gone.add('vm-fork-2')
  await turn(chat, 'rebuild', [{ name: 'follow_up_task', input: { id: built.id, message: 'Build again.' } }, 'Added it.', forkShell, done(built.revision + 1), null], 'capped')
  const rebuilt = await task(build, built.revision)
  Assert.equal(rebuilt.attempt!.state.status, 'finished', JSON.stringify(rebuilt))
  Assert.ok(await seen(/fork-9/))
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['CreateVmFromSnapshot', 'SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal(stub.sessions.get('vm-fork-4'), built.session)
  Assert.ok(!(await held()).some(([id]) => id === 'vm-fork-2'))
  console.log('PASS at most three machines are awake, and a machine boxd deleted leaves the pool for a fresh one')

  // A task that is cancelled, archived or completed gives up its machine: the host deletes it, it does not sleep.
  await api({ op: 'tasks', command: { command: 'change', id: other.id, revision: other.revision, change: { command: 'cancel', reason: 'Not needed after all.' } } })
  const cancelled = ((await api({ op: 'activity' })).places as { tasks: Task[] }[]).flatMap(place => place.tasks).find(t => t.id === other.id)
  Assert.equal(cancelled?.state.status, 'cancelled', JSON.stringify(cancelled))
  Assert.ok(stub.destroyed.includes('vm-fork-1'), stub.destroyed.join())
  await api({ op: 'archive_task', id: first.id, archived: true })
  Assert.ok(stub.destroyed.includes(machineId), stub.destroyed.join())
  const ended = await held()
  Assert.ok(!ended.some(([, owned]) => owned === other.session || owned === first.session), JSON.stringify(ended))
  // An open task keeps its machine, and the task without one has none to delete.
  Assert.ok(ended.some(([, owned]) => owned === built.session) && ended.some(([, owned]) => owned === spaceTask.session))
  Assert.ok(!ended.some(([, owned]) => owned === cappedTask.session))
  await handExited()
  console.log('PASS a cancelled or archived task\'s machine is deleted; open tasks keep theirs')

  // GitHub pushes: the member connects their own account, and a push from a task uses it through the one-push forwarder.
  const signIn = async (identity: string, code: string, status = 302) => {
    const started = await fetch(base + '/github/connect', { headers: { 'cf-access-jwt-assertion': identity }, redirect: 'manual' })
    Assert.equal(started.status, 302)
    const authorize = new URL(started.headers.get('location')!)
    Assert.equal(authorize.origin + authorize.pathname, 'https://github.com/login/oauth/authorize')
    Assert.equal(authorize.searchParams.get('client_id'), 'Iv-fixture')
    Assert.equal(authorize.searchParams.get('redirect_uri'), base + '/github/callback')
    Assert.equal(authorize.searchParams.get('code_challenge_method'), 'S256')
    return { state: authorize.searchParams.get('state')!, finish: async (as = identity) => {
      const finished = await fetch(base + `/github/callback?state=${authorize.searchParams.get('state')}&code=${code}`, { headers: { 'cf-access-jwt-assertion': as }, redirect: 'manual' })
      Assert.equal(finished.status, status, await finished.clone().text())
      return finished
    } }
  }
  Assert.deepEqual(await api({ op: 'github' }), { available: true, login: null })
  // Another member cannot finish the owner's sign-in, and that state is then spent.
  const taken = await signIn(owner, 'owner-code', 409)
  await taken.finish(member)
  await taken.finish()
  Assert.deepEqual(await api({ op: 'github' }), { available: true, login: null })
  Assert.equal((await (await signIn(owner, 'owner-code')).finish()).headers.get('location'), '/')
  Assert.deepEqual(await api({ op: 'github' }), { available: true, login: 'owner-gh' })
  Assert.deepEqual(await api({ op: 'github' }, 200, member), { available: true, login: null })
  Assert.equal((await api({ op: 'github', extra: 1 }, 400)).error, 'Invalid operation or fields')

  await Fs.writeFile(Path.join(checkout, 'notes.md'), 'machine\n')
  git('add notes.md', checkout)
  git('commit -q -m "machine work"', checkout)
  await Fs.writeFile(Path.join(checkout, 'notes.md'), 'machine\nody\n')
  git('-c user.name=Ody -c user.email=ody@harness.test commit -q -am "ody work"', checkout)
  const trees = git('log -2 --format=%T HEAD', checkout)
  calls(); forkCalls()
  const push = { name: 'exec', input: { code: 'text(await tools.github_push({}))' } }
  const ship = 'Ship the notes'
  const asking = await turn(chat, 'push', [create(ship, 'push'), `Started a new thread, "${ship}".`, 'YES', push, done(2), null], 'rebuild')
  // The chat's instructions say how pushing works and that the sender is connected, and that pushes happen inside a task.
  Assert.match(asking.requests[0]!, /never use gh auth/)
  Assert.match(asking.requests[0]!, /connected to GitHub as @owner-gh\. Pushes happen inside a thread/)
  Assert.ok(!tools(asking.requests[0]!).includes('github_push'))
  const shipped = await task(ship)
  Assert.equal(shipped.attempt!.state.status, 'finished', JSON.stringify(shipped))
  const pushed = await requests()
  Assert.match(pushed.requests[3]!, /github_push/)
  Assert.match(pushed.requests[3]!, /connected to GitHub as @owner-gh\. Call github_push/)
  Assert.match(pushed.requests[4]!, /Pushed to odyslam\/remorse master by @owner-gh, authored by the Remorse agent with @owner-gh as co-author, signed by GitHub/)
  // The forwarder refused every other update with the live grant, and those refusals did not use the grant up.
  Assert.deepEqual(refusals.map(([, status]) => status), [403, 403, 403, 403, 403, 403, 404], JSON.stringify(refusals))
  // GitHub made each commit again as the App's bot with the member as co-author and the same tree; the member moved master and the branch is gone.
  const coauthor = 'Co-authored-by: Olivia Owner <101+owner-gh@users.noreply.github.com>'
  Assert.deepEqual(git('log --format="%an|%ae|%s" master', upstream).split('\n'), [`${bot.name}|${bot.email}|ody work`, `${bot.name}|${bot.email}|machine work`, 'Machine|machine@harness.test|base'])
  Assert.deepEqual(git('log -2 --format=%B%x00 master', upstream).split('\0').map(text => text.trim()).filter(Boolean), [`ody work\n\n${coauthor}`, `machine work\n\n${coauthor}`])
  const [[url, ref]] = pushes as [[string, string]]
  Assert.match(ref, /^remorse-agent\/push-[A-Za-z0-9_-]{12}$/)
  Assert.equal(git('log -2 --format=%T master', upstream), trees)
  Assert.equal(git(`for-each-ref refs/heads/remorse-agent`, upstream), '')
  Assert.deepEqual(githubCalls, ['GET /installation app', 'POST /app/installations/7/access_tokens app', `GET /compare/master...${encodeURIComponent(ref)} bot`,
    'POST /git/commits bot', 'POST /git/commits bot', 'PATCH /git/refs/heads/master member', `DELETE /git/refs/heads/${ref} bot`])
  // The checkout moved to the published master.
  Assert.equal(git('rev-parse master', upstream), git('rev-parse HEAD', checkout))
  Assert.ok(githubAuthorizations.length >= 2 && githubAuthorizations.every(header => header === 'Basic ' + Buffer.from('x-access-token:ghu_owner_1').toString('base64')), githubAuthorizations.join())
  // The machine got a grant, never a token, and neither reached the model.
  Assert.match(url, new RegExp(`^${base}/hand/git/[A-Za-z0-9_-]{43}/odyslam/remorse\\.git$`))
  const grantPath = new URL(url).pathname
  Assert.ok(!JSON.stringify(pushed.requests).includes(grantPath.split('/')[3]!) && !/gh[usr]_/.test(JSON.stringify(pushed.requests)), 'the model saw the grant or a token')
  Assert.ok([...ops(), ...forkCalls()].includes('Exec push'))
  // The used grant opens nothing.
  Assert.equal((await fetch(`${url}/info/refs?service=git-receive-pack`)).status, 403)
  Assert.equal((await fetch(base + grantPath + '/git-receive-pack', { method: 'POST', headers: { 'content-type': 'application/x-git-receive-pack-request' },
    body: pkt(`${'0'.repeat(40)} ${'b'.repeat(40)} refs/heads/${ref}\0report-status\n`) + '0000PACK' })).status, 403)
  const pushedHead = git('rev-parse master', upstream)

  // After disconnect the member's next push stops before the machine, and GitHub was asked to revoke the authorization.
  Assert.deepEqual(await api({ op: 'github_disconnect' }), { available: true, login: null })
  const revoked = await (await fetch(base + '/__fixture/github')).json() as { revoked: string[]; exchanges: string[] }
  Assert.deepEqual(revoked.revoked, ['ghu_owner_1'])
  git('commit -q --allow-empty -m "machine again"', checkout)
  await turn(chat, 'push-refused', [{ name: 'follow_up_task', input: { id: shipped.id, message: 'Push the new commit.' } }, 'Added it.', push, done(shipped.revision + 1), null], 'push')
  const reshipped = await task(ship, shipped.revision)
  const refused = await requests()
  Assert.match(refused.requests[2]!, /has not connected GitHub\. When they ask to push or whether GitHub is connected, tell them to click Connect next to GitHub in Settings/)
  Assert.match(refused.requests[3]!, /has not connected GitHub/)
  Assert.equal(pushes.length, 1)
  Assert.equal(git('rev-parse master', upstream), pushedHead)
  // Accepting the task completes it, and its machine is deleted.
  const shipMachine = (await held()).find(([, owned]) => owned === shipped.session)![0] as string
  await api({ op: 'tasks', command: { command: 'change', id: shipped.id, revision: reshipped.revision, change: { command: 'accept' } } })
  Assert.ok(stub.destroyed.includes(shipMachine), stub.destroyed.join())
  Assert.ok(!(await held()).some(([, owned]) => owned === shipped.session))
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  // Every copy was locked down before its first attach.
  Assert.deepEqual([...stub.forks.keys()].map(id => stub.locked.get(id)), [...stub.forks.keys()].map(() => ({ auth: 'on', ssh: false, hibernate: 600 })))
  console.log('PASS a task pushes through a one-use grant for its own branch as the member who asked; GitHub signs each commit as the App bot with the member as co-author, and the member moves master; the machine and the model never see a token; accepting the task deletes its machine')

  // Shorten the limits only in this fixture. The host should wait for the build without asking the model to poll it.
  Assert.ok((await fetch(base + '/__fixture/short-turns', { method: 'POST' })).ok)
  const long = 'Run the long build'
  const busyChat = await newSession()
  calls()
  forkCalls()
  stub.agentBusy = true
  // Leave enough history to summarize a prefix and preserve the most recent tools.
  await turn(busyChat, 'long', [create(long, 'long'), 'Started.', 'YES', forkShell, forkShell, shell,
    { ...shell, tokens: 250_000 }, shell, done(3), null])
  const paused = await task(long)
  Assert.equal(paused.attempt!.state.status, 'failed', JSON.stringify(paused))
  Assert.equal(paused.attempt!.revision, 2)
  const until = Date.now() + 10_000
  while (![...stub.calls, ...stub.forkCalls].includes('Exec pgrep')) {
    Assert.ok(Date.now() < until, 'the host never checked for the running build')
    await new Promise(resolve => setTimeout(resolve, 100))
  }
  await new Promise(resolve => setTimeout(resolve, 500))
  const waiting = await requests()
  Assert.equal(JSON.parse(waiting.requests[7]!).compaction?.type, 'summarize')
  Assert.equal(waiting.unused, 2)
  const machine = (await held()).find(([, session]) => session === paused.session)![0]
  stub.agentBusy = false
  const continued = await task(long, 2)
  Assert.equal(continued.attempt!.state.status, 'finished', JSON.stringify(continued))
  Assert.equal(continued.state.status, 'reviewable', JSON.stringify(continued))
  Assert.equal((await held()).find(([, session]) => session === continued.session)![0], machine)
  const longRun = await requests()
  Assert.equal(longRun.unused, 0)
  Assert.match(longRun.requests[4]!, /fork-9/)
  const resumedRequest = longRun.requests[9]!
  Assert.match(resumedRequest, /host_continuation.*requests/)
  Assert.match(resumedRequest, /BUILD_SUMMARY/)
  Assert.doesNotMatch(resumedRequest, /fork-9/)
  Assert.match(resumedRequest, /auto-16/)
  console.log('PASS a Thread waits for the build after its request limit, then resumes on the same machine')

  const slow = 'Check the last result'
  await said(room, 'slow', [create(slow, 'slow'), 'Started.', 'NO', { delay: 6000 }, 'NO', done(3, false), null], member)
  const recovered = await task(slow, 2, member)
  Assert.equal(recovered.state.status, 'reviewable', JSON.stringify(recovered))
  Assert.ok(await seen(/host_continuation.*deadline/))
  const resumed = await api({ op: 'task_conversation', session: recovered.session }, 200, member)
  Assert.deepEqual(resumed.turns.map((turn: { prompt: string }) => turn.prompt), ['', ''])
  console.log('PASS a Space Thread without a machine resumes after its deadline without posting as the member')
} catch (error) {
  console.error(Buffer.concat(logs).toString().slice(-4000))
  console.error(Buffer.concat(stub.logs).toString().slice(-2000))
  throw error
} finally {
  stub.child?.kill('SIGKILL')
  for (const vm of stub.forks.values()) vm.child?.kill('SIGKILL')
  proc.kill('SIGKILL')
  server.close()
  githubServer.close()
}
