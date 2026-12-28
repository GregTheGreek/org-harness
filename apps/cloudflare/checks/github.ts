import * as Provider from './Provider.ts'

const issue = { id: 'I_plan', number: 9, state: 'OPEN', url: 'https://github.com/example/product/issues/9', title: 'Release timing', updatedAt: '2026-01-01T12:00:00Z' }
const update = '2026-01-02T12:00:00Z'
let methodReads = 0
let calls = 0
let attempts = 0

export async function request(input: Request) {
  if (input.method !== 'POST' || input.redirect !== 'manual' || input.headers.get('authorization') !== 'Bearer PRIVATE_ISSUES')
    throw new Error('Invalid issue transport')
  const { query, variables } = await input.json() as { query: string; variables: Record<string, unknown> }
  if (variables.repo !== 'R_product' || !query.startsWith('query ') || query.includes('mutation') || !query.includes('viewer{id login}'))
    throw new Error('Wrong repository or query')
  if (query.startsWith('query Assigned(')) {
    if (variables.login !== 'operator' || !query.includes('filterBy:{assignee:$login,states:[OPEN]}') ||
        !query.includes('UPDATED_AT,direction:DESC') || query.includes(' body') || ![1, 2, 10].includes(Number(variables.first)))
      throw new Error('Unexpected assignment sample')
    const nodes = [
      { ...issue, id: 'I_one', title: 'EARLY_CONTROL_A package review', body: 'BODY_LEAK' },
      { ...issue, id: 'I_two', number: 10, url: 'https://github.com/example/product/issues/10', title: 'EARLY_CONTROL_B deadline review' },
    ].slice(0, Number(variables.first))
    const issues = variables.first === 10 ? { totalCount: nodes.length, pageInfo: { hasNextPage: false, endCursor: null }, nodes }
      : { totalCount: 5, pageInfo: { hasNextPage: true, endCursor: 'STOP' }, nodes }
    return Response.json({ data: { viewer: { id: 'U_owner', login: 'operator' }, node: { id: 'R_product', nameWithOwner: 'example/product', issues } } })
  }
  attempts++
  if (variables.first === 2) return new Response('DENIED_BODY_WITHHOLD', { status: 403 })
  if (variables.first === 6 || variables.first === 7) {
    const item = { ...issue, id: variables.first === 6 ? 'I_confirmed' : 'I_changing', title: 'Confirm the staging checklist' }
    const issues = { totalCount: 1, pageInfo: { hasNextPage: false, endCursor: null }, nodes: [item] }
    return Response.json({ data: { viewer: { id: 'U_owner', login: 'operator' }, node: { id: 'R_product', nameWithOwner: 'example/product', issues } } })
  }
  if (variables.first === 4) {
    const interrupted = { ...issue, id: 'I_interrupted', number: 12, url: 'https://github.com/example/product/issues/12' }
    const issues = { totalCount: 1, pageInfo: { hasNextPage: false, endCursor: null }, nodes: [interrupted] }
    return Response.json({ data: { viewer: { id: 'U_owner', login: 'operator' }, node: { id: 'R_product', nameWithOwner: 'example/product', issues } } })
  }
  if (variables.first === 3) {
    const next = variables.after === null
    if ((!next && variables.after !== 'checkpoint') || !query.includes('issues(first:') || query.includes(' body')) throw new Error('Unexpected checkpoint read')
    const closed = { ...issue, id: 'I_closed', number: 11, url: 'https://github.com/example/product/issues/11', state: 'CLOSED' }
    const issues = { totalCount: 2, pageInfo: { hasNextPage: next, endCursor: next ? 'checkpoint' : null }, nodes: [next ? issue : closed] }
    return Response.json({ data: { viewer: { id: 'U_owner', login: 'operator' }, node: { id: 'R_product', nameWithOwner: 'example/product', issues } } })
  }
  if (variables.first === 5 || variables.number === 23) {
    const entry = { ...issue, id: 'I_method', number: 23, url: 'https://github.com/example/product/issues/23', title: 'Process update' }
    const body = ++methodReads === 1 && variables.number === 23
      ? 'Changed while the review was open.'
      : 'SOURCE_WORKING_DETAIL Check the release record instead of the planning board.'
    const data = variables.number === 23 ? { issue: { ...entry, body } }
      : { issues: { totalCount: 1, pageInfo: { hasNextPage: false, endCursor: null }, nodes: [entry] } }
    return Response.json({ data: { viewer: { id: 'U_owner', login: 'operator' }, node: { id: 'R_product', nameWithOwner: 'example/product', ...data } } })
  }
  const n = ++calls
  const item = n >= 3 ? { ...issue, updatedAt: update } : issue
  let result
  if (n === 3 || n === 5) {
    if (variables.number !== 9 || !query.includes('issue(number:$number)')) throw new Error('Unexpected issue')
    result = { issue: { ...item, body: n === 3 ? 'STALE_BODY_WITHHOLD' : 'SOURCE_ONLY_SENTINEL Launch moved to Friday. Legal review unresolved.' } }
  } else {
    const page = n === 2
    if (variables.first !== 1 || variables.after !== (page ? 'cursor-1' : null) || !query.includes('issues(first:') || query.includes(' body'))
      throw new Error('Unexpected page')
    const first = { ...item, id: 'I_other', number: 10, url: 'https://github.com/example/product/issues/10', title: 'Other issue' }
    result = { issues: { totalCount: 2, pageInfo: { hasNextPage: !page, endCursor: page ? 'cursor-2' : 'cursor-1' }, nodes: [n === 1 ? first : item] } }
  }
  return Response.json({ data: { viewer: { id: 'U_owner', login: 'operator' }, node: { id: 'R_product', nameWithOwner: 'example/product', ...result } } })
}

