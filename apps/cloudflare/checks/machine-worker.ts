import { DurableObject } from 'cloudflare:workers'
import * as Provider from './Provider.ts'
import Worker, { type Env } from '../host/Worker.ts'
export { DirectoryObject, OrganizationObject, SessionObject } from '../host/Worker.ts'

type FixtureEnv = Env & { FIXTURE_JWKS: string; FIXTURE_BOXD: string }
// A string step is a plain text answer, such as the decision model's YES or NO.
type Step = { name: string; input: unknown } | string | null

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

let jwks = '', boxd = ''
let steps: Step[] = []
const requests: string[] = []
let blocked = 0
const original = globalThis.fetch
globalThis.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
  const url = input instanceof Request ? input.url : String(input)
  if (url === 'https://fixture-access.invalid/cdn-cgi/access/certs') return Response.json(JSON.parse(jwks))
  // The only other network peer is the local boxd stub.
  if (url.startsWith(boxd + '/')) return original(input, init)
  if (url === 'https://api.anthropic.com/v1/messages?beta=true') {
    if (new Headers(init?.headers).get('authorization') !== 'Bearer PRIVATE_CLAUDE_PLAN') throw new Error('Incorrect Claude plan request')
    const body = new TextDecoder().decode(init?.body as Uint8Array)
    // The default memory review of a private chat runs in the background; it gets a plain answer and leaves the script to the turns.
    if (body.includes('"org_review_finish"')) return Provider.response(null, 'claude', 'No proposals.')
    requests.push(body)
    if (!steps.length) throw new Error('Scripted provider exhausted')
    const step = steps.shift()!
    return typeof step === 'string' ? Provider.response(null, 'claude', step) : Provider.response(step, 'claude', 'Machine answer')
  }
  blocked++
  throw new Error('Outbound fetch is forbidden in this fixture: ' + url)
}

export default {
  async fetch(request: Request, env: FixtureEnv) {
    jwks = env.FIXTURE_JWKS
    boxd = env.FIXTURE_BOXD
    const url = new URL(request.url)
    if (url.pathname === '/__fixture/script' && request.method === 'POST') {
      steps = await request.json() as Step[]
      requests.length = 0
      return Response.json({ scripted: steps.length })
    }
    if (url.pathname === '/__fixture/requests') return Response.json({ requests, unused: steps.length, blocked })
    // The same host without the vendor key: everything about the hand must stay off.
    if (url.pathname.startsWith('/__fixture/inert/'))
      return Worker.fetch(new Request(new URL(url.pathname.slice('/__fixture/inert'.length), url), request), { ...env, BOXD_API_KEY: '' })
    return Worker.fetch(request, env)
  },
}
