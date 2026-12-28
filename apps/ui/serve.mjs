// Local preview: serves this folder and forwards POST /api to a running local server.
// Usage: node apps/ui/serve.mjs [STATE_DIR] [PORT]. The server stays headless; this file is only a dev server.
import http from 'node:http'
import { existsSync } from 'node:fs'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

if (!process.argv[2] && existsSync('output/local') && existsSync('output/desk'))
  throw new Error('Multiple local workspaces found. Pass a state directory explicitly.')
const state = process.argv[2] || (existsSync('output/desk') ? 'output/desk' : 'output/local')
const port = Number(process.argv[3] || 8790)
const server = new URL((await readFile(join(state, 'local-url.txt'), 'utf8')).trim())
const files = { '/': ['index.html', 'text/html'], '/app.js': ['app.js', 'text/javascript'], '/style.css': ['style.css', 'text/css'],
  '/workflows.js': ['workflows.js', 'text/javascript'], '/workflows.css': ['workflows.css', 'text/css'],
  '/memories.js': ['memories.js', 'text/javascript'], '/memories.css': ['memories.css', 'text/css'],
  '/decisions.js': ['decisions.js', 'text/javascript'],
  '/heartbeat.js': ['heartbeat.js', 'text/javascript'], '/heartbeat.css': ['heartbeat.css', 'text/css'],
  '/threads.js': ['threads.js', 'text/javascript'], '/threads.css': ['threads.css', 'text/css'],
  '/activity.js': ['activity.js', 'text/javascript'], '/activity.css': ['activity.css', 'text/css'] }
const origin = `http://127.0.0.1:${port}`

http.createServer(async (request, response) => {
  // A chat link (/?chat=ID or /?space=ID) loads the same page; the client reads the query.
  const path = new URL(request.url, origin).pathname
  if (request.method === 'POST' && path === '/api') {
    // Same check the server makes, applied to this origin, then the request goes out as the server's own origin.
    if (request.headers.origin && request.headers.origin !== origin) { response.writeHead(403).end(); return }
    const headers = { 'content-type': request.headers['content-type'] || '', ...(request.headers.authorization ? { authorization: request.headers.authorization } : {}) }
    const upstream = http.request({ host: server.hostname, port: server.port, path: '/api', method: 'POST', headers }, reply => {
      response.writeHead(reply.statusCode, { 'content-type': reply.headers['content-type'] || 'application/json', 'cache-control': 'no-store' })
      reply.pipe(response)
    })
    upstream.on('error', () => { response.writeHead(502, { 'content-type': 'application/json' }).end('{"error":"The server is unreachable."}') })
    request.pipe(upstream)
    return
  }
  const file = request.method === 'GET' && Object.hasOwn(files, path) && files[path]
  if (!file) { response.writeHead(404).end(); return }
  response.writeHead(200, { 'content-type': `${file[1]}; charset=utf-8`, 'cache-control': 'no-store', 'x-content-type-options': 'nosniff',
    'content-security-policy': "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'" })
  response.end(await readFile(new URL(file[0], import.meta.url)))
}).listen(port, '127.0.0.1', () => process.stdout.write(`Chat UI: ${origin}/${server.hash}\nKeep this URL private; it carries the server credential.\n`))
