import { DurableObject } from 'cloudflare:workers'
import agent from './agent.wasm'
import organizationModule from './organization.wasm'
import * as HostCells from '../../../output/cloudflare-sdk/HostCells.js'
import * as LoaderCells from '../../../output/cloudflare-sdk/cloudflare/LoaderCells.js'
import * as Hand from '../src/Hand.ts'
import * as HandControl from '../src/HandControl.ts'
import * as History from '../src/History.ts'
import * as AgentRuntime from '../../../output/cloudflare-sdk/AgentRuntime.js'
import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Session from '../src/Session.ts'
import * as Provider from './Provider.ts'
import commands from './worker.ts'
export { OrganizationObject, SmallObject } from './worker.ts'

type Env = { LOADER: WorkerLoader; ORGANIZATIONS: DurableObjectNamespace; SMALL: DurableObjectNamespace; AGENTS: DurableObjectNamespace }
type Run = { replaceCatalogBeforeTool?: unknown; revokeAfterHandPoll?: { scope: Session.Scope; revision: number; principal: string }; hand?: boolean; provider?: 'claude' | 'codex' | 'antigravity' | 'pi'; scope: Session.Scope; session: string; id: string; prompt: string; steps: ({ name: string; input: unknown } | null)[]; revokeAfterHistoryRead?: { scope: Session.Scope; revision: number; principal: string }; revokeBeforeTool?: { scope: Session.Scope; revision: number; principal: string } }

