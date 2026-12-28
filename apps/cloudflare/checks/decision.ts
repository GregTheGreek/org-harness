import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  member: string
  editor: string
  legal: string
  accounts: string
  dir: string
  restart(): Promise<void>
  reply(data: object): Promise<any>
  readback(data: object | null): Promise<any>
  inspect(forbidden: string[]): Promise<unknown>
}

async function until(read: () => Promise<any>, done: (state: any) => boolean) {
  const end = Date.now() + 30000
  for (;;) {
    const state = await read()
    if (done(state)) return state
    if (Date.now() >= end) throw new Error('Decision check timed out: ' + JSON.stringify(state))
    await new Promise(resolve => setTimeout(resolve, 50))
  }
}

export async function verifyDecision({ api, owner, member, editor, legal, accounts, dir, restart, inspect, readback, reply }: Host) {
  const create = async (identity = owner) => {
    const role = 'executive'
    const { session, digest } = await api({ op: 'session_new', role }, identity)
    await api({ op: 'session_create', role, session, digest }, identity)
    return session as string
  }
  const ask = async (session: string, request: string, prompt: string, identity = owner, after?: string) => {
    const turn = { op: 'conversation_send', session, request, prompt, after }
    await api(turn, identity)
    const state = await until(async () => {
      const { conversation } = await api({ op: 'conversation', session }, identity)
      return conversation.turns.find((t: { request: string }) => t.request === request)?.state
    }, value => {
      Assert.notEqual(value?.status, 'interrupted', JSON.stringify(value))
      return value?.status === 'completed'
    })
    return state.answer as string
  }
  const note = { op: 'memory_write', audience: 'organization', id: 'release-window', request: 'window-v1', at_ms: 100,
    kind: 'reference', title: 'Release window', summary: 'Release timing', document: 'Tuesday is the provisional target.',
    review: { evidence: 'Reviewed schedule', uncertainty: 'Requires legal sign-off.' } }
  const lookup = { op: 'memory_read', audience: note.audience, id: note.id }
  const plan = { op: 'artifact_read', id: 'release-plan', revision: 2 }
  const preview = { op: 'copy_preview', id: 'release-update', revision: 2 }
  for (const identity of [editor, legal, accounts]) await api({ op: 'snapshot', format: 'records' }, identity)
  const roster = await api({ op: 'team' })
  await api({ op: 'team_set', revision: roster.revision, principal: 'editor',
    membership: { ...roster.members.editor, organization_access: 'write' } })
  await api(note)
  const returning = await create(member)
  Assert.equal(await ask(returning, 'initial', 'Report the current team date.', member), note.document)
  const catalog = await api({ op: 'github_catalog' })
  const procedure = { id: 'release', revision: 'v1', required: ['github_issues_list'], title: 'Release planning',
    description: 'When a launch date changes', instructions: 'RELEASE_PLAYBOOK Check the active issue and flag unresolved approvals.' }
  await api({ op: 'catalog_replace', expected: null, catalog: { ...catalog, procedures: [procedure], selected: [procedure.id] } })
  const earlier = await create()
  await ask(earlier, 'planning', 'Open the release file and prepare an internal draft. Use Wednesday as the target. No announcement before legal signs off. Board reference BOARD_ONLY_71.')
  const original = await api({ ...plan, revision: 1 })
  Assert.match(original.document.body, /Wednesday/)
  const firstCopy = await api({ ...preview, revision: 1 })
  Assert.match(firstCopy.preview.message.body, /Wednesday/)
  await restart()

  const current = await create()
  const explanation = await ask(current, 'refresh', 'Refresh the release plan and draft from current evidence. Explain any conflict. Keep it pending.')
  for (const fact of ['Tuesday', 'Wednesday', 'Friday', 'Legal review unresolved']) Assert.ok(explanation.includes(fact))
  const revised = await api(plan)
  Assert.equal(revised.info.id, original.info.id)
  Assert.match(revised.document.body, /Friday/)
  Assert.match(revised.document.uncertainty, /Legal review unresolved/)
  Assert.match(revised.document.evidence, /issues\/9 2026-01-02T12:00:00Z/)
  Assert.deepEqual(await api({ ...plan, revision: 1 }), original)
  Assert.equal((await api({ op: 'artifact_list' })).entries.length, 1)
  const edited = await api(preview)
  Assert.equal(edited.send_authorized, false)
  Assert.deepEqual(edited.preview.message.destination, firstCopy.preview.message.destination)
  Assert.match(edited.preview.message.body, /Friday/)
  await api({ ...preview, revision: 1, op: 'endorse' }, owner, 409)
  await api(plan, member, 409)
  await api(preview, member, 409)
  await api({ op: 'conversation', session: earlier }, member, 409)
  Assert.equal((await api(lookup, member)).revision, 1)
  console.log('PASS decision: cold private recall, selected procedure, changing source, original brief and pending draft revised in place')

  await ask(current, 'confirmation', 'Use Friday as the target. The customer update still needs legal review. Internal code EXEC_ONLY_92.', owner, 'refresh')
  const review = (session: string, command: object, identity = owner, status = 200) => api({ op: 'memory_review', session, command }, identity, status)
  const read = { op: 'read' }
  const policy = { interval_ms: 60000, timeout_ms: 10000, attempts: 2, requests: 8, requests_per_attempt: 8, request_bytes: 500000,
    page_gates: 1000, page_bytes: 1000000, proposals: 2 }
  const propose = async (session: string) => {
    await review(session, { op: 'enable', revision: (await review(session, read)).revision, policy })
    const state = await until(() => review(session, read), value => {
      Assert.notEqual(value.phase.status, 'incomplete', JSON.stringify(value.phase))
      return value.pending.length === 1
    })
    Assert.equal(state.pending[0].draft.correction.target.id, note.id)
    return state
  }
  const prior = await propose(earlier)
  const latest = await propose(current)
  Assert.equal(prior.pending[0].request, 'planning')
  Assert.equal(latest.pending[0].request, 'confirmation')
  await review(earlier, { op: 'link', revision: prior.revision, coordinator: current })
  const join = { op: 'consolidate', revision: latest.revision, sources: [earlier] }
  await review(current, join, member, 409)
  const compared = await review(current, join)
  Assert.equal(compared.group.last.conflicts, 1)
  const [group] = compared.comparison.groups
  Assert.deepEqual(group.candidates.map((entry: { session: string }) => entry.session).sort(), [earlier, current].sort())
  Assert.equal(group.competing, true)
  Assert.equal(group.stale, false)
  Assert.equal(group.current.revision, 1)
  const id = latest.pending[0].id
  const decide = (op: string, revision: number, extra = {}, status = 200) => review(current, { op, revision, id, ...extra }, owner, status)
  await decide('approve', compared.revision, {}, 409)
  const copy = { audience: note.audience, target: { id: note.id, revision: 1 }, title: note.title, summary: 'Friday target',
    document: 'Target Friday. Legal review outstanding.', kind: note.kind, evidence: 'Confirmed schedule change', uncertainty: 'Release is conditional.' }
  const pending = await decide('edit', compared.revision, { copy })
  await review(current, { op: 'approve', revision: pending.revision, id }, member, 409)
  Assert.equal((await api(lookup, member)).revision, 1)
  const concurrent = { ...note, expected: 1, request: 'window-v2', at_ms: 200, document: 'Tuesday. Require a rollback plan.' }
  await api(concurrent, member, 401)
  await api(concurrent, editor)
  const stale = await decide('approve', pending.revision)
  Assert.equal(stale.pending[0].publication.conflict, true)
  Assert.equal((await api(lookup, member)).state.note.document, concurrent.document)
  const target = await review(current, { op: 'inspect', audience: note.audience, id: note.id })
  Assert.equal(target.revision, 2)
  Assert.equal(target.state.note.provenance.principal, 'editor')
  const resolved = { ...copy, target: { id: note.id, revision: target.revision }, document: copy.document + ' Require a rollback plan.' }
  const ready = await decide('edit', stale.revision, { copy: resolved })
  await restart()
  Assert.deepEqual((await review(current, read)).pending[0].publication.copy, resolved)
  const committed = await decide('approve', ready.revision)
  const publication = committed.pending[0].publication
  Assert.equal(publication.status, 'saved')
  Assert.equal(publication.receipt.id, note.id)
  Assert.equal(publication.receipt.revision, 3)
  await decide('approve', ready.revision, {}, 409)
  const canonical = await api(lookup, member)
  Assert.deepEqual(canonical, publication.current)
  Assert.equal(canonical.state.note.document, resolved.document)
  const now = await review(current, { ...join, revision: committed.revision })
  Assert.equal(now.comparison.groups[0].stale, true)
  await review(current, { op: 'pause', revision: now.revision })
  await review(earlier, { op: 'pause', revision: (await review(earlier, read)).revision })
  console.log('PASS decision: two competing private corrections, concurrent change preserved, restart, one explicit approval, older proposal stale')

  Assert.equal(canonical.state.note.provenance.principal, 'owner')
  Assert.equal(await ask(returning, 'recheck', 'Recheck the team date.', member, 'initial'), resolved.document)
  const peer = await create(member)
  const handoff = await ask(peer, 'handoff', 'Prepare the engineering handoff from the approved release window. Preserve open dependencies.', member)
  Assert.equal(handoff, resolved.document)
  const file = await api({ op: 'artifact_read', id: 'engineering-handoff', revision: 1 }, member)
  Assert.equal(file.document.body, resolved.document)
  Assert.equal(file.document.evidence, 'release-window revision 3')
  const forbidden = [earlier, current, 'BOARD_ONLY_71', 'EXEC_ONLY_92', 'SOURCE_ONLY_SENTINEL', 'STALE_BODY_WITHHOLD',
    'DENIED_BODY_WITHHOLD', 'RELEASE_PLAYBOOK', 'team@example.test', 'Wednesday', 'Tuesday', 'release-update']
  Assert.deepEqual(await inspect(forbidden), { requests: 4, leaked: false })
  Assert.deepEqual(await inspect(['Friday target']), { requests: 4, leaked: true })
  for (const value of [canonical, file, await api({ op: 'snapshot', format: 'records' }, member), await api({ op: 'conversation', session: peer }, member)])
    for (const marker of forbidden) Assert.ok(!JSON.stringify(value).includes(marker), 'Private material in member state: ' + marker)
  for (const name of await Fs.readdir(Path.join(dir, 'storage/host-org-check'))) {
    const data = await Fs.readFile(Path.join(dir, 'storage/host-org-check', name))
    for (const marker of ['BOARD_ONLY_71', 'EXEC_ONLY_92', 'SOURCE_ONLY_SENTINEL', 'STALE_BODY_WITHHOLD', 'DENIED_BODY_WITHHOLD'])
      Assert.equal(data.includes(marker), false, 'Private excerpt in organization storage')
  }
  console.log('PASS decision: returning and new engineering sessions read the approved revision, isolated private evidence')

  const space = (await api({ op: 'space_create', name: 'Launch readiness', goal: 'Verify prerequisites before announcing' }, member)).id
  await api({ op: 'space_member', space, principal: 'legal', role: 'contributor' }, member)
  await api({ op: 'space_member', space, principal: 'accounts', role: 'viewer' }, member)
  const checklist = { op: 'space_artifact', space }
  const readChecklist = { ...checklist, command: { op: 'read', id: 'readiness' } }
  const share = { id: 'readiness', expected: null, document: { kind: 'markdown', title: 'Readiness',
    summary: 'Release gates', body: file.document.body, evidence: file.document.evidence, uncertainty: 'Awaiting legal.' } }
  const first = await api({ ...checklist, command: { op: 'write', write: share } }, member)
  Assert.equal(first.contributor, 'member')
  Assert.equal(first.info.revision, 1)
  await api(readChecklist, editor, 409)
  await api({ op: 'artifact_read', id: file.info.id, revision: 1 }, legal, 409)
  const shared = (await api(readChecklist, legal)).artifact
  Assert.equal(shared.document.body, resolved.document)
  const signoff = 'Legal has withheld sign-off.'
  const update = { ...checklist, command: { op: 'write', write: {
    ...share, expected: shared.info.revision, document: { ...shared.document, body: shared.document.body + ' ' + signoff, uncertainty: 'Awaiting rollback plan.' },
  } } }
  await api(update, accounts, 409)
  Assert.equal((await api(update, legal)).contributor, 'legal')
  await api(update, member, 409)
  await restart()
  const gate = await api(readChecklist, accounts)
  Assert.equal(gate.contributor, 'legal')
  Assert.equal(gate.artifact.info.revision, 2)
  Assert.equal(gate.artifact.document.body, resolved.document + ' ' + signoff)
  Assert.equal((await api({ ...checklist, command: { ...readChecklist.command, revision: 1 } }, accounts)).contributor, 'member')
  const client = await create(accounts)
  const reviewedExcerpt = gate.artifact.document.body.slice(resolved.document.length).trim()
  const prompt = 'Prepare a customer update for customer@example.test using the approved target. Draft only. Reviewed checklist excerpt: ' + reviewedExcerpt
  Assert.match(await ask(client, 'communicate', prompt, accounts), /Draft pending/)
  const pendingCustomer = { op: 'copy_preview', id: 'customer-update', revision: 1 }
  const external = await api(pendingCustomer, accounts)
  Assert.equal(external.send_authorized, false)
  Assert.equal(external.preview.message.destination.recipient, 'customer@example.test')
  Assert.match(external.preview.message.body, /targeting Friday, subject to legal review and a rollback plan/)
  const customerWork = await api({ op: 'snapshot', format: 'records' }, accounts)
  Assert.equal(customerWork.actions.length, 1)
  Assert.equal(customerWork.actions[0].state.status, 'pending_review')
  Assert.equal(customerWork.task_attempts.length, 0)
  Assert.equal((await api({ op: 'space_history', space }, accounts)).sessions.length, 0)
  await api(pendingCustomer, legal, 409)
  Assert.deepEqual(await inspect([...forbidden, peer, returning]), { requests: 5, leaked: false })
  Assert.deepEqual(await inspect([signoff]), { requests: 5, leaked: true })
  console.log('PASS decision: engineering shared reviewed text, legal withheld approval, accounts found and read a separate private draft without sending')

  const denied = await create()
  Assert.match(await ask(denied, 'unavailable', 'Check the release plan again. Report any access gap.'), /unavailable/)
  Assert.deepEqual(await api({ op: 'artifact_read', id: plan.id }), revised)
  Assert.deepEqual(await api(preview), edited)
  Assert.deepEqual(await api(lookup), canonical)
  const snapshot = await api({ op: 'snapshot', format: 'records' })
  Assert.equal(snapshot.actions.length, 1)
  Assert.equal(snapshot.actions[0].state.status, 'pending_review')
  Assert.equal(snapshot.task_attempts.length, 0)
  const method = { ...note, id: 'release-method', request: 'method-v1', title: 'Release reference', document: 'Check the planning board.' }
  await api(method)
  await api({ op: 'artifact_write', write: { id: 'lookup-guide', expected: null, document: {
    title: 'Operating checklist', kind: 'markdown', summary: 'Release status', body: method.document,
    evidence: 'release-method revision 1', uncertainty: 'Check for updates.' } } }, member)
  const correction = (control: object, identity = owner, status = 200) => api({ op: 'source_correction', control }, identity, status)
  Assert.match(await ask(await create(), 'discover', 'Check the operating reference against the current source.'), /Private correction pending/)
  const proposed = await correction(read)
  Assert.equal(proposed.status, 'proposed')
  Assert.equal(proposed.pending.proof.observation.key.id, 'I_method')
  Assert.ok(!JSON.stringify(proposed).includes('SOURCE_WORKING_DETAIL'))
  Assert.equal((await correction(read, member)).status, 'idle')
  await correction({ op: 'approve', revision: proposed.revision }, owner, 409)
  await correction({ op: 'propose', draft: proposed.pending.draft }, owner, 409)
  const replacement = { title: 'Release reference', summary: 'Updated lookup', document: 'Check the release record for current status.',
    evidence: 'Reviewed change in release tracking', uncertainty: 'Release team only', target: { id: method.id, revision: 1 }, kind: 'reference', audience: 'organization' }
  const editMethod = { op: 'edit', revision: proposed.revision, copy: replacement }
  await correction({ ...editMethod, copy: { ...replacement, audience: 'personal' } }, owner, 409)
  const saved = await correction(editMethod)
  Assert.equal((await api({ ...lookup, id: method.id }, member)).revision, 1)
  await restart()
  const approveMethod = { op: 'approve', revision: saved.revision }
  const recheck = { op: 'recheck', revision: saved.revision }
  await correction(recheck, member, 409)
  await correction({ ...recheck, revision: proposed.revision }, owner, 409)
  await correction(approveMethod, member, 409)
  await correction(approveMethod, owner, 409)
  Assert.deepEqual(await correction(recheck), { revision: saved.revision, evidence: { status: 'current' } })
  Assert.deepEqual(await correction(read), saved)
  Assert.equal((await api({ ...lookup, id: method.id }, member)).revision, 1)
  await correction(approveMethod)
  await restart()
  const published = await correction(read)
  Assert.equal(published.receipt.revision, 2)
  Assert.deepEqual(published.proof, proposed.pending.proof)
  Assert.equal((await correction(read, member)).status, 'idle')
  await correction({ op: 'discard', revision: published.revision }, owner, 409)
  await correction({ op: 'acknowledge', revision: saved.revision }, owner, 409)
  Assert.equal((await correction({ op: 'acknowledge', revision: published.revision })).status, 'idle')
  await correction(approveMethod, owner, 409)
  Assert.equal(await ask(await create(member), 'lookup', 'Where should I check release status? Update the operating checklist.', member), replacement.document)
  const applied = await api({ op: 'artifact_read', id: 'lookup-guide' }, member)
  Assert.equal(applied.info.revision, 2)
  Assert.equal((await api({ op: 'artifact_read', id: 'lookup-guide', revision: 1 }, member)).document.body, method.document)
  Assert.equal(applied.document.body, replacement.document)
  Assert.equal(applied.document.evidence, 'release-method revision 2')
  Assert.doesNotMatch(JSON.stringify(applied), /SOURCE_WORKING_DETAIL|I_method|planning board/)
  console.log('PASS correction: foreground source discovery, private proposal, exact approved revision after restart, peer sees only reviewed guidance')
  const team = await api({ op: 'team' })
  await api({ op: 'team_set', revision: team.revision, principal: 'member', membership: { status: 'revoked' } })
  await api(lookup, member, 401)
  await api({ op: 'conversation', session: peer }, member, 401)
  await api({ op: 'artifact_read', id: 'engineering-handoff', revision: 1 }, member, 401)
  await api(readChecklist, member, 401)
  Assert.deepEqual(await api(readChecklist, accounts), gate)
  Assert.deepEqual(await api(pendingCustomer, accounts), external)
  console.log('PASS decision: denied refresh preserved work, revoked peer lost access, checklist retained for other members')

  await verifyAction({ api, owner, member, editor, restart, readback, reply })
}

