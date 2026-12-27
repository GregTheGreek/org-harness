import * as Assert from 'node:assert/strict'
import { open } from './chat-fixture.ts'

for (const provider of ['codex', 'claude']) {
  const h = await open(provider)
  const codex = provider === 'codex'
  const model = codex ? 'gpt-6.3-astra' : 'claude-opus-5-6'
  const alternate = codex ? 'gpt-6.2-sol' : 'claude-haiku-5-5'
  const effort = { base: 'high', light: 'low' }
  const routing = { alternate, context_window: 200000, max_tokens: 1024, timeout_ms: 5000, ...(codex ? { effort } : {}) }
  const binding = h.binding(h.id)
  try {
    await h.admin({ op: 'initialize', owner: h.owner })
    await h.admin({ op: 'register', scope: h.owner, binding })
    await h.fixture(h.id, 'setup', { binding, provider, model, routing })
    await h.api({ ...h.send('override', 'Pick a model'), routing }, h.id, 'fixture-owner', 409)
    const requests = async () => await h.fixture(h.id, 'requests') as any[]
    const keys = new Set<string>()
    let execution: string | undefined
    let after: string | null = null
    async function turn(request: string, prompt: string, verdict: string | null, reason: string, thinking?: string) {
      const start = (await requests()).length
      const answer = 'Saved context ' + request
      const command = h.send(request, prompt, after)
      const charged = verdict !== null
      await h.fixture(h.id, 'script', { steps: charged ? [null, null] : [null], answer, verdict })
      await h.api(command)
      const read = await h.until(v => v.conversation.turns.at(-1)?.state.status !== 'running')
      Assert.deepEqual(read.conversation.turns.at(-1).state, { status: 'completed', answer })
      Assert.deepEqual(read.host.routing, { model: codex ? alternate : model, request, charged, reason, ...(thinking ? { thinking } : {}) })
      const dispatched = (await requests()).slice(start)
      Assert.equal(dispatched.length, charged ? 2 : 1)
      if (charged) {
        const selector = dispatched[0]
        Assert.equal(selector.model, alternate)
        Assert.doesNotMatch(JSON.stringify(selector), /actions_prepare|Memory never grants permission/)
        if (after) Assert.match(JSON.stringify(selector), /Saved context/)
        if (codex) {
          Assert.ok(selector.prompt_cache_key && !keys.has(selector.prompt_cache_key))
          keys.add(selector.prompt_cache_key)
        }
      }
      const body = dispatched.at(-1)
      Assert.equal(body.model, read.host.routing.model)
      Assert.match(JSON.stringify(body), /actions_prepare/)
      Assert.doesNotMatch(JSON.stringify(body), /Judge whether a smaller model|INJECTED_VERDICT/)
      if (codex) {
        const update = body.input.filter((item: { type: string }) => item.type === 'configuration_update').at(-1)
        Assert.equal(update?.reasoning?.effort ?? body.reasoning?.effort, thinking)
        execution ??= body.prompt_cache_key
        Assert.ok(execution && !keys.has(execution))
        Assert.equal(body.prompt_cache_key, execution)
      }
      await h.api(command)
      Assert.equal((await requests()).length, start + dispatched.length)
      after = request
    }
    if (codex) {
      await turn('first', 'Shorten the summary.', '{"difficulty":"easy"}', 'classified_easy', 'low')
      await h.restart()
      await turn('second', 'Assess the risks.', '{"difficulty":"hard"}', 'classified_hard', 'high')
      await turn('third', 'Continue the review.', '{"difficulty":"easy","extra":"INJECTED_VERDICT"}', 'backend_error', 'high')
      await h.restart()
      await turn('fourth', 'Give this a title.', '{"difficulty":"easy"}', 'classified_easy', 'low')
      await turn('fifth', '/brief', null, 'slash_command', 'high')
    } else {
      await turn('first', 'Review the constraints.', '{"difficulty":"needs_info"}', 'needs_info')
      await h.restart()
      await turn('second', 'Continue that review.', null, 'ineligible_model')
    }
    const last = await h.api({ op: 'read' })
    await h.fixture(h.id, 'setup', { binding, provider, model })
    await h.restart()
    Assert.deepEqual((await h.api({ op: 'read' })).host.routing, last.host.routing)
    const count = (await requests()).length
    await h.api(h.send('drift', 'New work', after), h.id, 'fixture-owner', 409)
    Assert.equal((await requests()).length, count)
    await h.fixture(h.id, 'setup', { binding, provider, model, routing: 'configured' })
    await h.restart()
    await h.fixture(h.id, 'script', { steps: [null], answer: 'Continued without a selector' })
    await h.api(h.send('configured', 'Give me the next step.', after))
    const resumed = await h.until(v => v.conversation.turns.at(-1).state.status !== 'running')
    const pinned = codex ? alternate : model
    Assert.equal(resumed.conversation.turns.at(-1).state.answer, 'Continued without a selector')
    Assert.deepEqual(resumed.host.routing, { model: pinned, request: 'configured', reason: 'configured_model', charged: false, ...(codex ? { thinking: 'low' } : {}) })
    const continued = (await requests()).slice(count)
    Assert.deepEqual(continued.map(r => r.model), [pinned])
    if (codex) {
      const body = continued[0]
      const last = body.input.filter((item: { type: string }) => item.type === 'configuration_update').at(-1)
      Assert.equal(last?.reasoning?.effort ?? body.reasoning?.effort, 'low')
    }
    const peer = h.binding(h.peer)
    await h.admin({ op: 'register', scope: h.owner, binding: peer })
    await h.fixture(h.peer, 'setup', { binding: peer, provider, model, routing, policy: { requests_per_turn: codex ? 2 : 1 } })
    if (codex) {
      await h.fixture(h.peer, 'script', { steps: [null, null], slow: true, verdict: '{"difficulty":"easy"}' })
      await h.api(h.send('cancel', 'Shorten this note.'), h.peer)
      const timeout = AbortSignal.timeout(5000)
      while (!(await h.fixture(h.peer, 'requests')).length) {
        timeout.throwIfAborted()
        await new Promise(resolve => setTimeout(resolve, 10))
      }
      await h.api({ op: 'stop', request: 'cancel' }, h.peer)
      const stopped = await h.until(v => v.conversation.turns[0].state.status === 'interrupted', h.peer)
      Assert.equal(stopped.conversation.turns[0].state.reason, 'cancelled')
      Assert.equal(stopped.conversation.turns[0].state.partial, '')
      await h.restart()
      Assert.equal((await h.api({ op: 'read' }, h.peer)).conversation.turns[0].state.reason, 'cancelled')
      Assert.deepEqual((await h.fixture(h.peer, 'requests')).map((r: any) => r.model), [alternate])
      await h.api(h.send('resume', 'Continue safely.', 'cancel'), h.peer, 'fixture-owner', 409)
      await h.fixture(h.peer, 'script', { steps: [null], answer: 'Continued on the base model' })
      await h.api(h.send('resume', 'Continue safely.', 'cancel', 'cancel'), h.peer)
      const resumed = await h.until(v => v.conversation.turns[1].state.status !== 'running', h.peer)
      Assert.equal(resumed.conversation.turns[1].state.answer, 'Continued on the base model')
      Assert.equal(resumed.host.routing.reason, 'unsafe_turn_context')
      Assert.deepEqual((await h.fixture(h.peer, 'requests')).map((r: any) => r.model), [alternate, model])
    } else {
      await h.fixture(h.peer, 'script', { steps: [null], answer: 'Answer in one request' })
      await h.api(h.send('single', 'Answer briefly.'), h.peer)
      const single = await h.until(v => v.conversation.turns[0].state.status !== 'running', h.peer)
      Assert.equal(single.host.routing.charged, false)
      Assert.equal(single.conversation.turns[0].state.answer, 'Answer in one request')
      Assert.deepEqual((await h.fixture(h.peer, 'requests')).map((r: any) => r.model), [model])
    }
    console.log('PASS hosted model routing, request isolation, restart and configuration drift', provider)
  } finally {
    await h.stop()
  }
}
