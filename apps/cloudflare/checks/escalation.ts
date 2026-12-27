import * as Assert from 'node:assert/strict'
import { open } from './chat-fixture.ts'

for (const provider of ['codex', 'claude']) {
  const h = await open(provider)
  const codex = provider === 'codex'
  const model = codex ? 'gpt-6.3-astra' : 'claude-opus-5-6'
  const alternate = codex ? 'gpt-6.2-sol' : 'claude-haiku-5-5'
  const routing = { alternate, per_turn: true, context_window: 200000, max_tokens: 1024, timeout_ms: 5000,
    ...(codex ? { effort: { base: 'high', light: 'low' } } : {}) }
  const binding = h.binding(h.id)
  const requests = async () => await h.fixture(h.id, 'requests') as any[]
  try {
    await h.admin({ op: 'initialize', owner: h.owner })
    await h.admin({ op: 'register', scope: h.owner, binding })
    await h.fixture(h.id, 'setup', { binding, provider, model, routing })
    let after: string | null = null
    let previous: string | undefined
    let key: string | undefined
    const opening = 'Draft a note about the March renewal.'
    const pixelData = 'iVBORw0KGgoAAAANSUhEUgAAAAMAAAACAQMAAACnuvRZAAAAA1BMVEUiqmZsij9aAAAADElEQVQI12NgYGAAAAAEAAEnNCcKAAAAAElFTkSuQmCC'
    async function turn(request: string, prompt: string, difficulty: string | null, expected: string, tool?: object, images?: string[]) {
      const start = (await requests()).length
      const answer = 'Recorded ' + request
      const command = { ...h.send(request, prompt, after), images }
      const steps = [...(difficulty ? [null] : []), ...(tool ? [tool] : []), null]
      await h.fixture(h.id, 'script', { steps, answer, verdict: difficulty && JSON.stringify({ difficulty }) })
      await h.api(command)
      const read = await h.until(v => v.conversation.turns.at(-1)?.state.status !== 'running')
      if (images) Assert.equal(read.host.routing.reason, 'attachments')
      Assert.deepEqual(read.conversation.turns.at(-1).state, { status: 'completed', answer })
      const receipt = read.host.routing
      Assert.equal(receipt.model, expected)
      Assert.equal(receipt.previous_model, previous === expected ? undefined : previous)
      Assert.equal(receipt.charged, !!difficulty)
      if (difficulty) Assert.equal(receipt.reason, difficulty === 'needs_info' ? difficulty : 'classified_' + difficulty)
      const dispatched = (await requests()).slice(start)
      Assert.equal(dispatched.length, steps.length)
      if (difficulty) {
        const selector = dispatched.shift()
        Assert.equal(selector.model, alternate)
        Assert.equal(selector.tools?.length ?? 0, 0)
        for (const entry of selector.input ?? []) Assert.equal(entry.tools?.length ?? 0, 0)
        const system = codex
          ? selector.input.find((item: any) => item.role === 'developer' && item.type === 'message').content[0].text
          : selector.system[0].text
        Assert.match(system, /^Judge whether a smaller model/)
        Assert.ok(!system.includes(prompt))
        const wire = JSON.stringify(selector)
        Assert.equal(wire.split('Judge whether a smaller model').length, 2)
        Assert.ok(!wire.includes(pixelData))
        Assert.doesNotMatch(wire, /Ask for (Monday|Friday) confirmation|Memory never grants permission/)
        const messages = codex ? selector.input : selector.messages
        const input = messages.filter((item: any) => item.role === 'user').at(-1)
        const data = JSON.parse(input.content[0].text)
        Assert.equal(data.current, prompt)
        Assert.ok(data.entries.length <= 7)
        if (request === 'first') Assert.equal(data.signals.history_limited, false)
        if (request === 'third') {
          Assert.equal(data.signals.history_limited, true)
          Assert.deepEqual(data.signals.recent_tools, ['actions_prepare', 'actions_revise'])
          Assert.equal(data.entries.some((entry: any) => entry.text === opening), false)
          Assert.ok(data.entries.some((entry: any) => entry.kind === 'tool' && entry.text === '' && !entry.failed))
        }
      }
      for (const body of dispatched) {
        Assert.equal(body.model, expected)
        Assert.doesNotMatch(JSON.stringify(body), /Judge whether a smaller model/)
        const history = JSON.stringify(codex ? body.input : body.messages)
        Assert.equal(history.split(opening).length, 2)
        if (images) Assert.ok(history.includes(pixelData))
        if (after) {
          Assert.ok(history.includes('Recorded first'))
          Assert.ok(history.includes('Ask for Monday confirmation.'))
        }
        if (codex) {
          key ??= body.prompt_cache_key
          Assert.ok(key && key === body.prompt_cache_key)
          const update = body.input.filter((entry: any) => entry.type === 'configuration_update').at(-1)
          Assert.equal(update?.reasoning?.effort ?? body.reasoning?.effort, expected === model ? 'high' : 'low')
        }
      }
      await h.restart()
      Assert.deepEqual((await h.api({ op: 'read' })).host.routing, receipt)
      await h.api(command)
      Assert.equal((await requests()).length, start + steps.length)
      after = request
      previous = expected
    }
    await turn('first', opening, 'easy', alternate, { name: 'actions_prepare', input: {
      id: 'change', destination: { kind: 'new_message', recipient: 'review@example.test' }, body: 'Ask for Monday confirmation.' } })
    await turn('second', 'Assess the tradeoffs and revise it.', 'hard', model, { name: 'actions_revise', input: {
      id: 'change', revision: 1, body: 'Ask for Friday confirmation.' } })
    await turn('third', 'Consider other constraints.', 'hard', model)
    await turn('fourth', 'Suggest a title.', 'easy', alternate)
    await turn('ambiguous', 'Do the other thing we discussed.', 'needs_info', model)
    await turn('restatement', 'Rephrase this sentence. We are ready.', 'easy', alternate)
    await turn('verify', 'Check whether the underlying claim still holds.', 'medium', model)
    await turn('heading', 'Capitalize the supplied heading.', 'easy', alternate)
    await turn('diagram', 'Summarize this image.', null, model, undefined, ['data:image/png;base64,' + pixelData])
    await turn('caption', 'Shorten the supplied caption. Doors open at noon.', 'easy', alternate)
    const before = (await requests()).length
    await h.fixture(h.id, 'script', { steps: [null], failConnect: true, verdict: '{"difficulty":"hard"}' })
    await h.api(h.send('outage', 'Evaluate the new proposal.', after))
    const outage = await h.until(v => v.conversation.turns.at(-1).state.status !== 'running')
    Assert.equal(outage.conversation.turns.at(-1).state.status, 'interrupted', JSON.stringify(outage.host.routing))
    Assert.equal(outage.host.routing.model, model)
    Assert.equal(outage.host.routing.previous_model, alternate)
    await h.restart()
    await h.fixture(h.id, 'script', { steps: [null], answer: 'Recovered' })
    await h.api(h.send('check', 'Check existing work.', 'outage', 'outage'))
    const recovered = await h.until(v => v.conversation.turns.at(-1).state.status !== 'running')
    Assert.equal(recovered.conversation.turns.at(-1).state.answer, 'Recovered')
    Assert.equal(recovered.host.routing.model, alternate)
    Assert.deepEqual((await requests()).slice(before).map(body => body.model), [alternate, alternate])
    after = 'check'
    const count = (await requests()).length
    await h.fixture(h.id, 'script', { steps: [null], slow: true, answer: 'Incomplete' })
    await h.api(h.send('cancel', '/brief', after))
    const deadline = AbortSignal.timeout(routing.timeout_ms)
    while ((await requests()).length === count) {
      deadline.throwIfAborted()
      await new Promise(resolve => setTimeout(resolve, 10))
    }
    await h.api({ op: 'stop', request: 'cancel' })
    const stopped = await h.until(v => v.conversation.turns.at(-1).state.status === 'interrupted')
    Assert.equal(stopped.conversation.turns.at(-1).state.reason, 'cancelled')
    Assert.equal(stopped.host.routing.model, model)
    Assert.equal(stopped.host.routing.previous_model, alternate)
    await h.restart()
    await h.api(h.send('resume', 'Check the status.', 'cancel'), h.id, 'fixture-owner', 409)
    await h.fixture(h.id, 'script', { steps: [null], answer: 'Still pending' })
    await h.api(h.send('resume', 'Check the status.', 'cancel', 'cancel'))
    const resumed = await h.until(v => v.conversation.turns.at(-1).state.status !== 'running')
    Assert.equal(resumed.conversation.turns.at(-1).state.answer, 'Still pending')
    Assert.equal(resumed.host.routing.reason, 'unsafe_turn_context')
    Assert.equal(resumed.host.routing.charged, false)
    Assert.deepEqual((await requests()).slice(count).map(body => body.model), [model, model])
    Assert.equal(resumed.host.routing.model, model)
    previous = model
    after = 'resume'
    await turn('fifth', '/brief', null, model)
    await h.fixture(h.id, 'setup', { binding, provider, model, routing: 'configured' })
    await h.restart()
    const beforeFixed = (await requests()).length
    await h.fixture(h.id, 'script', { steps: [null], answer: 'Still pending review' })
    await h.api(h.send('configured', 'What is the draft waiting for?', after))
    const fixed = await h.until(v => v.conversation.turns.at(-1).state.status !== 'running')
    Assert.equal(fixed.conversation.turns.at(-1).state.answer, 'Still pending review')
    Assert.deepEqual(fixed.host.routing, { model, reason: 'configured_model', request: 'configured', charged: false, ...(codex ? { thinking: 'low' } : {}) })
    const fixedRequests = (await requests()).slice(beforeFixed)
    Assert.deepEqual(fixedRequests.map(r => r.model), [model])
    if (codex) {
      const body = fixedRequests[0]
      const last = body.input.filter((item: { type: string }) => item.type === 'configuration_update').at(-1)
      Assert.equal(last?.reasoning?.effort ?? body.reasoning?.effort, 'low')
    }
    Assert.ok(JSON.stringify(fixedRequests).includes(opening))
    Assert.doesNotMatch(JSON.stringify(fixedRequests), /Judge whether a smaller model/)
    const result = await h.admin({ op: 'session', scope: h.owner, session: h.id, command: {
      op: 'tool', root_session_id: h.id, name: 'actions_list', input: {}, context: { session_id: h.id, turn_id: 'probe',
        call_id: 'review', model: 'scripted', instruction_revision: null, origin: null, subagent: null } } })
    const drafts = JSON.parse(result.output)
    Assert.equal(drafts.length, 1)
    Assert.equal(drafts[0].origin, h.id)
    Assert.equal(drafts[0].revision, 2)
    Assert.equal(drafts[0].state.status, 'pending_review')

    const other = h.binding(h.peer)
    await h.admin({ op: 'register', scope: h.owner, binding: other })
    await h.fixture(h.peer, 'setup', { binding: other, provider, model, routing })
    const failed = { name: 'actions_revise', input: { id: 'missing', revision: 1, body: 'Private attempted edit' } }
    let prior: string | null = null
    for (let index = 0; index <= 12; index++) {
      const request = 'followup-' + index
      const prompt = index === 6 ? 'Check again.' : index >= 11 ? 'Can I sign in?' : '/brief'
      const expired = index === 12
      const script = expired ? { steps: [null, null], verdict: '{"difficulty":"easy"}' } : { steps: index ? [null] : [failed, null] }
      await h.fixture(h.peer, 'script', { ...script, answer: 'Recorded' })
      await h.api(h.send(request, prompt, prior), h.peer)
      const page = await h.until(v => v.conversation.turns.at(-1)?.state.status !== 'running', h.peer)
      Assert.equal(page.conversation.turns.at(-1).state.answer, 'Recorded')
      Assert.equal(page.host.routing.charged, expired)
      if (index === 6 || index === 11) Assert.equal(page.host.routing.reason, 'unsafe_turn_context')
      if (index === 0 || index === 10) await h.restart()
      prior = request
    }
    const calls = await h.fixture(h.peer, 'requests')
    Assert.deepEqual(calls.map((body: any) => body.model), [...Array(13).fill(model), alternate, alternate])
    Assert.doesNotMatch(JSON.stringify(calls.at(-2)), /Private attempted edit|actions_revise|March renewal/)
    await h.fixture(h.peer, 'setup', { binding: other, provider, model, routing: 'configured' })
    await h.restart()
    await h.fixture(h.peer, 'script', { steps: [null], answer: 'Configured discussion model' })
    await h.api(h.send('restore-base', 'Continue the discussion.', prior), h.peer)
    const migrated = await h.until(v => v.conversation.turns.at(-1).state.status !== 'running', h.peer)
    Assert.equal(migrated.conversation.turns.at(-1).state.answer, 'Configured discussion model')
    Assert.deepEqual(migrated.host.routing, { model, previous_model: alternate, reason: 'configured_model', request: 'restore-base', charged: false, ...(codex ? { thinking: 'low' } : {}) })
    Assert.deepEqual((await h.fixture(h.peer, 'requests')).slice(calls.length).map((r: any) => r.model), [model])
    if (codex) {
      const id = '01a29970-b4fd-7569-bbcb-214eb1e7e5be'
      const binding = h.binding(id)
      await h.admin({ op: 'register', scope: h.owner, binding })
      const alternate = 'gpt-6-luna'
      await h.fixture(id, 'setup', { binding, provider, model, routing: { ...routing, alternate } })
      await h.fixture(id, 'script', { steps: [null, null], answer: 'Opened', verdict: '{"difficulty":"easy"}' })
      await h.api(h.send('first', 'Shorten the draft.'), id)
      await h.until(v => v.conversation.turns.at(-1)?.state.status === 'completed', id)
      await h.fixture(id, 'script', { steps: [null], failConnect: true, verdict: '{"difficulty":"hard"}' })
      await h.api(h.send('outage', 'Evaluate the new proposal.', 'first'), id)
      await h.until(v => v.conversation.turns.at(-1)?.state.status === 'interrupted', id)
      await h.fixture(id, 'setup', { binding, provider, model, routing: 'configured' })
      await h.restart()
      await h.fixture(id, 'script', { steps: [null], answer: 'Acknowledged' })
      await h.api(h.send('recover', 'Check existing work.', 'outage', 'outage'), id)
      const restored = await h.until(v => v.conversation.turns.at(-1)?.state.status !== 'running', id)
      Assert.equal(restored.conversation.turns.at(-1).state.answer, 'Acknowledged')
      Assert.deepEqual(restored.host.routing, { model: alternate, request: 'recover', reason: 'configured_model', charged: false, thinking: 'medium' })
      const calls = await h.fixture(id, 'requests')
      Assert.deepEqual(calls.map((body: any) => body.model), [alternate, alternate, alternate, alternate])
      const body = calls.at(-1)
      const update = body.input.filter((item: { type: string }) => item.type === 'configuration_update').at(-1)
      Assert.equal(update?.reasoning?.effort ?? body.reasoning?.effort, 'medium')
    }
    console.log('PASS per-turn model changes, pending review and bounded failure history across restarts', provider)
  } finally {
    await h.stop()
  }
}