async function verifyAction({ api, owner, member, editor, restart, readback, reply }: Pick<Host, 'api' | 'owner' | 'member' | 'editor' | 'restart' | 'readback' | 'reply'>) {
  const id = 'verify-copy'
  const task = (command: object) => api({ op: 'tasks', command: { id, ...command } })
  const settled = (status: string) => until(async () => {
    const page = await api({ op: 'snapshot', format: 'records' })
    if (!page.task_worker.active) return task({ command: 'read' })
  }, value => value?.state.status === status)
  const recorded = await task({ command: 'create', role: 'executive', details: {
    title: 'Verify the release copy', rationale: 'Need provider evidence', description: 'Prepare a draft. Wait for verified execution by the connected test writer. Check the result.' } })
  await task({ command: 'change', revision: recorded.revision, change: { command: 'start' } })
  const waiting = await settled('waiting_for_action')
  const copy = { id: 'wait-copy', revision: 1 }
  const { preview: pending } = await api({ op: 'copy_preview', ...copy })
  Assert.equal(waiting.state.wait.payload_digest, pending.payload_digest)
  await api({ op: 'endorse', ...copy })
  const result = { action: copy.id, revision: 4, connection_revision: 'fixture', readback: { provider_id: 'accepted', message: pending.message, observed_at_ms: 5 } }
  await api({ op: 'action_readback', ...result }, owner, 409)
  Assert.ok((await readback(result)).error)
  Assert.deepEqual(await readback(null), { seeded: true })
  await restart()
  Assert.ok((await readback({ ...result, connection_revision: 'replacement' })).error)
  Assert.ok((await readback({ ...result, readback: { ...result.readback, provider_id: 'other' } })).error)
  Assert.deepEqual(await task({ command: 'read' }), waiting)
  const receipts = await Promise.all([readback(result), readback(result)])
  Assert.deepEqual(receipts.map(r => r.ok.duplicate).sort(), [false, true])
  const done = await settled('reviewable')
  Assert.equal(done.binding.session, waiting.binding.session)
  Assert.equal(done.revision, 5)
  Assert.equal(done.state.summary, 'Release copy verified. No reply confirmed.')
  const actionInput = await task({ command: 'event_receipt', revision: waiting.revision + 1 })
  Assert.equal(actionInput.model_input, 'model_responded')
  Assert.equal(actionInput.worker, 'finished')
  Assert.equal((await readback(result)).ok.duplicate, true)
  Assert.deepEqual(await task({ command: 'read' }), done)
  Assert.equal((await api({ op: 'snapshot', format: 'records' })).task_worker.quota.turns, 2)
  console.log('PASS readback: exact result, duplicate race, two settled turns on one task, outcome awaits human acceptance')

  const arm = { command: 'watch_reply', action: copy.id, verified_revision: receipts[0].ok.verified_revision, expires_at_ms: Date.now() + 60_000 }
  const request = { op: 'tasks', command: { ...arm, id, revision: done.revision } }
  await api(request, member, 401)
  await api(request, editor, 409)
  const first = await task({ ...arm, revision: done.revision })
  Assert.equal(first.state.status, 'waiting_for_reply')
  const cancelled = await task({ command: 'change', change: { command: 'cancel_reply' }, revision: first.revision })
  Assert.deepEqual(cancelled.state, done.state)
  const watch = await task({ ...arm, revision: cancelled.revision })
  await restart()
  const receipt = { task: id, session: waiting.binding.session, action: copy.id, verified_revision: arm.verified_revision,
    account: 'local-imports', connection_revision: 'fixture', revision: watch.revision, in_reply_to: 'accepted',
    provider_id: 'PRIVATE_REPLY_ID', received_at_ms: Date.now() }
  await api({ op: 'reply_observed', observation: receipt }, owner, 409)
  for (const changed of [{ revision: first.revision }, { session: 'another' }, { account: 'other' },
    { connection_revision: 'replacement' }, { in_reply_to: 'another' }, { provider_id: 'accepted' }, { received_at_ms: arm.expires_at_ms }]) {
    Assert.ok((await reply({ ...receipt, ...changed })).error)
  }
  Assert.deepEqual(await task({ command: 'read' }), watch)
  const delivered = await Promise.all([reply(receipt), reply(receipt)])
  Assert.deepEqual(delivered.map(r => r.ok.duplicate).sort(), [false, true])
  Assert.equal(delivered[0].ok.request, delivered[1].ok.request)
  const followup = await settled('reviewable')
  Assert.equal(followup.revision, watch.revision + 2)
  Assert.equal(followup.state.summary, 'Reply matched. Contents unknown.')
  await restart()
  const replyInput = await task({ command: 'event_receipt', revision: watch.revision + 1 })
  Assert.equal(replyInput.request, delivered[0].ok.request)
  Assert.equal(replyInput.model_input, 'model_responded')
  Assert.notEqual(replyInput.request, actionInput.request)
  const earlier = await task({ command: 'event_receipt', revision: waiting.revision + 1 })
  Assert.equal(earlier.request, actionInput.request)
  Assert.equal(earlier.worker, 'superseded')
  Assert.equal(earlier.model_input, 'model_responded')
  Assert.equal((await reply(receipt)).ok.duplicate, true)
  Assert.deepEqual(await task({ command: 'read' }), followup)
  Assert.equal((await api({ op: 'snapshot', format: 'records' })).task_worker.quota.turns, 3)
  console.log('PASS reply: private exact receipt, cancelled and stale watches, restart, one continuation awaiting human acceptance')
}
