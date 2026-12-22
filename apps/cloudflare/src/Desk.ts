import type * as Chat from './Chat.ts'

export function create<E, Principal, Command = Chat.Command>(options: create.Options<E, Principal, Command>) {
  return {
    async fetch(request: Request, env: E): Promise<Response> {
      const url = new URL(request.url)
      const headers = { 'cache-control': 'no-store', 'referrer-policy': 'no-referrer', 'x-content-type-options': 'nosniff',
        'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'" }
      const reply = (status: number, value: unknown) => Response.json(value, { status, headers })
      if (url.protocol !== 'https:' && !(url.protocol === 'http:' && ['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname)))
        return reply(403, { error: 'HTTPS required outside loopback development' })
      if (url.search || url.hash) return reply(400, { error: 'Query parameters are not accepted' })
      if (request.method === 'GET') {
        const file = url.pathname.split('/').at(-1)
        const asset = file === '' ? ['text/html', options.assets.html] : file === 'app.js' ? ['text/javascript', options.assets.script] : file === 'style.css' ? ['text/css', options.assets.style] : null
        if (!asset) return reply(404, { error: 'Not found' })
        return new Response(asset[1], { headers: { ...headers, 'content-type': asset[0]! } })
      }
      if (request.method !== 'POST' || !url.pathname.endsWith('/api')) return reply(405, { error: 'POST to the desk API required' })
      const origin = request.headers.get('origin')
      const site = request.headers.get('sec-fetch-site')
      if ((origin !== null && origin !== url.origin) || (site !== null && site !== 'same-origin') || request.headers.has('cookie'))
        return reply(403, { error: 'Same-origin bearer authentication required' })
      if (request.headers.get('content-type') !== 'application/json') return reply(415, { error: 'JSON required' })
      if (!request.headers.get('authorization')?.startsWith('Bearer ')) return reply(401, { error: 'Host credential required' })
      let principal: Principal | null
      try { principal = await options.authenticate(request, env) }
      catch { return reply(503, { error: 'Authentication unavailable' }) }
      if (principal === null) return reply(401, { error: 'Host credential expired or revoked' })
      const limit = options.requestBytes(env)
      if (!Number.isSafeInteger(limit) || limit <= 0) return reply(503, { error: 'Invalid request policy' })
      const reader = request.body?.getReader()
      if (!reader) return reply(400, { error: 'Command required' })
      let text = ''
      try {
        let bytes = 0
        const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: false })
        for (;;) {
          const next = await reader.read()
          if (next.done) break
          bytes += next.value.byteLength
          if (bytes > limit) { await reader.cancel(); return reply(413, { error: 'Message exceeds host byte policy' }) }
          text += decoder.decode(next.value, { stream: true })
        }
        text += decoder.decode()
      } catch { return reply(400, { error: 'Invalid message encoding' }) }
      let command: Command
      try { command = JSON.parse(text) as Command }
      catch { return reply(400, { error: 'Invalid message JSON' }) }
      try {
        const target = await options.target(principal, request, env)
        if (!target) return reply(403, { error: 'No access to this private conversation' })
        return reply(200, await target.control(command))
      } catch {
        return reply(409, { error: 'Request refused or outcome uncertain. Refresh before retrying; review interruptions before continuing.' })
      }
    },
  }
}

export declare namespace create {
  type Options<E, Principal, Command = Chat.Command> = {
    assets: { html: string; script: string; style: string }
    authenticate(request: Request, env: E): Principal | null | Promise<Principal | null>
    target(principal: Principal, request: Request, env: E): { control(command: Command): Promise<unknown> } | null | Promise<{ control(command: Command): Promise<unknown> } | null>
    requestBytes(env: E): number
  }
}
