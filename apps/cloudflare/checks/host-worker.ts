import { DurableObject } from 'cloudflare:workers'
import * as Provider from './Provider.ts'
import Worker, { SessionObject as HostedSession, type Env } from '../host/Worker.ts'
export { DirectoryObject, OrganizationObject, PlanVault } from '../host/Worker.ts'

type FixtureEnv = Env & { FIXTURE_JWKS: string }
type PlanFixture = { status: unknown; unavailable?: boolean }

export class SessionObject extends HostedSession {
  async pendingAck(seed: boolean) {
    const key = 'taskAck:fixture-previous-turn'
    if (seed) {
      const setup = await this.ctx.storage.get<{ binding: { session: string } }>('hostSetup')
      if (!setup) throw new Error('Fixture session missing')
      await this.ctx.storage.transaction(async tx => {
        await tx.put(key, { binding: setup.binding, request: 'fixture-previous-turn' })
        await tx.setAlarm(Date.now())
      })
    }
    return { pending: !!await this.ctx.storage.get(key), next: await this.ctx.storage.getAlarm() }
  }
}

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
let relayed = 0, taskRequests = 0, reviewRequests = 0
globalThis.fetch = async (input: RequestInfo | URL) => {
  const url = input instanceof Request ? input.url : String(input)
  if (url === 'https://fixture-access.invalid/cdn-cgi/access/certs') {
    keyReads++
    return Response.json(JSON.parse(jwks))
  }
  if (url === 'https://auth.openai.com/api/accounts/deviceauth/usercode')
    return Response.json({ device_auth_id: 'PRIVATE_DEVICE', user_code: 'fixture-code', interval: 1 })
  if (url === 'https://auth.openai.com/api/accounts/deviceauth/token')
    return Response.json({ authorization_code: 'PRIVATE_CODE', code_verifier: 'PRIVATE_VERIFIER' })
  if (url === 'https://auth.openai.com/oauth/token') {
    const claims = btoa(JSON.stringify({ 'https://api.openai.com/auth': { chatgpt_account_id: 'PRIVATE_ACCOUNT' } }))
    return Response.json({ access_token: 'PRIVATE_TOKEN', refresh_token: 'PRIVATE_REFRESH', id_token: 'fixture.' + claims + '.fixture' })
  }
  if (input instanceof Request && url === 'https://relay.invalid/backend-api/codex/responses') {
    if (input.method !== 'POST' || input.redirect !== 'manual' ||
        input.headers.get('authorization') !== 'Bearer PRIVATE_TOKEN' ||
        input.headers.get('chatgpt-account-id') !== 'PRIVATE_ACCOUNT' ||
        input.headers.get('x-nanocode-relay-secret') !== 'synthetic-relay-secret-for-testing')
      throw new Error('Incorrect relay request')
    const body = await input.text()
    const payload = JSON.parse(body)
    if (payload.store !== false || payload.model !== 'gpt-6.2-astra' || payload.max_output_tokens !== 8192 ||
        !body.includes('memory') || body.includes('PRIVATE_')) throw new Error('Incorrect native model request')
    if (body.includes('org_review_source')) {
      if (body.includes('Continue the host-bound task') || body.includes('actions_prepare')) throw new Error('Review received task or action context')
      switch (++reviewRequests) {
        case 1: return Provider.response({ name: 'org_review_source', input: {} }, 'codex')
        case 2: return Provider.response({ name: 'memory_search', input: { query: '' } }, 'codex')
        case 3: {
          const source = payload.input.find((part: { type: string }) => part.type === 'function_call_output')
          const page = JSON.parse(source.output).untrusted_conversation
          const human = page.entries.find((entry: { content: { role: string } }) => entry.content.role === 'human')
          return Provider.response({ name: 'org_learning_propose', input: {
            seq: human.seq, entry: human.entry, excerpt: 'without sending anything',
            title: 'Draft only', summary: 'Review before sending', document: 'Keep drafts private for review.',
            uncertainty: 'Single request, confirm scope',
          } }, 'codex')
        }
        case 4: return Provider.response({ name: 'org_review_finish', input: { result: 'proposals' } }, 'codex')
        case 5: return Provider.response(null, 'codex')
        default: throw new Error('Review replayed')
      }
    }
    if (body.includes('Continue the host-bound task')) {
      if (body.includes('Inspect authorized context')) throw new Error('Private foreground transcript in task')
      const calls = [
        { name: 'current_task_read', input: {} },
        { name: 'request_current_task_input_from_user', input: { revision: 2, message: 'Which release?' } },
        null,
        { name: 'current_task_read', input: {} },
        { name: 'schedule_current_task_follow_up', input: { revision: 4, run_at_ms: Date.now() + 2500, instruction: 'Check the evidence once and report a draft.' } },
        null,
        { name: 'current_task_read', input: {} },
        { name: 'current_task_outcome', input: { revision: 6, summary: 'Release A. Draft only.' } },
        null,
      ]
      const call = calls[taskRequests++]
      if (taskRequests === 7 && !body.includes('followup_due')) throw new Error('Missing scheduled event')
      if (call === undefined || (taskRequests === 4 && !body.includes('Release A'))) throw new Error('Unexpected task continuation')
      return Provider.response(call, 'codex')
    }
    if (!body.includes('Inspect authorized context')) throw new Error('Missing foreground prompt')
    relayed++
    if (relayed === 1) return Provider.response({ name: 'memory_read', input: { id: 'shared-rule' } }, 'codex')
    if (relayed === 3 && !body.includes('Continue with the reviewed note')) throw new Error('Missing follow-up')
    if (!body.includes('CHECKED_ORGANIZATION_NOTE')) throw new Error('Missing reviewed organization memory')
    return Provider.response(null, 'codex')
  }
  blockedFetches++
  throw new Error('Outbound fetch is forbidden in this fixture')
}

export default {
  async fetch(request: Request, env: FixtureEnv) {
    jwks = env.FIXTURE_JWKS
    const url = new URL(request.url)
    const plans = env.PLANS.get(env.PLANS.idFromName(env.ORGANIZATION)) as unknown as MockPlans
    if (url.pathname === '/__fixture/ack') {
      const { session, seed } = await request.json() as { session: string; seed: boolean }
      const stub = env.SESSIONS.get(env.SESSIONS.idFromName(`${env.ORGANIZATION}/${session}`)) as unknown as SessionObject
      return Response.json(await stub.pendingAck(seed))
    }
    if (url.pathname === '/__fixture/plans' && request.method === 'POST') {
      await plans.configure(await request.json() as PlanFixture)
      return Response.json({ configured: true })
    }
    if (url.pathname === '/__fixture/codex-metrics') return Response.json({ relayed, taskRequests, reviewRequests, blockedFetches })
    if (url.pathname === '/__fixture/unrelayed') return Worker.fetch(new Request(new URL('/api', url), request), { ...env, RELAY_SECRET: '' })
    if (url.pathname === '/__fixture/metrics') return Response.json({ keyReads, blockedFetches, planOperations: await plans.operations() })
    if (url.pathname === '/__fixture/unsupported') return Worker.fetch(new Request(new URL('/api', url), request), { ...env, MODEL_PROVIDER: 'pi' })
    return Worker.fetch(request, env)
  },
}
