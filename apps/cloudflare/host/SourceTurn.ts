import * as Native from 'nanocode-ts/cloudflare/session'
import agentModule from './agent.wasm'
import * as Turn from '../src/Turn.ts'
import * as Engine from '../src/Engine.ts'
import organizationModule from './organization.wasm'
import * as Host from './Host.ts'
import * as GitHub from './GitHub.ts'
import * as Feeds from './Feeds.ts'
import * as Model from './Model.ts'

export type Target = { session: string; binding: string }
type Receipt = { target: Target; revision: number }
type Work = { attempt: string; deadline_ms: number } & (
  | { kind: 'read'; provider: 'catalog'; query: unknown; recheck: boolean }
  | { kind: 'read'; provider?: 'feed'; query: unknown; sweep?: unknown }
  | { kind: 'infer'; max_tokens?: number; recheck?: boolean; prompt: string; instructions: string; titles?: string[]; targets?: Target[] }
)
export type Reply = { revision: number; status: string; alarm_ms?: number | null; work?: Work | null }

export async function arm(storage: DurableObjectStorage, key: 'attention' | 'standingAlarm') {
  const ticket = crypto.randomUUID()
  await storage.transaction(async tx => {
    await tx.put(key, ticket)
    const current = await tx.getAlarm(), due = Date.now() + Host.taskRetryMs
    if (current === null || current > due) await tx.setAlarm(due)
  })
  return async (reply: Reply) => {
    await storage.transaction(async tx => {
      if (await tx.get(key) !== ticket) return
      if (reply.alarm_ms === undefined) throw new Error('Missing source turn deadline')
      if (reply.alarm_ms === null) await tx.deleteAlarm()
      else await tx.setAlarm(reply.alarm_ms)
    })
    return reply
  }
}

export function bind(env: Host.Env, kind: 'attention' | 'connection_learning', principal: string, sample?: { account: string; configuration: string }) {
  return async function command<T = Reply>(command: { op: string; control?: unknown; [key: string]: unknown }): Promise<T> {
    const control = (command.control as { op?: string } | null)?.op
    const needsSource = kind === 'attention' ? (control === undefined || control === 'enable') : control !== 'discard'
    const source = command.op !== 'fail' && needsSource ? GitHub.source(env) : undefined
    const reader = command.op !== 'fail' && needsSource ? Feeds.reader(env) : undefined
    const host = { source: source ?? null, reader, execution: { provider: env.MODEL_PROVIDER, model: env.MODEL }, timeout_ms: Host.chatPolicy.timeout_ms }
    const reply = await Host.organization(env).team({
      policy: Host.teamPolicy(env), principal, automatic: Host.taskMember,
      request: { kind, host, command: sample ? { op: 'sample', ...sample, command } : command },
    })
    if (!('ok' in reply)) throw new Error('Source turn refused')
    return reply.ok as T
  }
}

type Command = ReturnType<typeof bind>

async function step(storage: DurableObjectStorage, env: Host.Env, command: Command, work: Work, signal: AbortSignal) {
  const { attempt } = work
  const check = async () => {
    signal.throwIfAborted()
    const reply = await command<{ authorized?: boolean }>({ op: 'check', attempt })
    if (reply.authorized !== true) throw new Error('Source turn stopped')
    signal.throwIfAborted()
  }
  const read = async (page: Extract<Work, { kind: 'read' }>) => {
    await check()
    if (page.provider === 'catalog') {
      const response = await Feeds.discover(env, page.query, signal)
      return command({ op: 'feed_catalog', attempt, recheck: page.recheck, ...response })
    }
    const response = page.provider === 'feed'
      ? await Feeds.read(env, '/page', page.query, signal)
      : await GitHub.fetchPage(env, page.query, signal)
    return command({ op: page.provider === 'feed' ? 'feed_page' : 'page', attempt, ...(page.sweep ? { sweep: page.sweep } : {}), ...response })
  }
  if (work.kind === 'read') return read(work)
  await check()
  let prompt = work.prompt
  let recent: Receipt[] | undefined
  let idle = false
  if (work.targets) {
    const digests = []
    for (const target of work.targets) {
      signal.throwIfAborted()
      digests.push(await Host.session(env, target.session).attentionDigest(attempt, target))
    }
    const { execute } = Engine.bind({ storage, module: organizationModule, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes }, 'chat')
    const input = execute({ op: 'attention_prompt', prompt, targets: work.targets, digests }) as { prompt: string; recent: Receipt[]; idle: boolean }
    idle = input.idle
    prompt = input.prompt
    recent = input.recent
    await check()
  }
  const verify = async () => {
    for (const { target, revision } of recent ?? []) {
      signal.throwIfAborted()
      const answer = await Host.session(env, target.session).attentionDigest(attempt, target, revision) as { verified?: boolean }
      if (answer.verified !== true) throw new Error('Attention context changed')
    }
  }
  if (idle) {
    await verify()
    return command({ op: 'unchanged', attempt, recent })
  }
  const send = Model.dispatch(env)
  const report = await Native.run({
    module: agentModule, sql: Native.Sql.create(storage, { valueLimit: Host.sqlValueBytes }),
    session: attempt, request: attempt, metadata: {}, recover: null, prompt, signal, check,
    configuration: { ...Turn.configuration({ scope: attempt, session_id: attempt, ...Model.configuration(env, undefined, work.max_tokens) }, attempt), ...Turn.hostToolsOnly, tools: [] },
    runtime: {
      instructions: work.instructions,
      tools: { call: async () => { throw new Error('No source turn tools') } },
      dispatch: Turn.dispatch({ send: (request, abort, timing, before) => send(request, abort, timing, async () => {
        await verify()
        await before()
      }), signal, check, charge: async bytes => {
        const reply = await command({ op: 'dispatch', attempt, bytes, ...(recent ? { recent } : {}) })
        if (reply.status !== 'running') throw new Error('Dispatch refused')
      } }),
    },
  })
  if (work.recheck) {
    let reply = await command({ op: 'recheck', attempt })
    while (reply.work?.kind === 'read') reply = await read(reply.work)
    if (reply.status !== 'running') return reply
  }
  await verify()
  await check()
  return command({ op: 'finish', attempt, report, ...(work.titles ? { titles: work.titles } : {}) })
}

export async function run(storage: DurableObjectStorage, env: Host.Env, command: Command, reply: Reply) {
  if (!reply.work) return reply
  const { attempt, deadline_ms } = reply.work
  const abort = new AbortController()
  const timer = setTimeout(() => abort.abort(), deadline_ms - Date.now())
  try {
    while (reply.work) reply = await step(storage, env, command, reply.work, abort.signal)
  } catch {
    try { reply = await command({ op: 'fail', attempt }) }
    catch { reply = await command({ op: 'control', control: { op: 'read' } }) }
  } finally {
    clearTimeout(timer)
  }
  return reply
}
