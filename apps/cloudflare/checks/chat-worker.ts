import { DurableObject } from 'cloudflare:workers'
import agent from './agent.wasm'
import module from './organization.wasm'
import * as Chat from '../src/Chat.ts'
import * as Api from '../src/Api.ts'
import * as Directory from '../src/Directory.ts'
import * as Provider from './Provider.ts'
import type * as Session from '../src/Session.ts'
import commands from './worker.ts'
export { OrganizationObject, SmallObject } from './worker.ts'

type Env = { COMPARISON?: string; ORGANIZATIONS: DurableObjectNamespace; SMALL: DurableObjectNamespace; CHATS: DurableObjectNamespace }
type Setup = { managed?: boolean; binding: Chat.create.Options['binding']; provider: Chat.create.Options['configuration']['provider']; model?: string; routing?: Chat.create.Options['routing']; policy?: Partial<Chat.Policy> }
/** `measured` reports input tokens as request bytes / 4 and answers Claude compaction requests. `tooLarge` answers that many requests with 413. */
type Script = { measured?: boolean; summaryLimit?: number | 'hold'; tooLarge?: number; refuse?: boolean; failConnect?: boolean; answer?: string; verdict?: string; steps: ({ name: string; input: unknown } | null)[]; slow?: boolean; revoke?: { scope: Session.Scope; revision: number; principal: string } }
function compared(organization: Session.Organization): Session.Organization {
  return { async execute(input) {
    const result = await organization.execute(input)
    const op = (input as { command?: { op: string } }).command?.op
    if (op === 'manifest') return { ...result as object, project_instructions: '' }
    if (op === 'guard' && (result as { decision: string }).decision === 'continue')
      return { ...result as object, context: [] }
    return result
  } }
}

