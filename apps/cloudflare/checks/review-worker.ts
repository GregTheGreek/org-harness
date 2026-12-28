import agent from './agent.wasm'
import module from './organization.wasm'
import * as Review from '../src/Review.ts'
import * as Api from '../src/Api.ts'
import type * as Chat from '../src/Chat.ts'
import type * as Session from '../src/Session.ts'
import * as Provider from './Provider.ts'
import chat, { ChatObject } from './chat-worker.ts'
export { OrganizationObject, SmallObject } from './worker.ts'

type Env = { ORGANIZATIONS: DurableObjectNamespace; SMALL: DurableObjectNamespace; CHATS: DurableObjectNamespace }
type Script = { answer?: string; steps: ({ name: string; input: unknown } | null)[]; slow?: boolean; revoke?: { scope: Session.Scope; revision: number; principal: string } }
export class ReviewObject extends ChatObject {
  private review: ReturnType<typeof Review.create> | undefined
  private failAlarm = false
  private hold = false
  private pauseBeforeConfirmation = false
  private publicationFailure: 'before' | 'after' | undefined
  private async reviewer() {
    if (this.review) return this.review
    const input = await this.ctx.storage.get<{ binding: Chat.create.Options['binding']; provider: Chat.create.Options['configuration']['provider'] }>('fixtureSetup')
    if (!input) throw new Error('Unconfigured fixture')
    const organization = this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName('/chat-org')) as unknown as Session.Organization
    const storage = new Proxy(this.ctx.storage, { get: (target, key) => {
      if (key === 'transaction') return <T>(callback: (transaction: DurableObjectTransaction) => Promise<T>) => target.transaction(transaction => callback(new Proxy(transaction, { get: (tx, method) => {
        if (method === 'setAlarm') return (...args: Parameters<DurableObjectTransaction['setAlarm']>) => {
          if (this.failAlarm) { this.failAlarm = false; throw new Error('Injected alarm persistence failure') }
          return tx.setAlarm(...args)
        }
        const value = Reflect.get(tx, method)
        return typeof value === 'function' ? value.bind(tx) : value
      } })))
      const value = Reflect.get(target, key)
      return typeof value === 'function' ? value.bind(target) : value
    } })
    return this.review = Review.create({ module, agentModule: agent, storage, organization: { execute: async command => {
      const input = command as { command?: { op?: string; operation?: { op?: string } } }
      const failure = input.command?.op === 'review_publication' && input.command.operation?.op === 'commit' ? this.publicationFailure : undefined
      if (failure) this.publicationFailure = undefined
      if (failure === 'before') throw new Error('Injected failure before publication dispatch')
      const result = await organization.execute(command)
      if (failure === 'after') { (result as Partial<Disposable> | null)?.[Symbol.dispose]?.(); throw new Error('Injected lost publication receipt') }
      return result
    } }, binding: input.binding,
      related: async () => {
        const target = await this.ctx.storage.get<string>('related')
        if (!target) return null
        return (this.env.CHATS.get(this.env.CHATS.idFromName(target)) as unknown as ReviewObject)
          .prior({ scope: input.binding.context.scope, session: target })
      },
      evidence: read => (this.env.CHATS.get(this.env.CHATS.idFromName(read.session)) as unknown as ReviewObject).reviewEvidence(read),
      limits: { page_items: 10, request_bytes: 2097152, result_bytes: 2097152, state_bytes: 2097152, tool_output_tokens: 4096 }, sqlValueBytes: 2097152,
      configuration: { scope: input.binding.session, session_id: input.binding.session, provider: input.provider,
        model: input.provider === 'claude' ? 'claude-haiku-5-5' : input.provider === 'antigravity' ? 'gemini-4-neon' : 'gpt-6.2-astra',
        subscription: false, endpoint: 'https://fixture.invalid', google: { auth: 'api_key' }, max_tokens: 4096 },
      dispatch: async (request, signal, _timing, beforePhysicalDispatch) => {
        await beforePhysicalDispatch()
        const plan = await this.ctx.storage.get<Script>('reviewScript')
        if (!plan?.steps.length) throw new Error('Review fixture exhausted')
        const requests = await this.ctx.storage.get<unknown[]>('reviewRequests') ?? []
        const payload = JSON.parse(await new Response(request.body as BodyInit).text())
        if (payload.tools?.some((tool: { name?: string; type?: string }) => tool.name === 'WebSearch' || tool.name === 'web_search' || tool.type === 'web_search'))
          throw new Error('Review offered web search')
        requests.push(payload)
        await this.ctx.storage.put('reviewRequests', requests)
        const step = plan.steps.shift()!
        await this.ctx.storage.put('reviewScript', plan)
        if (plan.revoke) await organization.execute({ op: 'member', ...plan.revoke, membership: { status: 'revoked' } })
        if (plan.slow) await new Promise<void>((_, reject) => {
          if (signal.aborted) reject(new Error('Cancelled'))
          signal.addEventListener('abort', () => reject(new Error('Cancelled')), { once: true })
        })
        return Provider.response(step, input.provider, plan.answer)
      },
    })
  }
  async reviewEvidence(read: Review.EvidenceRequest): Promise<unknown> {
    if (this.hold) await new Promise(resolve => setTimeout(resolve,30000))
    const reviewer = await this.reviewer()
    if (this.pauseBeforeConfirmation && (read as {expected?: number}).expected != null) {
      this.pauseBeforeConfirmation = false
      const setup = await this.ctx.storage.get<{binding: Chat.create.Options['binding']}>('fixtureSetup')
      const who = {session: setup!.binding.session, scope: setup!.binding.context.scope}
      const state = await reviewer.control(who,{op:'read'})
      await reviewer.control(who,{op:'pause',revision:state.revision})
    }
    return reviewer.evidence(read)
  }
  async linkReview(session: string) { await this.ctx.storage.put('related', session); return true }
  async prior(who: Chat.Identity): Promise<unknown> { return (await this.reviewer()).related(who) }
  async reviewControl(who: Chat.Identity, command: Review.Command) { return (await this.reviewer()).control(who, command) }
  async reviewExport(who: Chat.Identity, after: number, gates: number) { return (await this.reviewer()).export(who, after, gates) }
  async reviewScript(value: Script) { await this.ctx.storage.put('reviewScript', value); return true }
  async reviewRequests() { return await this.ctx.storage.get('reviewRequests') ?? [] }
  fixturePublicationFailure(mode: 'before' | 'after') { this.publicationFailure = mode; return true }
  pauseOnConfirm() { this.pauseBeforeConfirmation = true; return true }
  holdEvidence() { this.hold = true; return true }
  fixtureFailAlarm() { this.failAlarm = true; return true }
  async automatic() { await this.ctx.storage.put('automatic', true); return true }
  override async alarm() { await (await this.reviewer()).alarm(await this.ctx.storage.get('automatic') === true) }
  async fixtureAlarm() { this.ctx.waitUntil(this.alarm()); return true }
}
const http = Api.create<Env, string, Review.Command | { op: 'export'; after: number; gates: number }>({ requestBytes: () => 100000,
  authenticate(request) { const token = request.headers.get('authorization'); return token === 'Bearer fixture-owner' ? 'owner' : token === 'Bearer fixture-engineer' ? 'engineer' : null },
  target(principal, request, env) {
    const session = new URL(request.url).pathname.split('/')[2]!
    const scope = { organization: 'org', principal, project: principal === 'owner' ? 'executive' : 'engineering' }
    const stub = env.CHATS.get(env.CHATS.idFromName(session)) as unknown as ReviewObject
    return { control: command => command.op === 'export' ? stub.reviewExport({ scope, session }, command.after, command.gates) : stub.reviewControl({ scope, session }, command) }
  },
})
export default { async fetch(request: Request, env: Env) {
  const path = new URL(request.url).pathname
  if (path.startsWith('/review/')) return http.fetch(request, env)
  if (path === '/review-fixture') {
    const input = await request.json() as { session: string; op: string; value: Script }
    const stub = env.CHATS.get(env.CHATS.idFromName(input.session)) as unknown as ReviewObject
    return Response.json({ value: input.op === 'related' ? await stub.linkReview(String(input.value)) : input.op === 'automatic' ? await stub.automatic() : input.op === 'script' ? await stub.reviewScript(input.value) : input.op === 'alarm' ? await stub.fixtureAlarm() : input.op === 'pause-confirm' ? await stub.pauseOnConfirm() : input.op === 'hold' ? await stub.holdEvidence() : input.op === 'fail-alarm' ? await stub.fixtureFailAlarm() : input.op === 'fail-before' ? await stub.fixturePublicationFailure('before') : input.op === 'fail-after' ? await stub.fixturePublicationFailure('after') : await stub.reviewRequests() })
  }
  return chat.fetch(request, env)
} }
