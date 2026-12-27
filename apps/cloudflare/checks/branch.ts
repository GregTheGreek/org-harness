import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
}

export async function verifyBranch({ api, owner, editor, restart }: Host) {
  const role = 'executive'
  const { session, digest } = await api({ op: 'session_new', role })
  await api({ op: 'session_create', role, session, digest })
  const send = async (session: string, request: string, prompt: string, after?: string) => {
    await api({ op: 'conversation_send', session, request, prompt, after })
    for (const end = Date.now() + 30000; Date.now() < end;) {
      const { conversation } = await api({ op: 'conversation', session })
      const turn = conversation.turns.at(-1)
      if (turn?.request === request && turn.state.status !== 'running') {
        Assert.equal(turn.state.status, 'completed', JSON.stringify(turn.state))
        return conversation
      }
      await new Promise(resolve => setTimeout(resolve, 50))
    }
    throw new Error('Branch turn did not finish')
  }
  const first = await send(session, 'first', 'BRANCH_POINT')
  const later = await send(session, 'second', 'BRANCH_LATER', 'first')
  const destination = '0190a3f4-0000-7000-8000-000000000042'
  const op = (extra = {}) => ({ op: 'conversation_branch', session, command: { destination, revision: later.revision, request: 'first', ...extra } })
  await api(op(), editor, 409)
  await api(op({ revision: first.revision }), owner, 409)
  await api(op({ transcript: [] }), owner, 409)
  const preview = await api(op())
  Assert.deepEqual(preview.branch.transcript, [{ role: 'user', content: 'BRANCH_POINT' }, { role: 'assistant', content: 'BRANCH_ANSWER' }])
  Assert.doesNotMatch(JSON.stringify(preview), /BRANCH_LATER/)
  await api(op({ digest: preview.digest, request: 'second' }), owner, 409)
  const commit = op({ digest: preview.digest })
  const created = await api(commit)
  Assert.equal(created.created, true)
  Assert.deepEqual(await api(commit), created)
  await restart()
  const child = await send(destination, 'alt', 'BRANCH_CHILD')
  Assert.equal(child.turns.length, 1)
  Assert.equal(child.turns[0].state.answer, 'EXACT_CUT')
  await restart()
  const again = await send(destination, 'more', 'BRANCH_AGAIN', 'alt')
  Assert.equal(again.turns.length, 2)
  Assert.equal(again.turns[1].state.answer, 'EXACT_CUT')
  Assert.deepEqual((await api({ op: 'conversation', session })).conversation.turns, later.turns)
  console.log('PASS private conversation branch: historical assistant cutoff, receipt, scope, restart, no later turns or replay')
}
