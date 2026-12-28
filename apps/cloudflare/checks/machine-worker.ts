import { DurableObject } from 'cloudflare:workers'
import organizationModule from './organization.wasm'
import * as Host from '../host/Host.ts'
import * as Alarm from '../src/Alarm.ts'
import * as Provider from './Provider.ts'
import Worker, { type Env, SessionObject as HostSession } from '../host/Worker.ts'
export { DirectoryObject, OrganizationObject } from '../host/Worker.ts'

export class SessionObject extends HostSession {
  async fixtureReset() {
    // Make the retry due now rather than waiting a minute for the alarm after a release.
    const storage = this.ctx.storage
    const schedule = Alarm.create({ storage, module: organizationModule, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes })
    await storage.transaction(tx => schedule(tx, { op: 'task_ready' }))
    this.ctx.abort('Durable Object reset because its code was updated.')
  }
}

type FixtureEnv = Env & { FIXTURE_JWKS: string; FIXTURE_BOXD: string; FIXTURE_GIT: string }
// A string step is a plain text answer, such as the decision model's YES or NO.
type Step = { name: string; input: unknown; tokens?: number } | { hang: true } | { delay: number } | string | null

// A signed-in synthetic Claude plan. The fixture's fetch answers for Anthropic.
export class MockPlans extends DurableObject<FixtureEnv> {
  async status() { return { claude: { state: 'authenticated' } } }
  async signedIn(provider: string) { return provider === 'claude' }
  async inject(provider: string) {
    if (provider !== 'claude') throw new Error('Synthetic plan is Claude only')
    return { headers: { authorization: 'Bearer PRIVATE_CLAUDE_PLAN' }, generation: 'fixture-1' }
  }
  async rejected() { throw new Error('Synthetic credential rejected') }
  async signIn() { throw new Error('No model sign-in is permitted in this fixture') }
  async complete() { throw new Error('No model sign-in is permitted in this fixture') }
  async signOut() { throw new Error('No model sign-in is permitted in this fixture') }
}

let jwks = '', boxd = '', git = ''
// The synthetic GitHub App: token exchanges by grant type, and the user tokens GitHub was asked to revoke.
const github = { exchanges: [] as string[], revoked: [] as string[] }
let steps: Step[] = []
const requests: string[] = []
let blocked = 0
const original = globalThis.fetch
globalThis.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
  const url = input instanceof Request ? input.url : String(input)
  if (url === 'https://fixture-access.invalid/cdn-cgi/access/certs') return Response.json(JSON.parse(jwks))
  // The only other network peer is the local boxd stub.
  if (url.startsWith(boxd + '/')) return original(input, init)
  if (url === 'https://github.com/login/oauth/access_token') {
    const form = new URLSearchParams(String(init?.body))
    if (form.get('client_id') !== 'Iv-fixture' || form.get('client_secret') !== 'synthetic-app-secret') return Response.json({ error: 'incorrect_client_credentials' })
    github.exchanges.push(form.get('grant_type') ?? 'code')
    if (form.get('code') !== 'owner-code' || !form.get('code_verifier')) return Response.json({ error: 'bad_verification_code' })
    return Response.json({ access_token: 'ghu_owner_1', expires_in: 28800, refresh_token: 'ghr_owner_1', refresh_token_expires_in: 15897600, token_type: 'bearer', scope: '' })
  }
  if (url === 'https://api.github.com/user') {
    if (new Headers(init?.headers).get('authorization') !== 'Bearer ghu_owner_1') return new Response('{}', { status: 401 })
    return Response.json({ login: 'owner-gh', id: 101, name: 'Olivia Owner' })
  }
  if (url === 'https://api.github.com/applications/Iv-fixture/grant' && init?.method === 'DELETE') {
    github.revoked.push((JSON.parse(String(init.body)) as { access_token: string }).access_token)
    return new Response(null, { status: 204 })
  }
  // The repository's smart HTTP goes to the local git http-backend, and the App's REST calls to the stand-in beside it.
  if (url.startsWith('https://github.com/odyslam/remorse.git/')) return original(url.replace('https://github.com', git), init)
  if (url.startsWith('https://api.github.com/repos/odyslam/remorse/') || url.startsWith('https://api.github.com/app/installations/'))
    return original(url.replace('https://api.github.com', git + '/api'), init)
  if (url === 'https://api.anthropic.com/v1/messages?beta=true') {
    if (new Headers(init?.headers).get('authorization') !== 'Bearer PRIVATE_CLAUDE_PLAN') throw new Error('Incorrect Claude plan request')
    const body = new TextDecoder().decode(init?.body as Uint8Array)
    // The default memory review of a private chat runs in the background; it gets a plain answer and leaves the script to the turns.
    if (body.includes('"org_review_finish"')) return Provider.response(null, 'claude', 'No proposals.')
    requests.push(body)
    if (JSON.parse(body).compaction?.type === 'summarize') return Provider.compaction('BUILD_SUMMARY', 100)
    if (!steps.length) throw new Error('Scripted provider exhausted')
    const step = steps.shift()!
    if (step && typeof step === 'object' && 'hang' in step) {
      await scheduler.wait(Host.chatPolicy.timeout_ms)
      throw new Error('Expected a session reset')
    }
    if (step && typeof step === 'object' && 'delay' in step) {
      await scheduler.wait(step.delay)
      return Provider.response(null, 'claude', 'Late answer')
    }
    return typeof step === 'string' ? Provider.response(null, 'claude', step) : Provider.response(step, 'claude', 'Machine answer', undefined, step?.tokens)
  }
  blocked++
  throw new Error('Outbound fetch is forbidden in this fixture: ' + url)
}

export default {
  async fetch(request: Request, env: FixtureEnv) {
    jwks = env.FIXTURE_JWKS
    boxd = env.FIXTURE_BOXD
    git = env.FIXTURE_GIT
    const url = new URL(request.url)
    if (url.pathname === '/__fixture/short-turns' && request.method === 'POST') {
      Host.chatPolicy.requests_per_turn = 6
      Host.chatPolicy.timeout_ms = 5000
      return Response.json(Host.chatPolicy)
    }
    if (url.pathname === '/__fixture/script' && request.method === 'POST') {
      steps = await request.json() as Step[]
      requests.length = 0
      return Response.json({ scripted: steps.length })
    }
    if (url.pathname === '/__fixture/requests') return Response.json({ requests, unused: steps.length, blocked })
    if (url.pathname === '/__fixture/github') return Response.json(github)
    if (url.pathname.startsWith('/__fixture/reset/')) {
      const session = env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${url.pathname.slice('/__fixture/reset/'.length)}`)) as unknown as SessionObject
      await session.fixtureReset().catch(error => { if (!error.durableObjectReset) throw error })
      return Response.json({ reset: true })
    }
    // The same host without the vendor key: everything about the hand must stay off.
    if (url.pathname.startsWith('/__fixture/inert/'))
      return Worker.fetch(new Request(new URL(url.pathname.slice('/__fixture/inert'.length), url), request), { ...env, BOXD_API_KEY: '' })
    return Worker.fetch(request, env)
  },
}
