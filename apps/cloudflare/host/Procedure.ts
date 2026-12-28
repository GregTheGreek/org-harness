import * as Native from 'nanocode-ts/cloudflare/session'
import agentModule from './agent.wasm'
import * as Chat from '../src/Chat.ts'
import * as FirstPass from '../src/FirstPass.ts'
import type * as Engine from '../src/Engine.ts'
import * as Host from './Host.ts'
import * as Model from './Model.ts'

type Reply = {
  review: { revision: number }
  work?: { prompt: string; instructions: string }
  install?: unknown
  failed?: boolean
  checks?: unknown
}

export async function evidence(env: Host.Env, setup: Host.Setup, execute: Engine.create.ReturnType['execute'], read: unknown) {
  const { binding, provider, model } = setup
  const { scope } = binding.context
  const organization = Host.organization(env)
  const current = await organization.team({ policy: Host.teamPolicy(env), principal: scope.principal, automatic: Host.taskMember,
    request: { kind: 'operation', operation: { op: 'catalog_read' } } })
  if (!('ok' in current)) throw new Error('Catalog unavailable')
  await Chat.authorizeTurn(organization, execute, { scope, session: binding.session })
  return execute({ op: 'procedure_learning', binding, selection: { provider, model }, record: current.ok, step: { op: 'evidence', read } })
}

export async function run(storage: DurableObjectStorage, env: Host.Env, setup: Host.Setup, execute: Engine.create.ReturnType['execute'], command: unknown) {
  const { binding, provider, model } = setup
  const { scope } = binding.context
  const organization = Host.organization(env)
  const identity = { scope, session: binding.session }
  const team = async (operation: unknown) => {
    const result = await organization.team({ policy: Host.teamPolicy(env), principal: scope.principal, automatic: Host.taskMember,
      request: { kind: 'operation', operation } })
    if (!('ok' in result)) throw new Error('Catalog unavailable')
    return result.ok
  }
  const step = async (step: unknown, reviewOnly = false) => {
    const record = await team({ op: 'catalog_read' })
    if (!reviewOnly) await Chat.authorizeTurn(organization, execute, identity)
    const input = { op: 'procedure_learning', binding, selection: { provider, model } }
    const result = execute({ ...input, record, step }) as { reads?: { source: { session: string } }[] }
    if (!result.reads) return result
    const cases = []
    for (const read of result.reads) {
      const { session } = read.source
      const source = await organization.team({ policy: Host.teamPolicy(env), principal: scope.principal, automatic: Host.taskMember,
        request: { kind: 'binding', session } })
      if (!('ok' in source)) throw new Error('Example unavailable')
      cases.push(await Host.session(env, session).procedureEvidence(source.ok as Host.Setup['binding'], read))
    }
    const latest = await team({ op: 'catalog_read' })
    await Chat.authorizeTurn(organization, execute, identity)
    return execute({ ...input, record: latest, step: { op: 'collected', step, cases } })
  }
  const op = (command as { op?: unknown })?.op
  let reply = await step({ op: 'member', command }, op === 'read' || op === 'discard') as Reply
  if (reply.work) {
    const { revision } = reply.review
    const signal = AbortSignal.timeout(Host.reviewPolicy.timeout_ms)
    const check = async () => {
      signal.throwIfAborted()
      const result = await step({ op: 'check', revision }) as { authorized?: boolean }
      if (result.authorized !== true) throw new Error('Procedure review changed')
      signal.throwIfAborted()
    }
    const answer = await FirstPass.run({
      module: agentModule, sql: Native.Sql.create(storage, { valueLimit: Host.sqlValueBytes }),
      configuration: Model.configuration(env, setup), instructions: { project: reply.work.instructions },
      prompt: reply.work.prompt, signal, check, send: Model.dispatch(env),
      charge(bytes) {
        if (bytes > Host.reviewPolicy.request_bytes) throw new Error('Review request too large')
      },
    })
    reply = await step({ op: 'finish', revision, answer }) as Reply
  }
  if (reply.install) {
    await team(reply.install)
    reply = await step({ op: 'member', command: { op: 'read' } }, true) as Reply
  }
  return { ...reply.review, ...(reply.failed ? { rehearsal_failed: true, checks: reply.checks } : {}) }
}
