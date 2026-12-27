import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
}

export async function verifyProcedure({ api, owner, editor, restart }: Host) {
  const role = 'executive'
  const create = async () => {
    const { session, digest } = await api({ op: 'session_new', role }, editor)
    await api({ op: 'session_create', role, session, digest }, editor)
    return session
  }
  const ask = async (session: string, request: string, prompt: string, after?: string) => {
    await api({ op: 'conversation_send', session, request, prompt, after }, editor)
    const end = Date.now() + 30_000
    while (Date.now() < end) {
      const { conversation } = await api({ op: 'conversation', session }, editor)
      const last = conversation.turns.at(-1)
      if (last?.request === request && last.state.status !== 'running') {
        Assert.equal(last.state.status, 'completed')
        return { revision: conversation.revision, answer: last.state.answer }
      }
      await new Promise(resolve => setTimeout(resolve, 50))
    }
    throw new Error('Procedure example timed out')
  }
  const session = await create()
  const run = (command: object, status = 200, identity = editor) => api({ op: 'procedure_learning', session, command }, identity, status)
  const first = 'period-original', last = 'period-corrected'
  await ask(session, first, 'PROCEDURE_SOURCE report this quarter for OLD_CLIENT')
  const { revision } = await ask(session, last, 'Use the previous completed quarter instead.', first)
  const start = { op: 'extract', revision: 0, window: { first, last, revision } }
  await run(start, 409, owner)
  await run({ op: 'finish', revision: 0, answer: 'fake' }, 409)
  const proposal = await run(start)
  Assert.equal(proposal.status, 'proposed')
  Assert.equal(proposal.proposal.questions.length, 2)
  await restart()
  Assert.deepEqual(await run({ op: 'read' }), proposal)
  const edit = await run({ op: 'edit', revision: proposal.revision, copy: proposal.proposal.copy })
  await run({ op: 'approve', revision: edit.revision, proof: 'not tested' }, 409)
  const ready = await run({ op: 'rehearse', revision: edit.revision,
    sample: { inputs: { account: 'Beta', period: 'Q3' }, facts: 'REHEARSAL_FACTS Beta closed Q3 at 90.', contains: ['Q3', '90'], excludes: ['OLD_CLIENT'] } })
  Assert.equal(ready.status, 'ready')
  Assert.equal(ready.output, 'Beta Q3 total 90')
  Assert.equal(await api({ op: 'catalog_read' }, editor), null)
  const approved = await run({ op: 'approve', revision: ready.revision, proof: ready.proof })
  Assert.equal(approved.catalog_status, 'present')
  const { catalog } = await api({ op: 'catalog_read' }, editor)
  Assert.deepEqual(catalog.procedures, [approved.procedure])
  Assert.deepEqual(catalog.selected, [])
  Assert.doesNotMatch(JSON.stringify(catalog), /OLD_CLIENT|REHEARSAL_FACTS|period-corrected|Beta/)
  Assert.equal((await ask(await create(), 'new-example', '/closed-period REUSE_METHOD for Delta')).answer, 'Reviewed method in use')
  await api({ op: 'catalog_replace', expected: 1, catalog: { ...catalog, procedures: [] } }, editor)
  Assert.equal((await run({ op: 'read' })).catalog_status, 'unconfirmed')
  await run({ op: 'approve', revision: ready.revision, proof: ready.proof }, 409)
  Assert.equal((await run({ op: 'discard', revision: approved.revision })).status, 'idle')
  console.log('PASS procedure extraction, private review after restart, isolated rehearsal, exact approval and new session invocation')
}
