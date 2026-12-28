import * as Assert from 'node:assert/strict'
import * as Turn from 'nanocode-ts/cloudflare/session'
import * as Settings from '../host/Settings.ts'
import * as Transport from '../host/PlanTransport.ts'
import type { Plans } from 'nanocode-ts/plans'
import type * as Chat from '../src/Chat.ts'

const claude = (input: unknown) => Settings.control(account, { input, provider: 'claude' })
let state: Plans.Status['claude'] = { state: 'signed_out' }
let unavailable = false, statusCalls = 0, starts = 0, completes = 0, signsOut = 0, injections = 0, rejected = 0
let onInject = () => {}
const account: Plans.Account = {
  async status() { statusCalls++; if (unavailable) throw new Error('PRIVATE_VAULT_DETAIL'); return { claude: state, antigravity: { state: 'signed_out' }, codex: { state: 'signed_out' } } },
  async signedIn() { throw new Error('unused') },
  async signIn() { starts++; if (unavailable) throw new Error('PRIVATE_VAULT_DETAIL'); state = { state: 'pending', expires_at: 10 }; return { provider: 'claude', authorization_url: 'https://provider.example/explicit-sign-in', expires_at: 10 } },
  async complete(options) { Assert.equal(options.code, 'fixture-code'); completes++; state = { state: 'authenticated', account_id: 'PRIVATE_ACCOUNT', organization_id: 'PRIVATE_ORG', expires_at: 20 }; return state },
  async signOut() { signsOut++; state = { state: 'signed_out' } },
  async inject() { injections++; onInject(); return { headers: { authorization: 'Bearer PRIVATE_TOKEN' }, generation: String(injections) } },
  async rejected() { rejected++ },
}
for (const [next, expected] of [
  [{ state: 'signed_out' }, false], [{ state: 'authenticated', account_id: 'PRIVATE_ACCOUNT', organization_id: 'PRIVATE_ORG', expires_at: 20 }, true],
  [{ state: 'pending', expires_at: 10 }, false], [{ state: 'expired' }, false], [{ state: 'account_on_hold' }, false],
  [{ state: 'exchange_uncertain' }, null], [{ state: 'validating' }, null],
] as const) {
  state = next
  const value = await claude({ op: 'settings' })
  Assert.equal(value.account.state, next.state)
  Assert.equal(value.account.signed_in, expected)
  Assert.doesNotMatch(JSON.stringify(value), /PRIVATE_/)
}
Assert.equal(starts + completes + signsOut + injections, 0, 'reading status changes no credentials and performs no inference')
unavailable = true
const missing = await claude({ op: 'settings' })
Assert.equal(missing.account.state, 'unavailable'); Assert.equal(missing.account.signed_in, null); Assert.ok(missing.chat_error)
const failed = await claude({ op: 'settings_sign_in' })
Assert.equal(failed.sign_in.state, 'failed'); Assert.doesNotMatch(JSON.stringify(failed), /PRIVATE_/)
unavailable = false
const started = await claude({ op: 'settings_sign_in' })
Assert.deepEqual(started.sign_in, { state: 'pending', authorization_url: 'https://provider.example/explicit-sign-in', expires_at: 10 })
Assert.equal((await claude({ op: 'settings_complete', code: ' fixture-code ' })).account.signed_in, true)
Assert.equal((await claude({ op: 'settings_sign_out' })).account.signed_in, false)
for (const invalid of [null, [], { op: 'settings', principal: 'owner' }, { op: 'settings', provider: 'codex' }, { op: 'settings_unknown' }]) await Assert.rejects(claude(invalid))
Assert.equal(completes, 1); Assert.equal(signsOut, 1); Assert.ok(statusCalls > 0)

