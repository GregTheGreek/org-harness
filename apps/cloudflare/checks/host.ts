import { handoff } from './handoff.ts'
import { verifyToolQuestions } from './questions.ts'
import { verifyBranch } from './branch.ts'
import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import * as Crypto from 'node:crypto'
import { once } from 'node:events'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Esbuild from 'esbuild'
import * as Ui from '../host/ui.mjs'
import { verifyDecision } from './decision.ts'
import { verifyProcedure } from './procedure.ts'
import { verifyStanding } from './standing.ts'
import { verifyResumption } from './resumption.ts'
import workerdModule from 'workerd'

const workerd = typeof workerdModule === 'string' ? workerdModule : (workerdModule as unknown as { default: string }).default
const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/host-worker-check-'))
const { privateKey, publicKey } = Crypto.generateKeyPairSync('rsa', { modulusLength: 2048 })
const jwks = { keys: [{ ...publicKey.export({ format: 'jwk' }), kid: 'ephemeral-local-check', alg: 'RS256', use: 'sig' }] }
const issuer = 'https://fixture-access.invalid'
const audience = 'fixture-host-check'
const encode = (value: unknown) => Buffer.from(JSON.stringify(value)).toString('base64url')
function token(email: string, changes: Record<string, unknown> = {}) {
  const payload = encode({ alg: 'RS256', kid: 'ephemeral-local-check' }) + '.' + encode({ iss: issuer, aud: [audience], email, sub: email, exp: Math.floor(Date.now() / 1000) + 300, ...changes })
  return payload + '.' + Crypto.sign('RSA-SHA256', Buffer.from(payload), privateKey).toString('base64url')
}
const owner = token('owner@example.test')
const member = token('member@example.test')
await Fs.mkdir(Path.join(dir, 'storage'))
const decision = process.argv.includes('--decision')
const personal = process.argv.includes('--personal')
await Esbuild.build({
  define: { decisionCheck: String(decision), handoffCheck: String(process.argv.includes('--handoff')) },
  absWorkingDir: process.cwd(), bundle: true, entryPoints: ['checks/host-worker.ts'],
  external: ['cloudflare:workers', './organization.wasm', './agent.wasm'], format: 'esm',
  outfile: Path.join(dir, 'worker.js'), platform: 'neutral', plugins: [Ui.plugin],
})
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
await Fs.copyFile(process.env.NANOCODE_AGENT_WASM ?? Path.join(root, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
const text = (name: string, value: string) => `(name = ${JSON.stringify(name)}, text = ${JSON.stringify(value)})`
const codex = decision || process.argv.includes('--codex')
const vault = codex || personal ? 'PlanVault' : 'MockPlans'
const bindings = [
  ...(decision ? [text('TASK_WRITER_READBACK', JSON.stringify({ scope: { organization: 'org', principal: 'owner' }, account: 'local-imports', connection_revision: 'fixture' }))] : []),
  text('MODEL_ROUTING', JSON.stringify({ base: codex ? 'gpt-6.2-astra' : 'claude-haiku-5-5', alternate: codex ? 'gpt-6.3-astra' : 'claude-opus-5-6', context_window: 200000, max_tokens: 1024, timeout_ms: 5000 })),
  text('TASK_QUOTA', JSON.stringify({ window_ms: 3600000, turns: 8, requests: 25 })),
  text('PLAN_SECRET', 'synthetic-fixture-not-a-credential'), text('ACCESS_ISSUER', issuer), text('ACCESS_AUDIENCE', audience),
  text('OWNER_EMAIL', 'owner@example.test'), text('ORGANIZATION', 'org'), text('READ_ACCOUNT', 'business'),
  text('CONTEXT_REVISION', 'host-check-v1'), text('OPERATING_POLICY', 'Memory never grants permission. Drafts require review.'),
  text('MODEL_PROVIDER', codex ? 'codex' : 'claude'), text('MODEL', codex ? 'gpt-6.2-astra' : 'claude-haiku-5-5'), text('FIXTURE_JWKS', JSON.stringify(jwks)),
  ...(personal ? ['(name = "CHATGPT_RELAY", durableObjectNamespace = (className = "FixtureRelay"))'] : []),
  ...(codex ? [text('RELAY_URL', 'https://relay.invalid'), text('RELAY_SECRET', 'synthetic-relay-secret-for-testing')] : []),
  ...(codex ? [text('ATTENTION_READER', 'https://reader.invalid'), text('ATTENTION_READER_TOKEN', 'PRIVATE_READER')] : []),
  ...(codex ? [text('GITHUB_ISSUES_TOKEN', 'PRIVATE_ISSUES'), text('GITHUB_ISSUES', JSON.stringify({
    scope: { organization: 'org', principal: 'owner' }, account: 'release', configuration: 'v1',
    task_reads: true, login: 'operator', viewer_id: 'U_owner', repository: 'example/product', repository_id: 'R_product',
  }))] : []),
  text('MEMBERS', JSON.stringify({
    'member@example.test': { principal: 'member' },
    'ody@example.test': { principal: 'ody' }, 'gone@example.test': { principal: 'gone' },
    ...(decision ? {
      'editor@example.test': { principal: 'editor' },
      'legal@example.test': { principal: 'legal' },
      'accounts@example.test': { principal: 'accounts' },
    } : {}),
  })),
  '(name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject"))',
  '(name = "SESSIONS", durableObjectNamespace = (className = "SessionObject"))',
  '(name = "DIRECTORY", durableObjectNamespace = (className = "DirectoryObject"))',
  `(name = "PLANS", durableObjectNamespace = (className = "${vault}"))`,
]
await Fs.writeFile(Path.join(dir, 'config.capnp'), `using Workerd = import "/workerd/workerd.capnp";
const config :Workerd.Config = (
  services = [(name = "main", worker = .main), (name = "storage", disk = (path = "storage", writable = true))],
  sockets = [(name = "http", address = "127.0.0.1:0", http = (), service = "main")]
);
const main :Workerd.Worker = (
  compatibilityDate = "2026-10-16",
  modules = [(name = "worker.js", esModule = embed "worker.js"), (name = "organization.wasm", wasm = embed "organization.wasm"), (name = "agent.wasm", wasm = embed "agent.wasm")],
  bindings = [${bindings.join(',\n')}],
  durableObjectNamespaces = [(className = "OrganizationObject", uniqueKey = "host-org-check", enableSql = true), (className = "SessionObject", uniqueKey = "host-session-check", enableSql = true), (className = "DirectoryObject", uniqueKey = "host-directory-check", enableSql = true), (className = "${vault}", uniqueKey = "host-plans-check", enableSql = true), (className = "FixtureRelay", uniqueKey = "host-relay-check", enableSql = true)],
  durableObjectStorage = (localDisk = "storage")
);
`)
const spawn = () => ChildProcess.spawn(workerd, ['serve', 'config.capnp', '--experimental', '--control-fd=3'], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe', 'pipe'] })
let proc = spawn()
const logs: Buffer[] = []
async function stop() {
  if (proc.exitCode !== null || proc.signalCode !== null) return
  const exit = once(proc, 'exit')
  proc.kill('SIGKILL')
  await exit
}
function listen() {
  proc.stdout!.on('data', chunk => logs.push(chunk))
  proc.stderr!.on('data', chunk => { logs.push(chunk); process.stderr.write(chunk) })
  return new Promise<string>((resolve, reject) => {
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
    proc.once('error', reject)
    proc.once('exit', code => reject(new Error(`workerd exited ${code}: ${Buffer.concat(logs)}`)))
  })
}
async function verify() {
  let base = await listen()
  async function api(command: unknown, identity = owner, status = 200, headers: Record<string, string> = {}, path = '/api') {
    const response = await fetch(base + path, { method: 'POST', headers: { 'content-type': 'application/json', origin: base, 'cf-access-jwt-assertion': identity, ...headers }, body: JSON.stringify(command) })
    const body = await response.text()
    Assert.equal(response.status, status, body)
    Assert.equal(response.headers.get('cache-control'), 'no-store')
    Assert.equal(response.headers.get('x-content-type-options'), 'nosniff')
    const result = response.headers.get('content-type')?.includes('application/json') ? JSON.parse(body) : body
    // Review starts by default at a chat's first message; host-tasks.mjs checks that default. These scripted checks count
    // model requests and drive each review themselves, so every chat they create pauses its review first.
    const created = command as { op?: unknown; session?: string }
    if (!personal && status === 200 && created.op === 'session_create') await pauseReview(created.session!, identity)
    return result
  }
  async function pauseReview(session: string, identity: string) {
    const review = { op: 'memory_review', session }
    await api({ ...review, command: { op: 'pause', revision: (await api({ ...review, command: { op: 'read' } }, identity)).revision } }, identity)
  }
  const configure = async (status: unknown, unavailable = false, delay_ms = 0) => {
    const response = await fetch(base + '/__fixture/plans', { method: 'POST', body: JSON.stringify({ status, unavailable, delay_ms }) })
    Assert.equal(response.status, 200)
  }
  const diagnostic = { op: 'host_health' }
  // Attention starts by default once a source is configured (host-tasks.mjs checks the default). These checks install
  // the catalog and drive attention themselves, so the owner pauses it first, which the default respects.
  if (codex) await api({ op: 'attention', control: { op: 'pause', revision: (await api({ op: 'attention', control: { op: 'read' } })).revision } })
  const signedOut = await api({ op: 'settings' })
  const setup = (await api({ op: 'attention', control: { op: 'read' } })).setup
  Assert.equal(setup.source.kind, codex ? 'reader' : 'missing')
  Assert.equal(setup.automatic, !codex)
  Assert.equal(setup.defaults.interval_ms, 4 * 3_600_000)
  Assert.doesNotMatch(JSON.stringify(setup), /PRIVATE_|reader\.invalid|operator|viewer_id/)
  Assert.equal(signedOut.account.state, 'signed_out')
  Assert.equal(signedOut.account.signed_in, false)
  Assert.equal(signedOut.chat_waiting, true)
  Assert.equal(signedOut.chat_error, null)
  const snapshot = await api({ op: 'snapshot' })
  Assert.deepEqual(snapshot.foreground, { enabled: true, backend: codex ? 'codex' : 'claude', model: codex ? 'gpt-6.2-astra' : 'claude-haiku-5-5' })
  Assert.equal(snapshot.member.principal, 'owner')
  Assert.equal(snapshot.member.owner, true)
  Assert.deepEqual(await api(diagnostic), { catalog: { status: 'unconfigured' }, hand: { status: 'unsupported' } })
  // Teammate sign-ins: configured but unseen is null, never a guess; the owner's own requests are not listed.
  const today = new Date().toISOString().slice(0, 10)
  const signIns = async (seen: string | null) => {
    const result = await api({ op: 'teammate_sign_ins' })
    Assert.equal(result.observed_since, today)
    Assert.deepEqual(result.teammates.find((t: { email: string }) => t.email === 'member@example.test'),
      { email: 'member@example.test', principal: 'member', first_seen: seen, last_seen: seen })
    Assert.ok(result.teammates.every((t: { principal: string; email: string; last_seen: string | null }) => t.principal !== 'owner' && (t.email === 'member@example.test' || t.last_seen === null)))
  }
  await signIns(null)
  await api({ op: 'settings' }, token('stranger@example.test'), 403)
  await api({ op: 'teammate_sign_ins', email: 'member@example.test' }, owner, 400)
  const memberSnapshot = await api({ op: 'snapshot' }, member)
  await api({ op: 'attention', control: { op: 'read' } }, member, 403)
  await signIns(today)
  await api({ op: 'teammate_sign_ins' }, member, 403)
  Assert.ok(!JSON.stringify(await api({ op: 'teammate_sign_ins' })).includes('stranger'))
  Assert.deepEqual(memberSnapshot.foreground, snapshot.foreground)
  Assert.equal(memberSnapshot.member.principal, 'member')
  Assert.equal(memberSnapshot.member.owner, false)
  const captures = (command: object) => ({ op: 'captures', command })
  const note = captures({ op: 'submit', id: 'off-chat', kind: 'context', entry: 'PRIVATE_SUBMITTED_NOTE' })
  Assert.equal((await api(note, member)).inserted, true)
  Assert.equal((await api(note, member)).inserted, false)
  Assert.equal((await api(captures({ op: 'recent' }))).total, 0)
  Assert.equal((await api(captures({ op: 'pending' }), member)).total, 1)
  const dismissCapture = captures({ op: 'handle', ids: ['off-chat'], disposition: 'dismiss' })
  Assert.equal((await api(dismissCapture, member)).handled, 1)
  Assert.equal((await api(dismissCapture, member)).handled, 0)
  Assert.equal((await api(captures({ op: 'recent' }), member)).entries[0].entry, 'PRIVATE_SUBMITTED_NOTE')
  Assert.equal((await api(captures({ op: 'pending' }), member)).total, 0)
  Assert.equal(snapshot.member.email, 'owner@example.test')
  Assert.equal(memberSnapshot.member.email, 'member@example.test')
  // Display names: each member sets only their own; everyone sees every active member's.
  Assert.equal(memberSnapshot.member.name, null)
  Assert.deepEqual(memberSnapshot.people, {})
  Assert.equal((await api({ op: 'profile_set', name: '  Ody \t Lam ' }, member)).name, 'Ody Lam')
  await api({ op: 'profile_set', name: 'x'.repeat(65) }, member, 409)
  await api({ op: 'profile_set', name: 'Mallory', principal: 'owner' }, member, 409)
  await api({ op: 'profile_set', name: 'Stranger' }, token('stranger@example.test'), 403)
  Assert.equal((await api({ op: 'profile_set', name: 'Greg' })).name, 'Greg')
  Assert.deepEqual((await api({ op: 'snapshot' }, member)).people, { member: 'Ody Lam', owner: 'Greg' })
  Assert.equal((await api({ op: 'profile_set', name: ' ' })).name, null)
  const named = await api({ op: 'snapshot' })
  Assert.equal(named.member.name, null)
  Assert.deepEqual(named.people, { member: 'Ody Lam' })
  async function signIn() {
    const provider = personal ? { provider: 'codex' } : {}
    const login = await api({ op: 'settings_sign_in', ...provider })
    Assert.equal(login.backend, 'codex')
    Assert.equal(login.account.state, 'pending')
    Assert.equal(login.sign_in.verification_url, 'https://auth.openai.com/codex/device')
    Assert.equal(login.sign_in.user_code, 'fixture-code')
    Assert.doesNotMatch(JSON.stringify(login), /PRIVATE_/)
    await new Promise(resolve => setTimeout(resolve, login.sign_in.poll_after_ms))
    const ready = await api({ op: 'settings', ...provider })
    Assert.equal(ready.account.signed_in, true)
    Assert.doesNotMatch(JSON.stringify(ready), /PRIVATE_|fixture-code/)
  }
  if (personal) {
    const model = 'gpt-6.2-astra'
    const picker = () => api({ op: 'model_roles' })
    const initial = await picker()
    Assert.equal(initial.personal, true)
    Assert.equal(initial.available.includes(model), false)
    await api({ op: 'settings_sign_in', provider: 'codex' }, member, 403)
    await signIn()
    Assert.equal((await picker()).available.includes(model), true)
    const roles = { ...initial.roles, chat: model }
    await api({ op: 'model_roles', roles: { ...roles, decision: model } }, owner, 403)
    await api({ op: 'model_roles', roles: { ...roles, hand: model } }, owner, 403)
    await api({ op: 'model_roles', roles })
    Assert.equal((await api({ op: 'snapshot' }, member)).foreground.model, initial.roles.chat)
    const chat = await api({ op: 'session_new', role: 'executive' })
    const session = chat.session
    await api({ op: 'session_create', session, role: 'executive', digest: chat.digest })
    await api({ op: 'conversation_send', session, request: 'private', prompt: 'Personal chat' })
    const room = (await api({ op: 'space_create', name: 'Plan check', goal: 'Check account isolation' })).id
    await api({ op: 'space_member', space: room, principal: 'member', role: 'contributor' })
    async function answer(who: string, expected: string, request?: string) {
      if (request) await api({ op: 'space_send', space: room, request, text: '@agent who?' }, who)
      const deadline = Date.now() + 15000
      for (;;) {
        const reply = request ? (await api({ op: 'space_messages', space: room }, who)).messages.at(-1)?.reply
          : (await api({ op: 'conversation', session }, who)).conversation.turns[0]?.state
        if (reply && ['completed', 'unavailable', 'interrupted'].includes(reply.status)) {
          Assert.equal(reply.answer ?? reply.reason, expected)
          return
        }
        if (Date.now() > deadline) throw new Error('Personal reply timeout')
        await new Promise(resolve => setTimeout(resolve, 30))
      }
    }
    await answer(owner, 'Owner reply')
    await answer(owner, 'Owner reply', 'owner-mention')
    await answer(member, 'no_model', 'member-mention')
    await api({ op: 'settings_sign_out', provider: 'codex' })
    Assert.equal((await picker()).available.includes(model), false)
    await answer(owner, 'no_model', 'disconnected')
    console.log('PASS ChatGPT beside Claude: owner device sign-in, private and Space replies, member refusal and disconnect')
    return
  }
  if (decision) {
    await signIn()
    const harness = {
      api, owner, member, dir,
      editor: token('editor@example.test'), legal: token('legal@example.test'), accounts: token('accounts@example.test'),
      reply: async (data: object) => (await fetch(base + '/__fixture/reply', { method: 'POST', body: JSON.stringify(data) })).json(),
      conversationReply: async (data: object) => (await fetch(base + '/__fixture/conversation-reply', { method: 'POST', body: JSON.stringify(data) })).json(),
      readback: async (data: object | null) => (await fetch(base + '/__fixture/readback', { method: 'POST', body: JSON.stringify(data) })).json(),
      inspect: async (forbidden: string[]) => (await fetch(base + '/__fixture/decision', { method: 'POST', body: JSON.stringify(forbidden) })).json(),
      async restart() {
        await stop()
        proc = spawn()
        base = await listen()
      },
    }
    if (process.argv.includes('--handoff')) {
      await handoff({ ...harness, async hold(release) {
        const response = await fetch(base + '/__fixture/in-flight', { method: release ? 'POST' : 'GET' })
        return ((await response.json()) as { waiting: boolean }).waiting
      } })
      return
    }
    await verifyDecision(harness)
    await verifyResumption({ ...harness, async hold(release) {
      const response = await fetch(base + '/__fixture/in-flight', { method: release ? 'POST' : 'GET' })
      return ((await response.json()) as { waiting: boolean }).waiting
    } })
    await verifyProcedure(harness)
    await verifyStanding(harness)
    await verifyBranch(harness)
    await verifyToolQuestions(harness)
    return
  }
  const binary = { id: 'private-bytes', expected: null, document: { kind: 'binary', body: 'AP+AQQ==', title: 'Private file', summary: 'Opaque upload', evidence: 'https://example.invalid/file', uncertainty: 'Untrusted' } }
  const download = { op: 'artifact_download', id: binary.id, revision: 1 }
  const savedBytes = await api({ op: 'artifact_write', write: binary })
  Assert.equal(savedBytes.bytes, 4)
  const inspection = await api({ ...download, op: 'artifact_inspect' })
  Assert.equal(inspection.info.body_digest, savedBytes.body_digest)
  Assert.equal(inspection.filename, 'artifact-private-bytes-r1.bin')
  Assert.equal(inspection.external_links, 'not_checked')
  Assert.doesNotMatch(JSON.stringify(inspection), /AP\+AQQ|example\.invalid/)
  await api(download, member, 409)
  await api({ op: 'artifact_write', write: { ...binary, expected: 1, document: { ...binary.document, body: 'bad base64' } } }, owner, 409)
  await api({ op: 'artifact_write', write: { ...binary, expected: 1, document: { ...binary.document, body: 'AQID' } } })
  Assert.equal((await api(download)).base64, binary.document.body)
  Assert.equal((await api({ ...download, revision: 2 })).base64, 'AQID')
  const reference = { ...binary, id: 'reference', document: { ...binary.document, kind: 'link', body: 'https://example.invalid/review' } }
  await api({ op: 'artifact_write', write: reference })
  Assert.deepEqual((await api({ op: 'artifact_inspect', id: reference.id, revision: 1 })).link, { url: reference.document.body, fetched: false, verified: false })
  console.log('PASS private binary inspection, exact downloads, unverified link, peer and malformed upload denial')
  const files = { op: 'session_files', role: 'executive', session: '01a29970-b4fd-7569-bbcb-215300000099', attachments: ['private-brief'] }
  const importBrief = async (content: string) => api({ op: 'change', revision: (await api({ op: 'snapshot' }, member)).records.revision,
    command: { op: 'import', id: 'private-brief', title: 'Private brief', content } }, member)
  await importBrief('MEMBER_FILE_FIRST')
  await api(files, owner, 409)
  const firstReview = await api(files, member)
  Assert.doesNotMatch(JSON.stringify(firstReview), /MEMBER_FILE_FIRST/)
  await importBrief('MEMBER_FILE_REVISED')
  await api({ ...files, digest: firstReview.digest }, member, 409)
  const secondReview = await api(files, member)
  Assert.equal(secondReview.attachments[0].revision, 2)
  Assert.notEqual(firstReview.digest, secondReview.digest)
  const createWithFiles = { ...files, digest: secondReview.digest }
  Assert.equal((await api(createWithFiles, member)).created, true)
  Assert.equal((await api(createWithFiles, member)).created, true)
  await api({ ...createWithFiles, attachments: ['other'] }, member, 409)
  Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' })), /MEMBER_FILE_/)
  console.log('PASS hosted private file selection, cross-member denial, stale review and idempotent creation')
  // Spaces: two signed-in people chat through the shared Rust team handler. Posting runs no model.
  type Message = { seq: number; sender: string; text: string }
  Assert.deepEqual(memberSnapshot.spaces, [])
  const space = (await api({ op: 'space_create', name: 'Hosted launch', goal: 'Agree launch copy' }, member)).id as string
  await api({ op: 'space_messages', space }, owner, 409)
  await api({ op: 'space_send', space, request: 'outsider', text: 'Let me in' }, owner, 409)
  // The space's manager picks teammates from a list. A sign-in email names the same teammate; a wrong one says so.
  // A configured teammate who never signed in can be added; one the owner revoked is neither offered nor admitted.
  await api({ op: 'team_set', revision: (await api({ op: 'team' })).revision, principal: 'gone', membership: { status: 'revoked' } })
  Assert.deepEqual((await api({ op: 'snapshot' }, member)).spaces[0].candidates, ['ody', 'owner'])
  const addAs = (principal: string, status = 409) => api({ op: 'space_member', space, principal, role: 'contributor' }, member, status)
  Assert.match((await addAs('ody@github.test')).error, /^Nobody in this organization signs in as ody@github\.test\. Check the address/)
  Assert.match((await addAs('Ody Slam')).error, /is not a member name\. Pick a teammate from the list/)
  Assert.match((await addAs('gone@example.test')).error, /gone is not an active member of this organization\. Pick someone from the list/)
  Assert.match((await addAs('nobody')).error, /nobody is not an active member/)
  const before = await api({ op: 'team' })
  Assert.equal(before.members.ody, undefined)
  Assert.deepEqual(before.members.gone, { status: 'revoked' })
  const ody = token('ody@example.test')
  await addAs('Ody@Example.test', 200)
  Assert.equal((await api({ op: 'team' })).members.ody.status, 'active')
  const odyView = (await api({ op: 'snapshot' }, ody)).spaces
  Assert.deepEqual(odyView.map((s: { id: string; role: string; can_manage: boolean; candidates: string[] }) => [s.id, s.role, s.can_manage, s.candidates]), [[space, 'contributor', false, []]])
  Assert.deepEqual((await api({ op: 'snapshot' }, member)).spaces[0].candidates, ['owner'])
  await api({ op: 'space_member', space, principal: 'owner', role: 'contributor' }, ody, 409)
  await api({ op: 'space_member', space, principal: 'ody', role: null }, member)
  Assert.deepEqual((await api({ op: 'snapshot' }, ody)).spaces, [])
  await api({ op: 'space_messages', space }, ody, 409)
  await api({ op: 'snapshot' }, token('gone@example.test'), 401)
  console.log('PASS hosted space invites: picker lists signed-in and configured teammates, email resolves, wrong address and revoked member refused with guidance')
  await api({ op: 'space_member', space, principal: 'owner', role: 'contributor' }, member)
  await api({ op: 'space_task_change', space, id: 'plan', revision: 1, change: { command: 'start' } }, member, 409)
  const spaceWriter = (command: unknown) => ({ op: 'space_writer', space, command })
  const draftCommand = { op: 'draft', id: 'update', destination: { kind: 'new_message', recipient: 'team@example.test' }, body: 'Review the plan' }
  const sharedDraft = await api(spaceWriter(draftCommand))
  const previewCommand = spaceWriter({ op: 'preview', ...sharedDraft })
  await api(previewCommand, member, 409)
  const writerGrant = { organization: 'org', space, account: 'space-' + space, connection_revision: 'writer-v1', expires_at_ms: Date.now() + 300000, send_enabled: true }
  await api({ ...previewCommand, space_writers: JSON.stringify([writerGrant]) }, member, 409)
  const spaceCatalog = { op: 'space_history', space }
  Assert.deepEqual(await api(spaceCatalog, owner), { sessions: [], next: null })
  const spaceFile = { op: 'space_artifact', space }
  const readOriginal = { ...spaceFile, command: { op: 'read', id: binary.id, revision: 1 } }
  const createShared = { ...spaceFile, command: { op: 'write', write: binary } }
  await api(readOriginal, owner, 409)
  const written = await api(createShared)
  Assert.equal(written.contributor, 'owner')
  Assert.equal(written.info.account, 'space-' + space)
  await api({ ...createShared, contributor: 'member' }, owner, 409)
  const secondWrite = { ...spaceFile, command: { op: 'write', write: { ...binary, expected: 1, document: { ...binary.document, body: 'BAUG' } } } }
  Assert.equal((await api(secondWrite, member)).contributor, 'member')
  await api(secondWrite, owner, 409)
  Assert.equal((await api(readOriginal, member)).contributor, 'owner')
  const readShared = { ...spaceFile, command: { op: 'read', id: binary.id } }
  Assert.equal((await api(readShared)).artifact.document.body, 'BAUG')
  Assert.equal((await api({ ...download, revision: 2 })).base64, 'AQID')
  const hello = { op: 'space_send', space, request: 'h1', text: 'Draft is in, @owner' }
  const first = await api(hello, member) as Message
  Assert.deepEqual(await api(hello, member), first)
  const reply = await api({ op: 'space_send', space, request: 'h2', text: 'Reviewing now' }) as Message
  const history = (await api({ op: 'space_messages', space }, member)).messages as Message[]
  Assert.deepEqual(history.map(m => [m.sender, m.text]), [['member', hello.text], ['owner', 'Reviewing now']])
  // The first pass over the post may not have run yet, so its reply status varies.
  Assert.deepEqual(((await api({ op: 'space_messages', space, after: first.seq })).messages as (Message & { reply?: unknown })[]).map(({ reply: _, ...m }) => m), [reply])
  const learning = (command: object) => ({ op: 'space_learning', space, command })
  const queue = learning({ op: 'read' })
  Assert.deepEqual(await api(queue, member), { revision: 0, candidates: {} })
  const nomination = { op: 'propose', revision: 0, seq: first.seq, request: hello.request }
  await api(learning({ ...nomination, request: 'h2' }), owner, 409)
  Assert.deepEqual(await api(learning(nomination), member), { revision: 1, duplicate: false })
  const proposed = await api(queue)
  const ids = Object.keys(proposed.candidates)
  Assert.equal(ids.length, 1)
  const id = ids[0]!
  Assert.equal(proposed.candidates[id].excerpt, hello.text)
  Assert.doesNotMatch(JSON.stringify(proposed), /MEMBER_FILE_|Reviewing now/)
  const decide = (audience: string) => learning({ op: 'review', revision: proposed.revision, decision: {
    op: 'accept_shared_learning', id, audience, title: 'Launch status', summary: 'Review pending',
    document: 'The draft awaits review.', evidence: 'Launch discussion', uncertainty: 'No decision yet',
  } })
  await api(decide('organization'), member, 409)
  Assert.deepEqual(await api(queue), proposed)
  await api(decide('space'), owner)
  await api(decide('space'), member, 409)
  const confirmed = learning({ op: 'saved', id })
  const reviewed = await api(confirmed, member)
  Assert.equal(reviewed.note.provenance.principal, 'owner')
  Assert.equal(reviewed.note.document, 'The draft awaits review.')
  Assert.doesNotMatch(JSON.stringify(reviewed), /Draft is in|MEMBER_FILE_/)
  await api({ op: 'memory_read', audience: 'space', id: reviewed.receipt.id }, member, 401)
  const savedNote = learning({ op: 'note', id: reviewed.receipt.id })
  await api(savedNote, ody, 409)
  await api({ op: 'space_member', space, principal: 'ody', role: 'viewer' }, member)
  Assert.equal((await api(learning({ op: 'notes', after: null }), ody)).entries[0].id, reviewed.receipt.id)
  Assert.equal((await api(savedNote, ody)).state.note.document, reviewed.note.document)
  await api(queue, ody, 409)
  await api(confirmed, ody, 409)
  await api({ op: 'space_member', space, principal: 'ody', role: null }, member)
  await api(savedNote, ody, 409)
  console.log('PASS space learning: selected shared post, denied organization grant, attributed space-only approval and readback')
  // Without a signed-in plan, a mention posts and records why the agent did not answer.
  const asked = await api({ op: 'space_send', space, request: 'h3', text: '@agent summarize' }, member)
  Assert.equal(asked.mention, true)
  const mention = ((await api({ op: 'space_messages', space, after: reply.seq })).messages as (Message & { reply?: unknown })[])[0]
  Assert.deepEqual(mention?.reply, { status: 'unavailable', reason: 'no_model' })
  if (!codex) {
    await configure({ claude: { state: 'signed_out' } }, true)
    await api({ op: 'space_send', space, request: 'h3b', text: '@agent again' }, member)
    const unconfirmed = ((await api({ op: 'space_messages', space, after: asked.seq })).messages as (Message & { reply?: unknown })[])[0]
    Assert.deepEqual(unconfirmed?.reply, { status: 'unavailable', reason: 'model_unconfirmed' })
    await configure({ claude: { state: 'signed_out' } })
  }
  Assert.deepEqual(await api(spaceCatalog, owner), { sessions: [], next: null })
  await api({ op: 'space_stop', space, request: 'h3' }, member, 409)
  Assert.deepEqual((await api({ op: 'snapshot' })).spaces.map((s: { id: string }) => s.id), [space])
  await api({ op: 'space_messages', space }, token('stranger@example.test'), 403)
  const archive = { op: 'archive_space', id: space, revision: (await api({ op: 'snapshot' }, member)).spaces[0].revision, archived: true }
  const archived = await api(archive, member)
  await api(archive, member, 409)
  await api(queue, member, 409)
  Assert.equal((await api(readOriginal, owner)).contributor, 'owner')
  await api({ op: 'space_send', space, request: 'blocked', text: 'closed' }, owner, 409)
  await api(spaceWriter({ ...draftCommand, id: 'blocked' }), member, 409)
  await api({ ...archive, revision: archived.revision, archived: false }, member)
  const starter = { op: 'guidance_preview', id: 'prepare-followup' }
  const readStarter = { op: 'memory_read', audience: 'organization', id: starter.id }
  await api(starter, member, 401)
  const offer = await api(starter)
  Assert.equal(offer.approval.change.action, 'install')
  Assert.match(offer.proposed.document, /independent readback/)
  await api(readStarter, member, 409)
  const install = { op: 'guidance_approve', approval: offer.approval, request: 'install-guide', at_ms: 50,
    review: { evidence: 'Checked the shared procedure', uncertainty: 'Check the current destination' } }
  await api(install, member, 401)
  await api({ ...install, approval: { ...offer.approval, digest: 'changed' } }, owner, 409)
  await api({ ...install, document: 'unreviewed replacement' }, owner, 409)
  await api({ ...install, review: undefined }, owner, 409)
  await api(readStarter, owner, 409)
  const installed = await api(install)
  Assert.equal(installed.revision, 1)
  Assert.deepEqual(await api(install), installed)
  Assert.equal((await api(readStarter, member)).state.note.document, offer.proposed.document)
  Assert.equal((await api(starter)).status, 'unchanged')
  await api({ op: 'memory_forget', audience: 'organization', id: starter.id, expected: 1, request: 'withdraw-guide', at_ms: 51 })
  await api(install, owner, 409)
  Assert.deepEqual(await api(starter), { status: 'withdrawn', revision: 2 })
  Assert.equal((await api(readStarter, member)).state.state, 'forgotten')
  console.log('PASS shared starter procedure: owner preview, exact approval, readback, withdrawal and replay denial')
  const team = await api({ op: 'team' })
  await api({ op: 'team_set', revision: team.revision, principal: 'member', membership: { status: 'revoked' } })
  await api({ op: 'space_messages', space }, member, 401)
  await api(readShared, member, 401)
  await api(confirmed, member, 401)
  await api({ op: 'team_set', revision: (await api({ op: 'team' })).revision, principal: 'member', membership: team.members.member })
  await api({ op: 'space_member', space, principal: 'owner', role: null }, member)
  await api({ op: 'space_messages', space }, owner, 409)
  Assert.deepEqual((await api({ op: 'snapshot' })).spaces, [])
  await api(readShared, owner, 409)
  await api(spaceCatalog, owner, 409)
  await api(confirmed, owner, 409)
  Assert.equal((await api(readShared, member)).contributor, 'member')
  Assert.equal(((await api({ op: 'space_messages', space }, member)).messages as Message[]).length, codex ? 3 : 4)
  console.log('PASS hosted spaces: two Access identities, attributed shared history, nonmember, removal and revocation refused, no model call')
  if (!codex) {
    // Regression: one signed-in Claude plan answers a private chat and an explicit @agent mention in a space,
    // and the space request never carries the private chat.
    await configure({ claude: { state: 'authenticated' } })
    const own = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: own.session, role: 'executive', digest: own.digest })
    // Images on a message reach the model as image blocks; the fixture refuses the turn without them.
    const png = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAACAQMAAACnuvRZAAAAA1BMVEUiqmZsij9aAAAADElEQVQI12NgYGAAAAAEAAEnNCcKAAAAAElFTkSuQmCC'
    // Labelled PNG, but JPEG bytes: the host takes the type from the bytes.
    const jpeg = 'data:image/png;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAYEBQYFBAYGBQYHBwYIChAKCgkJChQODwwQFxQYGBcUFhYaHSUfGhsjHBYWICwgIyYnKSopGR8tMC0oMCUoKSj/2wBDAQcHBwoIChMKChMoGhYaKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCgoKCj/wAARCAACAAIDASIAAhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAAAAX/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFQEBAQAAAAAAAAAAAAAAAAAABgf/xAAUEQEAAAAAAAAAAAAAAAAAAAAA/9oADAMBAAIRAxEAPwCAAIqi/9k='
    const sha = (url: string) => Crypto.createHash('sha256').update(Buffer.from(url.split(',')[1]!, 'base64')).digest('hex')
    const send = { op: 'conversation_send', session: own.session, request: 'private', prompt: 'CLAUDE_PRIVATE_SENTINEL plan the launch privately' }
    for (const images of [[png, png, png, png, png], ['data:image/png;base64,' + btoa('not an image')], [png.replace('iVBOR', 'iVB*R')]])
      await api({ ...send, images }, owner, 400)
    await api({ ...send, images: [png, jpeg] })
    await api({ ...send, images: [png] }, owner, 409)
    await api(send, owner, 409)
    await api({ ...send, images: [jpeg, png] }, owner, 409)
    const until = async <T>(read: () => Promise<T | undefined>) => {
      const deadline = Date.now() + 30000
      for (;;) {
        const value = await read()
        if (value !== undefined) return value
        if (Date.now() > deadline) throw new Error('Claude reply timeout')
        await new Promise(resolve => setTimeout(resolve, 20))
      }
    }
    const privateReply = await until(async () => {
      const state = (await api({ op: 'conversation', session: own.session })).conversation.turns[0]?.state
      Assert.notEqual(state?.status, 'interrupted', JSON.stringify(state))
      return state?.status === 'completed' ? state : undefined
    })
    Assert.equal(privateReply.answer, 'Private answer')
    await api({ ...send, images: [png, jpeg] })
    const evidence = (await api({op:'conversation_receipt',session:own.session,request:'private'})).inputs
    Assert.deepEqual(evidence.images, [png,jpeg].map((url,index) => ({mime:index ? 'image/jpeg' : 'image/png',bytes: Buffer.from(url.split(',')[1]!, 'base64').length,unchanged_in_request:true})))
    Assert.doesNotMatch(JSON.stringify(evidence), /CLAUDE_PRIVATE_SENTINEL|base64|iVBOR/)

    Assert.deepEqual((await api({ op: 'conversation', session: own.session })).conversation.turns[0].images, [sha(png), sha(jpeg)])
    const picture = async (path: string, identity = owner) => {
      const response = await fetch(base + path, { headers: { 'cf-access-jwt-assertion': identity } })
      return { status: response.status, type: response.headers.get('content-type'), bytes: Buffer.from(await response.arrayBuffer()) }
    }
    const shown = await picture(`/images/chat/${own.session}/${sha(jpeg)}`)
    Assert.deepEqual([shown.status, shown.type, shown.bytes.toString('base64')], [200, 'image/jpeg', jpeg.split(',')[1]])
    Assert.equal((await picture(`/images/chat/${own.session}/${sha(jpeg)}`, member)).status, 404)
    Assert.equal((await picture(`/images/chat/${own.session}/${'0'.repeat(64)}`)).status, 404)
    const room = (await api({ op: 'space_create', name: 'Claude room', goal: 'Plan the launch' })).id as string
    await api({ op: 'space_member', space: room, principal: 'member', role: 'contributor' })
    await api({ op: 'space_send', space: room, request: 'c1', text: '@agent what is next?', images: [png] }, member)
    const spaceReply = await until(async () => {
      const reply = ((await api({ op: 'space_messages', space: room }, member)).messages as { request: string; reply?: { status: string; answer?: string } }[])
        .find(m => m.request === 'c1')?.reply
      Assert.ok(reply?.status === 'running' || reply?.status === 'completed', JSON.stringify(reply))
      return reply?.status === 'completed' ? reply : undefined
    })
    Assert.equal(spaceReply.answer, 'Space answer')
    Assert.deepEqual(((await api({ op: 'space_messages', space: room }, owner)).messages as { request: string; images?: string[] }[]).find(m => m.request === 'c1')?.images, [sha(png)])
    Assert.equal((await picture(`/images/space/${room}/${sha(png)}`, member)).status, 200)
    Assert.equal((await picture(`/images/space/${room}/${sha(png)}`, token('ody@example.test'))).status, 404)
    await api({ op: 'conversation', session: own.session }, member, 409)
    Assert.equal((await (await fetch(base + '/__fixture/metrics')).json() as { claudeRequests: number }).claudeRequests, 3)
    // A message may be only images. Without text or an image it is refused, and a client cannot claim images it did not send.
    const alone = await api({ op: 'space_send', space: room, request: 'c2', text: '', images: [jpeg] }, member)
    Assert.deepEqual([alone.text, alone.attached, alone.mention], ['', 1, undefined])
    await api({ op: 'space_send', space: room, request: 'c2x', text: ' ' }, member, 409)
    await api({ op: 'space_send', space: room, request: 'c2y', text: '', attached: 3 }, member, 409)
    const photo = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: photo.session, role: 'executive', digest: photo.digest })
    await api({ op: 'conversation_send', session: photo.session, request: 'empty', prompt: '' }, owner, 409)
    await api({ op: 'conversation_send', session: photo.session, request: 'photo', prompt: '', images: [jpeg] })
    const photoTurn = await until(async () => {
      const turn = (await api({ op: 'conversation', session: photo.session })).conversation.turns[0]
      Assert.notEqual(turn?.state.status, 'interrupted', JSON.stringify(turn?.state))
      return turn?.state.status === 'completed' ? turn : undefined
    })
    Assert.equal((await api({op:'conversation_receipt',session:photo.session,request:'photo'})).inputs.images[0].unchanged_in_request, true)
    Assert.deepEqual((await api({ op: 'conversation', session: photo.session })).host.vision_grounding,
      { mode: 'shadow', request: 'photo', trigger: 'image', observed: [] })
    Assert.deepEqual([photoTurn.prompt, photoTurn.images, photoTurn.state.answer], ['', [sha(jpeg)], 'Image-only answer'])
    const big = await api({ op:'session_new', role:'executive' })
    await api({op:'session_create',session:big.session,role:'executive',digest:big.digest})
    const images = [1,2,3,4].map(n => 'data:image/png;base64,' + Buffer.concat([Buffer.from(png.split(',')[1]!, 'base64'), Buffer.alloc(240*1024,n)]).toString('base64'))
    await api({op:'conversation_send',session:big.session,request:'large',prompt:'Check the image list',images})
    const result = await until(async () => {
      const r = await api({op:'conversation_receipt',session:big.session,request:'large'})
      return r.poll ? undefined : r
    })
    Assert.equal(result.state.answer,'Four images',JSON.stringify(result.state))
    Assert.ok(result.inputs.incomplete || result.inputs.images.length===4)
    const reply = async (request: string) =>
      ((await api({ op: 'space_messages', space: room }, member)).messages as { request: string; reply?: { status: string; reason?: string; answer?: string } }[])
        .find(m => m.request === request)?.reply
    // A reader between the post and the reply opening sees it starting, then the answer.
    await configure({ claude: { state: 'authenticated' } }, false, 1500)
    const sending = api({ op: 'space_send', space: room, request: 'c3', text: '@agent and the budget?' }, member)
    await new Promise(resolve => setTimeout(resolve, 300))
    Assert.deepEqual(await reply('c3'), { status: 'starting' })
    await sending
    await configure({ claude: { state: 'authenticated' } })
    Assert.equal((await until(async () => {
      const r = await reply('c3')
      Assert.ok(r?.status === 'starting' || r?.status === 'running' || r?.status === 'completed', JSON.stringify(r))
      return r?.status === 'completed' ? r : undefined
    })).answer, 'Space answer')
    // A space reply asks the member whose mention started it. Every reader sees the question; only that contributor answers.
    await api({ op: 'space_send', space: room, request: 'cq', text: '@agent SPACE_QUESTION_TEST' }, member)
    type Asked = { status: string; question?: { id: string; ticket: { request: string; prompt: unknown } } }
    const waiting = await until(async () => {
      const r = await reply('cq') as Asked | undefined
      Assert.ok(r?.status === 'starting' || r?.status === 'running', JSON.stringify(r))
      return r?.question
    })
    Assert.deepEqual([waiting.ticket.request, waiting.ticket.prompt], ['cq', { question: 'Which venue?', choices: ['north', 'south'] }])
    const seen = ((await api({ op: 'space_messages', space: room }, owner)).messages as { request: string; reply?: Asked }[]).find(m => m.request === 'cq')?.reply
    Assert.equal(seen?.question?.id, waiting.id)
    const answer = { op: 'space_question', space: room, request: 'cq', command: { op: 'answer', id: waiting.id, answer: 'north' } }
    await api(answer, owner, 409)
    await api({ ...answer, command: { ...answer.command, answer: 'east' } }, member, 409)
    await api({ ...answer, request: 'c3' }, member, 409)
    await api({ ...answer, command: { op: 'read', id: waiting.id } }, member, 400)
    Assert.deepEqual((await api(answer, member)).state, { status: 'answered', answer: 'north' })
    Assert.equal((await until(async () => {
      const r = await reply('cq')
      Assert.ok(r?.status === 'running' || r?.status === 'completed', JSON.stringify(r))
      return r?.status === 'completed' ? r : undefined
    })).answer, 'SPACE_USED_north')
    // The asker can also cancel; the reply then goes on without the fact.
    await api({ op: 'space_send', space: room, request: 'cq2', text: '@agent SPACE_QUESTION_TEST' }, member)
    const skipped = await until(async () => {
      const r = await reply('cq2') as Asked | undefined
      Assert.ok(r?.status === 'starting' || r?.status === 'running', JSON.stringify(r))
      return r?.question
    })
    const cancel = { op: 'space_question', space: room, request: 'cq2', command: { op: 'cancel', id: skipped.id } }
    await api(cancel, owner, 409)
    Assert.deepEqual((await api(cancel, member)).state, { status: 'cancelled' })
    Assert.equal((await until(async () => {
      const r = await reply('cq2')
      Assert.ok(r?.status === 'running' || r?.status === 'completed', JSON.stringify(r))
      return r?.status === 'completed' ? r : undefined
    })).answer, 'SPACE_CANCELLED')
    console.log('PASS space tool question: sender-only answer and cancel, wrong choice and stale reply refused, reply resumes')
    const oversized = await api({ op: 'session_new', role: 'executive' })
    const session = oversized.session
    await api({ op: 'session_create', session, role: 'executive', digest: oversized.digest })
    await api({ op: 'conversation_send', session, request: 'size', prompt: 'CHECK_OVERSIZED_REQUEST' })
    const refused = await until(async () => {
      const receipt = await api({ op: 'conversation_receipt', session, request: 'size' })
      return receipt.poll ? undefined : receipt
    })
    Assert.deepEqual(refused.state, { status: 'interrupted', reason: 'request_too_large' })
    const destination = '0190a3f4-0000-7000-8000-000000000005'
    const command = { destination, request: 'size', revision: refused.revision, attachments: [], artifacts: [] }
    const recovery = { op: 'conversation_recovery', session, command }
    await api(recovery, member, 409)
    const hostConfig = Path.join(dir, 'config.capnp')
    const installed = await Fs.readFile(hostConfig, 'utf8')
    const rotate = async (config: string) => {
      await stop()
      await Fs.writeFile(hostConfig, config)
      proc = spawn()
      base = await listen()
    }
    await rotate(installed.replace(text('MODEL', 'claude-haiku-5-5'), text('MODEL', 'claude-sonnet-4-6')))
    Assert.deepEqual(await api({ op: 'conversation_receipt', session, request: 'size' }), refused)
    await api({ op: 'conversation_receipt', session, request: 'size' }, member, 409)
    const preview = await api(recovery)
    await rotate(installed)
    await configure({ claude: { state: 'authenticated' } })
    Assert.equal(preview.recovery.evidence.recent[0].text, 'CHECK_OVERSIZED_REQUEST')
    await api({ ...recovery, command: { ...command, digest: 'tampered' } }, owner, 409)
    const confirm = { ...recovery, command: { ...command, digest: preview.digest } }
    Assert.equal((await api(confirm)).created, true)
    Assert.equal((await api(confirm)).created, true)
    Assert.deepEqual((await api({ op: 'conversation', session: destination })).conversation.turns, [])
    await api({ op: 'conversation_send', session: destination, request: 'new', prompt: 'CHECK_NEW_SESSION_CLEAN' })
    const resumed = await until(async () => {
      const receipt = await api({ op: 'conversation_receipt', session: destination, request: 'new' })
      return receipt.poll ? undefined : receipt
    })
    Assert.equal(resumed.state.answer, 'Fresh request', JSON.stringify(resumed))
    Assert.deepEqual(await api({ op: 'conversation_receipt', session, request: 'size' }), refused)
    console.log('PASS hosted oversized recovery, owner review, fresh request and original receipt retained')
    // The owner picks a model per role. A new chat model starts the space's next reply in a new session, and the
    // earlier replies stay readable. An existing private chat keeps the model it started with.
    const roles = (await api({ op: 'model_roles' })).roles
    Assert.deepEqual(roles, { chat: 'claude-haiku-5-5', decision: 'claude-haiku-5-5', hand: 'claude-haiku-5-5' })
    Assert.deepEqual((await api({ op: 'model_roles', roles: { ...roles, chat: 'claude-sonnet-5-5' } })).roles, { ...roles, chat: 'claude-sonnet-5-5' })
    Assert.equal((await api({ op: 'snapshot' }, member)).foreground.model, 'claude-sonnet-5-5')
    const sessions = (await api({ op: 'space_history', space: room }, member)).sessions.length
    for (const request of ['c4', 'c5']) {
      await api({ op: 'space_send', space: room, request, text: '@agent and now?' }, member)
      Assert.equal((await until(async () => {
        const r = await reply(request)
        Assert.ok(r?.status === 'starting' || r?.status === 'running' || r?.status === 'completed', JSON.stringify(r))
        return r?.status === 'completed' ? r : undefined
      })).answer, 'Space answer')
    }
    Assert.deepEqual((await (await fetch(base + '/__fixture/passes')).json() as { spaceModels: string[] }).spaceModels.slice(-2), ['claude-sonnet-5-5', 'claude-sonnet-5-5'])
    Assert.equal((await api({ op: 'space_history', space: room }, member)).sessions.length, sessions + 1)
    Assert.equal((await reply('c1'))?.answer, 'Space answer')
    Assert.equal((await api({ op: 'conversation', session: own.session })).host.model, 'claude-haiku-5-5')
    // OpenAI connects with an API key beside the Claude plan. Its models are offered once it is connected, and a GPT
    // chat model answers new private chats and the space's next reply, while existing chats keep their Claude model.
    {
      const openai = (command: object, identity = owner, status = 200) => api({ ...command, provider: 'codex' }, identity, status)
      const chosen = (await api({ op: 'model_roles' })).roles
      Assert.deepEqual((await api({ op: 'model_roles' })).providers, ['claude', 'codex'])
      Assert.equal((await openai({ op: 'settings' })).account.signed_in, false)
      await openai({ op: 'settings' }, member, 403)
      await api({ op: 'model_roles', roles: { ...chosen, chat: 'gpt-6.2-astra' } }, owner, 400)
      Assert.equal((await openai({ op: 'settings_sign_in', key: 'sk-not-the-fixture-key-0123' })).sign_in.error, 'OpenAI did not accept this key.')
      const linked = await openai({ op: 'settings_sign_in', key: 'sk-fixture-openai-key-0123456789' })
      Assert.deepEqual([linked.method, linked.account.signed_in], ['key', true])
      Assert.doesNotMatch(JSON.stringify(linked) + JSON.stringify(await openai({ op: 'settings' })), /sk-/)
      Assert.deepEqual((await api({ op: 'snapshot' })).models.available.filter((id: string) => id.startsWith('gpt-')), ['gpt-6.2-astra', 'gpt-5.4-mini'])
      await api({ op: 'model_roles', roles: { ...chosen, chat: 'gpt-6.2-astra' } })
      const gpt = await api({ op: 'session_new', role: 'executive' })
      await api({ op: 'session_create', session: gpt.session, role: 'executive', digest: gpt.digest })
      await api({ op: 'conversation_send', session: gpt.session, request: 'gpt', prompt: 'Answer from OpenAI' })
      Assert.equal((await until(async () => {
        const turn = (await api({ op: 'conversation', session: gpt.session })).conversation.turns.at(-1)?.state
        return turn?.status === 'completed' ? turn : undefined
      })).answer, 'OpenAI answer')
      Assert.deepEqual([(await api({ op: 'conversation', session: gpt.session })).host.model, (await api({ op: 'conversation', session: own.session })).host.model], ['gpt-6.2-astra', 'claude-haiku-5-5'])
      const gptRoom = (await api({ op: 'space_create', name: 'OpenAI room', goal: 'Check OpenAI replies' })).id as string
      await api({ op: 'space_send', space: gptRoom, request: 'g1', text: '@agent answer from OpenAI' })
      Assert.equal((await until(async () => {
        const r = (await api({ op: 'space_messages', space: gptRoom })).messages.find((m: { request: string }) => m.request === 'g1')?.reply
        return r?.status === 'completed' ? r : undefined
      })).answer, 'OpenAI space answer')
      Assert.deepEqual((await (await fetch(base + '/__fixture/metrics')).json() as { openaiModels: string[] }).openaiModels.slice(-2), ['gpt-6.2-astra', 'gpt-6.2-astra'])
      Assert.equal((await openai({ op: 'settings_sign_out' })).account.signed_in, false)
      Assert.equal((await api({ op: 'snapshot' })).models.available.includes('gpt-6.2-astra'), false)
      Assert.equal((await api({ op: 'model_roles' })).roles.chat, 'gpt-6.2-astra')
      await api({ op: 'space_send', space: gptRoom, request: 'g2', text: '@agent still there?' })
      Assert.deepEqual(await until(async () => {
        const r = (await api({ op: 'space_messages', space: gptRoom })).messages.at(-1)?.reply
        return r?.status === 'unavailable' || r?.status === 'completed' ? r : undefined
      }), { status: 'unavailable', reason: 'no_model' })
      await api({ op: 'model_roles', roles: chosen })
      Assert.equal((await api({ op: 'conversation', session: gpt.session })).host.backend, 'codex')
      console.log('PASS OpenAI API key beside the Claude plan: owner-only, checked and never returned, GPT replies in a new private chat and a space, models withdrawn on disconnect')
    }
    // A provider failure after a tool call ends the reply as failed. The next mention cancels the open native
    // turn without replaying it and answers.
    await api({ op: 'space_send', space: room, request: 'cfail', text: '@agent SPACE_TOOL_FAIL check the budget' }, member)
    Assert.equal((await until(async () => {
      const r = await reply('cfail')
      Assert.ok(r?.status === 'starting' || r?.status === 'running' || r?.status === 'interrupted', JSON.stringify(r))
      return r?.status === 'interrupted' ? r : undefined
    })).reason, 'failed')
    const failedRequests = (await (await fetch(base + '/__fixture/metrics')).json() as { claudeRequests: number }).claudeRequests
    await api({ op: 'space_send', space: room, request: 'c6', text: '@agent after the failure?' }, member)
    Assert.equal((await until(async () => {
      const r = await reply('c6')
      Assert.ok(r?.status === 'starting' || r?.status === 'running' || r?.status === 'completed', JSON.stringify(r))
      return r?.status === 'completed' ? r : undefined
    })).answer, 'Space answer')
    Assert.equal((await (await fetch(base + '/__fixture/metrics')).json() as { claudeRequests: number }).claudeRequests, failedRequests + 2)
    await api({ op: 'space_send', space: room, request: 'overflow', text: 'Earlier image', images: [jpeg] }, member)
    for (const [request, images] of [['newest', [png, png, png, png]], ['remaining', []]] as const) {
      await api({ op: 'space_send', space: room, request, text: '@agent review ' + request, images }, member)
      await until(async () => {
        const r = await reply(request)
        Assert.notEqual(r?.status, 'interrupted', JSON.stringify(r))
        return r?.status === 'completed' || undefined
      })
    }
    // A 413 can shed previous images, but the model must never answer without a new attachment.
    await api({ op: 'space_send', space: room, request: 'size-old', text: '@agent SPACE_SIZE_TEST' }, member)
    Assert.equal(await until(async () => {
      const r = await reply('size-old')
      Assert.notEqual(r?.status, 'interrupted', JSON.stringify(r))
      return r?.answer
    }), 'Continued from summary')
    const beforePhoto = (await (await fetch(base + '/__fixture/metrics')).json() as { claudeRequests: number }).claudeRequests
    await api({ op: 'space_send', space: room, request: 'size-new', text: '@agent SPACE_NEW_IMAGE', images: [png] }, member)
    Assert.equal(await until(async () => (await reply('size-new'))?.reason), 'request_too_large')
    Assert.equal((await (await fetch(base + '/__fixture/metrics')).json() as { claudeRequests: number }).claudeRequests, beforePhoto + 1)
    // Each batch fits on its own, but the second request with both batches would exceed 2 MB.
    const photos = (await api({ op: 'space_create', name: 'Photos', goal: 'Check new images' })).id
    for (const batch of ['A', 'B']) {
      const images = Array(4).fill(png + batch.repeat(260_000))
      await api({ op: 'space_send', space: photos, request: 'batch-' + batch, text: '@agent PHOTO_BATCH_' + batch, images })
      const answer = await until(async () => {
        const reply = (await api({ op: 'space_messages', space: photos })).messages.at(-1)?.reply
        Assert.notEqual(reply?.status, 'interrupted', JSON.stringify(reply))
        return reply?.answer
      })
      Assert.equal(answer, 'Saw four ' + batch)
    }
    // The summary API refuses even the reduced history. Claude's text summary
    // and the next reply must still run in this Space, with both posts saved.
    await api({ op: 'space_send', space: photos, request: 'after-photos', text: '@agent AFTER_PHOTOS' })
    const continued = await until(async () => {
      const { messages } = await api({ op: 'space_messages', space: photos })
      const reply = messages.at(-1)?.reply
      Assert.notEqual(reply?.status, 'interrupted', JSON.stringify(reply))
      return reply?.answer ? messages : undefined
    })
    Assert.deepEqual(continued.map((m: { reply: { answer: string } }) => m.reply.answer), ['Saw four A', 'Saw four B', 'Continued after photos'])
    const notesRoom = (await api({ op: 'space_create', name: 'Review days', goal: 'Keep review decisions' })).id
    await api({ op: 'space_send', space: notesRoom, request: 'friday', text: 'PROACTIVE_REMEMBER Reviews move to Friday.' })
    await until(async () => {
      const reply = (await api({ op: 'space_messages', space: notesRoom })).messages[0]?.reply
      Assert.ok(['pending', 'considering', 'considered'].includes(reply?.status), JSON.stringify(reply))
      return reply.status === 'considered' || undefined
    })
    const saved = await api({ op: 'space_learning', space: notesRoom, command: { op: 'notes', after: null } })
    Assert.deepEqual(saved.entries.map((note: { summary: string }) => note.summary), ['Reviews move to Friday.'])
    console.log('PASS Claude Space maintenance with only the three memory tools and no public reply')
    const taskRoom = (await api({ op: 'space_create', name: 'Task room', goal: 'Track launch work' })).id as string
    await api({ op: 'space_member', space: taskRoom, principal: 'member', role: 'contributor' })
    const privateChat = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: privateChat.session, role: 'executive', digest: privateChat.digest })
    type Work = { session: string; details: { title: string }; state: { status: string; summary?: string }; attempt?: { state: { status: string } } }
    const holding = async () => ((await (await fetch(base + '/__fixture/in-flight')).json()) as { waiting: boolean }).waiting
    for (const scope of ['Private', 'Space']) {
      // An earlier chat's pending alarm could hide a missing wake in this one.
      await until(async () => (await (await fetch(base + '/__fixture/task-alarm')).json()) === null || undefined)
      const shared = scope === 'Space', request = 'task-batch'
      const prompt = 'TASK_BATCH prepare a launch checklist and review the budget. Save the venue search for later.'
      if (shared) await api({ op: 'space_send', space: taskRoom, request, text: '@agent ' + prompt }, member)
      else await api({ op: 'conversation_send', session: privateChat.session, request, prompt })
      await until(async () => await holding() || undefined)
      const work = async () => {
        const places = (await api({ op: 'activity' }, shared ? member : owner)).places
        const place = places.find((p: { space?: string; kind: string }) => shared ? p.space === taskRoom : p.kind === 'private')
        return (place.tasks as Work[]).filter(t => t.details.title.startsWith(scope + ' '))
      }
      // Hold both child requests at the provider. A serial executor cannot reach this point.
      const simultaneous = await until(async () => {
        const pending = await (await fetch(base + '/__fixture/executing')).json() as string[]
        return pending.length === 2 ? pending : undefined
      })
      Assert.deepEqual(simultaneous, [scope + ' budget review', scope + ' launch checklist'])
      const batch = await work()
      Assert.equal(batch.length, 3, 'a retry must reuse its task')
      Assert.equal(new Set(batch.map(task => task.session)).size, 3)
      for (const task of batch) {
        if (!shared) Assert.equal((task as Work & { origin: string }).origin, privateChat.session)
        if (task.details.title === scope + ' venue search') {
          Assert.equal(task.state.status, 'recorded')
          Assert.ok(!task.attempt)
        } else Assert.deepEqual([task.state.status, task.attempt?.state.status], ['running', 'reserved'])
      }
      await fetch(base + '/__fixture/executing', { method: 'POST' })
      const finished = await until(async () => {
        const tasks = await work()
        for (const task of tasks) Assert.notEqual(task.attempt?.state.status, 'failed', JSON.stringify(task))
        return tasks.filter(task => task.attempt?.state.status === 'finished').length === 2 ? tasks : undefined
      })
      Assert.ok(await holding(), 'both tasks must run before the parent reply finishes')
      for (const task of finished) {
        if (task.attempt) Assert.deepEqual([task.state.status, task.state.summary], ['reviewable', task.details.title + ' ready.'])
        else Assert.equal(task.state.status, 'recorded')
      }
      await fetch(base + '/__fixture/in-flight', { method: 'POST' })
      Assert.equal((await until(async () => {
        const reply = shared ? (await api({ op: 'space_messages', space: taskRoom })).messages.at(-1)?.reply
          : (await api({ op: 'conversation', session: privateChat.session })).conversation.turns.at(-1)?.state
        return reply?.status === 'completed' ? reply : undefined
      })).answer, 'Two started, one saved.')
      console.log('PASS ' + scope + ' tasks execute concurrently as their sender before the parent reply, one retry and one deferred item')
    }
    const reminder = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: reminder.session, role: 'executive', digest: reminder.digest })
    await api({ op: 'conversation_send', session: reminder.session, request: 'supplier', prompt: 'REMINDER_WAKE check supplier status in four seconds' })
    const supplier = async () => (await api({ op: 'activity' })).places.find((place: any) => place.kind === 'private').tasks.find((task: any) => task.details.title === 'Supplier reminder')
    const armed = await until(supplier)
    Assert.equal(armed.state.status, 'waiting_for_followup')
    Assert.ok(!armed.attempt)
    await new Promise(resolve => setTimeout(resolve, Math.max(0, armed.state.run_at_ms - Date.now()) + 1500))
    const done = await until(async () => {
      const task = await supplier()
      Assert.notEqual(task.attempt?.state.status, 'failed', JSON.stringify(task))
      return task.attempt?.state.status === 'finished' ? task : undefined
    })
    Assert.equal(done.state.summary, 'Supplier check ran once.')
    Assert.equal(done.revision, 3)
    console.log('PASS a timed reminder fires once with no open conversation')
    const other = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: other.session, role: 'executive', digest: other.digest })
    const askReminder = async (request: string, prompt: string, after: string | null) => {
      await api({ op: 'conversation_send', session: other.session, request, prompt, after })
      await until(async () => {
        const turn = (await api({ op: 'conversation', session: other.session })).conversation.turns.at(-1)
        return turn?.request === request && turn.state.status === 'completed' ? turn : undefined
      })
      const tasks = (await api({ op: 'activity' })).places.find((p: any) => p.kind === 'private').tasks
      return tasks.find((t: any) => t.origin === other.session && t.details.title === 'Supplier reminder')
    }
    const original = await askReminder('one', 'REMINDER_WAKE editable reminder', null)
    const later = original.state.run_at_ms + 60_000
    const moved = await askReminder('move', 'CHANGE_REMINDER move ' + original.id + ' 1 ' + later, 'one')
    Assert.deepEqual([moved.id, moved.revision, moved.state.run_at_ms], [original.id, 2, later])
    const stale = await askReminder('stale', 'CHANGE_REMINDER cancel ' + original.id + ' 1 0', 'move')
    Assert.equal(stale.state.run_at_ms, later)
    const cancelled = await askReminder('withdraw', 'CHANGE_REMINDER cancel ' + original.id + ' 2 0', 'stale')
    Assert.deepEqual([cancelled.id, cancelled.state.status, cancelled.revision], [original.id, 'cancelled', 3])
    console.log('PASS move and cancel a one-time reminder in chat at the exact revision')
    await api({ op: 'model_roles', roles })
    // Delete: only the chat's member and the space's owner. Rust removes the records, the Worker erases the session
    // objects, a repeat succeeds so a failed erase can finish, and a deleted chat's ID is never bound again.
    const deleteChat = { op: 'delete_session', session: own.session }
    await api(deleteChat, member, 409)
    Assert.deepEqual(await api(deleteChat), { deleted: true, sessions: [own.session] })
    Assert.deepEqual(await api(deleteChat), { deleted: true, sessions: [own.session] })
    await api({ op: 'conversation', session: own.session }, owner, 409)
    await api({ op: 'session_create', session: own.session, role: 'executive', digest: own.digest }, owner, 409)
    Assert.equal(((await api({ op: 'sessions' })).entries as { session: string }[]).some(e => e.session === own.session), false)
    const deleteRoom = { op: 'delete_space', id: room, revision: ((await api({ op: 'snapshot' })).spaces as { id: string; revision: number }[]).find(s => s.id === room)!.revision }
    await api(deleteRoom, member, 409)
    const deleted = await api(deleteRoom) as { sessions: string[] }
    Assert.equal(deleted.sessions.length, sessions + 1)
    Assert.deepEqual(await api(deleteRoom), deleted)
    Assert.equal(((await api({ op: 'snapshot' }, member)).spaces as { id: string }[]).some(s => s.id === room), false)
    for (const path of [`/images/chat/${own.session}/${sha(jpeg)}`, `/images/space/${room}/${sha(png)}`]) Assert.equal((await picture(path)).status, 404)
    await configure({ claude: { state: 'signed_out' } })
    console.log('PASS hosted Claude plan: private reply and explicit space @agent reply on the same plan, each with its images as image blocks that only its readers can open, private chat kept out of the space, a failed reply leaves the next mention answerable, a reply still starting reads as starting, a new chat model starts a new space session, then both deleted by their owner only')
  }
  for (const op of ['settings', 'settings_sign_in', 'settings_sign_out', 'settings_complete']) await api({ op, ...(op === 'settings_complete' ? { code: 'synthetic' } : {}) }, member, 403)
  const malformed = await fetch(base + '/api', { method: 'POST', headers: { 'content-type': 'application/json', origin: base, 'cf-access-jwt-assertion': owner }, body: '{' })
  Assert.equal(malformed.status, 400)
  Assert.equal(malformed.headers.get('cache-control'), 'no-store')
  Assert.equal((await malformed.json() as { error: string }).error, 'Invalid operation or fields')
  await api({ op: ['memory_review'] }, owner, 400)
  await api({ op: 'settings' }, owner, 415, { 'content-type': 'text/plain' })
  await api({ op: 'settings', extra: true }, owner, 409)
  await api({ op: 'settings_sign_out' }, owner, 403, { origin: 'https://foreign.invalid' })
  await api({ op: 'settings_sign_out' }, owner, 403, { origin: '' })
  await api({ op: 'settings_sign_out' }, owner, 403, { 'sec-fetch-site': 'cross-site' })
  await api({ op: 'settings' }, '', 403, { authorization: 'Bearer ' + owner })
  await api({ op: 'settings' }, token('owner@example.test', { aud: ['other-app'] }), 403)
  await api({ op: 'settings' }, token('owner@example.test', { exp: 1 }), 403)
  await api({ op: 'settings' }, token('stranger@example.test'), 403)
  // A signed-in member gets the chat client, marked as an edge session. Strangers and unsigned requests get no page.
  // Chat and space links reload the same page; the client resolves the ID against the member's own lists.
  const links = ['/?thread=0190a3f4-0000-7000-8000-000000000001', '/?space=room']
  for (const path of ['/', '/index.html', '/app.js', '/style.css', ...links]) {
    const response = await fetch(base + path, { headers: { 'cf-access-jwt-assertion': owner } })
    Assert.equal(response.status, 200, path)
    Assert.equal(response.headers.get('cache-control'), 'no-store')
    Assert.match(response.headers.get('content-security-policy') ?? '', /script-src 'self'/)
    const body = await response.text()
    if (path === '/' || path === '/index.html' || links.includes(path)) Assert.match(body, /<html data-session="edge"/)
    else Assert.doesNotMatch(body, /<html/i)
  }
  for (const identity of ['', token('stranger@example.test')]) for (const path of ['/', ...links]) {
    const response = await fetch(base + path, { headers: { 'cf-access-jwt-assertion': identity } })
    Assert.equal(response.status, 403)
    Assert.doesNotMatch(await response.text(), /<html|<script|<!doctype/i)
  }
  Assert.equal((await fetch(base + '/app.js', { method: 'POST', headers: { 'cf-access-jwt-assertion': owner } })).status, 404)
  for (const path of ['/serve.mjs', '/AGENTS.md', '/next', '/next/app.js', '/next/delegation.js', '/next/morning.js', '/next/style.css', '/review/', '/review/review.js', '/workspace/', '/api/session/', '/model', '/model/', '/model/sign-in', '/model/sign-out']) {
    const response = await fetch(base + path, { headers: { 'cf-access-jwt-assertion': owner } })
    Assert.equal(response.status, 404, path)
    Assert.equal(response.headers.get('cache-control'), 'no-store')
    Assert.doesNotMatch(await response.text(), /<html|<script|<!doctype/i)
  }
  await api({ code: 'synthetic' }, owner, 404, {}, '/model/complete')
  await api({ op: 'settings' }, owner, 503, {}, '/__fixture/unsupported')
  if (codex) {
    await api({ op: 'settings' }, owner, 503, {}, '/__fixture/unrelayed')
    await api({ op: 'settings_sign_in', provider: 'claude' }, owner, 409)
    await api({ op: 'settings_complete', code: 'unused' }, owner, 409)
    // The owner opens the picker before device sign-in. It must see the new plan without a vault restart.
    const offersGPT = async () => (await api({ op: 'model_roles' }, owner, 200, {}, '/__fixture/alongside')).available.includes('gpt-6.2-astra')
    Assert.equal(await offersGPT(), false)
    await signIn()
    Assert.equal(await offersGPT(), true)
    const note = { op: 'memory_write', id: 'shared-rule', request: 'shared-rule-v1', at_ms: 100,
      title: 'Shared rule', summary: 'Review before acting', document: 'CHECKED_ORGANIZATION_NOTE Launch on Tuesday.', kind: 'reference' }
    await api(note, owner, 409)
    await api({ ...note, review: { evidence: 'Reviewed synthetic rule', uncertainty: 'Check current source' } })
    Assert.match(JSON.stringify(await api({ op: 'memory_read', id: 'shared-rule' }, member)), /CHECKED_ORGANIZATION_NOTE/)
    const { session, digest } = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session, role: 'executive', digest })
    const turn = { op: 'conversation_send', session, request: 'first', prompt: 'Inspect authorized context without sending anything' }
    async function completed(index: number, target = session, identity = owner) {
      const deadline = Date.now() + 30000
      for (;;) {
        const page = await api({ op: 'conversation', session: target }, identity)
        Assert.doesNotMatch(JSON.stringify(page), /PRIVATE_|fixture-code|synthetic-relay/)
        const state = page.conversation.turns[index]?.state
        if (state?.status === 'completed') {
          Assert.equal(state.answer, 'ok')
          break
        }
        Assert.notEqual(state?.status, 'interrupted', JSON.stringify(page))
        if (Date.now() > deadline) throw new Error('Hosted chat timeout: ' + JSON.stringify(page))
        await new Promise(resolve => setTimeout(resolve, 20))
      }
    }
    await api(turn)
    await completed(0)
    await api(turn)
    {
      const changed = ['data:image/gif;base64,' + btoa('GIF8private')]
      await api({ ...turn, images: changed }, owner, 409)
      const rejected = { ...turn, request: 'follow-up', after: 'unknown', prompt: 'Continue with the reviewed note' }
      await api({ ...rejected, images: changed }, owner, 409)
      const imageId = Crypto.createHash('sha256').update('GIF8private').digest('hex')
      const orphan = await fetch(base + '/images/chat/' + session + '/' + imageId, { headers: { 'cf-access-jwt-assertion': owner } })
      Assert.equal(orphan.status, 404)
      await api({ ...turn, request: 'follow-up', after: 'first', prompt: 'Continue with the reviewed note' })
      await completed(1)
      const saved = (await api({ op: 'conversation', session })).conversation.turns
      Assert.deepEqual(saved.map((t: { images?: string[] }) => t.images), [undefined, undefined])
    }
    let restartedSpace: (() => Promise<void>) | undefined
    if (!decision) {
      // The space's agent answers mentions in the space's own session, with only the space's conversation.
      const room = (await api({ op: 'space_create', name: 'Agent room', goal: 'Plan the launch together' })).id as string
      await api({ op: 'space_member', space: room, principal: 'member', role: 'contributor' })
      type Said = Message & { request: string; reply?: { status: string; answer?: string; reason?: string; partial?: string } }
      const said = async (request: string, identity = owner) =>
        ((await api({ op: 'space_messages', space: room }, identity)).messages as Said[]).find(m => m.request === request)!
      async function settled(request: string, status: string) {
        const deadline = Date.now() + 30000
        for (;;) {
          const reply = (await said(request)).reply
          if (reply?.status === status) return reply
          if (reply?.status !== 'running' || Date.now() > deadline) throw new Error(`Space reply ${request}: ` + JSON.stringify(reply))
          await new Promise(resolve => setTimeout(resolve, 20))
        }
      }
      const holding = async () => {
        const held = base + '/__fixture/in-flight'
        const deadline = Date.now() + 30000
        while (!(await (await fetch(held)).json() as { waiting: boolean }).waiting)
          if (Date.now() > deadline) throw new Error('Space reply did not reach the provider')
          else await new Promise(resolve => setTimeout(resolve, 20))
      }
      await api({ op: 'space_send', space: room, request: 's1', text: 'Context line from member' })
      Assert.equal((await api({ op: 'space_send', space: room, request: 's2', text: '@agent what should we check first?' }, member)).mention, true)
      Assert.deepEqual(await settled('s2', 'completed'), { status: 'completed', answer: 'Space answer' })
      Assert.equal((await api({ op: 'space_history', space: room }, member)).sessions.length, 1)
      // One reply runs at a time: a second mention waits quietly, any contributor can stop the first,
      // and the agent then answers the waiting mention by itself.
      await api({ op: 'space_send', space: room, request: 's3', text: '@agent SPACE_HOLD draft the plan' })
      await holding()
      Assert.equal((await said('s3', member)).reply?.status, 'running')
      await api({ op: 'space_send', space: room, request: 's4', text: '@agent and the budget?' }, member)
      Assert.deepEqual((await said('s4')).reply, { status: 'queued' })
      await api({ op: 'space_stop', space: room, request: 's3' }, member)
      await fetch(base + '/__fixture/in-flight', { method: 'POST' })
      Assert.equal((await settled('s3', 'interrupted')).reason, 'cancelled')
      for (const deadline = Date.now() + 30000; ;) {
        const reply = (await said('s4')).reply
        if (reply?.status === 'completed') { Assert.equal(reply.answer, 'Space answer'); break }
        if (!['queued', 'starting', 'running'].includes(reply?.status ?? '') || Date.now() > deadline) throw new Error('Queued mention s4: ' + JSON.stringify(reply))
        await new Promise(resolve => setTimeout(resolve, 20))
      }
      // A provider failure ends the reply as failed, and the next mention continues the same session.
      await api({ op: 'space_send', space: room, request: 's5', text: '@agent SPACE_FAIL try again' }, member)
      Assert.equal((await settled('s5', 'interrupted')).reason, 'failed')
      await api({ op: 'space_send', space: room, request: 's6', text: '@agent one more time' })
      Assert.equal((await settled('s6', 'completed')).answer, 'Space answer')
      await api({ op: 'space_send', space: room, request: 's6', text: '@agent one more time' })
      Assert.equal((await said('s6')).reply?.answer, 'Space answer')
      // Runs after the fixture's in-memory counters are read, since it restarts workerd.
      restartedSpace = async () => {
        // A release or other restart during a reply does not end it: the next read of the space resumes the reply
        // in the new instance, which sends the model call the restart cut off once more and finishes.
        await api({ op: 'space_send', space: room, request: 's7', text: '@agent SPACE_HOLD finish after a restart' })
        await holding()
        await stop()
        proc = spawn()
        base = await listen()
        Assert.equal((await said('s7')).reply?.status, 'running')
        await holding()
        await fetch(base + '/__fixture/in-flight', { method: 'POST' })
        Assert.equal((await settled('s7', 'completed')).answer, 'Space answer')
        console.log('PASS restarted space reply: resumed by the next read without a new message')
      }
      // Without a mention, a cheap first pass decides, also over a message naming a person. Readers see each one read.
      const fixture = async () => await (await fetch(base + '/__fixture/passes')).json() as { passes: string[]; spaceModels: string[] }
      const waitFor = async (request: string, done: (reply: Said['reply'], passes: string[]) => boolean) => {
        const deadline = Date.now() + 30000
        for (;;) {
          const reply = (await said(request)).reply, { passes } = await fixture()
          if (done(reply, passes)) return reply
          if (reply?.status === 'interrupted' || reply?.status === 'unavailable' || Date.now() > deadline) throw new Error(`First pass ${request}: ` + JSON.stringify(reply))
          await new Promise(resolve => setTimeout(resolve, 20))
        }
      }
      const before = (await fixture()).passes.length
      await api({ op: 'space_send', space: room, request: 'p1', text: 'Thanks @member, that helps' })
      await api({ op: 'space_send', space: room, request: 'p2', text: 'Lunch was great' }, member)
      Assert.deepEqual(await waitFor('p2', (reply, passes) => passes.length > before + 1 && reply?.status === 'considered'), { status: 'considered' })
      Assert.deepEqual(await waitFor('p1', reply => reply?.status === 'considered'), { status: 'considered' })
      await api({ op: 'space_send', space: room, request: 'p3', text: 'PROACTIVE_REPLY which risks remain?' }, member)
      Assert.deepEqual(await waitFor('p3', reply => reply?.status === 'completed'), { status: 'completed', answer: 'Space answer' })
      const used = (await fixture()).passes.slice(before)
      Assert.deepEqual(used, ['gpt-6.2-astra', 'gpt-6.2-astra', 'gpt-6.2-astra'])
      const notes = async () => (await api({ op: 'space_learning', space: room, command: { op: 'notes', after: null } })).entries
      const maintain = async (request: string, text: string, actor: string) => {
        await api({ op: 'space_send', space: room, request, text: 'PROACTIVE_REMEMBER ' + text }, actor)
        await waitFor(request, reply => {
          if (reply) Assert.ok(['pending', 'considering', 'considered'].includes(reply.status), JSON.stringify(reply))
          return reply?.status === 'considered'
        })
        Assert.deepEqual((await said(request)).reply, { status: 'considered' })
        Assert.deepEqual((await api({ op: 'space_learning', space: room, command: { op: 'read' } })).candidates, {})
      }
      await maintain('p5', 'we agreed: Launch moves to Monday.', member)
      const added = await notes()
      Assert.equal(added.length, 1)
      Assert.equal(added[0].summary, 'Launch moves to Monday.')
      Assert.equal(added[0].provenance.kind, 'inference')
      await api({ op: 'space_send', space: room, request: 'p5-busy', text: '@agent SPACE_HOLD sketch the timeline' })
      await holding()
      await api({ op: 'space_send', space: room, request: 'p5-change', text: 'PROACTIVE_REMEMBER Launch now Tuesday.' })
      await api({ op: 'space_send', space: room, request: 'p5-thanks', text: 'Thanks!' }, member)
      await fetch(base + '/__fixture/in-flight', { method: 'POST' })
      const deadline = Date.now() + 30000
      while ((await notes())[0]?.revision !== 2 && Date.now() < deadline) await new Promise(resolve => setTimeout(resolve, 20))
      Assert.equal((await notes())[0]?.revision, 2)
      await waitFor('p5-thanks', reply => reply?.status === 'considered')
      const revised = await notes()
      Assert.equal(revised.length, 1)
      Assert.equal(revised[0].id, added[0].id)
      Assert.equal(revised[0].summary, 'Launch now Tuesday.')
      Assert.equal(revised[0].revision, 2)
      await maintain('p5-forget', 'Launch cancelled.', member)
      Assert.deepEqual(await notes(), [])
      // A message that came in while a reply ran waits unread, and gets its pass once that reply ends.
      await api({ op: 'space_send', space: room, request: 'p6', text: '@agent SPACE_HOLD sketch the timeline' })
      await holding()
      await api({ op: 'space_send', space: room, request: 'p7', text: 'PROACTIVE_REPLY and who owns each step?' }, member)
      Assert.deepEqual((await said('p7')).reply, { status: 'pending' })
      await fetch(base + '/__fixture/in-flight', { method: 'POST' })
      Assert.equal((await settled('p6', 'completed')).answer, 'Space answer')
      Assert.deepEqual(await waitFor('p7', reply => reply?.status === 'completed'), { status: 'completed', answer: 'Space answer' })
      await api({ op: 'space_send', space: room, request: 'invalid-pass', text: 'MALFORMED_PASS' })
      Assert.deepEqual(await waitFor('invalid-pass', reply => reply?.status === 'incomplete'), { status: 'incomplete' })
      // Only the owner picks role models, and only models the plan serves.
      await api({ op: 'model_roles' }, member, 403)
      const roles = (await api({ op: 'model_roles' })).roles
      Assert.deepEqual(roles, { chat: 'gpt-6.2-astra', decision: 'gpt-6.2-astra', hand: 'gpt-6.2-astra' })
      await api({ op: 'model_roles', roles: { ...roles, chat: 'gpt-unknown' } }, owner, 400)
      Assert.deepEqual((await api({ op: 'snapshot' }, member)).models, { available: ['gpt-6.2-astra', 'gpt-6.3-astra', 'gpt-6.2-sol', 'gpt-6-luna'], roles, providers: ['codex'] })
      console.log('PASS hosted first pass: every message read, addressed ones and chatter quiet, one sent during a reply passed after it, marked reply answered on the decision model, quiet space memory lifecycle, owner-only role models')
      await api({ op: 'space_stop', space: room, request: 's6' }, member, 409)
      await api({ op: 'space_messages', space: room }, token('stranger@example.test'), 403)
      await api({ op: 'space_member', space: room, principal: 'member', role: 'viewer' })
      await api({ op: 'space_send', space: room, request: 's7', text: '@agent viewers cannot ask' }, member, 409)
      Assert.equal((await said('s6', member)).reply?.answer, 'Space answer')
      console.log('PASS hosted space agent: mention answered with space-only context, a mention while busy answered after stop, provider failure, recovery, replay and viewer refused')
    }
    const window = { limit: 1 }
    const receipts = { op: 'conversation_page', session, window }
    const exact = { op: 'conversation_receipt', session, request: 'first' }
    const observed = await api(exact)
    Assert.equal(observed.poll, false)
    Assert.equal(observed.latest, false)
    Assert.ok(observed.inputs.declared.includes('history_find'), JSON.stringify(observed.inputs))
    Assert.ok(observed.inputs.context.some((c: {kind: string; observed: boolean}) => c.kind === 'organization' && c.observed), JSON.stringify(observed.inputs))
    Assert.doesNotMatch(JSON.stringify(observed.inputs), /Inspect authorized context|base64|PRIVATE_/)

    Assert.equal(observed.request, 'first')
    await api(exact, member, 409)
    await api({ ...exact, request: 'missing' }, owner, 409)
    await api({ ...exact, principal: 'owner' }, owner, 400)
    const firstPage = await api(receipts)
    Assert.equal(firstPage.total, 2)
    Assert.equal(firstPage.turns.length, 1)
    Assert.equal(firstPage.turns[0].request, 'first')
    const lastPage = await api({ ...receipts, window: { ...window, cursor: firstPage.next } })
    Assert.equal(lastPage.turns[0].request, 'follow-up')
    Assert.equal(lastPage.next, null)
    await api(receipts, member, 409)
    await api({ ...receipts, principal: 'owner' }, owner, 400)
    await api({ op: 'conversation', session }, member, 409)
    const review = (command: object, identity = owner, status = 200) => api({ op: 'memory_review', session, command }, identity, status)
    const initial = await review({ op: 'read' })
    Assert.equal(initial.phase.status, 'paused')
    await review({ op: 'read' }, member, 409)
    await api({ op: 'memory_review', session, scope: { principal: 'owner' }, command: { op: 'read' } }, member, 400)
    const policy = { interval_ms: 60000, timeout_ms: 10000, attempts: 2, requests: 8, requests_per_attempt: 8, request_bytes: 500000,
      page_gates: 1000, page_bytes: 1000000, proposals: 2 }
    await review({ op: 'enable', revision: initial.revision, policy })
    const id = 'release'
    const task = (command: object) => api({ op: 'tasks', command: { id, ...command } })
    const delegated = await task({ command: 'delegate', role: 'executive',
      details: { title: 'Review release', rationale: 'Confirm scope', description: 'Ask which release. Draft only.' } })
    async function settled(status: string) {
      const deadline = Date.now() + 30000
      for (;;) {
        const page = await api({ op: 'snapshot' })
        const attempt = page.task_attempts[0]
        Assert.notEqual(attempt?.state.status, 'failed', JSON.stringify(attempt))
        if (!page.task_worker.active && page.tasks[0]?.state.status === status) {
          Assert.equal(attempt.state.status, 'finished')
          Assert.equal(attempt.session, delegated.binding.session)
          const receipt = await task({ command: 'event_receipt', revision: attempt.revision })
          Assert.equal(receipt.model_input, 'model_responded')
          Assert.equal(receipt.worker, 'finished')
          Assert.equal(JSON.stringify(receipt).includes('Release A'), false)
          return page.tasks[0]
        }
        if (Date.now() >= deadline) throw new Error('Hosted task timeout ' + JSON.stringify([attempt, page.tasks[0]?.state]))
        await new Promise(resolve => setTimeout(resolve, 100))
      }
    }
    const question = await settled('waiting_for_input')
    Assert.equal(question.state.question, 'Which release?')
    Assert.equal((await api({ op: 'snapshot' }, member)).task_attempts.length, 0)
    await task({ command: 'change', revision: question.revision, change: { command: 'answer', request: question.state.request, answer: 'Release A' } })
    const scheduled = await settled('waiting_for_followup')
    const lookup = { op: 'memory_search', audience: 'personal', query: 'selection' }
    Assert.equal((await api(lookup)).entries[0]?.summary, 'Release A')
    Assert.deepEqual((await api(lookup, member)).entries, [])
    const reviewed = await settled('reviewable')
    Assert.ok(Date.now() >= scheduled.state.run_at_ms)
    Assert.equal(reviewed.revision, 11)
    for (const revision of [6, 8, 10]) {
      const event = await task({ command: 'event_receipt', revision })
      Assert.equal(event.model_input, 'model_responded')
      Assert.equal(event.worker, revision === 10 ? 'finished' : 'superseded')
      Assert.equal(event.outbox_acknowledged, true)
      Assert.ok(!JSON.stringify(event).includes('Verify the second event.'))
    }
    Assert.equal(reviewed.state.summary, 'Release A. Draft only.')
    await api({ op: 'tasks', command: { command: 'change', id, revision: reviewed.revision, change: { command: 'accept' } } }, member, 409)
    Assert.equal((await task({ command: 'change', revision: reviewed.revision, change: { command: 'accept' } })).state.status, 'completed')
    console.log('PASS hosted task alarms: delegation, durable question, owner answer, three same-session alarm continuations, review and owner acceptance')
    await api({ op: 'memory_review', session: delegated.binding.session, command: { op: 'read' } }, owner, 409)
    const deadline = Date.now() + 30000
    let result = await review({ op: 'read' })
    while (!result.pending.length) {
      Assert.notEqual(result.phase.status, 'incomplete', JSON.stringify(result.phase))
      if (Date.now() >= deadline) throw new Error('Hosted memory review timeout')
      await new Promise(resolve => setTimeout(resolve, 100))
      result = await review({ op: 'read' })
    }
    Assert.equal(result.attempts, 1)
    Assert.equal(result.requests, 5)
    Assert.equal(result.pending[0].source_session, session)
    Assert.equal(result.pending[0].request, 'first')
    const ack = async (seed: boolean) => (await fetch(base + '/__fixture/ack', {
      method: 'POST', body: JSON.stringify({ session, seed }),
    })).json() as Promise<{ pending: boolean; next: number | null }>
    Assert.ok(result.alarm_ms > Date.now())
    let transport = await ack(true)
    while (transport.pending || transport.next !== result.alarm_ms) {
      if (Date.now() >= deadline) throw new Error('Review deadline lost during acknowledgment recovery')
      await new Promise(resolve => setTimeout(resolve, 50))
      transport = await ack(false)
    }
    Assert.deepEqual(await review({ op: 'read' }), result)
    console.log('PASS same-object recovery: a pre-index task acknowledgment drains and restores the original review alarm')
    await review({ op: 'approve', id: result.pending[0].id, revision: result.revision }, owner, 409)
    await review({ op: 'read' }, member, 409)
    const paused = await review({ op: 'pause', revision: result.revision })
    Assert.equal(paused.alarm_ms, null)
    Assert.equal((await ack(false)).next, null)
    Assert.equal(paused.pending.length, 1)
    Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Keep drafts private for review|without sending anything/)
    console.log('PASS private review alongside task alarms: opt-in, source isolation, pending-only proposal, premature approval rejected and pause')
    Assert.deepEqual(await (await fetch(base + '/__fixture/codex-metrics')).json(), { relayed: 3, taskRequests: 16, reviewRequests: 5, blockedFetches: 0 })
    await restartedSpace?.()
    const initialDraft = await api({ op: 'draft', id: 'copy-check', recipient: 'review@example.test', body: 'First copy', attention: null })
    const see = { op: 'copy_preview', id: initialDraft.id, revision: initialDraft.revision }
    const original = await api(see)
    Assert.equal(original.preview.schema, 'message.v1')
    Assert.equal(original.preview.message.account, 'local-drafts')
    Assert.equal(original.preview.message.destination.recipient, 'review@example.test')
    Assert.equal(original.preview.route.status, 'disconnected')
    Assert.equal(original.send_authorized, false)
    Assert.equal(original.task, initialDraft.task)
    Assert.equal(original.origin, initialDraft.origin)
    await api(see, member, 409)
    const edited = await api({ ...see, op: 'revise', body: 'Edited private copy', recipient: 'edited@example.test' })
    await api(see, owner, 409)
    await api({ ...see, op: 'endorse' }, owner, 409)
    const current = { ...see, revision: edited.revision }
    const changed = await api(current)
    Assert.notEqual(changed.preview.payload_digest, original.preview.payload_digest)
    Assert.equal(changed.preview.message.destination.recipient, 'edited@example.test')
    Assert.equal(changed.preview.message.body, 'Edited private copy')
    await api({ ...current, op: 'endorse' }, member, 409)
    Assert.deepEqual(await api({ ...current, op: 'endorse' }), { ok: true, delivery: 'blocked_no_provider', send_authorized: false })
    await stop()
    const config = Path.join(dir, 'config.capnp')
    await Fs.writeFile(config, (await Fs.readFile(config, 'utf8')).replace('bindings = [', 'bindings = [' + text('SPACE_WRITERS', JSON.stringify([writerGrant])) + ','))
    proc = spawn()
    base = await listen()
    await api(previewCommand, owner, 409)
    const { preview } = await api(previewCommand, member)
    Assert.equal(preview.message.account, writerGrant.account)
    const approve = spaceWriter({ op: 'approve', preview, expires_at_ms: writerGrant.expires_at_ms })
    await api(approve, owner, 409)
    const approval = await api(approve, member)
    Assert.equal(approval.approved_by, 'member')
    Assert.equal(approval.dispatched, false)
    Assert.equal((await api(spaceWriter({ op: 'list' }), member)).actions[0].state.review.actor, 'member')
    await api(approve, member, 409)
    console.log('PASS space writer: host grant after restart, removed author denied, contributor approval, no dispatch')
    Assert.equal((await api(download)).base64, binary.document.body)
    Assert.deepEqual(await api(current), changed)
    Assert.equal((await api(readOriginal, member)).contributor, 'owner')
    Assert.equal((await api(readShared, member)).contributor, 'member')
    const copyState = await api({ op: 'snapshot' })
    Assert.ok(copyState.reviewed_copies.includes(initialDraft.id))
    Assert.equal(copyState.records.endorsements[initialDraft.id].digest, changed.preview.payload_digest)
    Assert.equal(copyState.actions.find((item: { id: string }) => item.id === initialDraft.id).state.status, 'pending_review')
    Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Edited private copy|edited@example.test/)
    const newer = await api({ ...current, op: 'revise', body: 'Another revision', recipient: 'edited@example.test' })
    Assert.ok(!(await api({ op: 'snapshot' })).reviewed_copies.includes(initialDraft.id))
    const latest = { ...see, revision: newer.revision }
    const dismissed = await api({ ...latest, op: 'dismiss_action', reason: 'No longer needed' })
    await api({ ...latest, revision: dismissed.revision }, owner, 409)
    const watch = await task({ command: 'create', id: 'watch', role: 'executive',
      details: { title: 'Review signal', rationale: 'Check release evidence', description: 'Inspect the event. Draft only.' } })
    const wait = await task({ command: 'change', id: 'watch', revision: watch.revision, change: { command: 'wait_for_event', source: 'tracker', event: 'release-1' } })
    const notice = { command: 'notify', id: 'watch', revision: wait.revision, source: 'tracker', event: 'release-1' }
    await api({ op: 'tasks', command: notice }, member, 409)
    await api({ op: 'tasks', command: { ...notice, event: 'wrong' } }, owner, 409)
    const delivered = await task(notice)
    Assert.equal(delivered.worker, 'persisted')
    Assert.equal(delivered.model_input, 'unconfirmed')
    Assert.equal(delivered.duplicate, false)
    Assert.equal(delivered.outbox_acknowledged, false)
    const until = Date.now() + 30000
    for (;;) {
      const check = await task(notice)
      Assert.equal(check.duplicate, true)
      Assert.equal(check.request, delivered.request)
      if (check.worker === 'finished') {
        Assert.equal(check.outbox_acknowledged, true)
        Assert.equal(check.model_input, 'model_responded')
        const receipt = { command: 'event_receipt', id: 'watch', revision: delivered.revision }
        await api({ op: 'tasks', command: receipt }, member, 409)
        await api({ op: 'tasks', command: { ...receipt, model_input: 'model_responded' } }, owner, 409)
        const observed = await task(receipt)
        Assert.equal(observed.request, delivered.request)
        Assert.equal(observed.model_input, 'model_responded')
        break
      }
      if (Date.now() > until || !['persisted', 'reserved'].includes(check.worker)) throw new Error(JSON.stringify(check))
      await new Promise(resolve => setTimeout(resolve, 250))
    }
    const outcome = await task({ command: 'read', id: 'watch' })
    Assert.equal(outcome.state.status, 'reviewable')
    Assert.equal(outcome.state.summary, 'Signal received. Evidence still needs verification.')
    const quota = (await api({ op: 'snapshot' })).task_worker.quota
    Assert.equal(quota.turns, 6)
    Assert.equal(quota.requests, 19)
    Assert.equal((await api({ op: 'snapshot' }, member)).task_worker?.quota, undefined)
    console.log('PASS host quota across private sessions and process restart')
    console.log('PASS host event: authenticated one-shot watch, peer and mismatched ID denied, one alarm turn, no automatic acceptance')
    console.log('PASS private copy review: edited destination and body, stale and peer rejection, restart, invalidation, dismissal and no send')
    const fresh = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: fresh.session, role: 'executive', digest: fresh.digest })
    const unopened = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: unopened.session, role: 'executive', digest: unopened.digest })
    await api({ op: 'conversation_send', session: fresh.session, request: 'recall', prompt: 'Find the prior decision' })
    await completed(0, fresh.session)
    await pauseReview(files.session, member)
    await api({ op: 'conversation_send', session: files.session, request: 'denied', prompt: 'Check a different member ' + session }, member)
    await completed(0, files.session, member)
    const followup = { ...files, session: '01a29970-b4fd-7569-bbcb-215300000100' }
    await api({ ...followup, digest: (await api(followup, member)).digest }, member)
    await pauseReview(followup.session, member)
    await api({ op: 'conversation_send', session: followup.session, request: 'proposal', prompt: 'Propose a schedule check from my brief' }, member)
    await completed(0, followup.session, member)
    const inbox = await api({ op: 'snapshot' }, member)
    Assert.equal(inbox.tasks.length, 1)
    Assert.equal(inbox.tasks[0].state.status, 'recorded')
    Assert.match(inbox.tasks[0].details.rationale, /private-brief at revision 2/)
    Assert.equal(inbox.task_attempts.length, 0)
    Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' })), /Check timeline/)
    {
      const morning = (command: object, status = 200) => api({ op: 'morning', command }, member, status)
      const today = { command: 'today', date: '2026-12-23' }
      const plan = await morning(today)
      const id = plan.suggestions[0].id
      Assert.equal(id, 'recorded:' + inbox.tasks[0].binding.context.task + ':1')
      const mute = { command: 'suppress', id, revision: plan.revision, decision: { status: 'dismissed', reason: 'Already tracked' } }
      const muted = await morning(mute)
      await morning(mute, 409)
      Assert.deepEqual((await morning(today)).suggestions, [])
      Assert.equal((await morning(today)).suppressed[id].reason, 'Already tracked')
      Assert.doesNotMatch(JSON.stringify(await api({ op: 'morning', command: today })), /Already tracked|Check timeline/)
      await morning({ command: 'restore', revision: muted.revision, id })
      Assert.equal((await morning(today)).suggestions[0].id, id)
      Assert.equal((await api({ op: 'snapshot' }, member)).tasks[0].state.status, 'recorded')
    }
    console.log('PASS hosted member-only unstarted follow-up, private planning dismissal, stale denial and restore')
    Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Inspect authorized context/)
    Assert.deepEqual(await review({ op: 'read' }), paused)
    const recent = (command: object) => api({op:'memory_review',session:fresh.session,command})
    const unreviewed = await recent({op:'read'})
    await recent({op:'enable',revision:unreviewed.revision,policy})
    const limit = Date.now() + 30000
    let eligible = await recent({op:'read'})
    while (eligible.cursor===0) {
      if (Date.now()>limit || eligible.phase.status==='incomplete') throw new Error('Source review stalled: '+JSON.stringify(eligible.phase))
      await new Promise(resolve=>setTimeout(resolve,20))
      eligible = await recent({op:'read'})
    }
    const linked = await recent({op:'link',coordinator:session,revision:eligible.revision})
    await review({op:'enable',revision:paused.revision,policy})
    let coordinator = await review({op:'read'})
    while (coordinator.phase.waiting!=='no_new_human_messages') {
      if (Date.now()>limit) throw new Error('Coordinator did not resume')
      await new Promise(resolve=>setTimeout(resolve,20))
      coordinator = await review({op:'read'})
    }
    const join = {op:'consolidate',revision:coordinator.revision,sources:[fresh.session]}
    await review(join,member,409)
    const compared = await review(join)
    Assert.equal(compared.group.last.status,'compared')
    Assert.deepEqual(compared.comparison.coverage.map((p:any)=>p.session),[session,fresh.session])
    Assert.deepEqual(compared.comparison.groups,[])
    Assert.doesNotMatch(JSON.stringify(compared.comparison),/Find the prior decision|without sending anything/)
    await review({op:'pause',revision:compared.revision})
    await recent({op:'pause',revision:linked.revision})
    console.log('PASS authenticated private joint review: linked source, exact coverage, member denial, no transcript export')
    for (const name of await Fs.readdir(Path.join(dir, 'storage/host-org-check'))) {
      const storage = await Fs.readFile(Path.join(dir, 'storage/host-org-check', name))
      Assert.equal(storage.includes('Inspect authorized context'), false)
    }
    {
      const id = 'cancel-in-flight'
      await task({ id, command: 'delegate', role: 'executive', details: {
        title: 'Review before withdrawal', rationale: 'Check cancellation', description: 'Inspect the task and return a reviewable draft.',
      } })
      const deadline = Date.now() + 30000
      const endpoint = base + '/__fixture/in-flight'
      while (!(await (await fetch(endpoint)).json() as { waiting: boolean }).waiting) {
        if (Date.now() >= deadline) throw new Error('Task did not reach second provider dispatch')
        await new Promise(resolve => setTimeout(resolve, 50))
      }
      const active = await task({ id, command: 'read' })
      await task({ id, command: 'change', revision: active.revision, change: { command: 'cancel', reason: 'Withdrawn during dispatch' } })
      await fetch(endpoint, { method: 'POST' })
      for (;;) {
        const snapshot = await api({ op: 'snapshot' })
        if (!snapshot.task_worker.active) {
          Assert.equal(snapshot.task_attempts.find((attempt: { task: string }) => attempt.task === id).state.status, 'failed')
          Assert.equal(snapshot.task_worker.quota.requests, 21)
          Assert.equal(snapshot.task_worker.quota.turns, 7)
          break
        }
        if (Date.now() >= deadline) throw new Error('Withdrawal did not settle')
        await new Promise(resolve => setTimeout(resolve, 50))
      }
      Assert.equal((await task({ id, command: 'read' })).state.status, 'cancelled')
      const receipt = await task({ id, command: 'event_receipt', revision: active.revision })
      Assert.equal(receipt.worker, 'failed')
      Assert.equal(receipt.model_input, 'model_responded')
      console.log('PASS signed cancellation after physical dispatch and tool read rejects late task outcome')
    }
    await api({ op: 'github_catalog' }, member, 409)
    await api({ op: 'github_catalog', account: 'other' }, owner, 409)
    const catalog = await api({ op: 'github_catalog' })
    Assert.doesNotMatch(JSON.stringify(catalog), /PRIVATE_/)
    Assert.equal(catalog.accounts[0].id, 'release')
    await api({ op: 'catalog_replace', expected: null, catalog })
    const health = await api(diagnostic)
    const learned = { op: 'memory_search', audience: 'personal', query: 'coordination' }
    const untilSampled = Date.now() + 30000
    while (!(await api(learned)).entries.length && Date.now() < untilSampled) await new Promise(resolve => setTimeout(resolve, 50))
    const inferred = (await api(learned)).entries
    Assert.equal(inferred.length, 1)
    Assert.equal(inferred[0].provenance.kind, 'inference')
    Assert.deepEqual((await api(learned, member)).entries, [])
    console.log('PASS connection saves a scoped observation before opening Memories')
    Assert.equal(health.catalog.pin.revision, 1)
    Assert.equal(health.catalog.accounts[0].configuration, catalog.accounts[0].configuration)
    Assert.equal(health.catalog.accounts[0].status, 'available')
    Assert.ok(health.catalog.available.length > 0)
    Assert.doesNotMatch(JSON.stringify(health), /self_identity|reason|instructions|PRIVATE_/)
    Assert.equal((await api(diagnostic, member)).catalog.status, 'unconfigured')
    const recovery = { op: 'account_recovery', pin: health.catalog.pin, account: 'release', configuration: catalog.accounts[0].configuration }
    await api(recovery, member, 409)
    await api({ ...recovery, configuration: 'wrong' }, owner, 409)
    const plan = await api(recovery)
    Assert.equal(plan.next, 'verify_installation')
    Assert.equal(plan.live_verified, false)
    Assert.deepEqual(await api(diagnostic), health)
    const source = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: source.session, role: 'executive', digest: source.digest })
    const bound = await api({ ...recovery, session: source.session })
    Assert.deepEqual(bound.session, { id: source.session, catalog_drift: false })
    await api({ ...recovery, session: files.session }, owner, 409)
    await api({ op: 'conversation_send', session: source.session, request: 'source', prompt: 'Reconcile the launch brief with current evidence. STAGING_REVIEW_DONE The staging checklist was already reviewed. No duplicate task please.' })
    await completed(0, source.session)
    Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Friday|SOURCE_ONLY_SENTINEL/)
    for (const name of await Fs.readdir(Path.join(dir, 'storage/host-org-check'))) {
      const storage = await Fs.readFile(Path.join(dir, 'storage/host-org-check', name))
      for (const marker of ['SOURCE_ONLY_SENTINEL','STALE_BODY_WITHHOLD','DENIED_BODY_WITHHOLD','PRIVATE_ISSUES']) Assert.equal(storage.includes(marker), false)
    }
    const attention = (control: unknown, status = 200) => api({ op: 'attention', control }, owner, status)
    const readAttention = { op: 'read' }
    await api({ op: 'attention', control: readAttention }, member, 403)
    await attention({ op: 'poll' }, 409)
    const pausedAttention = await attention(readAttention)
    Assert.equal(pausedAttention.status, 'paused')
    const enable = { op: 'enable', revision: pausedAttention.revision, pin: health.catalog.pin,
      policy: { attempts: 2, interval_ms: 1000, timeout_ms: 30000, pages: 2, page_items: 3, request_bytes: 500000 } }
    await attention({ ...enable, pin: { ...health.catalog.pin, revision: 2 } }, 409)
    const beforeAttention = await api({ op: 'snapshot' })
    Assert.equal((await attention(enable)).status, 'scheduled')
    const attentionDeadline = Date.now() + 35000
    let receipt = await attention(readAttention)
    while (['scheduled', 'running'].includes(receipt.status) && Date.now() < attentionDeadline) {
      await new Promise(resolve => setTimeout(resolve, 100))
      receipt = await attention(readAttention)
    }
    Assert.equal(receipt.status, 'exhausted', JSON.stringify(receipt))
    Assert.equal(receipt.requests, 1)
    Assert.equal(receipt.attempts, 2)
    Assert.equal(receipt.coverage.pages, 2)
    Assert.equal(receipt.coverage.records, 2)
    Assert.equal(receipt.last.outcome, 'quiet')
    Assert.equal(receipt.handoff.outcome, 'proposed')
    Assert.equal(receipt.handoff.occurrence.stage, 'request_reserved')
    Assert.equal(receipt.last.occurrence.stage, 'reading')
    Assert.equal(receipt.execution.task.status, 'recorded')
    Assert.equal(receipt.execution.task.attempt, null)
    Assert.deepEqual(receipt.execution.actions, [])
    const afterAttention = await api({ op: 'snapshot' })
    const suggested = afterAttention.tasks.find((task: { binding: { context: { task: string } } }) => task.binding.context.task === receipt.handoff.task)
    Assert.equal(suggested.state.status, 'recorded')
    Assert.match(suggested.details.rationale, /issues\/9/)
    Assert.equal(afterAttention.tasks.length, beforeAttention.tasks.length + 1)
    Assert.deepEqual(afterAttention.task_attempts, beforeAttention.task_attempts)
    Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Verify issue schedule/)
    console.log('PASS hosted attention: private metadata checkpoint, one fresh Codex turn, unstarted task, unchanged pass quiet')
    const proposed = receipt.handoff.task
    const activate = { command: 'change', id: proposed, revision: suggested.revision, change: { command: 'start' } }
    await api({ op: 'tasks', command: activate }, member, 409)
    Assert.equal((await task(activate)).state.cause.started_by, 'owner')
    const executionDeadline = Date.now() + 30000
    for (;;) {
      const snapshot = await api({ op: 'snapshot' })
      const latest = snapshot.task_attempts.find((attempt: { task: string }) => attempt.task === proposed)
      if (latest && latest.state.status !== 'reserved') {
        Assert.equal(latest.state.status, 'finished', JSON.stringify(latest))
        Assert.equal(snapshot.task_worker.quota.turns, 8)
        Assert.equal(snapshot.task_worker.quota.requests, 25)
        break
      }
      if (Date.now() > executionDeadline) throw new Error('Attention task never settled')
      await new Promise(resolve => setTimeout(resolve, 100))
    }
    const reviewable = await task({ command: 'read', id: proposed })
    Assert.equal(reviewable.state.status, 'reviewable')
    Assert.match(reviewable.state.summary, /Timing still unverified/)
    const attentionResult = await attention(readAttention)
    Assert.equal(attentionResult.execution.task.status, 'reviewable')
    Assert.equal(attentionResult.execution.task.attempt.status, 'finished')
    Assert.deepEqual(attentionResult.execution.actions, [])
    Assert.deepEqual(attentionResult.coverage, receipt.coverage)
    console.log('PASS approved attention task: fresh issue metadata, quota and reviewable result without acceptance')
    const withHistory = (revision: number, recent_sessions: string[], page_items = 6) => ({ ...enable, revision,
      policy: { ...enable.policy, attempts: 1, page_items, recent_sessions } })
    for (const ids of [[files.session], [delegated.binding.session], [session], [source.session, source.session]])
      await attention(withHistory(attentionResult.revision, ids), 409)
    const waitAttention = async () => {
      const end = Date.now() + 30000
      for (;;) {
        const result = await attention(readAttention)
        if (!['running', 'scheduled'].includes(result.status)) return result
        if (Date.now() > end) throw new Error('Attention digest timeout')
        await new Promise(resolve => setTimeout(resolve, 50))
      }
    }
    await attention(withHistory(attentionResult.revision, [source.session]))
    const quietDigest = await waitAttention()
    Assert.equal(quietDigest.status, 'exhausted', JSON.stringify(quietDigest))
    Assert.equal(quietDigest.last.outcome, 'quiet')
    Assert.equal(quietDigest.requests, attentionResult.requests + 1)
    Assert.equal(quietDigest.last.recent_sessions.length, 1)
    Assert.equal(quietDigest.last.recent_sessions[0].target.session, source.session)
    Assert.equal(quietDigest.last.recent_sessions[0].included, true)
    Assert.doesNotMatch(JSON.stringify(quietDigest), /STAGING_REVIEW_DONE|SOURCE_ONLY_SENTINEL/)
    await attention(withHistory(quietDigest.revision, [source.session], 7))
    const changedDeadline = Date.now() + 30000
    while (!(await (await fetch(base + '/__fixture/in-flight')).json() as { waiting: boolean }).waiting) {
      if (Date.now() > changedDeadline) throw new Error('No digest dispatch ' + JSON.stringify(await attention(readAttention)))
      await new Promise(resolve => setTimeout(resolve, 50))
    }
    await api({ op: 'conversation_send', session: source.session, request: 'changed', after: 'source', prompt: 'STAGING_CHANGED_AGAIN' })
    await completed(1, source.session)
    await fetch(base + '/__fixture/in-flight', { method: 'POST' })
    const changedDigest = await waitAttention()
    Assert.equal(changedDigest.status, 'incomplete')
    Assert.equal(changedDigest.requests, quietDigest.requests + 1)
    Assert.equal((await api({ op: 'snapshot' })).tasks.length, afterAttention.tasks.length)
    for (const name of await Fs.readdir(Path.join(dir, 'storage/host-org-check'))) {
      const storage = await Fs.readFile(Path.join(dir, 'storage/host-org-check', name))
      Assert.equal(storage.includes('STAGING_REVIEW_DONE'), false)
    }
    console.log('PASS attention digest: scoped opt-in, visible chat only, quiet with no task, changed source withholds late proposal')
    const drift = await fetch(base + '/__fixture/issue-drift', { method: 'POST', body: source.session })
    Assert.deepEqual(await drift.json(), { withheld: true, reads: 1 })
    console.log('PASS GitHub Issues: scoped catalog, invalid arguments, unavailable tool, stale detail, refresh, 403 without retry, private readback and drift refusal')
    const updated = (await api(diagnostic)).catalog.pin
    await attention({ ...withHistory(changedDigest.revision, [source.session]), pin: updated }, 409)
    await attention({ ...enable, revision: changedDigest.revision }, 409)
    await attention({ ...enable, revision: changedDigest.revision, pin: updated,
      policy: { ...enable.policy, timeout_ms: 5000, page_items: 4 } })
    const recoveryDeadline = Date.now() + 30000
    while (!(await (await fetch(base + '/__fixture/in-flight')).json() as { waiting: boolean }).waiting) {
      if (Date.now() >= recoveryDeadline) throw new Error('Attention did not reach dispatch')
      await new Promise(resolve => setTimeout(resolve, 50))
    }
    const interrupted = await attention(readAttention)
    Assert.equal(interrupted.current.stage, 'request_reserved')
    await stop()
    proc = spawn()
    base = await listen()
    const savedInput = await task({ command: 'event_receipt', id: 'watch', revision: delivered.revision })
    Assert.equal(savedInput.request, delivered.request)
    Assert.equal(savedInput.model_input, 'model_responded')
    let recovered = await attention(readAttention)
    while (recovered.status === 'running' && Date.now() < recoveryDeadline) {
      await new Promise(resolve => setTimeout(resolve, 100))
      recovered = await attention(readAttention)
    }
    Assert.equal(recovered.status, 'incomplete')
    Assert.equal(recovered.last.reason, 'expired_without_confirmation')
    Assert.deepEqual(recovered.last.occurrence, interrupted.current)
    Assert.deepEqual(recovered.coverage, interrupted.coverage)
    Assert.deepEqual(recovered.handoff, receipt.handoff)
    Assert.equal(recovered.requests, interrupted.requests)
    Assert.equal(recovered.attempts, interrupted.attempts)
    Assert.equal((await api({ op: 'snapshot' })).tasks.length, afterAttention.tasks.length)
    Assert.equal((await attention({ op: 'pause', revision: recovered.revision })).status, 'paused')
    console.log('PASS attention SIGKILL after dispatch: durable checkpoint, expired occurrence, no replay or new task')
    const learn = (control: unknown, status = 200) => api({ op: 'connection_learning', control }, owner, status)
    const pin = (await api(diagnostic)).catalog.pin
    const start = { op: 'start', revision: 0, pin, account: 'release', configuration: 'v1',
      policy: { items: 2, request_bytes: 500000, timeout_ms: 30000 } }
    await learn({ op: 'page' }, 409)
    Assert.equal((await learn({ op: 'read' })).status, 'idle')
    await learn({ ...start, account: 'other' }, 409)
    await api({ op: 'connection_learning', control: start }, member, 409)
    const quiet = await learn({ ...start, policy: { ...start.policy, items: 1 } })
    Assert.equal(quiet.status, 'quiet', JSON.stringify(quiet))
    Assert.equal(quiet.sampled, 1)
    Assert.equal(quiet.total, 5)
    const pending = await learn({ ...start, revision: quiet.revision })
    Assert.equal(pending.status, 'review', JSON.stringify(pending))
    Assert.doesNotMatch(JSON.stringify(pending), /EARLY_CONTROL_|BODY_LEAK|PRIVATE_/)
    Assert.equal(pending.review.sample.total, 5)
    Assert.deepEqual(pending.review.proposal.sources, ['I_one', 'I_two'])
    Assert.equal((await api({ op: 'connection_learning', control: { op: 'read' } }, member)).status, 'idle')
    await stop()
    proc = spawn()
    base = await listen()
    Assert.deepEqual(await learn({ op: 'read' }), pending)
    const draft = pending.review.proposal
    const copy = { ...draft.observation, title: 'Edited release brief', kind: 'observation', audience: 'personal', target: null,
      evidence: 'untrusted', uncertainty: draft.uncertainty }
    await learn({ op: 'approve_memory', revision: pending.revision }, 409)
    await learn({ op: 'approve_guide', revision: pending.revision }, 409)
    await learn({ op: 'edit_memory', revision: pending.revision, copy: { ...copy, audience: 'organization' } }, 409)
    const noteEdit = await learn({ op: 'edit_memory', revision: pending.revision, copy })
    Assert.match(noteEdit.review.memory.copy.evidence, /issues\/10/)
    Assert.doesNotMatch(noteEdit.review.memory.copy.evidence, /untrusted/)
    const edit = await learn({ op: 'edit_guide', revision: noteEdit.revision, select: true,
      copy: { ...draft.guide, instructions: 'REVIEWED_GUIDE ' + draft.guide.instructions } })
    Assert.deepEqual((await api(diagnostic)).catalog.pin, pin)
    await learn({ op: 'approve_memory', revision: noteEdit.revision }, 409)
    const installed = await learn({ op: 'approve_guide', revision: edit.revision })
    Assert.equal(installed.review.memory.status, 'editing')
    Assert.equal(installed.review.guide.selected, true)
    Assert.equal(installed.review.guide.pin.revision, pin.revision + 1)
    Assert.deepEqual((await api(diagnostic)).catalog.pin, installed.review.guide.pin)
    const saved = await learn({ op: 'approve_memory', revision: installed.revision })
    Assert.equal(saved.review.memory.status, 'saved')
    Assert.equal(saved.review.memory.receipt.revision, 1)
    await learn({ op: 'approve_memory', revision: saved.revision }, 409)
    const idle = await learn({ op: 'discard', revision: saved.revision })
    Assert.equal(idle.status, 'idle')
    const next = await learn({ ...start, revision: idle.revision, pin: installed.review.guide.pin })
    Assert.deepEqual(next.review.previous, installed.review.guide.procedure)
    for (const enabled of [false, true]) {
      const workflows = (await api({ op: 'workflows' })).workflows
      const toggle = workflows.find((item: { id: string }) => item.id === 'source-learning').control
      await api({ op: 'workflow_set', id: 'source-learning', enabled, revision: toggle.revision })
      Assert.deepEqual(await learn({ op: 'read' }), { revision: next.revision, status: 'blocked' })
      await learn({ op: 'edit_memory', revision: next.revision, copy }, 409)
    }
    Assert.equal((await learn({ op: 'discard', revision: next.revision })).status, 'idle')
    Assert.equal((await api({ op: 'snapshot' })).tasks.length, afterAttention.tasks.length)
    const guided = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session: guided.session, role: 'executive', digest: guided.digest })
    await api({ op: 'conversation_send', session: guided.session, request: 'guide', prompt: 'Exercise the reviewed release guide' })
    await completed(0, guided.session)
    for (const name of await Fs.readdir(Path.join(dir, 'storage/host-org-check'))) {
      const storage = await Fs.readFile(Path.join(dir, 'storage/host-org-check', name))
      Assert.doesNotMatch(storage.toString(), /EARLY_CONTROL_|BODY_LEAK/)
    }
    console.log('PASS connection learning: scoped sample, quiet, restart, independent approvals, reviewed guide in fresh native session')
    if (!decision) {
      const prompt = 'REMEMBER_PRIVATE Remember this: Launch reviews happen on Thursdays.'
      const asked = await api({ op: 'session_new', role: 'executive' })
      await api({ op: 'session_create', session: asked.session, role: 'executive', digest: asked.digest })
      await api({ op: 'conversation_send', session: asked.session, request: 'remember-private', prompt })
      await completed(0, asked.session)
      const { records } = await api({ op: 'snapshot' })
      Assert.ok(!Object.values(records.candidates).some(c => (c as { source: string }).source === 'turn-remember-private'))
      Assert.equal((await api({ op: 'memory_search', audience: 'personal', query: 'Thursdays' })).entries.length, 1)
      Assert.equal((await api({ op: 'memory_search', audience: 'personal', query: 'Thursdays' }, member)).entries.length, 0)
      const room = (await api({ op: 'space_create', name: 'Memory room', goal: 'Keep decisions' })).id as string
      await api({ op: 'space_member', space: room, principal: 'member', role: 'contributor' })
      await api({ op: 'space_send', space: room, request: 'remember-space', text: '@agent SPACE_REMEMBER remember that Demo day moves to Friday.' }, member)
      const deadline = Date.now() + 30000
      for (;;) {
        const reply = ((await api({ op: 'space_messages', space: room })).messages as { request: string; reply?: { status: string; answer?: string } }[]).find(m => m.request === 'remember-space')?.reply
        if (reply?.status === 'completed') { Assert.equal(reply.answer, 'Space answer'); break }
        if (reply?.status !== 'running' || Date.now() > deadline) throw new Error('Space remember reply: ' + JSON.stringify(reply))
        await new Promise(resolve => setTimeout(resolve, 20))
      }
      const queue = await api({ op: 'space_learning', space: room, command: { op: 'read' } })
      Assert.deepEqual(queue.candidates, {})
      for (const identity of [owner, member])
        Assert.deepEqual((await api({ op: 'space_learning', space: room, command: { op: 'notes', after: null } }, identity)).entries.map((e: { summary: string }) => e.summary), ['Demo day moves to Friday.'])
      Assert.equal((await api({ op: 'memory_search', audience: 'organization', query: 'Demo day moves' })).entries.length, 0)
      console.log('PASS hosted remember: private and space notes saved from admitted messages in the original audience')
    }
    if (!decision) {
      await api({ op: 'attention_catalog' }, member, 403)
      await api({ op: 'attention_catalog', reader: 'https://other.invalid' }, owner, 400)
      const feeds = await api({ op: 'attention_catalog' })
      Assert.deepEqual(feeds.accounts.map((a: { id: string }) => a.id), ['one', 'two'])
      Assert.deepEqual(feeds.capabilities, [])
      await api({ op: 'catalog_replace', expected: installed.review.guide.pin.revision, catalog: feeds })
      const permissions = () => learn({ op: 'permissions' })
      Assert.deepEqual((await permissions()).accounts.map((row: { account: string }) => row.account), ['one', 'two'])
      const sampleOne = { op: 'sample', account: 'one', configuration: 'r1', command: { op: 'retain' } }
      await learn({ ...sampleOne, configuration: 'r0' }, 409)
      Assert.equal((await learn(sampleOne)).status, 'quiet')
      Assert.deepEqual((await permissions()).accounts.map((row: { account: string }) => row.account), ['two'])
      const grant = { ...enable, revision: (await attention(readAttention)).revision, pin: (await api(diagnostic)).catalog.pin,
        policy: { ...enable.policy, attempts: 1, feeds: { accounts: [{ account: 'one', drafts: true }, { account: 'two' }] } } }
      const links = [{ primary: { account: 'one', thread: 'alpha', id: 'msg3' }, other: { account: 'two', id: 'msg3' } }]
      const before = await attention(readAttention)
      const actionsBefore = (await api({ op: 'snapshot' })).actions.length
      await attention({ ...grant, policy: { ...grant.policy, feeds: { ...grant.policy.feeds, links } } })
      const closed = await waitAttention()
      Assert.equal(closed.last.outcome, 'quiet')
      Assert.equal(closed.requests, before.requests)
      Assert.ok(Object.values(closed.coverage.combined.withheld).includes('handled_elsewhere'))
      await attention({ ...grant, revision: closed.revision, policy: { ...grant.policy, page_items: 4 } })
      const changed = await waitAttention()
      Assert.equal(changed.last.reason, 'source_changed_during_review', JSON.stringify(changed))
      Assert.equal((await api({ op: 'snapshot' })).actions.length, actionsBefore)
      await attention({ ...grant, revision: changed.revision })
      const proposed = await waitAttention()
      Assert.equal(proposed.last.outcome, 'drafted', JSON.stringify(proposed))
      Assert.equal(proposed.last.send_authorized, false)
      Assert.doesNotMatch(JSON.stringify(proposed), /PRIVATE_|FEED_REQUEST|CLOSED_OTHER_REQUEST/)
      const id = proposed.last.action
      const action = (await api({ op: 'snapshot' })).actions.find((a: { id: string }) => a.id === id)
      const { envelope, ...destination } = action.message.destination
      Assert.deepEqual({ ...action.message, destination }, { account: 'one', destination: { kind: 'addressed_reply', conversation: 'alpha', parent_message: 'msg3' }, body: 'Which date works?' })
      Assert.deepEqual(envelope.source.to, ['records'])
      Assert.equal(envelope.source.omitted, 'dated_reply')
      Assert.deepEqual(envelope.cc, [])
      Assert.doesNotMatch(JSON.stringify(action), /PRIVATE_QUOTED_HISTORY/)
      Assert.equal(action.state.status, 'pending_review')
      Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Which date works/)
      await api({ op: 'revise_reply', id, revision: 1, body: 'My reply', recipient: 'elsewhere' }, owner, 409)
      const edited = await api({ op: 'revise_reply', id, revision: 1, body: 'My reply' })
      Assert.deepEqual(edited.message.destination, action.message.destination)
      Assert.equal((await api({ op: 'copy_preview', id, revision: 2 })).send_authorized, false)
      const pin = { account: inspection.info.account, id: binary.id, revision: 1, filename: inspection.filename, body_digest: inspection.info.body_digest }
      const envelopeEdit = { op: 'revise_envelope', id, revision: 2, cc: ['alias', 'extra', 'RECORDS', 'me-one', 'peer'], reply_all: true, attachments: [pin] }
      await api(envelopeEdit, member, 409)
      await api({ ...envelopeEdit, attachments: [{ ...pin, revision: 2 }] }, owner, 409)
      await api({ ...envelopeEdit, to: ['other'] }, owner, 409)
      const configured = await api(envelopeEdit)
      Assert.equal(configured.state.status, 'pending_review')
      await api(envelopeEdit, owner, 409)
      await api({ op: 'copy_preview', id, revision: 2 }, owner, 409)
      const current = await api({ op: 'copy_preview', id, revision: 3 })
      Assert.equal(current.send_authorized, false)
      Assert.equal(current.preview.schema, 'reply.v2')
      Assert.deepEqual(current.preview.message.destination.envelope.cc, ['extra', 'reviewer', 'private_audience'])
      Assert.deepEqual(current.preview.message.destination.envelope.attachments, [pin])
      Assert.equal(current.preview.message.body, 'My reply')
      Assert.doesNotMatch(JSON.stringify(current), /AP\+AQQ|PRIVATE_QUOTED_HISTORY/)
      await api({ op: 'dismiss_action', id, revision: 3, reason: 'Handled' })
      await attention({ ...grant, revision: proposed.revision })
      const dismissed = await waitAttention()
      Assert.equal(dismissed.last.outcome, 'quiet')
      Assert.equal(dismissed.requests, proposed.requests)
      await attention({ ...grant, revision: dismissed.revision, policy: { ...grant.policy, page_items: 5 } })
      const recorded = await waitAttention()
      Assert.equal(recorded.last.outcome, 'proposed', JSON.stringify(recorded))
      Assert.equal(recorded.execution.task.status, 'recorded')
      Assert.equal(recorded.execution.task.attempt, null)
      Assert.match(JSON.stringify((await api({ op: 'snapshot' })).tasks), /inbox:msg5/)
      await attention({ ...grant, revision: recorded.revision, policy: { ...grant.policy, page_items: 6 } })
      const unavailable = await waitAttention()
      Assert.equal(unavailable.status, 'incomplete')
      Assert.deepEqual(unavailable.coverage, recorded.coverage)
      Assert.equal(unavailable.requests, recorded.requests)
      const pair = { ...grant.policy, page_items: 7, feeds: {
        accounts: [{ account: 'one', drafts: true }, { account: 'two', drafts: true }], draft_limit: 2,
      } }
      await attention({ ...grant, revision: unavailable.revision, policy: { ...grant.policy, attempts: 3, interval_ms: 100, page_items: 6,
        feeds: { ...grant.policy.feeds, retry_unavailable: true } } })
      const retried = await waitAttention()
      Assert.equal(retried.status, 'incomplete')
      Assert.equal(retried.last.reason, 'reader_unavailable')
      Assert.equal(retried.requests, unavailable.requests)
      Assert.equal(retried.attempts, unavailable.attempts + 2)
      Assert.equal(retried.last_completed_ms, recorded.last_completed_ms)
      Assert.deepEqual(retried.coverage, recorded.coverage)
      await attention({ ...grant, revision: retried.revision, policy: pair })
      const joint = await waitAttention()
      Assert.equal(joint.last.outcome, 'drafted', JSON.stringify(joint))
      Assert.equal(joint.last.send_authorized, false)
      Assert.equal(joint.last.actions.length, 2)
      Assert.equal(joint.last.actions[0], joint.last.action)
      Assert.doesNotMatch(JSON.stringify(joint), /priority|PAIR_REVIEW/)
      const batch = (await api({ op: 'snapshot' })).actions
      const routes = joint.last.actions.map((key: string) => {
        const row = batch.find((a: { id: string }) => a.id === key)
        Assert.equal(row.state.status, 'pending_review')
        Assert.deepEqual(row.message.destination, { kind: 'reply', conversation: 'beta', parent_message: 'pair' })
        return row.message.account
      })
      Assert.deepEqual(routes.sort(), ['one', 'two'])
      Assert.equal(batch.find((a: { id: string }) => a.id === joint.last.action).message.body, 'Earlier priority')
      Assert.doesNotMatch(JSON.stringify(await api({ op: 'snapshot' }, member)), /Earlier priority|Next priority/)
      await api({ op: 'dismiss_action', id: joint.last.action, revision: 1, reason: 'Resolved' })
      await attention({ ...grant, revision: joint.revision, policy: pair })
      const again = await waitAttention()
      Assert.equal(again.requests, joint.requests)
      Assert.equal(again.execution.actions[0].status, 'dismissed')
      Assert.equal(again.execution.actions[1].status, 'pending_review')
      const shared = await api({ op: 'organization_work' }, member)
      Assert.equal(shared.attention[0].outcome, 'quiet')
      Assert.equal(shared.attention[1].drafts, 2)
      Assert.equal(shared.attention[1].outcome, 'drafted')
      const title = shared.entries.find((e: { title: string }) => e.title === 'Prepare a date comparison')
      Assert.equal(title.status, 'recorded')
      Assert.deepEqual(Object.keys(title).sort(), ['member', 'revision', 'status', 'task', 'title'])
      Assert.doesNotMatch(JSON.stringify(shared), /Earlier priority|Next priority|PAIR_REVIEW|inbox:msg|FEED_REQUEST|Check both windows|PRIVATE_/)
      await api({ op: 'tasks', command: { command: 'read', id: title.task } }, member, 409)
      const choice = await api({ op: 'session_new', role: 'executive' })
      await api({ op: 'session_create', session: choice.session, role: 'executive', digest: choice.digest })
      await api({ op: 'conversation_send', session: choice.session, request: 'decision',
        prompt: 'REVIEW_MY_CHOICE I need to decide whether to attend our quarterly planning workshop. Hold off on sending anything until I confirm.' })
      await completed(0, choice.session)
      const watch = { ...pair, page_items: 8, recent_sessions: [choice.session], review_sessions: true }
      await attention({ ...grant, revision: again.revision, policy: watch })
      const noticed = await waitAttention()
      Assert.equal(noticed.last.outcome, 'needs_attention', JSON.stringify(noticed))
      const key = 'session:' + choice.session
      Assert.equal(noticed.inbox[key].reason, 'decision')
      Assert.doesNotMatch(JSON.stringify(noticed), /REVIEW_MY_CHOICE|quarterly planning/)
      const visible = await api({ op: 'organization_work' }, member)
      Assert.equal(visible.attention[0].outcome, 'needs_attention')
      Assert.equal(JSON.stringify(visible).includes(choice.session), false)
      Assert.equal((await api({ op: 'snapshot' })).actions.length, batch.length)
      await attention({ ...grant, revision: noticed.revision, policy: watch })
      const unchanged = await waitAttention()
      Assert.equal(unchanged.last.outcome, 'quiet')
      Assert.equal(unchanged.requests, noticed.requests)
      Assert.deepEqual(unchanged.inbox, noticed.inbox)
      const mute = { op: 'mute', revision: unchanged.revision, id: key }
      await api({ op: 'attention', control: mute }, member, 403)
      const muted = await attention(mute)
      Assert.deepEqual(muted.inbox, {})
      Assert.deepEqual(muted.muted, [key])
      const restored = await attention({ op: 'restore', revision: muted.revision, id: key })
      Assert.deepEqual(restored.muted, [])
      Assert.equal(restored.status, 'exhausted')
      console.log('PASS hosted private decision with empty feeds, unchanged check without inference, owner mute and restore')
      await attention({ ...grant, revision: restored.revision, policy: { ...pair, page_items: 9 } })
      const grounded = await waitAttention()
      Assert.equal(grounded.last.outcome, 'drafted', JSON.stringify(grounded))
      Assert.equal(grounded.last.send_authorized, false)
      Assert.deepEqual(grounded.last.review[0].basis, { kind: 'record',
        record: { source_id: 'record', account: 'two', at_ms: 2100, reference: 'schedule:workshop', revision: 'r1' } })
      Assert.doesNotMatch(JSON.stringify(grounded), /CONFIRM_SOURCE|CHECKED_START|starts at eleven/)
      const receipt = await api({ op: 'organization_work' }, member)
      Assert.doesNotMatch(JSON.stringify(receipt), /CONFIRM_SOURCE|CHECKED_START|schedule:workshop|starts at eleven/)
      await attention({ ...grant, revision: grounded.revision, policy: { ...pair, page_items: 10 } })
      const withdrawn = await waitAttention()
      Assert.equal(withdrawn.requests, grounded.requests)
      Assert.equal(withdrawn.execution.actions[0].id, grounded.last.action)
      Assert.equal(withdrawn.execution.actions[0].status, 'expired')
      console.log('PASS checked record on selected account, private citation, changed evidence expires untouched draft')
      console.log('PASS hosted attention across two accounts, independent approvals, human edit, dismissal and quiet repeat')
      const sampling = { op: 'start', revision: (await learn({ op: 'read' })).revision, pin: grant.pin, account: 'one', configuration: 'r1',
        policy: { ...start.policy, items: 11, provider: 'feed', retain_private_session: true } }
      await learn({ ...sampling, policy: { ...sampling.policy, retain_private_session: false } }, 409)
      await learn({ ...sampling, configuration: 'r0' }, 409)
      const sample = await learn(sampling)
      Assert.equal(sample.status, 'review', JSON.stringify(sample))
      Assert.equal(sample.review.sample.total, 17)
      Assert.deepEqual(sample.review.proposal.sources, ['1', '2'])
      Assert.doesNotMatch(JSON.stringify(sample), /SAMPLE_REVIEW|PRIVATE_|CONFIRM_SOURCE/)
      Assert.equal((await api({ op: 'connection_learning', control: { op: 'read' } }, member)).status, 'idle')
      await learn({ op: 'approve_memory', revision: sample.revision }, 409)
      await learn({ op: 'approve_guide', revision: sample.revision }, 409)
      const checked = await learn({ op: 'edit_memory', revision: sample.revision,
        copy: { ...copy, ...sample.review.proposal.observation, uncertainty: sample.review.proposal.uncertainty } })
      Assert.match(checked.review.memory.copy.evidence, /mail:north/)
      Assert.match(checked.review.memory.copy.evidence, /mail:south/)
      Assert.doesNotMatch(checked.review.memory.copy.evidence, /untrusted/)
      const approved = await learn({ op: 'approve_memory', revision: checked.revision })
      Assert.equal(approved.review.memory.status, 'saved')
      Assert.equal((await learn({ op: 'discard', revision: approved.revision })).status, 'idle')
      Assert.doesNotMatch(JSON.stringify(await api({ op: 'organization_work' }, member)), /Confirming cutoffs|mail:north|SAMPLE_REVIEW/)
      console.log('PASS selected account sample, consent, private citations, explicit personal approval, no procedure')
      const topics = await learn({ ...sampling, revision: (await learn({ op: 'read' })).revision, policy: { ...sampling.policy, items: 14 } })
      Assert.equal(topics.status, 'review', JSON.stringify(topics))
      Assert.equal(topics.review.observations.length, 2)
      Assert.doesNotMatch(JSON.stringify(topics), /SAMPLE_TOPICS/)
      const { sources, ...recap } = topics.review.proposal.observations[1]
      Assert.deepEqual(sources, ['3', '4'])
      const edit = { op: 'edit_observation', revision: topics.revision, index: 1,
        copy: { ...copy, ...recap, document: 'Offer a concise recap after a meeting.' } }
      await learn({ ...edit, copy: { ...edit.copy, audience: 'organization' } }, 409)
      const revised = await learn(edit)
      const selected = revised.review.observations[1].memory.copy
      Assert.match(selected.evidence, /item:2/)
      Assert.match(selected.evidence, /item:3/)
      Assert.doesNotMatch(selected.evidence, /item:[01]|untrusted/)
      const save = { op: 'approve_observation', revision: revised.revision, index: 1 }
      await learn({ ...save, index: 0 }, 409)
      await learn({ ...save, revision: topics.revision }, 409)
      await learn({ op: 'approve_memory', revision: revised.revision }, 409)
      const savedTopic = await learn(save)
      Assert.equal(savedTopic.review.observations[1].memory.status, 'saved')
      Assert.deepEqual(savedTopic.review.observations[0], topics.review.observations[0])
      Assert.deepEqual(await learn({ op: 'read' }), savedTopic)
      await learn({ ...save, revision: savedTopic.revision }, 409)
      Assert.equal((await learn({ op: 'discard', revision: savedTopic.revision })).status, 'idle')
      Assert.doesNotMatch(JSON.stringify(await api({ op: 'organization_work' }, member)), /SAMPLE_TOPICS|Written follow-up|Requesting agendas/)
      console.log('PASS independent observations, selected citations, stale and cross-index approvals denied')
      const brief = { ...grant, revision: withdrawn.revision, policy: { ...grant.policy, page_items: 12,
        feeds: { accounts: [{ account: 'one' }], briefing: true } } }
      await attention(brief)
      const digest = await waitAttention()
      Assert.equal(digest.last.outcome, 'briefed', JSON.stringify(digest))
      Assert.equal(digest.last.briefing.markdown, '## Heads-up\n- An evening slot has been added.')
      const [finding] = digest.last.briefing.lines[0].sources
      Assert.equal(digest.findings[finding].reference, 'reference:material')
      Assert.deepEqual(digest.inbox, {})
      Assert.doesNotMatch(JSON.stringify(digest), /MATERIAL_CHANGE/)
      const workView = await api({ op: 'organization_work' }, member)
      Assert.equal(workView.attention[0].outcome, 'briefed')
      Assert.doesNotMatch(JSON.stringify(workView), /MATERIAL_CHANGE|reference:material|evening slot/)
      const clear = { op: 'dismiss_finding', id: finding, revision: digest.revision }
      await api({ op: 'attention', control: clear }, member, 403)
      const several = { op: 'dismiss_findings', ids: [finding], revision: digest.revision }
      await api({ op: 'attention', control: several }, member, 403)
      await attention({ ...several, ids: [finding, 'not-a-finding'] }, 409)
      const removed = await attention(several)
      await attention(clear, 409)
      Assert.deepEqual(removed.findings, {})
      await attention({ ...brief, revision: removed.revision })
      const repeat = await waitAttention()
      Assert.equal(repeat.requests, digest.requests)
      Assert.deepEqual(repeat.findings, {})
      console.log('PASS private sourced briefing, distinct finding, organization sees only status, owner dismissal and suppression')
      const clock = (command: object) => api({ op: 'member_clock', command })
      const revision = (await clock({ op: 'confirm', zone: 'UTC', revision: (await clock({ op: 'read' })).revision })).revision
      const next = new Date()
      next.setUTCDate(next.getUTCDate() + 2)
      next.setUTCHours(7, 0, 0, 0)
      const schedule = { revision, zone: 'UTC', cron: `0 7 * * ${next.getUTCDay()}`, gap: 'skip', fold: 'earlier' }
      const locally = { ...brief, revision: repeat.revision, policy: { ...brief.policy, schedule, attempts: 2 } }
      await attention(locally, 409)
      const scheduled = await attention({ ...locally, policy: { ...locally.policy, interval_ms: undefined } })
      const until = Date.now() + 30000
      let afterSlot = await attention(readAttention)
      while (afterSlot.alarm_ms !== next.getTime() && Date.now() < until) {
        await new Promise(resolve => setTimeout(resolve, 50))
        afterSlot = await attention(readAttention)
      }
      Assert.equal(afterSlot.status, 'scheduled', JSON.stringify(afterSlot))
      Assert.equal(afterSlot.alarm_ms, next.getTime())
      Assert.equal(afterSlot.last.outcome, 'quiet')
      Assert.equal(afterSlot.requests, repeat.requests)
      Assert.equal(afterSlot.attempts, repeat.attempts + 1)
      Assert.deepEqual(afterSlot.last.occurrence.timing, { earliest_due_ms: scheduled.alarm_ms, scheduled_ms: null })
      const stopped = await attention({ op: 'pause', revision: afterSlot.revision })
      Assert.equal(stopped.alarm_ms, null)
      console.log('PASS immediate hosted briefing, unchanged sources quiet, next confirmed local slot and pause')
      const sweep = { ...grant, revision: stopped.revision, policy: { ...grant.policy, page_items: 13,
        feeds: { accounts: [{ account: 'one' }], mode: { kind: 'tasks', limit: 2, labels: ['ops'] } } } }
      await attention({ ...sweep, policy: { ...sweep.policy,
        feeds: { ...sweep.policy.feeds, accounts: [{ account: 'one', drafts: true }] } } }, 409)
      const priorWork = await api({ op: 'snapshot' })
      await attention(sweep)
      const forecast = await waitAttention()
      Assert.equal(forecast.last.outcome, 'proposed', JSON.stringify(forecast))
      const taskId = forecast.last.task
      Assert.deepEqual(forecast.last.tasks, [taskId])
      Assert.equal(forecast.execution.task.id, taskId)
      Assert.equal(forecast.execution.task.status, 'recorded')
      Assert.equal(forecast.execution.task.attempt, null)
      Assert.deepEqual(forecast.execution.actions, [])
      const [origin] = forecast.last.briefing.lines[0].sources
      const suggestion = forecast.suggestions[origin]
      Assert.equal(suggestion.id, taskId)
      Assert.equal(suggestion.revision, 1)
      Assert.deepEqual(suggestion.labels, ['ops'])
      Assert.deepEqual(suggestion.checks, [])
      const projected = await api({ op: 'organization_work' }, member)
      Assert.equal(projected.attention[0].outcome, 'proposed')
      Assert.equal(projected.attention[0].drafts, 0)
      Assert.equal(projected.entries.find((e: { task: string }) => e.task === taskId).title, 'Review the shipping forecast')
      Assert.doesNotMatch(JSON.stringify(projected), /FORECAST_REVIEW|record:forecast|Review forecast[.]|Check the planning window|prior period/)
      const adopt = { op: 'adopt', id: taskId, revision: forecast.revision, task_revision: suggestion.revision }
      await api({ op: 'attention', control: adopt }, member, 403)
      await attention({ ...adopt, task_revision: 2 }, 409)
      await attention({ ...adopt, revision: repeat.revision }, 409)
      const adopted = await attention(adopt)
      const remaining = { ...forecast.suggestions }
      delete remaining[origin]
      Assert.deepEqual(adopted.suggestions, remaining)
      await attention(adopt, 409)
      const afterAdoption = await attention(readAttention)
      Assert.equal(afterAdoption.execution.task.status, 'recorded')
      Assert.equal(afterAdoption.execution.task.attempt, null)
      Assert.equal(afterAdoption.execution.task.revision, 1)
      const present = await api({ op: 'snapshot' })
      Assert.deepEqual(present.task_attempts, priorWork.task_attempts)
      Assert.deepEqual(present.actions, priorWork.actions)
      console.log('PASS hosted task sweep, scoped suggestion, private briefing and owner adoption without execution')


    }
    Assert.equal((await api({ op: 'settings_sign_out' })).account.signed_in, false)
    console.log('PASS authenticated Worker recall after SIGKILL: paged discovery, SQL and role-aware gates, peer denied, no shared transcript or review mutation')
    console.log('PASS hosted Codex: actual Worker, sealed PlanVault device flow, Rust/WASM conversation, SDK relay client and sign-out with synthetic upstream responses')
  } else {
    for (const state of ['authenticated', 'signed_out', 'pending', 'expired', 'account_on_hold', 'exchange_uncertain', 'validating']) {
      await configure({ claude: { state } })
      const result = await api({ op: 'settings' })
      const uncertain = ['exchange_uncertain', 'validating'].includes(state)
      Assert.equal(result.account.state, state)
      Assert.equal(result.account.signed_in, uncertain ? null : state === 'authenticated')
      Assert.equal(result.chat_waiting, state !== 'authenticated')
      Assert.equal(result.chat_error === null, !uncertain)
    }
    for (const status of [null, false, [], { claude: { state: 'unknown' } }, { claude: { state: null } }, { claude: { state: false } }, { claude: null }, {}]) {
      await configure(status)
      const result = await api({ op: 'settings' })
      Assert.equal(result.account.state, 'unavailable')
      Assert.equal(result.account.signed_in, null)
      Assert.equal(result.chat_waiting, true)
      Assert.equal(typeof result.chat_error, 'string')
    }
    await configure({ claude: { state: 'authenticated' } }, true)
    Assert.equal((await api({ op: 'settings' })).account.signed_in, null)
    await configure({ claude: { state: 'authenticated' } })
    const signedOutAgain = await api({ op: 'settings_sign_out' })
    Assert.equal(signedOutAgain.account.signed_in, false)
    const metrics = await (await fetch(base + '/__fixture/metrics')).json() as { keyReads: number; blockedFetches: number; planOperations: number }
    Assert.equal(metrics.keyReads, 1)
    Assert.equal(metrics.blockedFetches, 0)
    Assert.equal(metrics.planOperations, 1)
    console.log('PASS actual hosted Worker HTTP: Access signatures, JSON member/settings, unavailable vs signed-out, owner-only controls, CSRF, chat client only after sign-in, unsupported backend refusal; only simulated model calls and no outbound service calls')
  }
}
try {
  await verify()
} finally {
  await stop()
  await Fs.writeFile(Path.join(dir, 'workerd.log'), Buffer.concat(logs))
}
