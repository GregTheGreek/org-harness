// The development hand through the real host Worker, against a local grpc-web stub of boxd that runs the real hand client.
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
const hand = Path.join(root, 'target/debug/org-harness-local')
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
  /** One call to answer by dropping the connection after its effect, or before it when `before` is set. */
  drop: undefined as { call: string; before?: boolean } | undefined,
  startExit: undefined as number | undefined,
  stopExit: undefined as number | undefined,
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
  const child = ChildProcess.spawn(hand, ['hand-attach', ...args], { stdio: ['pipe', 'ignore', 'pipe'], env: { ...process.env, ORG_HARNESS_DEV_WRAPPER: '/usr/bin/env' } })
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
    Assert.equal(request[0]!.snapshot, 'org-harness-template')
    Assert.equal(request[0]!.isolated, true)
    // Named and labelled for the owner (owner@example.test), so the boxd dashboard shows whom each machine serves.
    Assert.match(request[0]!.name, /^owner-[0-9a-f]{6}$/)
    Assert.deepEqual(request[0]!.labels, { harness: 'fork', user: 'owner' })
    // The first copy is `stub` itself, whose calls the earlier cases count in stub.calls.
    const first = !stub.created
    stub.created = true
    const id = first ? machineId : `vm-fork-${stub.forks.size + 1}`
    if (first) stub.status = 'running'
    else stub.forks.set(id, { status: 'running', files: new Map(), child: undefined })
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
  const label = name === 'Exec' ? 'Exec ' + (argv[2] === '-u' ? 'push' : Path.basename(argv[2]!)) : name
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
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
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
  await api({ op: 'conversation_send', session, request, prompt: 'Use the attached hand if there is one.', after })
  const deadline = Date.now() + 30_000
  for (;;) {
    const state = (await api({ op: 'conversation', session })).conversation.turns.find((turn: { request: string }) => turn.request === request)?.state
    if (state?.status === 'completed' || state?.status === 'interrupted') {
      const metrics = await (await fetch(base + '/__fixture/requests')).json() as { requests: string[]; unused: number; blocked: number }
      return { state, ...metrics }
    }
    Assert.ok(Date.now() < deadline, 'turn timeout')
    await new Promise(resolve => setTimeout(resolve, 50))
  }
}
const calls = () => stub.calls.splice(0)
/** The machine's calls without status reads and delete-timer renewals, which every attach of a copy makes. */
const ops = () => calls().filter(call => call !== 'GetVm' && call !== 'SetDeleteAfter')
const handExited = async () => {
  for (const child of [stub.child, ...[...stub.forks.values()].map(vm => vm.child)]) if (child && alive(child)) await once(child, 'exit')
}
const forkCalls = () => stub.forkCalls.splice(0)
/** The turn the host starts by itself after `after`, once it settles. */
async function continuation(session: string, after: string) {
  const deadline = Date.now() + 30_000
  for (;;) {
    const turns = (await api({ op: 'conversation', session })).conversation.turns as { request: string; state: { status: string } }[]
    const last = turns.at(-1)!
    if (last.request !== after && (last.state.status === 'completed' || last.state.status === 'interrupted')) return last
    Assert.ok(Date.now() < deadline, 'no continuation turn')
    await new Promise(resolve => setTimeout(resolve, 50))
  }
}
const newSession = async () => {
  const created = await api({ op: 'session_new', role: 'executive' })
  await api({ op: 'session_create', session: created.session, role: 'executive', digest: created.digest })
  return created.session as string
}

