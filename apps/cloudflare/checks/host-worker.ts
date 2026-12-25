import { DurableObject } from 'cloudflare:workers'
import Worker, { type Env } from '../host/Worker.ts'
export { DirectoryObject, OrganizationObject, SessionObject } from '../host/Worker.ts'

type FixtureEnv = Env & { FIXTURE_JWKS: string }
type PlanFixture = { status: unknown; unavailable?: boolean }

export class MockPlans extends DurableObject<FixtureEnv> {
  async configure(fixture: PlanFixture) { await this.ctx.storage.put('fixture', fixture) }
  async status() {
    const fixture = await this.ctx.storage.get<PlanFixture>('fixture')
    if (fixture?.unavailable) throw new Error('Synthetic vault unavailable')
    return fixture ? fixture.status : { claude: { state: 'signed_out' } }
  }
  async signOut() {
    await this.configure({ status: { claude: { state: 'signed_out' } } })
    await this.ctx.storage.put('operations', (await this.operations()) + 1)
  }
  async signIn() { throw new Error('No model sign-in is permitted in this fixture') }
  async complete() { throw new Error('No model sign-in is permitted in this fixture') }
  async operations() { return await this.ctx.storage.get<number>('operations') ?? 0 }
}

let jwks = ''
let keyReads = 0
let blockedFetches = 0
globalThis.fetch = async (input: RequestInfo | URL) => {
  const url = input instanceof Request ? input.url : String(input)
  if (url === 'https://fixture-access.invalid/cdn-cgi/access/certs') {
    keyReads++
    return Response.json(JSON.parse(jwks))
  }
  blockedFetches++
  throw new Error('Outbound fetch is forbidden in this fixture')
}

export default {
  async fetch(request: Request, env: FixtureEnv) {
    jwks = env.FIXTURE_JWKS
    const url = new URL(request.url)
    const plans = env.PLANS.get(env.PLANS.idFromName(env.ORGANIZATION)) as unknown as MockPlans
    if (url.pathname === '/__fixture/plans' && request.method === 'POST') {
      await plans.configure(await request.json() as PlanFixture)
      return Response.json({ configured: true })
    }
    if (url.pathname === '/__fixture/metrics') return Response.json({ keyReads, blockedFetches, planOperations: await plans.operations() })
    if (url.pathname === '/__fixture/unsupported') return Worker.fetch(new Request(new URL('/api', url), request), { ...env, MODEL_PROVIDER: 'codex' })
    return Worker.fetch(request, env)
  },
}
