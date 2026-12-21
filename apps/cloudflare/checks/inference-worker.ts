import { DurableObject } from 'cloudflare:workers'
import agent from './agent.wasm'
import organizationModule from './organization.wasm'
import * as History from '../src/History.ts'
import * as AgentRuntime from '../../../output/cloudflare-sdk/AgentRuntime.js'
import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Session from '../src/Session.ts'
import * as Provider from './Provider.ts'
import commands from './worker.ts'
export { OrganizationObject, SmallObject } from './worker.ts'

type Env = { ORGANIZATIONS: DurableObjectNamespace; SMALL: DurableObjectNamespace; AGENTS: DurableObjectNamespace }
type Run = { provider?: 'claude' | 'codex' | 'antigravity' | 'pi'; scope: Session.Scope; session: string; id: string; prompt: string; steps: ({ name: string; input: unknown } | null)[]; revokeAfterHistoryRead?: { scope: Session.Scope; revision: number; principal: string }; revokeBeforeTool?: { scope: Session.Scope; revision: number; principal: string } }

export class AgentObject extends DurableObject<Env> {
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
    const connection = await Session.connect({ organization, scope: input.scope, session: input.session, history: {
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
      codex_orchestration: 'direct',
      headless: provider === 'codex',
      codesign: false,
      subscription: false,
      endpoint: 'https://scripted.invalid',
      code_mode: false,
      claude_orchestration: 'direct',
      subagents: false,
    }, {
      ...connection.options,
      loopGuard: async (invocation, signal) => {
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

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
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
