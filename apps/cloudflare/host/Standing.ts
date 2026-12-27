import * as Host from './Host.ts'
import * as Feeds from './Feeds.ts'
import * as Model from './Model.ts'
import * as SourceTurn from './SourceTurn.ts'

export type Identity = Host.Member & { assignment: string }

export async function plan(env: Host.Env, binding: { session: string; context: {scope: { principal: string; project: string }} }, plan: unknown) {
  const { principal, project } = binding.context.scope
  const host = { project, reader: Feeds.reader(env), execution: { provider: env.MODEL_PROVIDER, model: env.MODEL },
    timeout_ms: Host.chatPolicy.timeout_ms, request_bytes: Host.chatPolicy.request_bytes, max_tokens: Model.configuration(env).max_tokens }
  const response = await Host.deskReply(Host.organization(env).desk({ policy: Host.deskPolicy(env), principal, automatic: Host.taskMember,
    request: { kind: 'standing_plan', session: binding.session, host, plan } }))
  if (!('ok' in response)) throw new Error('Preview refused. Check the confirmed time zone, approved procedure, current revision and account access.')
  return response.ok
}

function bind(env: Host.Env, identity: Identity): ReturnType<typeof SourceTurn.bind> {
  const { principal, project, assignment } = identity
  return async function command<T = SourceTurn.Reply>(command: { op: string; control?: unknown; [key: string]: unknown }): Promise<T> {
    const operation = (command.control as { op?: string } | null)?.op
    const needsReader = command.op !== 'fail' && (command.op !== 'control' || operation === 'approve' || operation === 'preview')
    const host = { project, reader: needsReader ? Feeds.reader(env) : undefined,
      execution: { provider: env.MODEL_PROVIDER, model: env.MODEL }, timeout_ms: Host.chatPolicy.timeout_ms,
      request_bytes: Host.chatPolicy.request_bytes, max_tokens: Model.configuration(env).max_tokens }
    const response = await Host.organization(env).desk({
      policy: Host.deskPolicy(env), principal, automatic: Host.taskMember,
      request: { kind: 'standing', assignment, host, command },
    })
    if (!('ok' in response)) {
      if (response.denied && command.op === 'poll') return { status: 'blocked', alarm_ms: null } as T
      throw new Error('Standing assignment refused')
    }
    return response.ok as T
  }
}

export async function control(storage: DurableObjectStorage, env: Host.Env, identity: Identity, control: unknown) {
  const command = bind(env, identity)
  const op = (control as { op?: string } | null)?.op
  const input = { op: 'control', control }
  if (op !== 'approve' && op !== 'pause' && op !== 'revoke') return command(input)
  await storage.put('standing', identity)
  const schedule = await SourceTurn.arm(storage, 'standingAlarm')
  return schedule(await command(input))
}

export async function alarm(storage: DurableObjectStorage, env: Host.Env, identity: Identity) {
  const members = JSON.parse(env.MEMBERS || '{}') as Record<string, Host.Member>
  const enabled = identity.principal === Host.taskMember ? identity.project === env.OWNER_PROJECT
    : Object.values(members).some(m => m?.principal === identity.principal && m?.project === identity.project)
  if (!enabled) return
  const command = bind(env, identity)
  const schedule = await SourceTurn.arm(storage, 'standingAlarm')
  const reply = await schedule(await command({ op: 'poll' }))
  if (reply.work) await schedule(await SourceTurn.run(storage, env, command, reply))
}
