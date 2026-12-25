import * as Assert from 'node:assert/strict'
import * as Settings from '../host/Settings.ts'
import * as Transport from '../host/PlanTransport.ts'
import type * as Plans from '../../../.deps/nanocode-ts/src/plans/Plans.ts'
import type * as Chat from '../src/Chat.ts'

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
  const value = await Settings.control(account, { op: 'settings' })
  Assert.equal(value.account.state, next.state)
  Assert.equal(value.account.signed_in, expected)
  Assert.doesNotMatch(JSON.stringify(value), /PRIVATE_/)
}
Assert.equal(starts + completes + signsOut + injections, 0, 'reading status changes no credentials and performs no inference')
unavailable = true
const missing = await Settings.control(account, { op: 'settings' })
Assert.equal(missing.account.state, 'unavailable'); Assert.equal(missing.account.signed_in, null); Assert.ok(missing.chat_error)
const failed = await Settings.control(account, { op: 'settings_sign_in' })
Assert.equal(failed.sign_in.state, 'failed'); Assert.doesNotMatch(JSON.stringify(failed), /PRIVATE_/)
unavailable = false
const started = await Settings.control(account, { op: 'settings_sign_in' })
Assert.equal(started.sign_in.authorization_url, 'https://provider.example/explicit-sign-in')
Assert.equal(started.sign_in.state, 'pending')
Assert.equal((await Settings.control(account, { op: 'settings_complete', code: ' fixture-code ' })).account.signed_in, true)
Assert.equal((await Settings.control(account, { op: 'settings_sign_out' })).account.signed_in, false)
for (const invalid of [null, [], { op: 'settings', principal: 'owner' }, { op: 'settings', provider: 'codex' }, { op: 'settings_unknown' }]) await Assert.rejects(Settings.control(account, invalid))
Assert.equal(completes, 1); Assert.equal(signsOut, 1); Assert.ok(statusCalls > 0)

const body = new TextEncoder().encode('{"fixture":true}')
const request: Parameters<Chat.create.Options['dispatch']>[0] = { provider: 'claude', endpoint: 'https://api.anthropic.com/v1/messages?beta=true', method: 'POST', headers: [['authorization', 'Bearer UNTRUSTED'], ['cookie', 'AMBIENT']], body, length: body.byteLength, origin: null, subagent: null }
const timing: Parameters<Chat.create.Options['dispatch']>[2] = { runtime_id: 'fixture', dispatch_id: 1, started_ms: 0, body_read_wait_ms: 0, body_reads: 0, bytes: 0, max_chunk_gap_ms: 0 }
let sends = 0, checks = 0, allowed = true, status = 200
const transport = Transport.create(account, async (input, init) => {
  sends++
  Assert.equal(String(input), request.endpoint); Assert.equal(init?.redirect, 'manual')
  const headers = new Headers(init?.headers)
  Assert.equal(headers.get('authorization'), 'Bearer PRIVATE_TOKEN'); Assert.equal(headers.get('cookie'), null)
  return new Response('fixture', { status })
})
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
await Assert.rejects(transport({ ...request, provider: 'codex' }, abort.signal, timing, check), /configured Claude backend/)
const injectedBefore = injections
await Assert.rejects(transport({ ...request, endpoint: 'https://elsewhere.invalid' }, abort.signal, timing, check), /does not serve/)
Assert.equal(injections, injectedBefore); Assert.equal(sends, 2)
abort.abort()
await Assert.rejects(transport(request, abort.signal, timing, check))
Assert.equal(sends, 2, 'cancellation prevents egress')
console.log('PASS headless host controls: explicit SDK sign-in, redacted unavailable status, current physical-egress authorization, destination restriction, cancellation and no hidden retry')
