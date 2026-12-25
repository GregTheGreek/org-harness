import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import * as Crypto from 'node:crypto'
import { once } from 'node:events'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Esbuild from 'esbuild'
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
await Esbuild.build({
  absWorkingDir: process.cwd(), bundle: true, entryPoints: ['checks/host-worker.ts'],
  external: ['cloudflare:workers', './organization.wasm', './agent.wasm'], format: 'esm',
  outfile: Path.join(dir, 'worker.js'), platform: 'neutral',
})
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
await Fs.copyFile(process.env.NANOCODE_AGENT_WASM ?? Path.join(root, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
const text = (name: string, value: string) => `(name = ${JSON.stringify(name)}, text = ${JSON.stringify(value)})`
const codex = process.argv.includes('--codex')
const vault = codex ? 'PlanVault' : 'MockPlans'
const bindings = [
  text('PLAN_SECRET', 'synthetic-fixture-not-a-credential'), text('ACCESS_ISSUER', issuer), text('ACCESS_AUDIENCE', audience),
  text('OWNER_EMAIL', 'owner@example.test'), text('ORGANIZATION', 'org'), text('OWNER_PROJECT', 'executive'), text('READ_ACCOUNT', 'business'),
  text('CONTEXT_REVISION', 'host-check-v1'), text('OPERATING_POLICY', 'Memory never grants permission. Drafts require review.'),
  text('MODEL_PROVIDER', codex ? 'codex' : 'claude'), text('MODEL', codex ? 'gpt-6.2-astra' : 'claude-haiku-5-5'), text('FIXTURE_JWKS', JSON.stringify(jwks)),
  ...(codex ? [text('RELAY_URL', 'https://relay.invalid'), text('RELAY_SECRET', 'synthetic-relay-secret-for-testing')] : []),
  text('MEMBERS', JSON.stringify({ 'member@example.test': { principal: 'member', project: 'engineering' } })),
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
  durableObjectNamespaces = [(className = "OrganizationObject", uniqueKey = "host-org-check", enableSql = true), (className = "SessionObject", uniqueKey = "host-session-check", enableSql = true), (className = "DirectoryObject", uniqueKey = "host-directory-check", enableSql = true), (className = "${vault}", uniqueKey = "host-plans-check", enableSql = true)],
  durableObjectStorage = (localDisk = "storage")
);
`)
const proc = ChildProcess.spawn(workerd, ['serve', 'config.capnp', '--experimental', '--control-fd=3'], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe', 'pipe'] })
const logs: Buffer[] = []
proc.stdout!.on('data', chunk => logs.push(chunk))
proc.stderr!.on('data', chunk => { logs.push(chunk); process.stderr.write(chunk) })
try {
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
    proc.once('error', reject)
    proc.once('exit', code => reject(new Error(`workerd exited ${code}: ${Buffer.concat(logs)}`)))
  })
  async function api(command: unknown, identity = owner, status = 200, headers: Record<string, string> = {}, path = '/api') {
    const response = await fetch(base + path, { method: 'POST', headers: { 'content-type': 'application/json', origin: base, 'cf-access-jwt-assertion': identity, ...headers }, body: JSON.stringify(command) })
    const body = await response.text()
    Assert.equal(response.status, status, body)
    Assert.equal(response.headers.get('cache-control'), 'no-store')
    Assert.equal(response.headers.get('x-content-type-options'), 'nosniff')
    return response.headers.get('content-type')?.includes('application/json') ? JSON.parse(body) : body
  }
  const configure = async (status: unknown, unavailable = false) => {
    const response = await fetch(base + '/__fixture/plans', { method: 'POST', body: JSON.stringify({ status, unavailable }) })
    Assert.equal(response.status, 200)
  }
  const signedOut = await api({ op: 'settings' })
  Assert.equal(signedOut.account.state, 'signed_out')
  Assert.equal(signedOut.account.signed_in, false)
  Assert.equal(signedOut.chat_waiting, true)
  Assert.equal(signedOut.chat_error, null)
  const snapshot = await api({ op: 'snapshot' })
  Assert.deepEqual(snapshot.foreground, { enabled: true, backend: codex ? 'codex' : 'claude', model: codex ? 'gpt-6.2-astra' : 'claude-haiku-5-5' })
  Assert.equal(snapshot.member.principal, 'owner')
  Assert.equal(snapshot.member.owner, true)
  const memberSnapshot = await api({ op: 'snapshot' }, member)
  Assert.deepEqual(memberSnapshot.foreground, snapshot.foreground)
  Assert.equal(memberSnapshot.member.principal, 'member')
  Assert.equal(memberSnapshot.member.owner, false)
  // Spaces: two signed-in people chat through the shared Rust desk handler. Posting runs no model.
  type Message = { seq: number; sender: string; text: string }
  Assert.deepEqual(memberSnapshot.spaces, [])
  const space = (await api({ op: 'space_create', name: 'Hosted launch', goal: 'Agree launch copy' }, member)).id as string
  await api({ op: 'space_messages', space }, owner, 409)
  await api({ op: 'space_send', space, request: 'outsider', text: 'Let me in' }, owner, 409)
  await api({ op: 'space_member', space, principal: 'owner', role: 'contributor' }, member)
  const hello = { op: 'space_send', space, request: 'h1', text: 'Draft is in, @owner' }
  const first = await api(hello, member) as Message
  Assert.deepEqual(await api(hello, member), first)
  const reply = await api({ op: 'space_send', space, request: 'h2', text: 'Reviewing now' }) as Message
  const history = (await api({ op: 'space_messages', space }, member)).messages as Message[]
  Assert.deepEqual(history.map(m => [m.sender, m.text]), [['member', hello.text], ['owner', 'Reviewing now']])
  Assert.deepEqual((await api({ op: 'space_messages', space, after: first.seq })).messages, [reply])
  // The host Worker runs no agent in spaces yet, so a mention posts and says so.
  const asked = await api({ op: 'space_send', space, request: 'h3', text: '@agent summarize' }, member)
  Assert.equal(asked.mention, true)
  const mention = ((await api({ op: 'space_messages', space, after: reply.seq })).messages as (Message & { reply?: unknown })[])[0]
  Assert.deepEqual(mention?.reply, { status: 'unavailable' })
  await api({ op: 'space_stop', space, request: 'h3' }, member, 409)
  Assert.deepEqual((await api({ op: 'snapshot' })).spaces.map((s: { id: string }) => s.id), [space])
  await api({ op: 'space_messages', space }, token('stranger@example.test'), 403)
  const team = await api({ op: 'team' })
  await api({ op: 'team_set', revision: team.revision, principal: 'member', membership: { status: 'revoked' } })
  await api({ op: 'space_messages', space }, member, 401)
  await api({ op: 'team_set', revision: (await api({ op: 'team' })).revision, principal: 'member', membership: team.members.member })
  await api({ op: 'space_member', space, principal: 'owner', role: null }, member)
  await api({ op: 'space_messages', space }, owner, 409)
  Assert.deepEqual((await api({ op: 'snapshot' })).spaces, [])
  Assert.equal(((await api({ op: 'space_messages', space }, member)).messages as Message[]).length, 3)
  console.log('PASS hosted spaces: two Access identities, attributed shared history, nonmember, removal and revocation refused, no model call')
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
  for (const path of ['/', '/index.html', '/app.js', '/style.css', '/next', '/next/app.js', '/next/delegation.js', '/next/morning.js', '/next/style.css', '/review/', '/review/review.js', '/workspace/', '/desk/session/', '/model', '/model/', '/model/sign-in', '/model/sign-out']) {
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
    const login = await api({ op: 'settings_sign_in' })
    Assert.equal(login.backend, 'codex')
    Assert.equal(login.account.state, 'pending')
    Assert.equal(login.sign_in.verification_url, 'https://auth.openai.com/codex/device')
    Assert.equal(login.sign_in.user_code, 'fixture-code')
    Assert.doesNotMatch(JSON.stringify(login), /PRIVATE_/)
    await new Promise(resolve => setTimeout(resolve, login.sign_in.poll_after_ms))
    const ready = await api({ op: 'settings' })
    Assert.equal(ready.account.signed_in, true)
    Assert.doesNotMatch(JSON.stringify(ready), /PRIVATE_|fixture-code/)
    const note = { op: 'memory_write', audience: 'organization', id: 'shared-rule', request: 'shared-rule-v1', at_ms: 100,
      title: 'Shared rule', summary: 'Review before acting', document: 'CHECKED_ORGANIZATION_NOTE', kind: 'reference' }
    await api(note, owner, 409)
    await api({ ...note, review: { evidence: 'Reviewed synthetic rule', uncertainty: 'Check current source' } })
    const { session, digest } = await api({ op: 'session_new', role: 'executive' })
    await api({ op: 'session_create', session, role: 'executive', digest })
    const turn = { op: 'conversation_send', session, request: 'first', prompt: 'Inspect authorized context without sending anything' }
    async function completed(index: number) {
      const deadline = Date.now() + 30000
      for (;;) {
        const page = await api({ op: 'conversation', session })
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
    await api({ ...turn, request: 'follow-up', after: 'first', prompt: 'Continue with the reviewed note' })
    await completed(1)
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
    const reviewed = await settled('reviewable')
    Assert.ok(Date.now() >= scheduled.state.run_at_ms)
    Assert.equal(reviewed.state.summary, 'Release A. Draft only.')
    await api({ op: 'tasks', command: { command: 'change', id, revision: reviewed.revision, change: { command: 'accept' } } }, member, 409)
    Assert.equal((await task({ command: 'change', revision: reviewed.revision, change: { command: 'accept' } })).state.status, 'completed')
    console.log('PASS hosted task alarms: delegation, durable question, owner answer, same-session alarm continuation, review and owner acceptance')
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
    Assert.equal((await api({ op: 'settings_sign_out' })).account.signed_in, false)
    Assert.deepEqual(await (await fetch(base + '/__fixture/codex-metrics')).json(), { relayed: 3, taskRequests: 9, reviewRequests: 5, blockedFetches: 0 })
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
    console.log('PASS actual hosted Worker HTTP: Access signatures, JSON member/settings, unavailable vs signed-out, owner-only controls, CSRF, no UI routes, unsupported backend refusal; no model or outbound service calls')
  }
} finally {
  if (proc.exitCode === null && proc.signalCode === null) {
    const exit = once(proc, 'exit')
    proc.kill('SIGKILL')
    await exit
  }
  await Fs.writeFile(Path.join(dir, 'workerd.log'), Buffer.concat(logs))
}
