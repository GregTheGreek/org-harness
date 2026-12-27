import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  legal: string
  restart(): Promise<void>
}

export async function verifyProcedure({ api, owner, editor, legal, restart }: Host) {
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
  const use = async (account: string, correction: string) => {
    const session = await create()
    const first = 'report', last = 'repair'
    await ask(session, first, '/closed-period REUSE_METHOD for ' + account)
    const { revision } = await ask(session, last, correction, first)
    return { session, window: { first, last, revision } }
  }
  const prior = await use('Cedar', 'Show the unit so the totals can be compared.')
  const focus = await use('Rowan', 'State the currency when reporting totals.')
  const single = await use('Willow', 'State the currency once only.')
  const refine = { op: 'refine', revision: 0, id: approved.procedure.id, expected: approved.procedure.revision, window: focus.window, prior: [prior] }
  const review = (command: object, status = 200, session = focus.session) => api({ op: 'procedure_learning', session, command }, editor, status)
  const found = await review({ op: 'uses', window: { limit: 1 } })
  Assert.deepEqual(found.uses, [{ request: 'report', id: 'closed-period', revision: approved.procedure.revision }])
  Assert.equal(found.revision, focus.window.revision)
  Assert.deepEqual((await review({ op: 'uses', window: { limit: 1, cursor: found.next } })).uses, [])
  Assert.doesNotMatch(JSON.stringify(found), /Rowan|State the currency/)
  await review({ ...refine, prior: [] }, 409)
  await review({ ...refine, prior: [focus] }, 409)
  await review({ ...refine, prior: [prior, prior] }, 409)
  await review({ ...refine, expected: 'wrong' }, 409)
  await review({ ...refine, cases: [{ turns: [] }] }, 409)
  const keep = await review({ ...refine, window: single.window }, 200, single.session)
  Assert.equal(keep.status, 'kept')
  await review({ op: 'edit', revision: keep.revision, copy: proposal.proposal.copy }, 409, single.session)
  const suggested = await review(refine)
  Assert.equal(suggested.status, 'proposed')
  Assert.deepEqual(suggested.proposal.evidence, ['example-1', 'example-2'])
  Assert.equal(suggested.change.why, 'Repeated unit ambiguity.')
  Assert.doesNotMatch(JSON.stringify(suggested), /Cedar|Rowan|State the currency/)
  const copy = suggested.proposal.copy
  for (const modify of [{ id: 'copy' }, { title: 'Override' }, { required: ['export'] }, { steps: ['State the currency when reporting totals.'] }])
    await review({ op: 'edit', revision: suggested.revision, copy: { ...copy, ...modify } }, 409)
  const changed = await review({ op: 'edit', revision: suggested.revision, copy })
  const firstSample = { inputs: { account: 'Delta', period: 'Q1' }, facts: 'NEW_FACTS Delta closed Q1 at 55 EUR.', contains: ['Q1', '55', 'EUR'], excludes: ['Cedar'] }
  const secondSample = { inputs: { account: 'Echo', period: 'Q4' }, facts: 'NEW_FACTS Echo closed Q4 at 22 GBP.', contains: ['Q4', '22', 'GBP'], excludes: ['Rowan'] }
  const checked = await review({ op: 'rehearse', revision: changed.revision, sample: firstSample })
  Assert.equal(checked.status, 'edited')
  await restart()
  Assert.deepEqual(await review({ op: 'read' }), checked)
  await review({ op: 'approve', revision: checked.revision, proof: checked.change.regression.proof }, 409)
  await review({ op: 'rehearse', revision: checked.revision, sample: { ...firstSample, facts: 'Some other facts' } }, 409)
  const tested = await review({ op: 'rehearse', revision: checked.revision, sample: secondSample })
  Assert.equal(tested.status, 'ready')
  Assert.deepEqual((await api({ op: 'catalog_read' }, editor)).catalog, catalog)
  await review({ op: 'approve', revision: tested.revision, proof: ready.proof }, 409)
  const revised = await review({ op: 'approve', revision: tested.revision, proof: tested.proof })
  Assert.equal(revised.catalog_status, 'present')
  Assert.notEqual(revised.procedure.revision, approved.procedure.revision)
  const replacement = await api({ op: 'catalog_read' }, editor)
  Assert.deepEqual(replacement.catalog, { ...catalog, procedures: [revised.procedure] })
  Assert.equal((await ask(await create(), 'fresh', '/closed-period REVISED_REUSE')).answer, 'New method in use')
  const origin = (await api({ op: 'host_health' }, editor)).catalog.pin
  const exportCommand = { op: 'procedure_transfer', pin: origin, command: { op: 'export', id: revised.procedure.id, expected: revised.procedure.revision } }
  const packet = await api(exportCommand, editor)
  Assert.deepEqual(packet, { procedure: revised.procedure })
  Assert.doesNotMatch(JSON.stringify(packet), /OLD_CLIENT|REHEARSAL_FACTS|Cedar|Rowan|period-corrected/)
  await api({ op: 'catalog_replace', expected: null, catalog: { ...catalog, procedures: [], selected: [] } }, legal)
  await api(exportCommand, legal, 409)
  const target = (await api({ op: 'host_health' }, legal)).catalog.pin
  const transfer = (command: object, status = 200) => api({ op: 'procedure_transfer', pin: target, command }, legal, status)
  const preview = await transfer({ op: 'preview', ...packet })
  Assert.deepEqual(preview.procedure, revised.procedure)
  const approve = { op: 'approve', proof: preview.proof, ...packet }
  await transfer({ ...approve, procedure: { ...packet.procedure, title: 'Altered' } }, 409)
  Assert.deepEqual((await api({ op: 'catalog_read' }, legal)).catalog.procedures, [])
  await restart()
  const saved = await transfer(approve)
  Assert.equal(saved.status, 'installed')
  Assert.deepEqual((await api({ op: 'host_health' }, legal)).catalog.pin, saved.pin)
  const adopted = (await api({ op: 'catalog_read' }, legal)).catalog
  Assert.deepEqual(adopted.procedures, [revised.procedure])
  Assert.deepEqual(adopted.selected, [])
  await transfer(approve, 409)
  Assert.deepEqual(await api({ op: 'catalog_read' }, editor), replacement)
  console.log('PASS one reviewed procedure across two member catalogs, verified readback without activation')
  await api({ op: 'catalog_replace', expected: replacement.revision, catalog: { ...catalog, procedures: [] } }, editor)
  Assert.equal((await run({ op: 'read' })).catalog_status, 'unconfirmed')
  await run({ op: 'approve', revision: ready.revision, proof: ready.proof }, 409)
  Assert.equal((await run({ op: 'discard', revision: approved.revision })).status, 'idle')
  console.log('PASS procedure extraction, repeated use, abstention, restart, regression and transfer rehearsals, exact approval and fresh invocation')
}
