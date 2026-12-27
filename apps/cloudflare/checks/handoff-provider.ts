import * as Provider from './Provider.ts'

let sent = false
export async function handoffStep(body: string, input: any[], hold: () => Promise<void>) {
  const say = (text: string) => Provider.response(null, 'codex', text)
  const call = (name: string, args: object) => Provider.response({ name, input: args }, 'codex')
  const last = input.findLast(m => m.role === 'user')
  const latest = JSON.stringify(last ?? {})

  const outputs = input.filter(m => m.type === 'function_call_output').map(m => String(m.output))
  if (body.includes('Analyze only the supplied excerpt.')) {
    if (/PINE-7781|standing_list|actions_prepare|memory_read/.test(body)) throw new Error('Child inherited a private capability')
    if (body.includes('Malformed result')) return say('{"wrong":"field"}')
    if (body.includes('Oversize result')) return say('x'.repeat(8192))
    if (body.includes('Stalled result')) { await hold(); return say('Never replay') }
    if (body.includes('Cancelled result')) {
      await new Promise(resolve => setTimeout(resolve, 300))
      return say('Late private data')
    }
    if (body.includes('First result')) {
      await new Promise(resolve => setTimeout(resolve, 300))
      return say('First finding')
    }
    if (body.includes('Second result')) return say('Second finding')
    if (body.includes('east dock')) {
      await new Promise(resolve => setTimeout(resolve, 500))
      return say('East dock confirmed.')
    }
    if (body.includes('invoice')) return say('Invoice awaiting review.')
    return say('{"total":"49"}')
  }
  if (body.includes('Testbrook settled')) return say('Testbrook Q1 54 units, excluding 72.')
  if (body.includes('Newwest closed Q4')) {
    if (body.includes('PINE-7781') || !body.includes('Use final periods')) throw new Error('Rehearsal used the wrong source')
    return say('Newwest Q4 93 units.')
  }
  if (body.includes('Northbay closed Q1')) {
    if (body.includes('PINE-7781') || !body.includes('Use final periods')) throw new Error('Peer saw the wrong method')
    return say('Northbay Q1 61 units.')
  }
  if (body.includes('CONTROLS_ONLY')) {
    if (latest.includes('Private background analysis completed.')) {
      const after = input.slice(input.lastIndexOf(last) + 1)
      if (!after.some(m => m.type === 'function_call_output')) return call('standing_list', { limit: 2 })
      const output = after.find(m => m.type === 'function_call_output').output
      if (String(output).includes('items')) throw new Error('An automatic turn used an interactive tool')
      return say(latest.includes('interrupted') ? 'Unconfirmed.' : 'Result received.')
    }
    const previous = outputs.at(-1) ?? ''
    const preview = { assignment: 'other', revision: 0, procedure: 'weekly', expected: 'v1',
      cron: '0 10 * * 1', runs: 3, instruction: 'Report completed periods.' }
    switch (outputs.length) {
      case 0: return call('analyze_excerpt', { question: 'Read', excerpt: 'Malformed result', fields: ['total'] })
      case 1:
        if (!previous.includes('invalid_output')) throw new Error('Malformed answer accepted')
        return call('analyze_excerpt', { question: 'Read', excerpt: 'Oversize result' })
      case 2:
        if (!previous.includes('over_budget')) throw new Error('Oversize output accepted')
        return call('standing_propose', preview)
      case 3:
        if (previous.includes('proof')) throw new Error('Approval proof exposed')
        return call('standing_propose', { ...preview, revision: JSON.parse(previous).revision, runs: 2 })
      case 4: return call('standing_retire', { assignment: preview.assignment, revision: JSON.parse(previous).revision })
      case 5:
        if (!previous.includes('revoke') || JSON.parse(previous).changed !== false) throw new Error('Retirement changed authority')
        return call('delegate_research', { question: 'Read', excerpt: 'Cancelled result' })
      case 6: return call('cancel_research', { id: JSON.parse(previous).id })
      case 7:
        if (!previous.includes('cancelled')) throw new Error('Cancellation unavailable')
        return call('delegate_research', { question: 'Read', excerpt: 'First result' })
      case 8: return call('delegate_research', { question: 'Read', excerpt: 'Second result' })
      case 9: return call('delegate_research', { question: 'Read', excerpt: 'Stalled result' })
      default:
        await new Promise(resolve => setTimeout(resolve, 600))
        return say('Ready for recovery.')
    }
  }
  if (!body.includes('PINE-7781')) return
  if (body.includes('Generalize a completed private conversation')) {
    if (!body.includes('closed-period-fix')) throw new Error('Missing correction')
    return say(JSON.stringify({
      copy: { id: 'final-periods', title: 'Final reports', required: [], description: 'Summarize settled figures',
        inputs: { account: 'Source', period: 'Window' }, steps: ['Use final periods and exclude provisional amounts.'],
        output: 'Period, entity, units', checks: ['Verify the reporting window.'] },
      evidence: ['initial-brief','closed-period-fix'], questions: ['Which business unit?', 'Which time range?'],
    }))
  }
  if (latest.includes('Private background analysis completed.')) {
    if (!latest.includes('generated_evidence') || !body.includes('Use only the closed Q2'))
      throw new Error('Missing correction or generated evidence')
    return say(latest.includes('invoice') ? 'Invoice awaits review.' : 'East dock confirmed.')
  }
  if (latest.includes('Automatic status update')) {
    const block = input.findLast(m => m.role === 'developer' && m.content?.[0]?.text?.startsWith('<resolved_events>'))
    if (JSON.stringify(block).includes('reply_received')) return say('Direct reply received, contents unknown.')
    if (!block?.content?.[0]?.text?.includes('"watch_until_ms":{"brief-send":')) throw new Error('No watch receipt')
    return say('Verified transmission. Reply watch active.')
  }
  if (!sent) { sent = true; await hold(); return call('standing_list', {}) }
  if (!body.includes('Use only the closed Q2')) throw new Error('Missing current correction')
  const previous = outputs.at(-1) ?? ''
  switch (outputs.length) {
    case 1:
      if (!previous.includes('items')) throw new Error('Schedule discovery unavailable ' + previous)
      return call('analyze_excerpt', { question: 'Report total', excerpt: 'Q2 total 49 units', fields: ['total'] })
    case 2:
      if (!previous.includes('49')) throw new Error('Missing excerpt result ' + previous)
      return call('delegate_research', { question: 'Check logistics', excerpt: 'east dock confirmed' })
    case 3:
      if (!previous.includes('dispatched')) throw new Error('Logistics unavailable ' + previous)
      return call('delegate_research', { question: 'Check finance', excerpt: 'invoice awaiting review' })
    case 4:
      if (!previous.includes('dispatched')) throw new Error('Finance unavailable ' + previous)
      return call('standing_propose', { assignment: 'monday', revision: 0, procedure: 'weekly', expected: 'v1',
        runs: 4, cron: '0 9 * * 1', instruction: 'Report totals for completed periods.' })
    case 5:
      if (!previous.includes('preview') || previous.includes('proof')) throw new Error('Missing preview ' + previous)
      return call('actions_prepare', { id: 'brief-send', destination: { kind: 'new_message', recipient: 'review@example.test' }, body: 'Q2 closed at 49 units.' })
    default: return say('Q2 closed at 49 units. Monday at 09:00 UTC for four runs. Schedule and draft await approval.')
  }
}