export class AgentObject extends DurableObject<Env> {
  private attachment?: Hand.create.ReturnType
  private revokeHand?: { remaining: number; change: NonNullable<Run['revokeAfterHandPoll']> }
  private hand() {
    return this.attachment ??= Hand.create({ module: organizationModule, storage: this.ctx.storage,
      organization: { execute: async (command: unknown) => {
        const organization = this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName('/inference-org')) as unknown as Session.Organization
        if (this.revokeHand && (command as { command?: { op: string } }).command?.op === 'hand_authorize' && --this.revokeHand.remaining === 0) {
          await organization.execute({ op: 'member', ...this.revokeHand.change, membership: { status: 'revoked' } })
          delete this.revokeHand
        }
        return organization.execute(command)
      } },
      timeoutMs: 30_000, sqlValueBytes: 2_097_152,
      limits: { page_items: 10, request_bytes: 2_097_152, result_bytes: 2_097_152, state_bytes: 2_097_152, tool_output_tokens: 4096 } })
  }
  async readyHand() { await this.hand().ready(); return true }
  override fetch(request: Request) { return this.hand().fetch(request) }
  async handControl(input: { binding: unknown; workbench: unknown; expires: number; revoke?: boolean }) {
    await this.hand().bind(input.binding)
    if (input.revoke) return this.hand().revoke()
    return this.hand().issue(input.expires, input.workbench)
  }

  async configureControl(input: { binding: unknown; policy: HandControl.Policy }) {
    await this.hand().bind(input.binding)
    await this.ctx.storage.put('fixtureControlPolicy', input.policy)
  }
  async authenticatedHandControl(identity: HandControl.Identity, command: HandControl.Command) {
    const policy = await this.ctx.storage.get<HandControl.Policy>('fixtureControlPolicy')
    if (!policy) throw new Error('no configured host control')
    return this.hand().control(identity, policy, command)
  }

  private history() {
    const organization = this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName('/inference-org')) as unknown as Session.Organization
    return History.create({ organization, module: organizationModule, storage: this.ctx.storage, sqlValueBytes: 2_097_152,
      limits: { page_items: 10, request_bytes: 100_000, result_bytes: 100_000, state_bytes: 1_000_000, tool_output_tokens: 4096 } })
  }

  async readHistory(read: unknown) {
    return this.history().read(read)
  }

  async run(input: Run) {
    const organization = this.env.ORGANIZATIONS.get(this.env.ORGANIZATIONS.idFromName('/inference-org')) as unknown as Session.Organization
    const local = this.history()
    const connection = await Session.connect({ organization, provider: input.provider ?? 'claude', model: input.provider === 'antigravity' ? 'gemini-4-neon' : (input.provider ?? 'claude') === 'claude' ? 'claude-haiku-5-5' : 'gpt-6.2-astra', scope: input.scope, session: input.session, ...(input.hand ? { hand: { bind: this.hand().bind, remote: async (provider: string) => {
      const remote = await this.hand().remote(provider)
      return { ...remote, execute: async (request, id) => {
        if (request.op === 'remote_poll' && input.revokeAfterHandPoll && requests.length > 0) {
          this.revokeHand = { remaining: 2, change: input.revokeAfterHandPoll }
          delete input.revokeAfterHandPoll
        }
        return remote.execute(request, id)
      } }
    } } } : {}), history: {
      bind: local.bind,
      read: async (request, signal) => {
        signal.throwIfAborted()
        const target = this.env.AGENTS.get(this.env.AGENTS.idFromName(request.target_session)) as unknown as { readHistory(read: unknown): Promise<{ success: boolean; output: unknown }> }
        const result = await target.readHistory(request.read)
        if (input.revokeAfterHistoryRead) {
          await organization.execute({ op: 'member', ...input.revokeAfterHistoryRead, membership: { status: 'revoked' } })
          delete input.revokeAfterHistoryRead
        }
        signal.throwIfAborted()
        return result
      },
    } })
    const runtime = await AgentRuntime.instantiate(agent, Sql.create(this.ctx.storage, { valueLimit: 2_097_152 }), { resume: true })
    const requests: unknown[] = []
    const hooks: unknown[] = []
    const toolCalls: unknown[] = []
    const steps = [...input.steps]
    const native = connection.options.loopGuard!
    const provider = input.provider ?? 'claude'
    await runtime.open({
      ...connection.configuration,
      scope: input.session,
      provider,
      model: provider === 'antigravity' ? 'gemini-4-neon' : provider === 'claude' ? 'claude-haiku-5-5' : 'gpt-6.2-astra',
      google: { auth: 'api_key' },
      codex_orchestration: input.hand ? 'code_mode' : 'direct',
      headless: provider === 'codex',
      codesign: false,
      subscription: false,
      endpoint: 'https://scripted.invalid',
      code_mode: !!input.hand,
      host_cells: !!input.hand,
      claude_orchestration: input.hand ? 'code_mode' : 'direct',
      subagents: false,
    }, {
      ...connection.options,
      ...(input.hand ? { cells: HostCells.create({ evaluate: LoaderCells.create({ loader: this.env.LOADER }) }) } : {}),
      loopGuard: async (invocation, signal) => {
        if (invocation.event.event === 'before_tool' && input.replaceCatalogBeforeTool) { await organization.execute(input.replaceCatalogBeforeTool); delete input.replaceCatalogBeforeTool }
        if (invocation.event.event === 'before_tool' && input.revokeBeforeTool) {
          await organization.execute({ op: 'member', ...input.revokeBeforeTool, membership: { status: 'revoked' } })
          delete input.revokeBeforeTool
        }
        const result = await native(invocation, signal)
        hooks.push({ invocation, result })
        return result
      },
      tools: { call: async (name, value, signal, context) => {
        toolCalls.push({ name, input: value, context })
        return connection.options.tools!.call(name, value, signal, context)
      } },
      dispatch: async (request) => {
        requests.push(JSON.parse(await new Response(request.body as BodyInit).text()))
        if (!steps.length) throw new Error('scripted provider exhausted')
        return Provider.response(steps.shift()!, provider)
      },
    })
    try {
      await runtime.submit(input.session, { request_id: input.id, prompt: input.prompt, metadata: {} })
      const deadline = Date.now() + 30_000
      for (;;) {
        if (Date.now() >= deadline) throw new Error('inference fixture timed out')
        const next = (await runtime.pending(input.session))[0]
        if (!next) break
        const driven = await runtime.drive(next.report.request_id)
        if (driven.retry) throw new Error('native interruption requires reconciliation: ' + JSON.stringify(driven))
        if (driven.waiting) await new Promise(resolve => setTimeout(resolve, 1))
      }
      const turn = await runtime.turn(input.session, input.id)
      return { turn, requests, hooks, toolCalls, unused: steps.length }
    } finally {
      await runtime.dispose()
    }
  }
}