try {
  // Without the vendor key the operation and the route are off, and nothing reaches the vendor.
  Assert.match((await api(hand_('inspect'), 409, owner, '/__fixture/inert/api')).error, /not configured/)
  Assert.equal(await upgrade('/__fixture/inert/hand/s', 'x'), 404)
  Assert.equal((await api(hand_('inspect'), 403, member)).error, 'Only the owner manages the development hand.')
  for (const invalid of [hand_('enable'), hand_('inspect', { session: 'x' }), hand_('start', { session: 'x' }), { ...hand_('revoke'), extra: 1 }]) await api(invalid, 400)
  Assert.deepEqual(calls(), [])
  console.log('PASS development hand stays off without its settings and refuses members and malformed requests')

  const session = await newSession(), other = await newSession()
  // The hand route skips Access sign-in, so it answers only for the session that is attaching or attached.
  Assert.equal(await handRoute(session, 'forged'), 404)
  const idle = await api(hand_('inspect'))
  Assert.equal(idle.machine.state, 'Hibernated')
  Assert.equal(idle.hand, null)

  const attached = await attach(session)
  Assert.equal(attached.machine.state, 'Attached', JSON.stringify(attached) + Buffer.concat(stub.logs))
  Assert.equal(attached.machine.session, session)
  // The pool starts empty: the first attach restores a copy of the template, named for the owner.
  Assert.match(attached.machine.name, /^owner-[0-9a-f]{6}$/)
  Assert.deepEqual(ops(), ['CreateVmFromSnapshot', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.deepEqual(stub.locked.get(machineId), { auth: 'on', ssh: false, hibernate: 600 })
  const [grant] = granted
  Assert.equal(granted.length, 1)
  Assert.equal(grant!.path, '/run/harness/grant.json')
  Assert.equal(grant!.mode, 0o600)
  const parsed = JSON.parse(grant!.text)
  Assert.deepEqual(Object.keys(parsed).sort(), ['binding', 'development', 'expires_at_ms', 'token', 'workbench'])
  Assert.equal(parsed.binding.session, session)
  Assert.ok(parsed.expires_at_ms > Date.now() && parsed.expires_at_ms <= Date.now() + 10 * 60_000)
  Assert.ok(!stub.files.has('/run/harness/grant.json'), 'the start consumes the grant file')
  const view = await api(hand_('inspect'))
  Assert.equal(view.machine.state, 'Attached')
  Assert.equal(view.hand.lease.phase, 'ready')
  Assert.equal(view.hand.binding.session, session)
  // The one-use grant cannot connect again.
  const replay = ChildProcess.spawn(hand, ['hand-attach', base.replace('http:', 'ws:') + '/hand/' + session, String(2 ** 21), '30000'], { stdio: ['pipe', 'ignore', 'ignore'] })
  replay.stdin!.end(grant!.text)
  Assert.notEqual((await once(replay, 'exit'))[0], 0)
  Assert.deepEqual(calls(), [])
  console.log('PASS owner attaches the machine: wake, grant file 0600, detached start, catalog accepted, grant used once')

  // A turn in the attached session runs the workbench on the machine; another session's turn has no hand.
  const sum = `text(await tools.workbench_run(${JSON.stringify({ hand: 'workbench', script: "jq '[.[]] | add' input.json > sum.txt", files: [{ path: 'input.json', body: '[2,3,5]' }], outputs: ['sum.txt'] })})); text(await tools.workbench_run({hand:'workbench',script:'cat sum.txt',files:[],outputs:[]})); text(await tools.dev_exec_command({hand:'workbench',cmd:'echo dev-$((6*7))',workdir:'/usr'}))`
  const computed = await turn(session, 'compute', [{ name: 'exec', input: { code: sum } }, null])
  Assert.equal(computed.state.status, 'completed', JSON.stringify(computed.state))
  Assert.equal(computed.unused, 0)
  // An attached hand switches the turn to Code Mode: its tools reach the model only through `exec` cells.
  const tools = (request: string) => (JSON.parse(request).tools as { name: string }[]).map(tool => tool.name)
  Assert.deepEqual(tools(computed.requests[0]!), ['exec', 'wait'])
  Assert.match(computed.requests[0]!, /An authenticated offline workbench is attached/)
  const result = JSON.parse(computed.requests[1]!).messages.flatMap((message: { content: unknown }) => Array.isArray(message.content) ? message.content : [])
    .filter((part: { type: string }) => part.type === 'tool_result').at(-1)
  const flat = typeof result.content === 'string' ? result.content : result.content.map((part: { text?: string }) => part.text ?? '').join('\n')
  const records = flat.split('\n').filter((line: string) => line.startsWith('{')).map((line: string) => JSON.parse(line))
  Assert.match(flat, /dev-42/)
  Assert.deepEqual(records[0].files.map(({ path, body }: { path: string; body: string }) => ({ path, body })), [{ path: 'sum.txt', body: '10\n' }])
  // The hand outlives the turn: a second turn in the same session reaches it again.
  const again = await turn(session, 'again', [{ name: 'exec', input: { code: "text(await tools.dev_exec_command({hand:'workbench',cmd:'echo again-$((2+3))',workdir:'/usr'}))" } }, null], 'compute')
  Assert.equal(again.state.status, 'completed', JSON.stringify(again.state))
  Assert.match(again.requests[1]!, /again-5/)
  // The other session's message goes through the decision pass first; an explicit attach is never moved, even on YES.
  // While the warm machine is held, another conversation that needs a machine gets a fresh one restored from the template.
  const forkShell = { name: 'exec', input: { code: "text(await tools.dev_exec_command({hand:'workbench',cmd:'echo fork-$((3*3))',workdir:'/usr'}))" } }
  const plain = await turn(other, 'plain', ['YES', forkShell, null])
  Assert.equal(plain.state.status, 'completed', JSON.stringify(plain.state) + Buffer.concat(stub.logs))
  Assert.match(plain.requests[0]!, /YES or NO/)
  Assert.match(plain.requests[2]!, /fork-9/)
  const pooled = await api(hand_('inspect'))
  Assert.equal(pooled.machine.session, session)
  Assert.deepEqual(pooled.machines.map((held: { id: string; session: string }) => [held.id, held.session]), [[machineId, session], ['vm-fork-1', other]])
  Assert.deepEqual(ops(), [])
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['CreateVmFromSnapshot', 'SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal(computed.blocked + plain.blocked, 0)
  console.log('PASS chat turns in the attached session run workbench_run and the development shell on the machine, across turns; a second conversation gets a fresh machine from the template')

  const released = await api(hand_('revoke'))
  Assert.equal(released.machine.state, 'Hibernated')
  Assert.deepEqual(ops(), ['Exec stop', 'HibernateVm'])
  Assert.equal(stub.status, 'hibernated')
  await handExited()
  Assert.equal(await handRoute(session, parsed.token), 404)
  const after = await turn(session, 'after', ['NO', null], 'again')
  Assert.equal(after.state.status, 'completed', JSON.stringify(after.state))
  Assert.ok(!tools(after.requests[1]!).includes('exec') && tools(after.requests[1]!).includes('memory_search'))
  Assert.deepEqual(calls(), [], 'a NO from the decision model touches no machine')
  console.log('PASS release revokes, stops the hand, hibernates, reads status; later turns have no hand')

  // A lost reply to the start is never sent again: the state is Uncertain until a status read.
  stub.drop = { call: 'Exec start' }
  Assert.match((await attach(session, 409)).error, /outcome is unknown/)
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('inspect'))).machine.state, 'Uncertain')
  Assert.match((await attach(session, 409)).error, /Uncertain/)
  Assert.deepEqual(calls(), [])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  const recovery = calls()
  Assert.equal(recovery[0], 'GetVm', 'status is read before any release call')
  Assert.deepEqual(recovery.filter(call => call !== 'GetVm'), ['Exec stop', 'HibernateVm'])
  Assert.ok(!recovery.includes('Exec start'))
  await handExited()

  // A lost wake that never took effect: the status read finds the machine asleep and nothing else is sent.
  stub.drop = { call: 'WakeVm', before: true }
  await attach(session, 409)
  // Before the wake, a copy's attach reads that boxd still has it and renews its delete timer.
  Assert.deepEqual(calls(), ['GetVm', 'SetDeleteAfter', 'WakeVm'])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  Assert.deepEqual(calls(), ['GetVm'])

  // A start the machine refuses leaves Failed; release reads status, stops and hibernates.
  stub.startExit = 3
  Assert.match((await attach(session, 409)).error, /already running/)
  stub.startExit = undefined
  Assert.equal((await api(hand_('inspect'))).machine.state, 'Failed')
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start', 'Exec stop', 'HibernateVm'])
  Assert.equal(stub.status, 'hibernated')

  // A hand that does not stop keeps the machine awake: hibernation would keep the process.
  await attach(session)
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

  // Automatic attach: a YES from the decision model wakes the machine before the turn, which then has the hand.
  const shell = { name: 'exec', input: { code: "text(await tools.dev_exec_command({hand:'workbench',cmd:'echo auto-$((4*4))',workdir:'/usr'}))" } }
  const auto = await turn(session, 'auto', ['YES', shell, null], 'after')
  Assert.equal(auto.state.status, 'completed', JSON.stringify(auto.state) + Buffer.concat(stub.logs))
  Assert.match(auto.requests[0]!, /YES or NO/)
  Assert.deepEqual(tools(auto.requests[1]!), ['exec', 'wait'])
  Assert.match(auto.requests[2]!, /auto-16/)
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  // The next message in the same session skips the decision pass and reuses the attachment.
  const reuse = await turn(session, 'reuse', [shell, null], 'auto')
  Assert.equal(reuse.state.status, 'completed', JSON.stringify(reuse.state))
  Assert.match(reuse.requests[1]!, /auto-16/)
  Assert.deepEqual(ops(), [])
  // Another session that needs it takes over an idle automatic attachment, though its chat opened without a hand.
  // Another session takes a free machine before it moves an idle attachment: here the fresh one it used before.
  forkCalls()
  const moved = await turn(other, 'moved', ['YES', shell, null], 'plain')
  Assert.equal(moved.state.status, 'completed', JSON.stringify(moved.state) + Buffer.concat(stub.logs))
  Assert.match(moved.requests[2]!, /auto-16/)
  Assert.deepEqual(ops(), [])
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('inspect'))).machine.session, session)
  // With no turn for the idle period (5 s here, 5 minutes by default), the machine goes back to sleep by itself.
  const deadline = Date.now() + 20_000
  while ((await api(hand_('inspect'))).machine.state !== 'Hibernated') {
    Assert.ok(Date.now() < deadline, 'the idle machine did not hibernate')
    await new Promise(resolve => setTimeout(resolve, 250))
  }
  Assert.deepEqual(ops(), ['Exec stop', 'HibernateVm'])
  Assert.equal(stub.status, 'hibernated')
  await handExited()
  console.log('PASS a YES from the decision model attaches the machine before the turn, an idle automatic attachment moves to the session that needs it, and it hibernates after the idle period')

  // Spaces: any contributor's message can wake a machine and use it.
  async function said(room: string, request: string, steps: unknown[], identity = owner) {
    await fetch(base + '/__fixture/script', { method: 'POST', body: JSON.stringify(steps) })
    Assert.equal((await api({ op: 'space_send', space: room, request, text: '@agent run the command on the dev machine' }, 200, identity)).mention, true)
    const deadline = Date.now() + 30_000
    for (;;) {
      const reply = ((await api({ op: 'space_messages', space: room })).messages as { request: string; reply?: { status: string } }[]).find(m => m.request === request)?.reply
      if (reply && reply.status !== 'running') {
        const metrics = await (await fetch(base + '/__fixture/requests')).json() as { requests: string[]; unused: number }
        return { reply, ...metrics }
      }
      Assert.ok(Date.now() < deadline, 'space reply timeout')
      await new Promise(resolve => setTimeout(resolve, 50))
    }
  }
  const room = (await api({ op: 'space_create', name: 'Dev room', goal: 'Ship the fix' })).id as string
  await api({ op: 'space_member', space: room, principal: 'member', role: 'contributor' })
  const mine = await said(room, 'm1', ['YES', shell, null])
  Assert.equal(mine.reply.status, 'completed', JSON.stringify(mine.reply) + Buffer.concat(stub.logs))
  Assert.match(mine.requests[0]!, /YES or NO/)
  Assert.match(mine.requests[2]!, /auto-16/)
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  const roomSession = (await api(hand_('inspect'))).machine.session as string
  Assert.ok(roomSession !== session && roomSession !== other)
  // A contributor's mention in the same space uses the attached machine, without a decision pass.
  const theirs = await said(room, 'm2', [shell, null], member)
  Assert.equal(theirs.reply.status, 'completed', JSON.stringify(theirs.reply))
  Assert.deepEqual(tools(theirs.requests[0]!), ['exec', 'wait'])
  Assert.match(theirs.requests[1]!, /auto-16/)
  Assert.deepEqual(ops(), [])
  // The owner's next message reuses the attachment without a decision pass.
  const again2 = await said(room, 'm3', [shell, null])
  Assert.equal(again2.reply.status, 'completed', JSON.stringify(again2.reply))
  Assert.match(again2.requests[1]!, /auto-16/)
  Assert.equal((await api(hand_('inspect'))).machine.session, roomSession)
  // A space the owner does not own: a contributor's message that needs a machine gets another one from the pool.
  const theirRoom = (await api({ op: 'space_create', name: 'Member room', goal: 'Plan' }, 200, member)).id as string
  await api({ op: 'space_member', space: theirRoom, principal: 'owner', role: 'contributor' }, 200, member)
  const guest = await said(theirRoom, 'g1', ['YES', shell, null])
  Assert.equal(guest.reply.status, 'completed', JSON.stringify(guest.reply))
  Assert.match(guest.requests[0]!, /YES or NO/)
  Assert.match(guest.requests[2]!, /auto-16/)
  const sessions = (await api(hand_('inspect'))).machines.map((held: { session: string | null }) => held.session).filter(Boolean)
  Assert.equal(sessions.length, 2)
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  // A machine the agent attaches during a space reply runs commands in that same reply.
  const shellRoom = (await api({ op: 'space_create', name: 'Shell room', goal: 'Build' })).id as string
  const sameReply = await said(shellRoom, 's1', ['NO', { name: 'dev_machine_attach', input: {} }, { name: 'dev_machine_exec', input: { cmd: 'echo space-$((5*5)) && pwd && exit 3', workdir: '/usr' } }, null])
  Assert.equal(sameReply.reply.status, 'completed', JSON.stringify(sameReply.reply) + Buffer.concat(stub.logs))
  Assert.ok(['dev_machine_attach', 'dev_machine_exec'].every(name => tools(sameReply.requests[1]!).includes(name)))
  Assert.match(sameReply.requests[2]!, /attached as the `workbench` hand[^"]*dev_machine_exec/)
  Assert.match(sameReply.requests[3]!, /exit 3\\nspace-25\\n\/usr/)
  Assert.equal(sameReply.unused, 0)
  Assert.equal(pushes.length, 0)
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  calls(); forkCalls()
  console.log('PASS in any space, every contributor\'s message can wake and use a machine, and a machine attached mid-reply runs commands in that reply')

  // The agent wakes the machine itself when the decision said NO; the host continues in a new turn that has the shell.
  calls()
  const asked = await turn(session, 'asked', ['NO', { name: 'dev_machine_attach', input: {} }, 'Attaching the machine.', shell, null], 'reuse')
  Assert.equal(asked.state.status, 'completed', JSON.stringify(asked.state) + Buffer.concat(stub.logs))
  Assert.ok(tools(asked.requests[1]!).includes('dev_machine_attach'))
  // This chat already had many turns: tools and instructions are composed again at every message.
  Assert.match(asked.requests[1]!, /remote development machine \(boxd\)/)
  Assert.match(asked.requests[1]!, /never tell anyone to start a new chat/)
  Assert.match(asked.requests[2]!, /The development machine owner-[0-9a-f]{6} is attached/)
  const continued = await continuation(session, 'asked')
  Assert.equal(continued.state.status, 'completed', JSON.stringify(continued.state))
  const after2 = await (await fetch(base + '/__fixture/requests')).json() as { requests: string[]; unused: number }
  Assert.equal(after2.unused, 0)
  Assert.deepEqual(tools(after2.requests[3]!), ['exec', 'wait'])
  Assert.match(after2.requests[3]!, /This `workbench` hand is the organization's remote development machine/)
  Assert.match(after2.requests[4]!, /auto-16/)
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  // A hand that dropped, as when a release restarts the host, reconnects at the owner's next message.
  stub.child!.kill('SIGKILL')
  await handExited()
  const dropped = await turn(session, 'dropped', [shell, null], continued.request)
  Assert.equal(dropped.state.status, 'completed', JSON.stringify(dropped.state) + Buffer.concat(stub.logs))
  Assert.match(dropped.requests[1]!, /auto-16/)
  Assert.deepEqual(ops(), ['Exec stop', 'HibernateVm', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  console.log('PASS a dropped hand reconnects at the next message')

  // The pool: the agent asks for a fresh machine, the cap of three stops more, and a machine boxd deleted leaves the pool.
  calls(); forkCalls()
  const third = await newSession()
  const freshTurn = await turn(third, 'fresh', ['NO', { name: 'dev_machine_attach', input: { fresh: true } }, 'Forking a machine.', forkShell, null])
  Assert.equal(freshTurn.state.status, 'completed', JSON.stringify(freshTurn.state))
  Assert.match(freshTurn.requests[2]!, /The development machine owner-[0-9a-f]{6} is attached/)
  Assert.equal((await continuation(third, 'fresh')).state.status, 'completed')
  Assert.match((await (await fetch(base + '/__fixture/requests')).json() as { requests: string[] }).requests[4]!, /fork-9/)
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['CreateVmFromSnapshot', 'SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('inspect'))).machines.length, 3)
  const fourth = await newSession()
  await turn(fourth, 'capped', ['NO', { name: 'dev_machine_attach', input: { fresh: true } }, 'Forking a machine.', shell, null])
  Assert.equal((await continuation(fourth, 'capped')).state.status, 'completed')
  Assert.ok(!forkCalls().includes('CreateVmFromSnapshot'), 'the cap stops a fourth machine')
  Assert.deepEqual(ops(), ['WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  calls(); forkCalls()
  stub.gone.add('vm-fork-1'); stub.gone.add('vm-fork-2')
  await attach(fourth)
  calls()
  const fifth = await newSession()
  const regrown = await turn(fifth, 'regrown', ['YES', forkShell, null])
  Assert.equal(regrown.state.status, 'completed', JSON.stringify(regrown.state))
  Assert.match(regrown.requests[2]!, /fork-9/)
  Assert.deepEqual((await api(hand_('inspect'))).machines.map((held: { id: string }) => held.id), [machineId, 'vm-fork-3'])
  Assert.deepEqual(forkCalls().filter(call => call !== 'GetVm'), ['CreateVmFromSnapshot', 'SetDeleteAfter', 'WakeVm', 'FsWrite', 'Exec start'])
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  // Every copy was locked down before its first attach.
  Assert.deepEqual([...stub.forks.keys()].map(id => stub.locked.get(id)), [...stub.forks.keys()].map(() => ({ auth: 'on', ssh: false, hibernate: 600 })))
  console.log('PASS the agent forks a fresh machine on request, at most three machines run, and a machine boxd deleted leaves the pool')
  console.log('PASS the agent wakes the machine itself with dev_machine_attach, and the private chat continues in a turn with its shell')

  // GitHub pushes: the member connects their own account, and a push uses it through the one-push forwarder.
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

  const pushSession = await newSession()
  Assert.equal((await attach(pushSession)).machine.state, 'Attached')
  await Fs.writeFile(Path.join(checkout, 'notes.md'), 'machine\n')
  git('add notes.md', checkout)
  git('commit -q -m "machine work"', checkout)
  await Fs.writeFile(Path.join(checkout, 'notes.md'), 'machine\nody\n')
  git('-c user.name=Ody -c user.email=ody@harness.test commit -q -am "ody work"', checkout)
  const trees = git('log -2 --format=%T HEAD', checkout)
  calls(); forkCalls()
  const push = { name: 'exec', input: { code: 'text(await tools.github_push({}))' } }
  const pushed = await turn(pushSession, 'push', [push, null])
  Assert.equal(pushed.state.status, 'completed', JSON.stringify(pushed.state))
  Assert.match(pushed.requests[0]!, /github_push/)
  // The instructions say how pushing works and that the sender is connected, so the agent can answer without pushing.
  Assert.match(pushed.requests[0]!, /never use gh auth/)
  Assert.match(pushed.requests[0]!, /connected to GitHub as @owner-gh\. Call github_push/)
  Assert.match(pushed.requests[1]!, /Pushed to odyslam\/remorse master by @owner-gh, authored by the Remorse agent with @owner-gh as co-author, signed by GitHub/)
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
  const refused = await turn(pushSession, 'push-refused', [push, null], 'push')
  Assert.match(refused.requests[0]!, /has not connected GitHub\. When they ask to push or whether GitHub is connected, tell them to click Connect next to GitHub in Settings/)
  Assert.match(refused.requests[1]!, /has not connected GitHub/)
  Assert.equal(pushes.length, 1)
  Assert.equal(git('rev-parse master', upstream), pushedHead)
  Assert.equal((await api(hand_('revoke'))).machine.state, 'Hibernated')
  await handExited()
  console.log('PASS a push goes out through a one-use grant for its own branch; GitHub signs each commit as the App bot with the member as co-author, and the member moves master; the machine and the model never see a token')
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