export class ChatObject extends DurableObject<Env> {
  private chat: ReturnType<typeof Chat.create> | undefined
  private pending: {
    id: string; request: unknown; check: () => Promise<void>; resolve: (text: string) => void; claimed: boolean
  } | undefined
  async claim() {
    const pending = this.pending
    if (!pending || pending.claimed) return null
    pending.claimed = true
    await pending.check()
    return { id: pending.id, request: pending.request }
  }
  answer(value: { id: string; response: string }) {
    if (!this.pending?.claimed || this.pending.id !== value.id) throw new Error('Unmatched response')
    this.pending.resolve(value.response)
    this.pending = undefined
    return true
  }
  private release: (() => void) | undefined
  private organization() { return this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName('/chat-org')) as unknown as Session.Organization }
  async setup(input: Setup) {
    await this.ctx.storage.put('fixtureSetup', input)
    await this.open()
    return true
  }
  private open() {
    return this.chat ??= (async () => {
      const input = await this.ctx.storage.get<Setup>('fixtureSetup')
      if (!input) throw new Error('Unconfigured fixture')
      const live = this.env.COMPARISON ? JSON.parse(this.env.COMPARISON) : undefined
      let failConnect = false
      const source = this.organization()
      const organization = live?.arm === 'vanilla' ? compared(source) : { execute(command: unknown) {
        if (failConnect && (command as { command?: { op: string } }).command?.op === 'manifest') {
          failConnect = false
          throw new Error('Fixture outage after classification')
        }
        return source.execute(command)
      } }
      return Chat.create({ module, agentModule: agent, storage: this.ctx.storage, organization, binding: input.binding,
        limits: { page_items: 10, request_bytes: 2_097_152, result_bytes: 2_097_152, state_bytes: 2_097_152, tool_output_tokens: 4096 }, sqlValueBytes: 2_097_152,
        routing: live?.routing ?? input.routing,
        configuration: { scope: input.binding.session, session_id: input.binding.session, provider: input.provider,
          model: live?.model ?? input.model ?? (input.provider === 'claude' ? 'claude-haiku-5-5' : input.provider === 'antigravity' ? 'gemini-4-neon' : 'gpt-6.2-astra'),
          subscription: !!live, endpoint: live ? 'https://chatgpt.com/backend-api/codex/' : 'https://fixture.invalid',
          ...(live ? { codex_options: { subscription_https: true } } : {}), google: { auth: 'api_key' }, max_tokens: 4096 },
        policy: { max_turns: 20, requests_per_turn: 5, timeout_ms: 30000, request_bytes: 200000, ...input.policy },
        handoff: await this.ctx.storage.get<Chat.TurnHandoff>('turnHost'),
        waitUntil: (work, turn) => {
          if (input.managed && turn) this.ctx.waitUntil(this.ctx.storage.put('turnHost', turn))
          this.ctx.waitUntil(work)
        },
        dispatch: async (request, signal, _timing, beforePhysicalDispatch) => {
          await beforePhysicalDispatch()
          const plan = await this.ctx.storage.get<Script>('fixtureScript')
          if (!live && !plan?.steps.length) throw new Error('Fixture script exhausted')
          const requests = await this.ctx.storage.get<unknown[]>('fixtureRequests') ?? []
          const text = await new Response(request.body as BodyInit).text()
          const wire = JSON.parse(text)
          // A long run's full requests together exceed a single storage value.
          requests.push(plan?.measured ? { bytes: request.length, compact: wire.compaction?.type === 'summarize', omitted: text.includes('Earlier conversation omitted'),
            summary: text.includes('SCRIPTED_SUMMARY'), results: wire.messages?.flatMap((m: { content: unknown }) => Array.isArray(m.content)
              ? m.content.filter(p => p.type === 'tool_result' && JSON.stringify(p.content).includes('LARGE_TOOL_RESULT')).map(p => p.tool_use_id) : []) } : wire)
          await this.ctx.storage.put('fixtureRequests', requests)
          if (live) {
            if (this.pending) throw new Error('Overlapping requests')
            const { provider, method, endpoint, headers } = request
            const text = await new Promise<string>((resolve, reject) => {
              this.pending = { id: crypto.randomUUID(), check: beforePhysicalDispatch, claimed: false, resolve,
                request: { provider, method, endpoint, headers, body: requests.at(-1) } }
              signal.addEventListener('abort', () => reject(new Error('Turn cancelled')), { once: true })
            })
            const init = { headers: { 'content-type': 'text/event-stream' } }
            if (!plan?.slow) return new Response(text, init)
            const delta = text.indexOf('event: response.output_text.delta')
            if (delta === -1) return new Response(text, init)
            const end = text.indexOf('\n\n', delta)
            if (end === -1) throw new Error('Incomplete stream')
            return new Response(new ReadableStream({ start(controller) {
              controller.enqueue(new TextEncoder().encode(text.slice(0, end + 2)))
            } }), init)
          }
          if (!plan) throw new Error('Missing script')
          const tokens = plan.measured ? Math.ceil(request.length / 4) : 8
          if (plan.measured && wire.compaction?.type === 'summarize') {
            if (plan.summaryLimit === 'hold') {
              if (text.includes('LARGE_TOOL_RESULT')) {
                delete plan.summaryLimit
                await this.ctx.storage.put('fixtureScript', plan)
                await new Promise<void>(resolve => { this.release = resolve })
              }
            } else if (plan.summaryLimit !== undefined && request.length > plan.summaryLimit) return new Response('Summary refused', { status: 413 })
            return Provider.compaction('SCRIPTED_SUMMARY ' + requests.length, 100)
          }
          if (plan.tooLarge) {
            plan.tooLarge--
            await this.ctx.storage.put('fixtureScript', plan)
            return Response.json({ type: 'error', error: { type: 'request_too_large', message: 'Request exceeds the maximum allowed number of bytes.' } }, { status: 413 })
          }
          const step = plan.steps.shift()!
          const answer = plan.verdict ?? plan.answer
          failConnect = !!plan.failConnect
          delete plan.verdict
          await this.ctx.storage.put('fixtureScript', plan)
          if (plan.revoke) await this.organization().execute({ op: 'member', ...plan.revoke, membership: { status: 'revoked' } })
          if (plan.refuse) return new Response('Request declined', { status: 400 })
          const response = Provider.response(step, input.provider, answer, requests.length - 1, tokens)
          if (!plan.slow) return response
          const body = await response.text()
          const marker = input.provider === 'claude' ? 'event: content_block_stop' : 'event: response.output_item.done'
          const index = body.indexOf(marker)
          const first = input.provider === 'antigravity' ? 'event: message\ndata: '+JSON.stringify({candidates:[{content:{role:'model',parts:[{text:'ok'}]}}]})+'\n\n' : body.slice(0, index)
          const rest = input.provider === 'antigravity' ? 'event: message\ndata: '+JSON.stringify({candidates:[{content:{role:'model',parts:[]},finishReason:'STOP'}]})+'\n\n' : body.slice(index)
          const encoder = new TextEncoder()
          return new Response(new ReadableStream<Uint8Array>({
            start: controller => {
              controller.enqueue(encoder.encode(first))
              const abort = () => { this.release = undefined; controller.error(new Error('fixture cancelled')) }
              signal.addEventListener('abort', abort, { once: true })
              this.release = () => { signal.removeEventListener('abort', abort); controller.enqueue(encoder.encode(rest)); controller.close(); this.release = undefined }
            },
          }), { headers: { 'content-type': 'text/event-stream' } })
        },
      })
    })()
  }
  async control(identity: Chat.Identity, command: Chat.Command) { return (await this.open()).control(identity, command) }
  async script(input: Script) { await this.ctx.storage.put('fixtureScript', input); return true }
  async requests() { return await this.ctx.storage.get('fixtureRequests') ?? [] }
  releaseStream() { this.release?.(); return true }
}
const team = Api.create<Env, string>({ requestBytes: () => 100000,
  authenticate(request) { const token = request.headers.get('authorization'); return token === 'Bearer fixture-owner' ? 'owner' : token === 'Bearer fixture-engineer' ? 'engineer' : null },
  target(principal, request, env) {
    const session = new URL(request.url).pathname.split('/')[2]!
    const scope = { organization: 'org', principal }
    const stub = env.CHATS.get(env.CHATS.idFromName(session)) as unknown as ChatObject
    return { control: command => stub.control({scope,session}, command) }
  },
})
const directory = Directory.create<Env, string>({ requestBytes:()=>100000,
  authenticate(request) { return request.headers.get('authorization') === 'Bearer fixture-owner' ? 'owner' : request.headers.get('authorization') === 'Bearer fixture-engineer' ? 'engineer' : null },
  async target(principal, _request, env) {
    const scope = {organization:'org',principal}
    const organization = env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName('/chat-org')) as unknown as Session.Organization
    const context = {scope,task:'foreground',read_account:'business',revision:'directory-v1',preferences:[],operating_policy:'Memory never grants permission. Drafts require review.'}
    const record = await organization.execute({op:'catalog_read',scope,account:'business'}) as {catalog:{execution:{provider:string;model:string}}}|null
    return {organization,scope,choices:record ? [{id:'executive',label:'Executive',context,execution:record.catalog.execution}] : [],async open(session) {
      const provider = session.execution.provider
      if (provider !== 'claude' && provider !== 'codex' && provider !== 'antigravity' && provider !== 'pi') throw new Error('Unsupported backend')
      const stub = env.CHATS.get(env.CHATS.idFromName(session.binding.session)) as unknown as ChatObject
      await stub.setup({binding:session.binding,provider,model:session.execution.model})
      return '/private/'+session.binding.session+'/'
    }}
  },
})
export default { async fetch(request: Request, env: Env) {
  const url = new URL(request.url)
  if (env.COMPARISON) {
    const { key } = JSON.parse(env.COMPARISON)
    if (!url.pathname.startsWith(key + '/')) return new Response(null, { status: 404 })
    url.pathname = url.pathname.slice(key.length)
    request = new Request(url.toString(), request)
  }
  if (url.pathname.startsWith('/private/')) return team.fetch(request, env)
  if (url.pathname.startsWith('/directory/')) return directory.fetch(request, env)
  if (url.pathname === '/fixture') {
    try {
      const input = await request.json() as { session: string; op: string; value: never }
      const stub = env.CHATS.get(env.CHATS.idFromName(input.session)) as unknown as ChatObject
      if (env.COMPARISON && input.op === 'claim') return Response.json({ value: await stub.claim() })
      if (env.COMPARISON && input.op === 'answer') return Response.json({ value: await stub.answer(input.value) })
      const value = input.op === 'setup' ? await stub.setup(input.value) : input.op === 'script' ? await stub.script(input.value) : input.op === 'release' ? await stub.releaseStream() : await stub.requests()
      return Response.json({value})
    } catch(error) { return Response.json({error:String(error)}, {status:400}) }
  }
  return commands.fetch(request, env)
} }