export function step(body: string, outputs: { output: string }[]) {
  if (!body.includes('github_issue_read') || !body.includes('github_issues_list') || /STALE_BODY_WITHHOLD|DENIED_BODY_WITHHOLD|PRIVATE_ISSUES/.test(body))
    throw new Error('Source installation or stale release')
  const call = (name: string, input: unknown) => Provider.response({ name, input }, 'codex')
  const last = outputs.at(-1)?.output ?? ''
  const document = { title: 'Launch', summary: 'Launch timing', kind: 'markdown', body: 'Launch on Tuesday.', evidence: 'Earlier plan', uncertainty: 'Confirm schedule' }
  const id = 'launch-decision'
  switch (outputs.length) {
    case 0: return call('github_issues_list', { limit: 0 })
    case 1:
      if (!last.includes('limit') || !last.includes('after') || attempts) throw new Error('Missing list repair')
      return call('github_issues_export', {})
    case 2:
      if (!last.includes('unsupported call: github_issues_export') || attempts) throw new Error('Unavailable tool dispatched')
      return call('github_issue_read', { id: 'I_earlier', number: 9, updated_at: issue.updatedAt })
    case 3:
      if (!last.includes('latest github_issues_list') || attempts) throw new Error('Unverified detail dispatched')
      return call('memory_read', { id: 'shared-rule' })
    case 4:
      if (!last.includes('Tuesday')) throw new Error('Missing previous plan')
      return call('artifacts_write', { id, expected: null, document })
    case 5: return call('github_issues_list', { limit: 1 })
    case 6: {
      const page = JSON.parse(last)
      if (page.coverage !== 'incomplete' || page.next !== 'cursor-1' || page.records[0].id !== 'I_other') throw new Error('Incomplete page missing')
      return call('github_issues_list', { limit: 1, after: page.next })
    }
    case 7: {
      const page = JSON.parse(last)
      if (page.next !== null || page.coverage !== 'incomplete' || page.records[0].detail.source_id !== issue.id) throw new Error('Last page misrepresented')
      return call('github_issue_read', page.detail_inputs[0])
    }
    case 8:
      if (!last.includes('Issue changed')) throw new Error('Changed issue was not refused')
      return call('github_issues_list', { limit: 1 })
    case 9: return call('github_issue_read', JSON.parse(last).detail_inputs[0])
    case 10: {
      const page = JSON.parse(last)
      const record = page.records[0]
      if (page.account !== 'release' || page.configuration !== 'v1' || !page.observed_at_ms || record.id !== issue.id ||
          !record.summary.includes('SOURCE_ONLY_SENTINEL') || record.provenance[1] !== update || calls !== 5) throw new Error('Missing fresh evidence')
      return call('artifacts_write', { id, expected: 1, document: { ...document, body: 'Launch moved to Friday.', uncertainty: 'Legal review unresolved', evidence: record.provenance.join(' ') } })
    }
    case 11: return call('github_issues_list', { limit: 2 })
    case 12: {
      const page = JSON.parse(last)
      if (attempts !== 6 || page.account !== 'release' || page.coverage !== 'incomplete' || !page.reason.startsWith('Permission:') ||
          page.records.length || page.detail_inputs.length || page.next !== null) throw new Error('Denied read was retried or misrepresented')
      return call('artifacts_read', { id, revision: 2 })
    }
    case 13:
      if (attempts !== 6 || !last.includes('Friday') || !last.includes(issue.url) || !last.includes('Legal review unresolved') || !last.includes(update))
        throw new Error('Revision readback failed or denied read retried')
      return Provider.response(null, 'codex')
    default: throw new Error('Unexpected issue step')
  }
}
