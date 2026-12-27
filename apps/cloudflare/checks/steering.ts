import * as Assert from 'node:assert/strict'
import { open } from './chat-fixture.ts'

async function interruptedCorrection(provider: string) {
  const chat = await open(provider)
  const { api, id, fixture, send, until } = chat
  try {
    await chat.initialize({ managed: true })
    await fixture(id, 'script', { steps: [null], slow: true })
    await api(send('brief', 'Prepare a brief for the current quarter.'))
    await until(v => v.conversation.turns.at(-1)?.state.partial === 'ok')
    const correction = { op: 'steer', request: 'period', after: 'brief', prompt: 'Use the revised quarter.' }
    Assert.equal((await api(correction)).conversation.status, 'accepted')
    await chat.restart()
    await fixture(id, 'script', { steps: [null, null] })
    const view = await until(v => v.conversation.turns.at(-1)?.state.status !== 'running')
    const turn = view.conversation.turns.at(-1)
    Assert.equal(turn.state.status, 'interrupted')
    Assert.equal(turn.state.reason, 'host_restarted')
    Assert.equal(turn.corrections[0].status, 'accepted')
    Assert.equal((await fixture(id, 'requests')).length, 1)
  } finally { await chat.stop() }
}

export async function checkSteering(provider: string) {
  await interruptedCorrection(provider)
  const chat = await open(provider)
  const { api, id, fixture, send, until } = chat
  const correction = { op: 'steer', request: 'period', after: 'brief', prompt: 'Use the revised quarter.' }
  const draft = { op: 'enqueue', revision: 0, request: 'later', after: 'brief', prompt: 'PRIVATE_SAVED_ONLY' }
  const running = (v: any) => v.conversation.turns.at(-1)?.state.partial === 'ok'
  const settled = (v: any) => v.conversation.turns.at(-1)?.state.status !== 'running'
  try {
    await chat.initialize()
    await fixture(id, 'script', { steps: [null], slow: true })
    await api(send('brief', 'Prepare a brief for the current quarter.'))
    await until(running)
    await api({ op: 'queue', command: draft })
    await api(correction, id, 'fixture-engineer', 409)
    for (const invalid of [{ after: 'stale' }, { request: 'brief' }, { request: draft.request }, { request: 'org-action-1' },
      { request: 'org-machine-1' }, { prompt: '' }, { approved: true }])
      await api({ ...correction, ...invalid }, id, 'fixture-owner', 409)
    await fixture(id, 'script', { steps: [null] })
    const receipt = (await api(correction)).conversation
    Assert.equal(receipt.after, 'brief')
    Assert.equal(receipt.request, 'period')
    Assert.ok(['accepted', 'model_input'].includes(receipt.status), JSON.stringify(receipt))
    await api({ ...correction, prompt: 'Different correction' }, id, 'fixture-owner', 409)
    await api({ op: 'queue', command: { ...draft, op: 'send_next', revision: 1, request: correction.request } }, id, 'fixture-owner', 409)
    await fixture(id, 'release')
    const result = await until(settled)
    Assert.equal(result.conversation.turns.length, 1)
    const turn = result.conversation.turns[0]
    Assert.equal(turn.state.status, 'completed')
    Assert.equal(turn.corrections.length, 1)
    Assert.equal(turn.corrections[0].status, 'model_input')
    Assert.equal(turn.corrections[0].prompt, correction.prompt)
    const requests = await fixture(id, 'requests')
    Assert.equal(requests.length, 2)
    Assert.doesNotMatch(JSON.stringify(requests), /PRIVATE_SAVED_ONLY/)
    Assert.doesNotMatch(JSON.stringify(requests[0]), /revised quarter/)
    Assert.match(JSON.stringify(requests[1]), /revised quarter/)
    await chat.restart()
    Assert.deepEqual((await api(correction)).conversation, { request: 'period', after: 'brief', status: 'model_input' })
    Assert.equal((await fixture(id, 'requests')).length, 2)
    await api({ ...correction, request: 'late' }, id, 'fixture-owner', 409)
    await api(send('period', 'Reuse a correction ID', 'brief'), id, 'fixture-owner', 409)
    await fixture(id, 'script', { steps: [null], slow: true })
    await api(send('running', 'Check the extension.', 'brief'))
    await until(running)
    const change = { ...draft, op: 'send_next', request: 'now', after: 'running', revision: 1, prompt: 'Apply the dates 12–15 May.' }
    const queue = (command: object) => api({ op: 'queue', command }).then(value => value.conversation)
    const queued = await queue(change)
    const promote = { op: 'promote_now', request: change.request, after: change.after, revision: queued.revision }
    await api(promote, id, 'fixture-engineer', 409)
    for (const invalid of [{ revision: 1 }, { after: 'brief' }, { request: draft.request }, { prompt: 'Replace the selected text' }, { approved: true }])
      await api({ ...promote, ...invalid }, id, 'fixture-owner', 409)
    Assert.deepEqual(await queue({ op: 'list' }), queued)
    await fixture(id, 'script', { steps: [null] })
    const offers = await Promise.all([api(promote), api(promote)])
    for (const result of offers)
      Assert.ok(['uncertain', 'accepted', 'model_input'].includes(result.conversation.status))
    const left = await queue({ op: 'list' })
    Assert.equal(left.revision, queued.revision + 1)
    Assert.deepEqual(left.items, queued.items.slice(0, 1))
    await api({ ...promote, revision: left.revision }, id, 'fixture-owner', 409)
    await api({ op: 'steer', after: change.after, request: change.request, prompt: change.prompt }, id, 'fixture-owner', 409)
    await fixture(id, 'release')
    const promoted = (await until(settled)).conversation.turns.at(-1)
    Assert.equal(promoted.state.status, 'completed')
    Assert.equal(promoted.corrections.length, 1)
    Assert.equal(promoted.corrections[0].prompt, change.prompt)
    Assert.equal(promoted.corrections[0].status, 'model_input')
    Assert.equal(promoted.corrections[0].queue_revision, queued.revision)
    const readback = await fixture(id, 'requests')
    Assert.equal(readback.length, 4)
    Assert.doesNotMatch(JSON.stringify(readback), /PRIVATE_SAVED_ONLY/)
    Assert.doesNotMatch(JSON.stringify(readback[2]), /12–15 May/)
    Assert.match(JSON.stringify(readback[3]), /12–15 May/)
    await chat.restart()
    Assert.deepEqual((await api(promote)).conversation, { request: change.request, after: change.after, status: 'model_input' })
    Assert.equal((await fixture(id, 'requests')).length, 4)
    await fixture(id, 'script', { steps: [null], slow: true })
    await api(send('failed', 'Check the tentative dates.', change.after))
    await until(running)
    await fixture(id, 'script', { steps: [null], refuse: true })
    const failed = { ...correction, after: 'failed', request: 'pending', prompt: 'The revised date is tentative.' }
    Assert.equal((await api(failed)).conversation.status, 'accepted')
    await fixture(id, 'release')
    Assert.equal((await until(settled)).conversation.turns.at(-1).state.status, 'interrupted')
    Assert.equal((await api(failed)).conversation.status, 'accepted')
    await fixture(id, 'setup', { binding: chat.binding(id), provider, policy: { requests_per_turn: 1 } })
    await chat.restart()
    await fixture(id, 'script', { steps: [null], slow: true })
    await api(send('final', 'Review the result.', 'failed', 'failed'))
    await until(running)
    const retained = { ...correction, after: 'final', request: 'held', prompt: 'RETAIN_THIS' }
    Assert.equal((await api(retained)).conversation.status, 'retained')
    const paused = await queue({ ...draft, after: 'final', request: 'parked', revision: left.revision, prompt: 'RETAIN_THIS_TOO' })
    const park = { op: 'promote_now', after: 'final', request: 'parked', revision: paused.revision }
    Assert.equal((await api(park)).conversation.status, 'retained')
    Assert.deepEqual((await queue({ op: 'list' })).items, left.items)
    await fixture(id, 'release')
    Assert.equal((await until(settled)).conversation.turns.at(-1).corrections[0].prompt, retained.prompt)
    Assert.equal((await api(park)).conversation.status, 'retained')
    Assert.doesNotMatch(JSON.stringify(await fixture(id, 'requests')), /RETAIN_THIS/)
    console.log('PASS private promotion ' + provider + ': revision, active parent, one removal, one correction, no replay, retained on exhausted budget')
    console.log('PASS private steer ' + provider + ': active turn only, identity, saved drafts, exact input, declined transport, restart and exhausted budget')
  } finally { await chat.stop() }
}
