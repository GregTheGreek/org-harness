import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
  readback(data: object): Promise<any>
  hold(release: boolean): Promise<boolean>
}

async function wait(check: () => Promise<boolean>) {
  const end = Date.now() + 30000
  while (!await check()) {
    if (Date.now() >= end) throw new Error('Private conversation did not settle')
    await new Promise(resolve => setTimeout(resolve, 50))
  }
}

export async function verifyResumption({ api, owner, editor, restart, readback, hold }: Host) {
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
      readback: { provider_id: 'accepted', observed_at_ms: 5, message: copy.preview.message } }
  }
  await send('prepare', 'WAKE_DRAFTS Prepare the four messages for review. Do not send.')
  Assert.equal((await settled(1)).state.answer, 'Drafts pending.')
  await api({ op: 'dismiss_action', id: 'wake-dismissed', revision: 1, reason: 'Already resolved.' })
  const first = await accepted('wake-a')
  await restart()
  await api({ op: 'action_readback', ...first }, owner, 409)
  Assert.ok((await readback({ ...first, connection_revision: 'retired' })).error)
  await api({ op: 'conversation_send', session, request: 'org-action-' + 'a'.repeat(64), after: 'prepare', prompt: 'Spoofed verification' }, owner, 409)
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

  await send('busy', 'WAKE_HOLD Check the remaining confirmations.', wake.request)
  await wait(() => hold(false))
  const next = { op: 'send_next', request: 'next', after: 'busy', revision: 1, prompt: 'WAKE_CORRECTION Use the revised period.' }
  await api({ op: 'conversation_steer', session, request: 'other', after: 'busy', prompt: 'Foreign instruction' }, editor, 409)
  await queue({ op: 'enqueue', request: 'saved', after: 'busy', revision: 0, prompt: 'Save only.' })
  await queue(next, editor, 409)
  await queue({ ...next, request: 'org-action-' + 'a'.repeat(64) }, owner, 409)
  await queue(next)
  await queue(next, owner, 409)
  await queue({ ...next, request: 'second', revision: 2, prompt: 'WAKE_SECOND Keep it internal.' })
  for (const id of ['wake-b', 'wake-c']) Assert.equal((await readback(await accepted(id))).ok.duplicate, false)
  Assert.equal((await turns()).length, 3)
  await hold(true)
  const following = await settled(5)
  Assert.equal(following.request, 'second')
  Assert.equal(following.state.answer, 'Applied both corrections.')
  const resumed = (await turns())[3]
  Assert.equal(resumed.request, 'next')
  Assert.equal(resumed.prompt, next.prompt)
  Assert.deepEqual(JSON.parse(resumed.state.answer), { correction: true, events: ['wake-b', 'wake-c'] })
  const pending = await queue({ op: 'list' })
  Assert.deepEqual(pending.items.map((x: { request: string }) => x.request), ['saved'])
  Assert.deepEqual(await readback({ fixture: 'inputs' }), [
    { id: 'wake-a', revision: '5', request: wake.request },
    { id: 'wake-b', revision: '5', request: 'next' },
    { id: 'wake-c', revision: '5', request: 'next' },
    { id: 'wake-dismissed', revision: '2', request: wake.request },
  ])
  console.log('PASS busy private chat: first of two ordered human corrections carries both verified results, saved text stays queued, exact input receipts')

  await send('stop-here', 'WAKE_HOLD Wait for the next result.', 'second')
  await wait(() => hold(false))
  const retained = await queue({ ...next, revision: pending.revision, after: 'stop-here', request: 'unsent' })
  await api({ op: 'conversation_stop', session, request: 'stop-here' })
  await hold(true)
  await settled(6, 'interrupted')
  await restart()
  Assert.equal((await turns()).length, 6)
  Assert.deepEqual(await queue({ op: 'list' }), retained)
  console.log('PASS interrupted private chat: no automatic continuation after stop and restart')
}
