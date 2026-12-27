import * as Body from '../src/Body.ts'
import * as Host from './Host.ts'

export function reader(env: Host.Env) {
  if (!env.ATTENTION_READER || !env.ATTENTION_READER_TOKEN) return undefined
  const url = new URL(env.ATTENTION_READER)
  if (url.protocol !== 'https:' || url.origin !== env.ATTENTION_READER) throw new Error('Expected an HTTPS reader origin')
  return url.origin
}

async function request(env: Host.Env, path: '/catalog' | '/page', query: unknown, signal: AbortSignal) {
  const origin = reader(env)
  if (!origin) throw new Error('Attention reader unavailable')
  return fetch(new Request(origin + path, {
    method: 'POST', redirect: 'manual', signal, cache: 'no-store',
    headers: { authorization: 'Bearer ' + env.ATTENTION_READER_TOKEN, 'content-type': 'application/json' },
    body: JSON.stringify(query),
  }))
}

export async function discover(env: Host.Env, query: unknown, signal: AbortSignal) {
  const response = await request(env, '/catalog', query, signal).catch(() => null)
  signal.throwIfAborted()
  if (!response) return { status: null, body: '' }
  if (response.status !== 200) {
    await response.body?.cancel()
    return { status: response.status, body: '' }
  }
  const result = await Body.read(response, { limit: Host.limits.request_bytes, tooLarge: 'oversized', invalid: 'invalid' })
  signal.throwIfAborted()
  return { status: response.status, body: 'text' in result ? result.text : '' }
}

export async function read(env: Host.Env, path: '/catalog' | '/page', query: unknown, signal: AbortSignal) {
  const response = await request(env, path, query, signal)
  if (response.status !== 200) {
    await response.body?.cancel()
    if (path === '/page' && !response.headers.has('retry-after')) return { status: response.status, body: '' }
    throw new Error('Attention reader refused')
  }
  const result = await Body.read(response, { limit: Host.limits.request_bytes, tooLarge: 'oversized', invalid: 'invalid' })
  signal.throwIfAborted()
  if (!('text' in result)) throw new Error('Invalid reader response')
  return { status: response.status, body: result.text }
}
