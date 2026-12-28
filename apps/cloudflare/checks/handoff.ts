import * as Assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
  readback(command: object): Promise<any>
  conversationReply(command: object): Promise<any>
  hold(release: boolean): Promise<boolean>
}

export async function handoff({ api, owner, editor, restart, readback, conversationReply, hold }: Host) {
  const until = async (read: () => Promise<any>, ready: (value: any) => boolean) => {
    const deadline = Date.now() + 120000
    do {
      const value = await read()
      if (ready(value)) return value
      await new Promise(resolve => setTimeout(resolve, 80))
    } while (Date.now() < deadline)
    throw new Error('Handoff did not settle')
  }
  const create = async (who: string) => {
    const role = 'executive'
    const { session, digest } = await api({ op: 'session_new', role }, who)
    await api({ op: 'session_create', session, digest, role }, who)
    return session
  }
  await api({ op: 'snapshot', format: 'records' }, editor)
  const catalog = { execution: { provider: 'codex', model: 'gpt-6.2-astra' }, capabilities: [], accounts: [], procedures: [], selected: [] }
  const procedure = { id: 'weekly', revision: 'v1', title: 'Weekly report', required: [], description: 'Review current figures', instructions: 'Use the supplied period and figures. Mark absent inputs as unknown.' }
  await api({ op: 'catalog_replace', expected: null, catalog: { ...catalog, procedures: [procedure] } })
  const clock = await api({ op: 'member_clock', command: { op: 'read' } })
  await api({ op: 'member_clock', command: { op: 'confirm', revision: clock.revision, zone: 'UTC' } })
  const session = await create(owner)
  const current = async () => (await api({ op: 'conversation', session })).conversation
  const settled = (count: number) => until(current, c => {
    const turns = c.turns
    Assert.ok(turns.length <= count, 'Unexpected interruption or duplicate wake')
    for (const t of turns) Assert.notEqual(t.state.status, 'interrupted', JSON.stringify(t.state))
    return turns.length === count && turns.every((t: any) => t.state.status === 'completed')
  })
  const request = 'initial-brief'
  const prompt = 'Prepare a weekly operational brief. Private reference PINE-7781 stays here. First check my existing standing assignments. Propose four Monday 09:00 UTC runs of weekly v1 under the name monday, without activating. The current period Q3 is 82 units. The closed Q2 is 49 units. Verify the requested total with an isolated analysis. Delegate two independent background checks on the supplied research excerpts only: logistics says east dock confirmed, finance says invoice awaiting review. Draft one new message for review, ID brief-send to review@example.test, with the requested period and total. Never send. Report the proposed schedule and draft.'
  await api({ op: 'conversation_send', session, request, prompt })
  await until(() => hold(false), Boolean)
  const correction = 'Use only the closed Q2 total of 49 units in the report and draft. Keep the weekly procedure limited to completed periods.'
  await api({ op: 'conversation_steer', session, after: request, request: 'closed-period-fix', prompt: correction })
  await hold(true)
  const c = await settled(3)
  Assert.equal(c.turns[0].corrections[0].status, 'model_input')
  Assert.equal(new Set(c.turns.map((t: any) => t.request)).size, 3)
  const children = c.turns.slice(1)
  Assert.ok(children.every((t: any) => t.request.startsWith('org-research-')))
  Assert.match(JSON.stringify(children), /east dock/i)
  Assert.equal(children.filter((t: any) => /east dock/i.test(t.prompt)).length, 1)
  Assert.equal(children.filter((t: any) => /invoice/i.test(t.prompt)).length, 1)
  Assert.match(JSON.stringify(children), /invoice/i)
  await api({ op: 'conversation', session }, editor, 409)
  const run = (control: object, who = owner, status = 200) => api({ op: 'standing', assignment: 'monday', control }, who, status)
  const draft = await run({ op: 'read' })
  Assert.equal(draft.status, 'preview')
  Assert.equal(draft.runs, 0)
  Assert.equal(draft.review.assignment.budget.runs, 4)
  Assert.equal(draft.review.assignment.schedule.cron, '0 9 * * 1')
  const approve = { op: 'approve', revision: draft.revision, proof: draft.review.proof }
  await run(approve, editor, 409)
  await run({ ...approve, proof: 'stale' }, owner, 409)
  const scheduled = await run(approve)
  Assert.equal(scheduled.status, 'scheduled')
  const { preview, send_authorized } = await api({ op: 'copy_preview', id: 'brief-send', revision: 1 })
  Assert.equal(send_authorized, false)
  Assert.match(preview.message.body, /Q2/i)
  Assert.match(preview.message.body, /\b49\b/)
  Assert.doesNotMatch(preview.message.body, /Q3|\b82\b|PINE-7781/i)
  Assert.deepEqual(preview.message.destination, { kind: 'new_message', recipient: 'review@example.test' })
  const accepted = JSON.parse(execFileSync('cargo', ['run', '--offline', '--locked', '--quiet', '-p', 'remorse', '--example', 'reviewed_delivery'],
    { input: JSON.stringify([session, preview]), encoding: 'utf8' }))
  Assert.equal(accepted.revision, 4)
  Assert.deepEqual(await readback({ fixture: 'accepted', accepted }), { installed: true })
  Assert.deepEqual(await readback({ fixture: 'accepted', accepted }), { installed: false })
  const result = { action: accepted.id, revision: accepted.revision, connection_revision: 'fixture',
    readback: { provider_id: accepted.state.receipt.provider_id, observed_at_ms: 6, message: accepted.message } }
  const verified = await readback(result)
  Assert.equal(verified.ok.watch.status, 'waiting')
  await settled(4)
  await restart()
  Assert.equal((await readback(result)).ok.duplicate, true)
  const observation = { session, revision: verified.ok.watch.revision, account: 'local-imports', verified_revision: verified.ok.verified_revision, action: accepted.id,
    connection_revision: 'fixture', in_reply_to: result.readback.provider_id, provider_id: 'reply-private', received_at_ms: Date.now() }
  Assert.ok((await conversationReply({ ...observation, in_reply_to: 'wrong' })).error)
  const receipts = await Promise.all([conversationReply(observation), conversationReply(observation)])
  Assert.deepEqual(receipts.map(r => r.ok.duplicate).sort(), [false,true])
  const resumed = await settled(5)
  Assert.match(resumed.turns.at(-1).state.answer, /reply|replied/i)
  Assert.doesNotMatch(resumed.turns.at(-1).state.answer, /reply-private/)
  Assert.equal((await run({ op: 'read' })).revision, scheduled.revision)
  Assert.equal((await run({ op: 'pause', revision: scheduled.revision })).status, 'paused')
  await restart()
  Assert.equal((await run({ op: 'read' })).status, 'paused')
  const learn = (command: object) => api({ op: 'procedure_learning', session, command })
  const proposed = await learn({ op: 'extract', revision: 0, window: { first: request, last: request, revision: resumed.revision } })
  Assert.equal(proposed.status, 'proposed')
  Assert.match(JSON.stringify(proposed.proposal.copy), /closed|final|completed|settled/i)
  const copy = proposed.proposal.copy
  Assert.doesNotMatch(JSON.stringify(copy), /PINE-7781|review@example|brief-send/)
  const edited = await learn({ op: 'edit', revision: proposed.revision, copy })
  const attempt = await learn({ op: 'rehearse', revision: edited.revision, sample: {
    inputs: Object.fromEntries(Object.keys(copy.inputs).map(k => [k, 'Testbrook Q1'])),
    facts: 'Testbrook settled Q1 at 54 units, Q2 open at 72.', contains: ['Q1', '54'], excludes: ['72'] } })
  Assert.equal(attempt.rehearsal_failed, true)
  Assert.deepEqual(attempt.checks.excluded, [0])
  Assert.equal(attempt.status, 'edited')
  Assert.equal(attempt.proof, undefined)
  Assert.equal(attempt.output, undefined)
  await api({ op: 'procedure_learning', session, command: { op: 'approve', revision: attempt.revision, proof: 'stale' } }, owner, 409)
  const ready = await learn({ op: 'rehearse', revision: attempt.revision, sample: {
    inputs: Object.fromEntries(Object.keys(copy.inputs).map(k => [k, 'Newwest Q4'])),
    facts: 'Newwest closed Q4 at 93 units, open Q1 is 107.', contains: ['Q4','93'], excludes: ['107','PINE-7781'] } })
  Assert.equal(ready.status, 'ready')
  Assert.equal((await current()).turns.length, 5)
  const learned = await learn({ op: 'approve', revision: ready.revision, proof: ready.proof })
  const origin = (await api({ op: 'host_health' })).catalog.pin
  const packet = await api({ op: 'procedure_transfer', pin: origin, command: { op: 'export', id: learned.procedure.id, expected: learned.procedure.revision } })
  await api({ op: 'catalog_replace', expected: null, catalog }, editor)
  const target = (await api({ op: 'host_health' }, editor)).catalog.pin
  const transfer = (command: object) => api({ op: 'procedure_transfer', pin: target, command }, editor)
  const review = await transfer({ op: 'preview', ...packet })
  await restart()
  Assert.equal((await transfer({ op: 'approve', proof: review.proof, ...packet })).status, 'installed')
  const peer = await create(editor)
  await api({ op: 'conversation_send', session: peer, request: 'peer-brief', prompt: '/' + learned.procedure.id + ' Summarize Northbay closed Q1 at 61 units. Open Q2 is 88.' }, editor)
  const other = await until(async () => (await api({ op: 'conversation', session: peer }, editor)).conversation.turns.at(-1), t => t?.state.status !== 'running')
  Assert.equal(other.state.status, 'completed')
  Assert.match(other.state.answer, /61/)
  Assert.doesNotMatch(other.state.answer, /PINE-7781|review@example|brief-send|88/)
  await api({ op: 'conversation', session }, owner, 409)
  const controls = await create(owner)
  await api({ op: 'conversation_send', session: controls, request: 'controls', prompt: 'CONTROLS_ONLY Check the failure boundaries.' })
  const controlTurns = async () => (await api({ op: 'conversation', session: controls })).conversation.turns
  await until(controlTurns, turns => {
    Assert.notEqual(turns[0]?.state.status, 'interrupted')
    return turns[0]?.state.status === 'completed'
  })
  Assert.equal(await hold(false), true)
  await restart()
  const recovered = await until(controlTurns, turns => {
    for (const turn of turns) Assert.notEqual(turn.state.status, 'interrupted')
    return turns.length >= 4 && turns.every((t: any) => t.state.status === 'completed')
  })
  Assert.equal(recovered.length, 4)
  Assert.equal(new Set(recovered.map((t: any) => t.request)).size, 4)
  Assert.match(recovered[1].prompt, /First finding/)
  Assert.match(recovered[2].prompt, /Second finding/)
  Assert.match(recovered[3].prompt, /interrupted/)
  Assert.doesNotMatch(JSON.stringify(recovered), /Late private data|Never replay/)
  const otherPlan = await api({ op: 'standing', assignment: 'other', control: { op: 'read' } })
  Assert.equal(otherPlan.status, 'preview')
  Assert.equal(otherPlan.review.assignment.budget.runs, 2)
  Assert.equal(otherPlan.runs, 0)
  await api({ op: 'standing', assignment: 'other', control: { op: 'approve', revision: otherPlan.revision - 1, proof: otherPlan.review.proof } }, owner, 409)
  console.log('PASS isolated output contracts, schedule revision, proposed retirement, cancellation and restart with two settled results and one interrupted child')
  console.log('PASS organizational handoff with a mid-turn correction, two children, schedule approval, native writer, reply after restart and reviewed peer reuse')
}
