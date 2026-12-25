import { DurableObject } from 'cloudflare:workers'
import agent from './agent.wasm'
import module from './organization.wasm'
import * as Chat from '../src/Chat.ts'
import * as Desk from '../src/Desk.ts'
import * as Workspace from '../src/Workspace.ts'
import * as Provider from './Provider.ts'
import type * as Session from '../src/Session.ts'
import commands from './worker.ts'
export { OrganizationObject, SmallObject } from './worker.ts'

type Env = { ORGANIZATIONS: DurableObjectNamespace; SMALL: DurableObjectNamespace; CHATS: DurableObjectNamespace }
type Setup = { binding: Chat.create.Options['binding']; provider: Chat.create.Options['configuration']['provider']; model?: string; policy?: Partial<Chat.Policy> }
type Script = { steps: ({ name: string; input: unknown } | null)[]; slow?: boolean; revoke?: { scope: Session.Scope; revision: number; principal: string } }
export class ChatObject extends DurableObject<Env> {
  private chat: ReturnType<typeof Chat.create> | undefined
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
      return Chat.create({ module, agentModule: agent, storage: this.ctx.storage, organization: this.organization(), binding: input.binding,
        limits: { page_items: 10, request_bytes: 2_097_152, result_bytes: 2_097_152, state_bytes: 2_097_152, tool_output_tokens: 4096 }, sqlValueBytes: 2_097_152,
        configuration: { scope: input.binding.session, session_id: input.binding.session, provider: input.provider,
          model: input.model ?? (input.provider === 'claude' ? 'claude-haiku-5-5' : input.provider === 'antigravity' ? 'gemini-4-neon' : 'gpt-6.2-astra'),
          subscription: false, endpoint: 'https://fixture.invalid', google: { auth: 'api_key' }, max_tokens: 4096 },
        policy: { max_turns: 20, requests_per_turn: 5, timeout_ms: 30000, request_bytes: 200000, ...input.policy },
        waitUntil: work => this.ctx.waitUntil(work),
        dispatch: async (request, signal, _timing, beforePhysicalDispatch) => {
          await beforePhysicalDispatch()
          const plan = await this.ctx.storage.get<Script>('fixtureScript')
          if (!plan?.steps.length) throw new Error('Fixture script exhausted')
          const requests = await this.ctx.storage.get<unknown[]>('fixtureRequests') ?? []
          requests.push(JSON.parse(await new Response(request.body as BodyInit).text()))
          await this.ctx.storage.put('fixtureRequests', requests)
          const step = plan.steps.shift()!
          await this.ctx.storage.put('fixtureScript', plan)
          if (plan.revoke) await this.organization().execute({ op: 'member', ...plan.revoke, membership: { status: 'revoked' } })
          const response = Provider.response(step, input.provider)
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
const desk = Desk.create<Env, string>({ requestBytes: () => 100000,
  authenticate(request) { const token = request.headers.get('authorization'); return token === 'Bearer fixture-owner' ? 'owner' : token === 'Bearer fixture-engineer' ? 'engineer' : null },
  target(principal, request, env) {
    const session = new URL(request.url).pathname.split('/')[2]!
    const scope = { organization: 'org', principal, project: principal === 'owner' ? 'executive' : 'engineering' }
    const stub = env.CHATS.get(env.CHATS.idFromName(session)) as unknown as ChatObject
    return { control: command => stub.control({scope,session}, command) }
  },
})
const workspace = Workspace.create<Env, string>({ requestBytes:()=>100000,
  authenticate(request) { return request.headers.get('authorization') === 'Bearer fixture-owner' ? 'owner' : request.headers.get('authorization') === 'Bearer fixture-engineer' ? 'engineer' : null },
  async target(principal, _request, env) {
    const scope = {organization:'org',principal,project:principal === 'owner' ? 'executive' : 'engineering'}
    const organization = env.ORGANIZATIONS.get(env.ORGANIZATIONS.idFromName('/chat-org')) as unknown as Session.Organization
    const context = {scope,task:'foreground',read_account:'business',revision:'workspace-v1',preferences:[],operating_policy:'Memory never grants permission. Drafts require review.'}
    const record = await organization.execute({op:'catalog_read',scope,account:'business'}) as {catalog:{execution:{provider:string;model:string}}}|null
    return {organization,scope,choices:record ? [{id:'executive',label:'Executive',context,execution:record.catalog.execution}] : [],async open(session) {
      const provider = session.execution.provider
      if (provider !== 'claude' && provider !== 'codex' && provider !== 'antigravity' && provider !== 'pi') throw new Error('Unsupported backend')
      const stub = env.CHATS.get(env.CHATS.idFromName(session.binding.session)) as unknown as ChatObject
      await stub.setup({binding:session.binding,provider,model:session.execution.model})
      return '/desk/'+session.binding.session+'/'
    }}
  },
})
export default { async fetch(request: Request, env: Env) {
  const url = new URL(request.url)
  if (url.pathname.startsWith('/desk/')) return desk.fetch(request, env)
  if (url.pathname.startsWith('/workspace/')) return workspace.fetch(request, env)
  if (url.pathname === '/fixture') {
    try {
      const input = await request.json() as { session: string; op: string; value: never }
      const stub = env.CHATS.get(env.CHATS.idFromName(input.session)) as unknown as ChatObject
      const value = input.op === 'setup' ? await stub.setup(input.value) : input.op === 'script' ? await stub.script(input.value) : input.op === 'release' ? await stub.releaseStream() : await stub.requests()
      return Response.json({value})
    } catch(error) { return Response.json({error:String(error)}, {status:400}) }
  }
  return commands.fetch(request, env)
} }