const body = new TextEncoder().encode('{"fixture":true}')
const request: Parameters<Chat.create.Options['dispatch']>[0] = { provider: 'claude', endpoint: 'https://api.anthropic.com/v1/messages?beta=true', method: 'POST', headers: [['authorization', 'Bearer UNTRUSTED'], ['cookie', 'AMBIENT']], body, length: body.byteLength, origin: null, subagent: null }
const timing: Parameters<Chat.create.Options['dispatch']>[2] = { runtime_id: 'fixture', dispatch_id: 1, started_ms: 0, body_read_wait_ms: 0, body_reads: 0, bytes: 0, max_chunk_gap_ms: 0 }
let sends = 0, checks = 0, allowed = true, status = 200
const transport = Transport.create({ account: () => account, routes: [{ provider: 'claude' }], key: async () => Assert.fail('Claude never reads the OpenAI key'), fetch: async (input, init) => {
  sends++
  Assert.equal(String(input), request.endpoint); Assert.equal(init?.redirect, 'manual')
  const headers = new Headers(init?.headers)
  Assert.equal(headers.get('authorization'), 'Bearer PRIVATE_TOKEN'); Assert.equal(headers.get('cookie'), null)
  return new Response('fixture', { status })
} })
const check = async () => { checks++; if (!allowed) throw new Error('revoked before physical dispatch') }
const abort = new AbortController()
Assert.equal((await transport(request, abort.signal, timing, check)).status, 200)
Assert.equal(sends, 1); Assert.equal(checks, 1)
onInject = () => { allowed = false }
await Assert.rejects(transport(request, abort.signal, timing, check), /revoked/)
Assert.equal(sends, 1, 'revocation while vault injection is awaited prevents physical egress')
onInject = () => {}; allowed = true; status = 401
await Assert.rejects(transport(request, abort.signal, timing, check), /Automatic plan retry refused/)
Assert.equal(sends, 2, 'SDK credential refresh must not make an unreserved second physical request')
Assert.equal(rejected, 1)
await Assert.rejects(transport({ ...request, provider: 'codex' }, abort.signal, timing, check), /configured backend/)
const injectedBefore = injections
await Assert.rejects(transport({ ...request, endpoint: 'https://elsewhere.invalid' }, abort.signal, timing, check), /does not serve/)
Assert.equal(injections, injectedBefore); Assert.equal(sends, 2)
abort.abort()
await Assert.rejects(transport(request, abort.signal, timing, check))
Assert.equal(sends, 2, 'cancellation prevents egress')
const env = { MODEL_PROVIDER: 'codex', MODEL: 'gpt-6.2-astra', PLAN_SECRET: 'synthetic-vault-secret-for-testing', RELAY_SECRET: 'synthetic-relay-secret-for-testing', RELAY_URL: 'https://relay.invalid' }
for (const RELAY_URL of ['', 'http://relay.invalid', 'https://user@relay.invalid', 'https://relay.invalid/path', 'https://relay.invalid?q=1', 'https://relay.invalid#x'])
  Assert.throws(() => Transport.route({ ...env, RELAY_URL }), /HTTPS relay/)
for (const RELAY_SECRET of ['', 'short', env.PLAN_SECRET, env.RELAY_SECRET + '\n'])
  Assert.throws(() => Transport.route({ ...env, RELAY_SECRET }), /RELAY_SECRET/)
Assert.throws(() => Transport.route({ ...env, MODEL_PROVIDER: 'pi' }), /supports/)
Assert.throws(() => Transport.route({ ...env, MODEL: ' ' }), /model name/)
Assert.throws(() => Transport.route({ ...env, MODEL_PROVIDER: 'claude' }), /configured plan/)
Assert.throws(() => Transport.route({ ...env, MODEL: 'claude-haiku-5-5' }), /configured plan/)
Assert.throws(() => Transport.route({ ...env, PLAN_SECRET: '' }), /PLAN_SECRET/)
const route = Transport.route(env)
Assert.equal(route.provider, 'codex')
const codex = { ...request, provider: 'codex' as const, endpoint: 'https://chatgpt.com/backend-api/codex/responses' }
let relayed = 0
const current = new AbortController()
const dispatch = Transport.create({
  account: () => account, key: async () => Assert.fail('A ChatGPT plan never reads an API key'),
  routes: [{ provider: 'codex', relay: { async fetch(input) {
    relayed++
    Assert.equal(input.url, codex.endpoint)
    Assert.equal(input.headers.get('authorization'), 'Bearer PRIVATE_TOKEN')
    Assert.equal(input.headers.get('cookie'), null)
    Assert.equal(input.redirect, 'manual')
    return new Response('fixture', { status })
  } } }],
  fetch: async () => Assert.fail('Codex must never use direct fetch'),
})
await Assert.rejects(dispatch(request, current.signal, timing, check), /configured backend/)
await Assert.rejects(dispatch({ ...codex, endpoint: request.endpoint }, current.signal, timing, check), /does not serve/)
await Assert.rejects(dispatch(codex, current.signal, timing, check), /Automatic plan retry refused/)
Assert.equal(relayed, 1)
onInject = () => { allowed = false }
await Assert.rejects(dispatch(codex, current.signal, timing, check), /revoked/)
allowed = true
onInject = () => current.abort()
await Assert.rejects(dispatch(codex, current.signal, timing, check))
Assert.equal(relayed, 1)
console.log('PASS Claude and Codex controls: redaction, route validation, post-injection authority, destination restriction, cancellation and no hidden retry')

