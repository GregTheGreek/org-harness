import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
}

export async function verifyToolQuestions({api, owner, editor, restart}: Host) {
  const open = async () => {
    const role = 'executive'
    const {session, digest} = await api({op: 'session_new', role})
    await api({op: 'session_create', role, session, digest})
    await api({op: 'conversation_send', session, request: 'lookup', prompt: 'MEMBER_QUESTION_TEST'})
    return session
  }
  const control = (session: string, command: object, actor = owner, status = 200) =>
    api({op: 'conversation_question', session, command}, actor, status)
  const wait = async (session: string, forQuestion: boolean) => {
    for (const end = Date.now() + 30000; Date.now() < end;) {
      const {conversation} = await api({op: 'conversation', session})
      const state = conversation.turns.at(-1).state
      if (state.status !== 'running') {
        Assert.equal(forQuestion, false, JSON.stringify(state))
        return state
      }
      if (forQuestion) {
        const {pending} = await control(session, {op: 'pending'})
        if (pending.length) return pending[0]
      }
      await new Promise(resolve => setTimeout(resolve, 50))
    }
    throw new Error('Tool question did not change state')
  }
  await api({op: 'snapshot', format: 'records'}, editor)
  const session = await open()
  const {id, ticket, state} = await wait(session, true)
  Assert.equal(ticket.tool, 'request_member_input')
  Assert.equal(ticket.request, 'lookup')
  Assert.ok(ticket.call_id)
  Assert.deepEqual(ticket.prompt.choices, ['north', 'south'])
  Assert.equal(state.status, 'pending')
  await control(session, {op: 'pending'}, editor, 409)
  const reply = {op: 'answer', id, answer: 'north'}
  await control(session, reply, editor, 409)
  await control(session, {...reply, answer: 'yes'}, owner, 409)
  await control(session, {...reply, approve: true}, owner, 409)
  const accepted = await control(session, reply)
  Assert.deepEqual(accepted.state, {status: 'answered', answer: 'north'})
  Assert.deepEqual(await control(session, reply), accepted)
  await control(session, {...reply, answer: 'south'}, owner, 409)
  await control(session, {op: 'cancel', id}, owner, 409)
  Assert.equal((await wait(session, false)).answer, 'USED_NORTH')
  Assert.deepEqual(await control(session, {op: 'pending'}), {pending: [], next: null})
  await restart()
  Assert.deepEqual(await control(session, {op: 'read', id}), accepted)
  const cancelled = await open()
  const pending = await wait(cancelled, true)
  await control(cancelled, reply, owner, 409)
  const cancel = {op: 'cancel', id: pending.id}
  Assert.equal((await control(cancelled, cancel)).state.status, 'cancelled')
  Assert.equal((await control(cancelled, cancel)).state.status, 'cancelled')
  Assert.equal((await wait(cancelled, false)).answer, 'CANCELLED_INPUT')
  const stopped = await open()
  const before = await wait(stopped, true)
  await api({op: 'conversation_stop', session: stopped, request: 'lookup'})
  Assert.equal((await control(stopped, {op: 'read', id: before.id})).state.status, 'cancelled')
  Assert.equal((await wait(stopped, false)).status, 'interrupted')
  const interrupted = await open()
  const orphan = await wait(interrupted, true)
  await restart()
  Assert.deepEqual(await control(interrupted, {op: 'read', id: orphan.id}), orphan)
  const answer = await control(interrupted, {...reply, id: orphan.id})
  Assert.equal(answer.state.answer, 'north')
  Assert.equal((await wait(interrupted, false)).status, 'interrupted')
  Assert.deepEqual(await control(interrupted, {op: 'read', id: orphan.id}), answer)
  await api({op: 'conversation_send', session: interrupted, request: 'recover', after: 'lookup', acknowledge: 'lookup', prompt: 'RECOVER_QUESTION_TEST ' + orphan.id})
  Assert.equal((await wait(interrupted, false)).answer, 'USED_NORTH')
  console.log('PASS private tool questions: native call, owner reply, duplicate, conflict, cancellation, stop, recovery without replay')
}
