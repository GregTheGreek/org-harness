import type * as Hand from './Hand.ts'
import type * as Contracts from '../../../output/cloudflare-sdk/Contracts.js'

export type Scope = { organization: string; principal: string; project: string }

export type HistoryRead = { target_session: string; read: unknown }

type ToolResult = { success: boolean; output: unknown }
type ToolReply = ToolResult | { history_read: HistoryRead }

export type Organization = { execute(command: unknown): Promise<unknown> }

type Manifest = {
  binding: { session: string; context: { scope: Scope } }
  policy_hooks: { turn_start: boolean; before_tool: boolean; turn_stop: boolean }
  catalog_execution?: { provider: string; model: string } | null
  project_instructions: string
  tools: Contracts.HostTool[]
}

export async function connect(options: connect.Options): Promise<connect.ReturnType> {
  const scope = { ...options.scope }
  const session = options.session
  const execute = async (command: unknown, signal?: AbortSignal): Promise<unknown> => {
    signal?.throwIfAborted()
    const value = await options.organization.execute({ op: 'session', scope, session, command, ...(options.history ? { history: true } : {}) })
    signal?.throwIfAborted()
    return value
  }
  const manifest = await execute({ op: 'manifest' }, options.signal) as Manifest
  if (manifest.binding.session !== session ||
      manifest.binding.context.scope.organization !== scope.organization ||
      manifest.binding.context.scope.principal !== scope.principal ||
      manifest.binding.context.scope.project !== scope.project)
    throw new Error('organization session authority does not match')

  if (manifest.policy_hooks?.turn_start !== true || manifest.policy_hooks?.before_tool !== true)
    throw new Error('organization manifest does not provide required loop guards')

  if (options.history) await options.history.bind(manifest.binding)
  options.signal?.throwIfAborted()

  if (options.hand) await options.hand.bind(manifest.binding)
  const remote = options.hand ? await options.hand.remote(options.provider ?? '') : undefined
  options.signal?.throwIfAborted()
  if (remote?.tools.some(tool => manifest.tools.some(existing => existing.name === tool.name)))
    throw new Error('brain and hand tool names must be distinct')

  if (manifest.catalog_execution) {
    const result = await execute({ op: 'installation', provider: options.provider ?? '', model: options.model ?? '', tools: [...manifest.tools, ...(remote?.tools ?? [])] }, options.signal) as { authorized?: boolean }
    if (result.authorized !== true) throw new Error('Installed catalog authority was not confirmed')
  }

  return {
    configuration: { session_id: session, tools: [...manifest.tools, ...(remote?.tools ?? [])], ...(remote?.configuration ?? {}) },
    options: {
      ...(remote ? { remote } : {}),
      instructions: [manifest.project_instructions, remote?.instructions].filter(Boolean).join('\n\n'),
      loopGuard: async (invocation, signal) =>
        await execute({ op: 'guard', invocation }, signal) as Contracts.GuardDecision,
      tools: {
        call: async (name, input, signal, context) => {
          const reply = await execute({ op: 'tool', root_session_id: session, context, name, input }, signal) as ToolReply
          let result: ToolResult
          if ('history_read' in reply) {
            if (!options.history) throw new Error('history transport is not installed')
            const read = reply.history_read
            result = await options.history.read(read, signal)
            const authorization = await execute({ op: 'history_validate', read: read.read }, signal) as { authorized?: boolean }
            if (authorization.authorized !== true) throw new Error('history authorization was not confirmed')
          } else result = reply
          if (!result.success) throw new Error(typeof result.output === 'string' ? result.output : JSON.stringify(result.output))
          return result.output
        },
      },
    },
  }
}

export declare namespace connect {
  type Options = {
    organization: Organization
    provider?: string
    model?: string
    hand?: Pick<Hand.create.ReturnType, 'bind' | 'remote'>
    history?: {
      bind(binding: unknown): Promise<void>
      read(request: HistoryRead, signal: AbortSignal): Promise<{ success: boolean; output: unknown }>
    }
    scope: Scope
    session: string
    signal?: AbortSignal
  }
  type ReturnType = {
    configuration: Pick<Contracts.AgentConfiguration, 'session_id' | 'tools'> & Hand.Configuration
    options: Pick<Contracts.RuntimeOptions, 'loopGuard' | 'instructions' | 'tools' | 'remote'>
  }
}
