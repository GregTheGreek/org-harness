import organizationModule from './organization.wasm'
import * as Body from '../src/Body.ts'
import * as Engine from '../src/Engine.ts'
import type * as Session from '../src/Session.ts'
import * as Host from './Host.ts'

export function source(env: Host.Env): unknown {
  if (!env.GITHUB_ISSUES || !env.GITHUB_ISSUES_TOKEN) return undefined
  try { return JSON.parse(env.GITHUB_ISSUES) }
  catch { throw new Error('Invalid GitHub Issues configuration') }
}

export function connection(env: Host.Env, storage: DurableObjectStorage): Pick<Session.connect.Options, 'github'> {
  const route = source(env)
  if (!route) return {}
  const { execute } = Engine.bind({ module: organizationModule, storage, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes }, 'github')
  return { github: {
    source: route,
    propose: (principal, command) => correction(env, principal, command),
    async read(read, previous, signal) {
      const query = execute({ op: 'request', read, previous })
      const { status, body } = await fetchPage(env, query, signal)
      return execute({ op: 'project', read, status, body }) as { success: boolean; output: unknown; continuation?: unknown }
    },
  } }
}

export async function fetchPage(env: Host.Env, query: unknown, signal: AbortSignal) {
  signal.throwIfAborted()
  let status = 0, body = ''
  try {
    const response = await fetch(new Request('https://api.github.com/graphql', {
      method: 'POST', redirect: 'manual', signal, cache: 'no-store',
      headers: { authorization: 'Bearer ' + env.GITHUB_ISSUES_TOKEN, 'content-type': 'application/json', 'user-agent': 'remorse' },
      body: JSON.stringify(query),
    }))
    status = response.status
    if (status === 200) {
      const result = await Body.read(response, { limit: Host.limits.request_bytes, tooLarge: 'oversized', invalid: 'invalid' })
      if ('text' in result) body = result.text
      else status = result.status
    } else await response.body?.cancel()
  } catch { status = 0 }
  signal.throwIfAborted()
  return { status, body }
}

async function correction(env: Host.Env, principal: string, command: unknown) {
  const host = { source: source(env) ?? null, execution: { provider: env.MODEL_PROVIDER, model: env.MODEL }, timeout_ms: Host.chatPolicy.timeout_ms }
  const reply = await Host.organization(env).team({ policy: Host.teamPolicy(env), principal, automatic: Host.taskMember,
    request: { kind: 'source_correction', host, command } })
  if (!('ok' in reply)) throw new Error('Correction refused. Check current evidence, learning consent and pending review.')
  return reply.ok
}

export async function review(env: Host.Env, principal: string, control: unknown, signal: AbortSignal) {
  const reply = await correction(env, principal, { op: 'control', control }) as { query?: unknown }
  if (!reply.query) return reply
  const page = await fetchPage(env, reply.query, AbortSignal.any([signal, AbortSignal.timeout(Host.chatPolicy.timeout_ms)]))
  signal.throwIfAborted()
  return correction(env, principal, { op: 'verified', control, ...page })
}
