import * as Host from './Host.ts'
import * as SourceTurn from './SourceTurn.ts'
import * as GitHub from './GitHub.ts'
import * as Feeds from './Feeds.ts'

export async function control(storage: DurableObjectStorage, env: Host.Env, control: unknown) {
  const command = SourceTurn.bind(env, 'attention', Host.taskMember)
  const input = { op: 'control', control }
  if ((control as { op?: unknown } | null)?.op === 'read') return command(input)
  const schedule = await SourceTurn.arm(storage, 'attention')
  return schedule(await command(input))
}

export async function alarm(storage: DurableObjectStorage, env: Host.Env) {
  const command = SourceTurn.bind(env, 'attention', Host.taskMember)
  const schedule = await SourceTurn.arm(storage, 'attention')
  const automatic = await storage.get('attentionDefault') === 'on'
  const reply = await schedule(await command({ op: automatic ? 'poll_default' : 'poll' }))
  if (reply.work) await schedule(await SourceTurn.run(storage, env, command, reply))
}

type Health = { catalog: { status: string; pin?: unknown; accounts?: { id: string; configuration: string; status: string }[] } }

function source(env: Host.Env) {
  try {
    const issues = GitHub.source(env) as { account?: string; repository?: string } | undefined
    if (env.ATTENTION_READER) return { kind: Feeds.reader(env) ? 'reader' : 'invalid' }
    if (issues && typeof issues.account === 'string' && typeof issues.repository === 'string')
      return { kind: 'github', account: issues.account, repository: issues.repository }
    return { kind: env.GITHUB_ISSUES ? 'invalid' : 'missing' }
  } catch { return { kind: 'invalid' } }
}

export async function setup(storage: DurableObjectStorage, env: Host.Env) {
  const mode = await storage.get<'on' | 'explicit' | 'paused'>('attentionDefault')
  return { source: source(env), automatic: mode !== 'paused' && mode !== 'explicit', model: env.MODEL, defaults: Host.attentionPolicy }
}

/** The owner's catalog, installed from the configured source when none is recorded yet. A recorded catalog is never replaced. */
export async function catalog(env: Host.Env, principal = Host.taskMember, install = true): Promise<Health['catalog'] | null> {
  const github = GitHub.source(env)
  if (!github && !env.ATTENTION_READER) return null
  const organization = Host.organization(env), scope = Host.owner(env), execution = { provider: env.MODEL_PROVIDER, model: env.MODEL }
  const team = async (operation: unknown) => {
    const reply = await organization.team({ policy: Host.teamPolicy(env), principal, automatic: Host.taskMember, request: { kind: 'operation', operation } })
    if (!('ok' in reply)) throw new Error(reply.error)
    return reply.ok
  }
  await organization.execute({ op: 'initialize', owner: scope })
  let health = await team({ op: 'host_health' }) as Health
  if (!install || principal !== scope.principal || health.catalog.status !== 'unconfigured') return health.catalog
  const installed = env.ATTENTION_READER
    ? await organization.execute({ op: 'attention_catalog', scope, execution,
      registry: JSON.parse((await Feeds.read(env, '/catalog', { scope }, AbortSignal.timeout(Host.chatPolicy.timeout_ms))).body) })
    : await organization.execute({ op: 'github_catalog', scope, source: github, execution })
  await team({ op: 'catalog_replace', expected: null, catalog: installed })
  health = await team({ op: 'host_health' }) as Health
  return health.catalog
}

/** Scheduled attention runs by default once a GitHub Issues or account reader source is configured. A finished, exhausted
 * series from an older host can be picked up once. An explicit enable or pause
 * through the API replaces the default. */
export async function byDefault(storage: DurableObjectStorage, env: Host.Env, changed = false) {
  if (!GitHub.source(env) && !env.ATTENTION_READER) return
  const mode = await storage.get<'on' | 'explicit' | 'paused'>('attentionDefault')
  if (mode === 'explicit' || mode === 'paused') return
  const now = Date.now(), checked = await storage.get<number>('attentionDefaultChecked')
  if (!changed && checked !== undefined && now - checked < Host.attentionRecheckMs) return
  await storage.put('attentionDefaultChecked', now)
  const recorded = await catalog(env)
  if (recorded?.status !== 'recorded') return
  const state = await control(storage, env, { op: 'read' }) as { status: string; revision: number; last?: { reason?: string } }
  const stoppedReader = mode === 'on' && state.last?.reason === 'reader_unavailable'
  if (state.status === 'scheduled' || state.status === 'running' || (!changed && state.status === 'incomplete' && !stoppedReader)) return
  const accounts = (recorded.accounts ?? []).filter(account => account.status === 'available').map(account => ({ account: account.id }))
  // The account reader feeds the briefing too; the legacy issue listing has no feed selection.
  const feeds = env.ATTENTION_READER ? { feeds: { briefing: true, accounts } } : {}
  if (env.ATTENTION_READER && !accounts.length) return
  if (await storage.get('attentionDefault') !== mode) return
  await control(storage, env, { op: 'enable', revision: state.revision, pin: recorded.pin, policy: { ...Host.attentionPolicy, ...feeds } })
  await storage.put('attentionDefault', 'on')
}

export async function remember(storage: DurableObjectStorage, control: unknown) {
  const op = (control as { op?: unknown } | null)?.op
  if (op === 'enable' || op === 'pause') await storage.put('attentionDefault', op === 'pause' ? 'paused' : 'explicit')
}