const controls = HandControl.create<Env, HandControl.Identity>({
  requestBytes: () => 32768,
  authenticate(request) {
    const credential = request.headers.get('authorization')
    if (credential === 'Bearer fixture-owner-control') return { scope: { organization: 'org', principal: 'owner', project: 'executive' }, session: new URL(request.url).pathname.split('/').at(-1)! }
    if (credential === 'Bearer fixture-engineer-control') return { scope: { organization: 'org', principal: 'engineer', project: 'engineering' }, session: new URL(request.url).pathname.split('/').at(-1)! }
    return null
  },
  async target(identity, request, env) {
    const target = env.AGENTS.get(env.AGENTS.idFromName(identity.session)) as unknown as { authenticatedHandControl(identity: HandControl.Identity, command: HandControl.Command): Promise<unknown> }
    const url = new URL(request.url)
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
    url.pathname = '/hand/' + identity.session
    return { handUrl: url.toString(), control: command => target.authenticatedHandControl(identity, command) }
  },
})

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const path = new URL(request.url).pathname
    if (path.startsWith('/control-redirect/')) return new Response(null, { status: 307, headers: { location: 'http://127.0.0.1:1/do-not-forward-credential' } })
    if (path.startsWith('/control-loss/')) {
      const copy = request.clone()
      const result = await controls.fetch(request, env)
      if (result.ok && (await copy.json() as { op: string }).op === 'issue') return new Response('fixture-owner-control: lost response', { status: 503 })
      return result
    }
    if (path.startsWith('/authenticated-hand-control/')) return controls.fetch(request, env)
    if (path === '/configure-hand-control') {
      try {
        const input = await request.json() as { binding: { session: string }; policy: HandControl.Policy }
        const target = env.AGENTS.get(env.AGENTS.idFromName(input.binding.session)) as unknown as { configureControl(input: unknown): Promise<void> }
        await target.configureControl(input)
        return Response.json({ value: { configured: true } })
      } catch (error) { return Response.json({ error: String(error) }, { status: 400 }) }
    }
    if (path === '/hand-ready') {
      try {
        const target = env.AGENTS.get(env.AGENTS.idFromName(new URL(request.url).searchParams.get('session')!)) as unknown as { readyHand(): Promise<boolean> }
        return Response.json(await target.readyHand())
      } catch (error) { return Response.json({ error: String(error) }, { status: 400 }) }
    }
    if (path.startsWith('/hand/')) return env.AGENTS.get(env.AGENTS.idFromName(path.slice('/hand/'.length))).fetch(request)
    if (path === '/hand-control') {
      try {
        const input = await request.json() as { binding: { session: string }; workbench: unknown; expires: number }
        const stub = env.AGENTS.get(env.AGENTS.idFromName(input.binding.session)) as unknown as { handControl(input: unknown): Promise<unknown> }
        return Response.json({ value: await stub.handControl(input) })
      } catch (error) { return Response.json({ error: String(error) }, { status: 400 }) }
    }
    if (new URL(request.url).pathname === '/history-probe') {
      try {
        const input = await request.json() as { target: string; read: unknown }
        const target = env.AGENTS.get(env.AGENTS.idFromName(input.target)) as unknown as { readHistory(read: unknown): Promise<unknown> }
        return Response.json({ value: await target.readHistory(input.read) })
      } catch (error) {
        return Response.json({ error: String(error) }, { status: 400 })
      }
    }
    if (new URL(request.url).pathname !== '/inference') return commands.fetch(request, env)
    try {
      const input = await request.json() as Run
      const stub = env.AGENTS.get(env.AGENTS.idFromName(input.session)) as unknown as { run(input: Run): Promise<unknown> }
      return Response.json(await stub.run(input))
    } catch (error) {
      return Response.json({ error: String(error) }, { status: 400 })
    }
  },
}