// OpenAI by API key beside a Claude plan: no relay, so ChatGPT sign-in is unavailable and the owner enters a key.
const claudeHost = { MODEL_PROVIDER: 'claude', MODEL: 'claude-haiku-5-5', PLAN_SECRET: env.PLAN_SECRET }
Assert.deepEqual(Transport.routes(claudeHost), [{ provider: 'claude' }, { provider: 'codex', key: true }])
Assert.equal((Transport.routes({ ...claudeHost, RELAY_URL: 'https://relay.invalid', RELAY_SECRET: env.RELAY_SECRET })[1] as { relay?: unknown }).relay !== undefined, true)
Assert.throws(() => Transport.routes({ ...claudeHost, RELAY_URL: 'https://relay.invalid' }), /RELAY_SECRET/)
Assert.deepEqual(Transport.routes(env).map(route => route.provider), ['codex'])
const OPENAI_KEY = 'sk-PRIVATE_OPENAI_KEY_0123456789'
let stored: string | null = null, checked: string[] = []
const keys = { models: async () => stored ? ['gpt-5.4'] : [], read: async () => stored, write: async (key: string | null) => { stored = key } }
const openai = (input: unknown) => Settings.control(account, { input, provider: 'codex', keys, fetch: async (url, init) => {
  checked.push(String(url))
  Assert.equal(init?.redirect, 'manual')
  return Response.json({ data: [{ id: 'gpt-5.4' }] }, { status: new Headers(init?.headers).get('authorization') === `Bearer ${OPENAI_KEY}` ? 200 : 401 })
} })
const before = statusCalls
Assert.equal((await openai({ op: 'settings', provider: 'codex' })).account.signed_in, false)
const failure = async (key: string) => ((await openai({ op: 'settings_sign_in', key })).sign_in as { error?: string }).error
Assert.equal(await failure('not a key'), 'Enter an OpenAI API key.')
Assert.equal(await failure('sk-wrong-key-0123456789abc'), 'OpenAI did not accept this key.')
Assert.equal(stored, null, 'a key OpenAI refuses is not stored')
const connectedKey = await openai({ op: 'settings_sign_in', key: ` ${OPENAI_KEY} ` })
Assert.equal(connectedKey.account.signed_in, true); Assert.equal(connectedKey.method, 'key'); Assert.equal(stored, OPENAI_KEY)
Assert.doesNotMatch(JSON.stringify(connectedKey), /PRIVATE_|sk-/)
Assert.deepEqual(checked, ['https://api.openai.com/v1/models', 'https://api.openai.com/v1/models'])
await Assert.rejects(openai({ op: 'settings_complete', code: 'x' }))
await Assert.rejects(openai({ op: 'settings', provider: 'claude' }))
await Assert.rejects(claude({ op: 'settings_sign_in', key: OPENAI_KEY }), /fields/)
Assert.equal(statusCalls, before, 'the API key never touches the plan vault')
Assert.equal((await openai({ op: 'settings_sign_out' })).account.signed_in, false); Assert.equal(stored, null)

