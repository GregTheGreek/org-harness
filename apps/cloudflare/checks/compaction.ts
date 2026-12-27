import * as Assert from 'node:assert/strict'

export const compactDecision = 'Keep the renewal on hold until the owner confirms the effective date.'

type Check = {
  provider: string
  compactWindow: number
  task: string
  infer(request: string, options: object): Promise<any>
  turnContext(turn: any): any
  restart(): Promise<void>
}

export async function verifyCompactions({ provider, compactWindow, task, infer, turnContext, restart }: Check) {
  const piRecentTokens = 20_000
  const piCharsPerToken = 4
  const options = {
    compactWindow, compactMarker: compactDecision, fillOnTool: 'actions_list',
    ...(provider === 'pi' ? { prompt: 'Context for the next turn. '.padEnd(piRecentTokens * piCharsPerToken, 'x') } : {}),
  }
  let previous = compactDecision
  const inline = []
  const rounds = ['compact-1', 'compact-2', ...(provider === 'claude' ? ['rapid-pressure'] : []), 'compact-3']
  for (const [index, request] of rounds.entries()) {
    if (index === 2) await restart()
    const pressure = await infer(request, options)
    Assert.equal(pressure.turn.report.status, 'completed')
    Assert.deepEqual(pressure.toolCalls.map((call: any) => call.name), ['actions_list'])
    const first = JSON.stringify(pressure.requests[0])
    Assert.ok(first.includes(previous), provider + ' missing previous decision before ' + request)
    const context = turnContext(pressure)
    Assert.deepEqual(context.attachments, { 'renewal-terms': 'current' })
    Assert.deepEqual(context.session_work, {
      artifacts: { entries: [{ id: 'outline', revision: 1 }], more: false },
      tasks: { entries: [{ id: task, revision: 1 }], more: false },
    })
    const summaries = pressure.requests.slice(1, -1)
    if (request === 'rapid-pressure') {
      Assert.equal(summaries.length, 0, 'Claude suppresses the third rapid compaction')
      Assert.ok(JSON.stringify(pressure.requests.at(-1)).includes(previous))
      continue
    }
    Assert.ok(summaries.length > 0, provider + ' missed ' + request)
    for (const summary of summaries) {
      if (provider === 'claude') Assert.equal(summary.compaction.type, 'summarize')
      else if (provider === 'pi') Assert.match(JSON.stringify(summary), /You are a context summarization assistant/)
      else if (provider === 'antigravity') Assert.match(JSON.stringify(summary), /Write a continuation summary/)
      else Assert.ok(summary.input.some((item: any) => item.type === 'compaction_trigger'))
    }
    Assert.ok(JSON.stringify(summaries).includes(previous), provider + ' missing previous decision during ' + request)
    previous = 'SCRIPTED_COMPACTED_SESSION_' + request + ' ' + compactDecision
    const compacted = JSON.stringify(pressure.requests.at(-1))
    Assert.ok(compacted.includes(previous), provider + ' missing summary after ' + request)
    Assert.match(compacted, /CATALOG_ACCOUNT_ONE/)
    Assert.match(compacted, /CATALOG_PROCEDURE_ONE/)
    Assert.match(compacted, /SERVER_GUIDE_ONE/)
    Assert.match(compacted, /renewal-terms/)
    Assert.doesNotMatch(compacted, /ATTACHED_PRIVATE_TERMS|PRIVATE_DELIVERABLE_ONLY|UNRESOLVED_TASK_BODY/)
    inline.push(compacted.includes(JSON.stringify(JSON.stringify(context)).slice(1, -1)))
  }
  console.log('PASS consecutive scripted compactions and restored task references', provider, { inlineTurnContext: inline })
  return previous
}
