import { Contracts } from 'nanocode-ts'
import * as Native from 'nanocode-ts/cloudflare/session'
import * as Turn from './Turn.ts'

export async function run(options: run.Options): Promise<string> {
  const { module, sql, configuration, instructions, prompt, signal, send, check } = options
  const session = Contracts.sessionUuid()
  const { endpoint, subscription, model, provider, thinking, max_tokens, codex_options, google, gateway, cloudflare_account_id } = configuration
  const isolated: Contracts.AgentConfiguration = {
    scope: session, session_id: session, endpoint, subscription, tools: [], web_search: false, workspace_tools: 'none',
    hedge: { cap_percent: 0 },
    ...('system' in instructions ? { instructions: instructions.system } : {}),
  }
  if (provider !== undefined) isolated.provider = provider
  if (model !== undefined) isolated.model = model
  if (thinking !== undefined) isolated.thinking = thinking
  if (max_tokens !== undefined) isolated.max_tokens = max_tokens
  if (codex_options !== undefined) isolated.codex_options = codex_options
  if (google !== undefined) isolated.google = google
  if (gateway !== undefined) isolated.gateway = gateway
  if (cloudflare_account_id !== undefined) isolated.cloudflare_account_id = cloudflare_account_id
  let attempted = false
  const report = await Native.run({
    module, sql, session, request: Contracts.sessionUuid(), metadata: {}, recover: null, prompt, signal, check,
    configuration: Turn.configuration(isolated, session),
    runtime: {
      ...('project' in instructions ? { instructions: instructions.project } : {}),
      tools: { call: async () => { throw new Error('No first pass tools') } },
      dispatch: Turn.dispatch({ send, signal, check, charge(bytes) {
        if (attempted) throw new Error('First pass budget exceeded')
        attempted = true
        return options.charge(bytes)
      } }),
    },
  })
  if (!report.ok) throw new Error('First pass did not complete')
  return report.ok.message ?? ''
}

export declare namespace run {
  type Options = Turn.dispatch.Options & {
    module: WebAssembly.Module
    sql: Contracts.SqlHost
    configuration: Omit<Contracts.AgentConfiguration, 'scope' | 'session_id'>
    instructions: { system: string } | { project: string }
    prompt: string
  }
}
