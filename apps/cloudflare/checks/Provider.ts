const enc = new TextEncoder()
const sse = (events: [string, unknown][]) =>
  new Response(
    enc.encode(
      events.map(([e, d]) => 'event: ' + e + '\ndata: ' + JSON.stringify(d) + '\n\n').join(''),
    ),
    { headers: { 'content-type': 'text/event-stream' } },
  )
let step = 0
export function response(code: { name: string; input: unknown } | null, provider = 'claude', answer = 'ok', s = step++, tokens = 8) {
  const tool = code !== null
  if (provider === 'antigravity') {
    const part = code ? { functionCall: { name: code.name, args: code.input } } : { text: answer }
    return sse([['message', { candidates: [{ content: { role: 'model', parts: [part] }, finishReason: 'STOP' }], usageMetadata: { promptTokenCount: 8, candidatesTokenCount: 4, totalTokenCount: 12 }, modelVersion: 'gemini-4-neon' }]])
  }
  if (provider === 'codex' || provider === 'pi') {
    const item = code
      ? provider === 'codex' && code.name === 'exec'
        ? { type: 'custom_tool_call', id: 'fc' + s, call_id: 't' + s, name: code.name, input: (code.input as { code: string }).code }
        : { type: 'function_call', id: 'fc' + s, call_id: 't' + s, name: code.name, arguments: JSON.stringify(code.input) }
      : { type: 'message', role: 'assistant', content: [{ type: 'output_text', text: answer }] }
    const events: [string, unknown][] = [['response.created', { type: 'response.created', response: { id: 'r' + s, model: 'gpt-6.2-astra' } }]]
    if (!code) events.push(['response.output_text.delta', { type: 'response.output_text.delta', delta: answer }])
    events.push(['response.output_item.done', { type: 'response.output_item.done', item }])
    events.push(['response.completed', { type: 'response.completed', response: { id: 'r' + s, model: 'gpt-6.2-astra', status: 'completed', usage: { input_tokens: 8, output_tokens: 4 } } }])
    return sse(events)
  }
  const block = tool
    ? [
        { type: 'tool_use', id: 't' + s, name: code.name, input: {} },
        { type: 'input_json_delta', partial_json: JSON.stringify(code.input) },
      ]
    : [
        { type: 'text', text: '' },
        { type: 'text_delta', text: answer },
      ]
  return sse([
    [
      'message_start',
      {
        type: 'message_start',
        message: {
          id: 'm' + s,
          type: 'message',
          role: 'assistant',
          model: 'claude-haiku-5-5',
          content: [],
          stop_reason: null,
          stop_sequence: null,
          usage: { input_tokens: tokens, output_tokens: 0 },
        },
      },
    ],
    ['content_block_start', { type: 'content_block_start', index: 0, content_block: block[0] }],
    ['content_block_delta', { type: 'content_block_delta', index: 0, delta: block[1] }],
    ['content_block_stop', { type: 'content_block_stop', index: 0 }],
    [
      'message_delta',
      {
        type: 'message_delta',
        delta: { stop_reason: tool ? 'tool_use' : 'end_turn', stop_sequence: null },
        usage: { output_tokens: 4 },
      },
    ],
    ['message_stop', { type: 'message_stop' }],
  ])
}

/** A Claude server-side compaction answer. */
export function compaction(summary: string, tokens: number) {
  return sse([
    ['message_start', { type: 'message_start', message: { id: 'm-compaction', type: 'message', role: 'assistant', model: 'claude-haiku-5-5', content: [], stop_reason: null, stop_sequence: null, usage: { input_tokens: tokens, output_tokens: 0 } } }],
    ['content_block_start', { type: 'content_block_start', index: 0, content_block: { type: 'compaction', content: summary, signature: 'fixture' } }],
    ['content_block_stop', { type: 'content_block_stop', index: 0 }],
    ['message_delta', { type: 'message_delta', delta: { stop_reason: 'compaction', stop_sequence: null }, usage: { output_tokens: 1 } }],
    ['message_stop', { type: 'message_stop' }],
  ])
}
