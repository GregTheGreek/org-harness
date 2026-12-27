import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
  readback(data: object): Promise<any>
  conversationReply(data: object): Promise<any>
  hold(release: boolean): Promise<boolean>
}

async function wait(check: () => Promise<boolean>, timeoutMs = 30000) {
  const end = Date.now() + timeoutMs
  while (!await check()) {
    if (Date.now() >= end) throw new Error('Private conversation did not settle')
    await new Promise(resolve => setTimeout(resolve, 50))
  }
}

export async function verifyResumption({ api, owner, editor, restart, readback, conversationReply, hold }: Host) {
  const role = 'executive'
  const { session, digest } = await api({ op: 'session_new', role })
  await api({ op: 'session_create', role, session, digest })
  const turns = async () => (await api({ op: 'conversation', session })).conversation.turns
  const settled = async (count: number, status = 'completed') => {
    await wait(async () => {
      const list = await turns()
      Assert.ok(list.length <= count, 'Unexpected extra conversation turn')
      const state = list[count - 1]?.state
      if (!state || state.status === 'running') return false
      Assert.equal(state.status, status, JSON.stringify(state))
      return true
    })
    return (await turns()).at(-1)
  }
  const queue = (command: object, identity = owner, status = 200) => api({ op: 'conversation_queue', session, command }, identity, status)
  const send = (request: string, prompt: string, after?: string) => api({ op: 'conversation_send', session, request, prompt, after })
  const accepted = async (id: string) => {
    const copy = await api({ op: 'copy_preview', id, revision: 1 })
    Assert.equal(copy.send_authorized, false)
    Assert.deepEqual(await readback({ fixture: 'seed', id, digest: copy.preview.payload_digest }), { seeded: true })
    return { action: id, revision: 4, connection_revision: 'fixture',
      readback: { provider_id: 'accepted-' + id, observed_at_ms: 5, message: copy.preview.message } }
  }
  await send('prepare', 'WAKE_DRAFTS Prepare the five messages for review. Do not send.')
  Assert.equal((await settled(1)).state.answer, 'Drafts pending.')
  await api({ op: 'dismiss_action', id: 'wake-dismissed', revision: 1, reason: 'Already resolved.' })
  const first = await accepted('wake-a')
  await restart()
  await api({ op: 'action_readback', ...first }, owner, 409)
  Assert.ok((await readback({ ...first, connection_revision: 'retired' })).error)
  for (const request of ['org-research-' + 'c'.repeat(64), 'org-action-' + 'a'.repeat(64), 'org-task-' + 'b'.repeat(64)])
    await api({ op: 'conversation_send', session, request, after: 'prepare', prompt: 'Spoofed verification' }, owner, 409)
  Assert.equal((await turns()).length, 1)
  const duplicate = await Promise.all([readback(first), readback(first)])
  Assert.deepEqual(duplicate.map(r => r.ok.duplicate).sort(), [false, true])
  const wake = await settled(2)
  Assert.match(wake.request, /^org-action-[a-f0-9]{64}$/)
  Assert.deepEqual(JSON.parse(wake.state.answer), { correction: false, events: ['wake-a', 'wake-dismissed'] })
  await api({ op: 'conversation', session }, editor, 409)
  await restart()
  Assert.equal((await readback(first)).ok.duplicate, true)
  Assert.equal((await turns()).length, 2)
  console.log('PASS private action wake: silent dismissal, stale readback denied, one tool-free turn across duplicate readback and restart')

  const watch = (command: object, identity = owner, status = 200) => api({ op: 'conversation_watch', session, command }, identity, status)
  const arm = (action: string, revision: number, delay = 120_000) => ({ op: 'arm', action, revision, verified_revision: 5, expires_at_ms: Date.now() + delay })
  const reply = (action: string, revision: number) => ({ action, session, revision, account: 'local-imports', verified_revision: 5,
    connection_revision: 'fixture', in_reply_to: 'accepted-' + action, provider_id: 'private-reply-test-' + action, received_at_ms: Date.now() })
  await watch(arm('wake-a', 0), editor, 403)
  await watch({ op: 'observe', observation: reply('wake-a', 0) }, owner, 409)
  await watch(arm('wake-b', 0), owner, 409)
  for (const receipt of duplicate) {
    Assert.equal(receipt.ok.watch.status, 'waiting')
    Assert.equal(receipt.ok.watch.revision, 1)
  }
  Assert.equal(duplicate[0].ok.watch.expires_at_ms, duplicate[1].ok.watch.expires_at_ms)
  await watch(arm('wake-a', 0), owner, 409)
  Assert.equal((await watch({ op: 'cancel', action: 'wake-a', revision: 1 })).status, 'cancelled')
  Assert.equal((await readback(first)).ok.watch.status, 'cancelled')
  Assert.equal((await watch(arm('wake-a', 2))).revision, 3)
  Assert.equal((await watch({ op: 'read', action: 'wake-a' })).status, 'waiting')
  Assert.ok((await conversationReply(reply('wake-a', 1))).error)
  Assert.ok((await conversationReply({ ...reply('wake-a', 3), in_reply_to: 'wrong-parent' })).error)
  Assert.ok((await conversationReply({ ...reply('wake-a', 3), connection_revision: 'retired' })).error)

  await send('busy', 'WAKE_HOLD Check the remaining confirmations.', wake.request)
  await wait(() => hold(false))
  const next = { op: 'send_next', request: 'next', after: 'busy', revision: 1, prompt: 'WAKE_CORRECTION Use the revised period.' }
  await api({ op: 'conversation_steer', session, request: 'other', after: 'busy', prompt: 'Foreign instruction' }, editor, 409)
  await queue({ op: 'enqueue', request: 'saved', after: 'busy', revision: 0, prompt: 'Save only.' })
  await queue(next, editor, 409)
  for (const request of ['org-research-' + 'c'.repeat(64), 'org-action-' + 'a'.repeat(64), 'org-task-reply', 'org-machine-setup'])
    await queue({ ...next, request }, owner, 409)
  const png = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAMAAAACAQMAAACnuvRZAAAAA1BMVEUiqmZsij9aAAAADElEQVQI12NgYGAAAAAEAAEnNCcKAAAAAElFTkSuQmCC'
  const stage = (command: object, images: string[], status = 200) =>
    api({ op: 'conversation_queue', session, command, images }, owner, status)
  await stage(next, ['data:image/png;base64,AAAA'], 400)
  await stage({ op: 'list' }, [png], 409)
  await stage({ ...next, request: 'scratch', op: 'enqueue', prompt: '' }, [png])
  await queue({ op: 'delete', request: 'scratch', revision: 2 })
  await stage({ ...next, revision: 3 }, [png])
  await stage({ ...next, revision: 3 }, [png, png], 409)
  const second = { ...next, request: 'scratch', revision: 4, prompt: 'WAKE_SECOND Keep it internal.' }
  await stage(second, [png, png])
  await api({ op: 'conversation_promote_now', session, revision: 5, request: second.request, after: 'busy' }, owner, 409)
  for (const id of ['wake-b', 'wake-c', 'wake-d']) {
    const receipt = await readback(await accepted(id))
    Assert.equal(receipt.ok.duplicate, false)
    Assert.equal(receipt.ok.watch.status, id === 'wake-b' ? 'degraded' : 'waiting')
  }
  const observed = reply('wake-a', 3)
  const results = await Promise.all([conversationReply(observed), conversationReply(observed)])
  Assert.deepEqual(results.map(r => r.ok.duplicate).sort(), [false, true])
  Assert.equal((await turns()).length, 3)
  const archive = (archived: boolean) => api({ op: 'archive_session', session, archived })
  const paused = await queue({ op: 'list' })
  Assert.doesNotMatch(JSON.stringify(paused), /base64|iVBOR/)
  const digestId = paused.items[1].images[0]
  Assert.match(digestId, /^[0-9a-f]{64}$/)
  Assert.deepEqual(paused.items[2].images, [digestId, digestId])
  await archive(true)
  await hold(true)
  Assert.equal((await settled(3)).state.answer, 'Finished.')
  Assert.equal((await readback(first)).ok.duplicate, true)
  Assert.equal((await turns()).length, 3)
  Assert.deepEqual(await queue({ op: 'list' }), paused)
  await restart()
  Assert.deepEqual(await queue({ op: 'list' }), paused)
  await archive(false)
  await queue({ op: 'promote', revision: paused.revision, request: next.request, after: 'busy' })
  const following = await settled(5)
  Assert.equal(following.request, second.request)
  Assert.deepEqual(following.images, [digestId, digestId])
  Assert.equal(following.state.answer, 'Applied both corrections.')
  const resumed = (await turns())[3]
  Assert.equal(resumed.request, 'next')
  Assert.deepEqual(resumed.images, [digestId])
  Assert.equal(resumed.prompt, next.prompt)
  Assert.deepEqual(JSON.parse(resumed.state.answer), { correction: true, events: ['wake-a', 'wake-b', 'wake-c', 'wake-d'], replies: ['reply_received'] })
  const pending = await queue({ op: 'list' })
  Assert.deepEqual(pending.items.map((x: { request: string }) => x.request), ['saved'])
  Assert.deepEqual(await readback({ fixture: 'inputs' }), [
    { id: 'wake-a', revision: '5', request: wake.request },
    { id: 'wake-b', revision: '5', request: 'next' },
    { id: 'wake-c', revision: '5', request: 'next' },
    { id: 'wake-d', revision: '5', request: 'next' },
    { id: 'wake-dismissed', revision: '2', request: wake.request },
  ])
  console.log('PASS queued images: delete and reuse, restart, promotion and automatic input with exact image count')
  console.log('PASS archived chat: settled in-flight turn, preserved pending inputs and results, explicitly promoted after reopen')
  console.log('PASS busy private chat: first of two ordered human corrections carries a direct reply and three verified results, saved text stays queued, exact input receipts')

  Assert.equal((await watch(arm('wake-b', 0, 2000))).status, 'waiting')
  await restart()
  const expired = await settled(6)
  Assert.match(expired.request, /^org-action-[a-f0-9]{64}$/)
  Assert.deepEqual(JSON.parse(expired.state.answer), { correction: false, events: ['wake-b'], replies: ['reply_expired'] })
  Assert.ok((await conversationReply(reply('wake-b', 1))).error)
  Assert.equal((await conversationReply(observed)).ok.duplicate, true)
  Assert.equal((await watch({ op: 'read', action: 'wake-b' })).status, 'reply_expired')
  Assert.equal((await turns()).length, 6)
  console.log('PASS private reply watch: owner-only arm/cancel, stale and wrong-parent refusal, one expiry after restart, no late or duplicate wake')

  Assert.equal((await watch({ op: 'read', action: 'wake-d' })).status, 'waiting')
  const lost = reply('wake-d', 1)
  Assert.ok((await conversationReply(lost)).error)
  const recovered = await settled(7)
  Assert.match(recovered.request, /^org-action-[a-f0-9]{64}$/)
  Assert.deepEqual(JSON.parse(recovered.state.answer), { correction: false, events: ['wake-d'], replies: ['reply_received'] })
  Assert.equal((await conversationReply(lost)).ok.duplicate, true)
  console.log('PASS private watch recovery: prearmed session alarm found a committed result after both notification and poll were lost')

  Assert.equal((await watch({ op: 'read', action: 'wake-c' })).status, 'waiting')
  await send('stop-here', 'WAKE_HOLD Wait for the next result.', recovered.request)
  await wait(() => hold(false))
  const retained = await queue({ ...next, revision: pending.revision, after: 'stop-here', request: 'unsent' })
  await api({ op: 'conversation_stop', session, request: 'stop-here' })
  await hold(true)
  await settled(8, 'interrupted')
  Assert.equal((await conversationReply(reply('wake-c', 1))).ok.status, 'reply_received')
  await restart()
  Assert.equal((await turns()).length, 8)
  Assert.deepEqual(await readback({ fixture: 'watches' }), [
    { id: 'wake-a', request: 'next' },
    { id: 'wake-b', request: expired.request },
    { id: 'wake-c', request: null },
    { id: 'wake-d', request: recovered.request },
  ])
  Assert.deepEqual(await queue({ op: 'list' }), retained)
  console.log('PASS interrupted private chat: no automatic continuation after stop and restart')

  const after = 'active-edit'
  await api({ op: 'conversation_send', session, request: after, after: 'stop-here', acknowledge: 'stop-here', prompt: 'WAKE_HOLD Update the period.' })
  await wait(() => hold(false))
  const prompt = 'WAKE_SECOND Use the revised dates.'
  const selected = await queue({ op: 'enqueue', request: 'apply-now', after, revision: retained.revision, prompt })
  const promote = { op: 'conversation_promote_now', session, after, request: 'apply-now', revision: selected.revision }
  await api({ ...promote, prompt: 'Changed text' }, owner, 400)
  await api({ ...promote, revision: retained.revision }, owner, 409)
  await api(promote, editor, 409)
  Assert.equal((await api(promote)).status, 'accepted')
  await hold(true)
  const changed = await settled(9)
  Assert.equal(changed.corrections[0].prompt, prompt)
  Assert.equal(changed.corrections[0].status, 'model_input')
  Assert.deepEqual((await queue({ op: 'list' })).items, retained.items)
  await restart()
  Assert.equal((await api(promote)).status, 'model_input')
  Assert.equal((await turns()).length, 9)
  console.log('PASS active promotion: exact selected draft, correction receipt across restart and no extra turn')

  // A release or other restart during a reply does not end it. Nothing reads the conversation after this restart,
  // so the session's alarm, due every minute while a turn runs, resumes the reply and sends the cut-off model call again.
  await api({ op: 'conversation_send', session, request: 'cut', after, prompt: 'WAKE_HOLD Finish after a restart.' })
  await wait(() => hold(false))
  await restart()
  await wait(() => hold(false), 90000)
  await hold(true)
  const cut = await settled(10)
  Assert.equal(cut.request, 'cut')
  Assert.equal(cut.state.answer, 'Finished.')
  console.log('PASS restarted private reply: the session alarm resumed it without a read or a new message')
}