stored = OPENAI_KEY
const api = { ...request, provider: 'codex' as const, endpoint: 'https://api.openai.com/v1/responses' }
let direct = 0
const keyed = Transport.create({ account: () => Assert.fail('An API key needs no plan vault'), routes: Transport.routes(claudeHost), key: keys.read, fetch: async (input, init) => {
  direct++
  Assert.equal(String(input), api.endpoint); Assert.equal(init?.redirect, 'manual')
  const headers = new Headers(init?.headers)
  Assert.equal(headers.get('authorization'), `Bearer ${OPENAI_KEY}`); Assert.equal(headers.get('cookie'), null)
  return direct === 1 ? new Response('fixture') : new Response(OPENAI_KEY, { status: 413 })
} })
checks = 0
Assert.equal((await keyed(api, new AbortController().signal, timing, check)).status, 200)
Assert.equal(direct, 1); Assert.equal(checks, 1)
const oversized = await keyed(api, new AbortController().signal, timing, check)
Assert.equal(oversized.status, 413); Assert.doesNotMatch(await oversized.text(), /sk-/)
for (const endpoint of ['https://chatgpt.com/backend-api/codex/responses', 'https://api.openai.com.evil.invalid/v1/responses', 'https://api.openai.com/v1/files', 'http://api.openai.com/v1/responses'])
  await Assert.rejects(keyed({ ...api, endpoint }, new AbortController().signal, timing, check), /only to api.openai.com/)
allowed = false
await Assert.rejects(keyed(api, new AbortController().signal, timing, check), /revoked/)
allowed = true; stored = null
await Assert.rejects(keyed(api, new AbortController().signal, timing, check), /not connected/)
Assert.equal(direct, 2, 'no request leaves without a reserved dispatch, an OpenAI destination and a stored key')
console.log('PASS OpenAI API key: checked before storing, never returned, sent only to api.openai.com after the dispatch check')

const input: Turn.drive.Options = { request: 'new', prompt: 'next', session: 'private', metadata: {}, recover: null,
  signal: new AbortController().signal, check: async () => {} }
const pendingTurn = (request_id: string) => ({ report: { request_id, status: 'running' } })
const receipt = { request_id: 'new', status: 'completed' }
let pending = [pendingTurn('prior')]
const cancelled: string[] = []
let submissions = 0
let driven: unknown = { finished: { report: receipt } }
const runtime = {
  pending: async () => pending,
  cancel: async (_session: string, id: string) => { cancelled.push(id); pending = [] },
  submit: async () => { submissions++; return { submitted: 'accepted' } },
  drive: async () => driven,
} as unknown as Parameters<typeof Turn.drive>[0]
await Assert.rejects(Turn.drive(runtime, input), /requires review/)
await Assert.rejects(Turn.drive(runtime, { ...input, recover: 'other' }), /requires review/)
await Assert.rejects(Turn.drive(runtime, { ...input, request: 'prior', recover: 'prior' }), /fresh native request/)
pending.push(pendingTurn('unrelated'))
await Assert.rejects(Turn.drive(runtime, { ...input, recover: 'prior' }), /requires review/)
pending.pop()
const revoked = new AbortController()
await Assert.rejects(Turn.drive(runtime, { ...input, recover: 'prior', signal: revoked.signal,
  check: async () => { revoked.abort() } }), { name: 'AbortError' })
Assert.deepEqual(cancelled, [])
Assert.equal(submissions, 0)
Assert.deepEqual(await Turn.drive(runtime, { ...input, recover: 'prior' }), receipt)
Assert.deepEqual(cancelled, ['prior'])
for (driven of [{ retry: true }, { idle: true }, { busy: true }, { resumed: 'foreign' }, { finished: pendingTurn('foreign') }])
  await Assert.rejects(Turn.drive(runtime, input), /Native execution is incomplete|Unexpected native/)
Assert.equal(submissions, 6)
const interrupted = new AbortController()
const during = { ...runtime, drive: async () => { interrupted.abort(); return { finished: { report: receipt } } } } as typeof runtime
await Assert.rejects(Turn.drive(during, { ...input, signal: interrupted.signal }), { name: 'AbortError' })
Assert.equal(submissions, 7)
Assert.equal(cancelled.at(-1), 'new')
const uncertain = { ...runtime, submit: async () => ({ submitted: 'duplicate' }) } as unknown as typeof runtime
const previous = cancelled.length
await Assert.rejects(Turn.drive(uncertain, input), /admission is uncertain/)
Assert.equal(cancelled.length, previous, 'uncertain admission cannot cancel another request')
console.log('PASS shared inbox adapter refuses unrelated pending work, mismatched receipts and unconfirmed dispatch without resubmission')
