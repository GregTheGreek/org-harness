import type { Contracts } from 'nanocode-ts'

export const hostToolsOnly = { web_search: false, workspace_tools: 'none' } as const

export type ProviderDispatch = (...args: [...Parameters<Contracts.RuntimeOptions['dispatch']>, beforePhysicalDispatch: () => Promise<void>]) => ReturnType<Contracts.RuntimeOptions['dispatch']>

export function configuration(configuration: Contracts.AgentConfiguration, session: string): Contracts.AgentConfiguration {
  return { ...configuration, scope: session, session_id: session,
    subagents: false, codesign: false, code_mode: false, host_cells: false,
    claude_orchestration: 'direct', codex_orchestration: 'direct', headless: configuration.provider === 'codex' }
}

export function dispatch(options: dispatch.Options): Contracts.RuntimeOptions['dispatch'] {
  return async (request, signal, timing) => {
    await options.check()
    const history = !request.subagent && (request.provider === 'claude' || request.provider === 'codex') ? options.history : undefined
    if (history && !(request.body instanceof Uint8Array)) {
      const body = new Uint8Array(await new Response(request.body).arrayBuffer())
      request = { ...request, body, length: body.length }
    }
    let serverSummary = false
    const fit = (rejected?: number) => {
      if (!history || !(request.body instanceof Uint8Array)) return
      const wire = JSON.parse(new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(request.body))
      const claude = request.provider === 'claude'
      const field = claude ? 'messages' : 'input'
      const items: WireItem[] = wire[field]
      if (Array.isArray(items)) {
        // Only an explicit summary request is safe to retry here. Ordinary model
        // calls (including tool selection) belong to the native loop.
        serverSummary = claude && wire.compaction?.type === 'summarize'
        if (rejected !== undefined && !serverSummary && (claude || !items.some(item => item.type === 'compaction_trigger'))) return
        const text = 'Earlier conversation omitted to fit this request. Check receipts before acting. Do not repeat uncertain work.'
        const notice = claude ? { role: 'user', content: [{ type: 'text', text }] }
          : { type: 'message', role: 'user', content: [{ type: 'input_text', text }] }
        const encoder = new TextEncoder()
        const size = (value: unknown) => encoder.encode(JSON.stringify(value)).length + 1 // include the array separator
        const shortened = new Map<number, WireItem>()
        const prompt = history.prompt
        const output = '[Older tool result omitted for space. Check receipts before acting.]'
        const layout = items.map((item, index) => {
          const parts = Array.isArray(item.content) ? item.content : []
          const result = parts.some(part => part.type === 'tool_result')
          if (result) shortened.set(index, { ...item, content: parts.map(part => part.type === 'tool_result' ? { ...part, content: output } : part) })
          if (item.type === 'function_call_output' || item.type === 'custom_tool_call_output') shortened.set(index, { ...item, output })
          const bytes = size(item)
          const saving = shortened.has(index) ? Math.max(0, bytes - size(shortened.get(index))) : 0
          // Codex puts its tool definitions and instructions inside input. Only msg_host_ developer
          // messages belong to individual turns. Claude puts most of its prefix outside messages.
          let kind = 'other'
          if (item.role === 'system' || (item.role === 'developer' && !item.id?.startsWith('msg_host_')) ||
              item.type === 'compaction' || parts.some(part => part.type === 'compaction') ||
              (!claude && parts[0]?.text?.startsWith('# AGENTS.md instructions for '))) kind = 'fixed'
          else if (item.type === 'function_call' || item.type === 'custom_tool_call' || parts.some(part => part.type === 'tool_use')) kind = 'call'
          else if (item.role === 'assistant' && parts.some(part => part.type === 'text' || part.type === 'output_text')) kind = 'answer'
          else if (item.role === 'user' && !result) {
            const current = parts.some(part => prompt ? part.text === prompt : part.type === 'image' || part.type === 'input_image')
            kind = current ? 'prompt' : 'user'
          }
          return { kind, bytes, saving }
        })
        const plan = history.fit({ bytes: request.length, rejected, notice: size(notice), items: layout })
        if (plan && (plan.omit.length || plan.shorten.length)) {
          const omit = new Set(plan.omit)
          for (const i of plan.shorten) items[i] = shortened.get(i)!
          wire[field] = items.filter((_, i) => !omit.has(i))
          if (plan.omit.length) wire[field].splice(plan.omit[0], 0, notice)
          const body = encoder.encode(JSON.stringify(wire))
          return { ...request, body, length: body.length }
        }
      }
    }
    const send = async (outgoing: typeof request) => {
      const refusal = await options.charge(outgoing.length)
      if (refusal instanceof Response) return { refusal }
      const response = await options.send(outgoing, AbortSignal.any([signal, options.signal]), timing, options.check)
      try { await options.check(); return { response } }
      catch (error) { await response.body?.cancel(); throw error }
    }
    const first = history && request.length > history.limit ? fit() ?? request : request
    let result = await send(first)
    if (result.refusal) return result.refusal
    if (history && (result.response.status === 400 || result.response.status === 413)) {
      const smaller = fit(first.length)
      if (smaller && smaller.length < first.length) {
        await result.response.body?.cancel()
        console.warn('Retrying rejected summary:', request.provider, result.response.status, first.length, smaller.length)
        result = await send(smaller)
        if (result.refusal) return result.refusal
      }
      // A bare refusal lacks the error type Claude uses to switch from the
      // summarize API to its tool-free text summary. Preserve the HTTP status.
      if (serverSummary && (result.response.status === 400 || result.response.status === 413)) {
        await result.response.body?.cancel()
        return Response.json({ type: 'error', error: { type: 'invalid_request_error', message: 'Server summary request refused.' } }, { status: result.response.status })
      }
    }
    if (options.history && !request.subagent && result.response.status === 413) return options.history.refused(result.response)
    return result.response
  }
}

type WireItem = { type?: string; role?: string; id?: string; content?: { type: string; text?: string }[]; output?: string }

export declare namespace dispatch {
  type Options = {
    send: ProviderDispatch
    signal: AbortSignal
    check(): Promise<void>
    history?: {
      limit: number
      prompt: string
      refused(response: Response): Promise<Response>
      fit(layout: object): { omit: number[]; shorten: number[] } | null
    }
    /** A refusal response goes back to the native loop without sending the request. */
    charge(bytes: number): unknown
  }
}
