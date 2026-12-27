import * as Assert from 'node:assert/strict'

type Host = {
  api(command: object, identity?: string, status?: number): Promise<any>
  owner: string
  editor: string
  restart(): Promise<void>
}

export async function verifyStanding({ api, editor, owner, restart }: Host) {
  const previous = await api({ op: 'catalog_read' }, editor)
  const procedure = { id: 'brief', revision: 'v1', title: 'Brief', description: 'Summarize the closed period',
    required: [], instructions: 'Compare the approved reporting periods.' }
  await api({ op: 'catalog_replace', expected: previous.revision, catalog: { ...previous.catalog, procedures: [procedure] } }, editor)
  const { catalog } = await api({ op: 'host_health' }, editor)
  const clock = (command: object) => api({ op: 'member_clock', command }, editor)
  const { revision } = await clock({ op: 'confirm', zone: 'UTC', revision: (await clock({ op: 'read' })).revision })
  const run = (control: object, status = 200, identity = editor) => api({ op: 'standing', assignment: 'brief', control }, identity, status)
  const read = () => run({ op: 'read' })
  const list = (identity = editor) => api({ op: 'standing_list', page: { limit: 5 } }, identity)
  Assert.deepEqual(await list(), {items: [], next: null})
  await api({ op: 'standing_list', principal: 'owner', page: { limit: 1 } }, editor, 400)
  Assert.equal((await read()).status, 'empty')
  await run({ op: 'poll' }, 409)
  await run({ op: 'dispatch', attempt: 'fake', bytes: 1 }, 409)
  const assignment = { procedure: procedure.id, expected: procedure.revision, pin: catalog.pin, instruction: 'SCHEDULED_REPORT for this period',
    schedule: { revision, zone: 'UTC', cron: '* * * * *', gap: 'skip', fold: 'earlier' }, accounts: [], memory: [],
    budget: { runs: 1, timeout_ms: 30000, request_bytes: 120000, max_tokens: 1024, pages: 0, page_items: 5 } }
  const preview = () => read().then(state => run({ op: 'preview', revision: state.revision, assignment }))
  const first = await preview()
  Assert.equal(first.review.dates.length, 3)
  Assert.equal(first.review.warning, 'high_frequency')
  Assert.equal(first.alarm_ms, null)
  await run({ op: 'approve', revision: first.revision, proof: 'wrong' }, 409)
  Assert.equal((await run({ op: 'read' }, 200, owner)).status, 'empty')
  await restart()
  Assert.deepEqual(await read(), first)
  if (Date.now() % 60000 > 58000) await new Promise(resolve => setTimeout(resolve, 2100))
  const ready = await preview()
  const grant = await run({ op: 'approve', revision: ready.revision, proof: ready.review.proof })
  Assert.equal(grant.status, 'scheduled')
  const end = Date.now() + 30000
  let state = await read()
  while (['running', 'scheduled'].includes(state.status) && Date.now() < end) {
    await new Promise(resolve => setTimeout(resolve, 50))
    state = await read()
  }
  Assert.equal(state.status, 'exhausted')
  Assert.equal(state.runs, 1)
  Assert.equal(state.alarm_ms, null)
  Assert.doesNotMatch(JSON.stringify(state), /Scheduled brief ready/)
  const receipt = await run({ op: 'run', number: 1 })
  Assert.equal(receipt.result.message, 'Scheduled brief ready')
  const page = await list()
  Assert.equal(page.items[0].assignment, 'brief')
  Assert.equal(page.items[0].last.status, 'completed')
  Assert.doesNotMatch(JSON.stringify(page), /SCHEDULED_REPORT|Scheduled brief ready/)
  Assert.deepEqual(await list(owner), {items: [], next: null})
  Assert.equal(receipt.stage.status, 'dispatched')
  Assert.equal(receipt.proof, ready.review.proof)
  Assert.equal(receipt.earliest_due_ms, grant.alarm_ms)
  await run({ op: 'run', number: 1 }, 409, owner)
  await run({ op: 'revoke', revision: state.revision })
  await restart()
  Assert.equal((await read()).status, 'revoked')
  Assert.deepEqual(await run({ op: 'run', number: 1 }), receipt)
  console.log('PASS authenticated standing assignment, isolated alarm inference, exact approval, budget, restart and private receipt')
}
