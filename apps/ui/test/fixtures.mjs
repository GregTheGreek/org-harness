// Fixture data for the mock server. Field names and nesting follow the real local API's replies, recorded in
// recorded-shapes.json; contract.test.mjs fails when a reply built from this data leaves that shape.
// Values are synthetic. Times are relative to `now` so the UI shows "2h ago" rather than a fixed date.

export const MODEL = 'claude-sonnet-4-5'
// The models the mock plan serves, as the hosted Worker lists them for each role.
export const MODELS = [MODEL, 'claude-opus-5-5', 'claude-haiku-5-5']
const MIN = 60000, HOUR = 60 * MIN

// Who can sign in to the mock, by token: `/#token=owner`. `newcomer` is a member with nothing yet, for empty states.
export const MEMBERS = {
  owner: { owner: true, membership: { status: 'active', project: 'executive', project_access: 'write', organization_access: 'write' }, email: 'owner@example.test' },
  maya: { owner: false, membership: { status: 'active', project: 'executive', project_access: 'write', organization_access: 'read' }, email: 'maya@example.test' },
  sam: { owner: false, membership: { status: 'active', project: 'executive', project_access: 'read', organization_access: 'read' }, email: 'sam@example.test' },
  newcomer: { owner: false, membership: { status: 'active', project: 'research', project_access: 'write', organization_access: 'read' }, email: 'new@example.test' },
}

const turn = (request, prompt, at_ms, state, corrections) => ({ request, prompt, at_ms, state, ...(corrections ? { corrections } : {}) })
const done = answer => ({ status: 'completed', answer })

export function scenario(now) {
  const chats = {
    owner: [
      { session: '01900000-0000-7000-8000-000000000001', turns: [
        turn('o1-1', 'Draft a reply to the vendor about the March invoice', now - 3 * HOUR, done('Here is a draft:\n\n**Subject:** March invoice\n\nThanks for sending the invoice. We will pay it by **March 30** once the PO is attached.\n\n- Confirms the date\n- Asks for the PO'),
          // The member corrected the reply while it ran; the hosted server lists such corrections on the turn.
          [{ request: 'o1-1-c1', prompt: 'Use our usual sign-off', status: 'accepted', token: '01900000-0000-7000-8000-0000000000c1' }]),
        turn('o1-2', 'Make it shorter', now - 2 * HOUR, done('Thanks for the March invoice. We will pay by March 30 once the PO is attached.')),
      ] },
      { session: '01900000-0000-7000-8000-000000000002', turns: [
        turn('o2-1', 'Which launch date should we pick?', now - 50 * MIN, done('Both dates work for engineering; marketing prefers the later one.\n\nWhich date should we announce?\n\n1. **April 14** (recommended) – gives marketing a full week\n2. **April 7** – matches the original plan\n3. **Hold** – wait for the board review')),
      ] },
      { session: '01900000-0000-7000-8000-000000000003', turns: [
        turn('o3-1', 'Summarize the Q1 board deck', now - 26 * HOUR, { status: 'interrupted', reason: 'failed', partial: 'The deck covers three themes: revenue,' }),
      ] },
      { session: '01900000-0000-7000-8000-000000000004', turns: [
        turn('o4-1', 'Prepare a travel estimate', now - 27 * HOUR, { status: 'waiting', kind: 'human', question: 'Which city should I use?' }),
      ] },
      { session: '01900000-0000-7000-8000-000000000005', turns: [
        turn('o5-1', 'Check the supplier portal', now - 28 * HOUR, { status: 'waiting', kind: 'browser', question: 'Sign in to the portal in your browser, then let me know.' }),
      ] },
      // The agent offered its likely next replies (conversation.rs `suggested`).
      { session: '01900000-0000-7000-8000-000000000007', turns: [
        turn('o7-1', 'Write the launch doc on the dev machine', now - 4 * HOUR, { ...done('Wrote **docs/LAUNCH.md** and committed it on the dev machine. Nothing is pushed yet.'), suggestions: ['Push', 'Keep it local'] }),
      ] },
      { session: '01900000-0000-7000-8000-000000000006', archived: true, turns: [
        turn('o6-1', 'Plan the team offsite', now - 90 * HOUR, done('Here is a two-day plan with one workshop each morning.')),
      ] },
    ],
    maya: [
      { session: '01900000-0000-7000-8000-000000000011', turns: [
        turn('m1-1', 'What did we decide about the onboarding flow?', now - 5 * HOUR, done('You decided to drop the second email and add a checklist on day one.')),
      ] },
    ],
    sam: [],
    newcomer: [],
  }

  const spaces = [
    { id: 'launch-7f3a21', name: 'Launch', goal: 'Ship the April launch without surprises', owner: 'owner', state: 'open', revision: 4,
      members: [{ principal: 'maya', role: 'contributor' }, { principal: 'owner', role: 'contributor' }, { principal: 'sam', role: 'viewer' }],
      messages: [
        { request: 's1-1', sender: 'owner', text: 'Morning @maya, can you own the press list?', at_ms: now - 4 * HOUR },
        { request: 's1-2', sender: 'maya', text: 'Yes. @agent what is still open for launch?', at_ms: now - 3 * HOUR, mention: true,
          reply: done('Three things are open:\n\n1. Press list (Maya)\n2. Pricing page copy\n3. Support macros') },
        { request: 's1-3', sender: 'maya', text: '@owner pricing copy needs your sign-off today', at_ms: now - 40 * MIN },
        { request: 's1-4', sender: 'owner', text: '@agent draft the support macros', at_ms: now - 30 * MIN, mention: true, reply: { status: 'queued' } },
      ],
      // A manually submitted suggestion to share the embargo policy.
      learning: { revision: 3, notes: [], candidates: {
        'c-embargo': { id: 'c-embargo', current: true, source: 'press-policy', source_revision: 1, observed_at_ms: now - 20 * MIN, title: 'Press embargo time',
          excerpt: 'press embargoes lift at 9am Pacific.', inference: { summary: 'Press embargoes lift at 9am Pacific', document: 'Press embargoes lift at 9am Pacific.', uncertainty: 'Stated once in the space.' },
          state: { status: 'proposed' } } } } },
    { id: 'board-2c9e04', name: 'Board prep', goal: 'Prepare the Q2 board meeting', owner: 'owner', state: 'open', revision: 2,
      members: [{ principal: 'maya', role: 'viewer' }, { principal: 'owner', role: 'contributor' }],
      messages: [{ request: 's2-1', sender: 'owner', text: 'Deck draft is in the shared drive.', at_ms: now - 30 * HOUR },
        { request: 's2-2', sender: 'owner', text: '@agent turn the deck notes into a one-pager', at_ms: now - 29 * HOUR, mention: true,
          reply: { ...done('The one-pager is ready in the shared drive.'), suggestions: ['Share it with the board'] } }] },
    { id: 'hiring-91bd30', name: 'Hiring 2025', goal: 'Close the hiring plan', owner: 'owner', state: 'archived', revision: 7,
      members: [{ principal: 'owner', role: 'contributor' }],
      messages: [{ request: 's3-1', sender: 'owner', text: 'Plan approved; archiving.', at_ms: now - 200 * HOUR }] },
  ]

  // The real local API's built-in workflows and templates, as the local server lists them.
  const workflows = [
    { id: 'source-learning', name: 'Learn from imported sources', status: 'on', source: 'A source you import or update', action: 'Proposes memory from each section; nothing is saved until you accept it',
      detail: '1 source read.', history: 'latest_only', next_at_ms: null, control: { kind: 'toggle', enabled: true, revision: 5 },
      runs: [{ at_ms: now - 2 * HOUR, outcome: 'succeeded', summary: 'Read 1 source; 1 new suggestion' }] },
    { id: 'source-attention', name: 'Follow-ups from sources', status: 'failing', source: 'Open to-do lines in a source you import or update', action: 'Adds each one to your attention list and withdraws it when the line is done or removed',
      detail: 'The last pass failed: the source was too large to read.', history: 'latest_only', next_at_ms: null, control: { kind: 'toggle', enabled: true, revision: 5 },
      runs: [{ at_ms: now - 2 * HOUR, outcome: 'failed', summary: 'The source was too large to read' }] },
    { id: 'task-runs', name: 'Run due tasks', status: 'off', source: 'A task that becomes due, including a scheduled follow-up', action: "The task's role agent works on it and stops for your answer or review",
      detail: 'No follow-ups scheduled. Due tasks wait until a task worker runs.', history: 'retained', next_at_ms: null,
      control: { kind: 'launch', hint: 'Chosen when the server starts (scripts/serve-tasks, which needs TASK_WORKER_AUTHORIZE).' }, runs: [] },
    { id: 'model-review', name: 'Periodic memory review', status: 'off', source: 'A timer on the server while it runs', action: 'A model reviews your recent private history and proposes memory for you to accept',
      detail: 'Off. This server was started without it.', history: 'not_recorded', next_at_ms: null,
      control: { kind: 'launch', hint: 'Chosen when the server starts (scripts/serve-review, which needs AUTOREVIEW_AUTHORIZE).' }, runs: [] },
    { id: 'template-ticket-fixes', name: 'Ticket fixes', status: 'template', source: 'A new ticket in the issue tracker', action: 'Drafts a fix and opens a pull request for review',
      detail: 'Template only. It has never run.', history: 'not_recorded', next_at_ms: null, control: { kind: 'none', reason: 'No ticket tracker or repository is connected to this server.' }, runs: [] },
  ]

  const note = (id, title, summary, document, kind, at, provenance) => ({ id, title, summary, document, kind, modified_at_ms: at, revision: 1, provenance })
  const memories = {
    'personal:owner': [
      note('tone', 'Reply tone', 'Keep vendor replies short and friendly', 'Two or three sentences. No exclamation marks.', 'preference', now - 6 * HOUR, { kind: 'user_statement', request: 'tone-write', session: '01900000-0000-7000-8000-000000000001' }),
    ],
    'personal:maya': [],
    'project:executive': [
      note('release-rule', 'Release checklist', 'Run the checklist before every release', 'Check open incidents, then the changelog, then support macros.', 'procedure', now - 30 * HOUR,
        { kind: 'member_review', principal: 'maya', request: 'release-rule-write', evidence: 'Used for the last three releases', uncertainty: 'May change after the April launch' }),
    ],
    'organization:': [
      note('travel', 'Travel policy', 'Book economy for flights under six hours', 'Economy under six hours; premium economy above.', 'reference', now - 80 * HOUR,
        { kind: 'member_review', principal: 'owner', request: 'travel-write', evidence: 'Finance policy, 2025', uncertainty: 'Finance may revise it yearly' }),
    ],
  }

  // A suggestion from an imported document, as the server's learning proposes it.
  const candidates = {
    'c-handbook-1': { id: 'c-handbook-1', current: true, source: 'handbook', source_revision: 1, observed_at_ms: now - 2 * HOUR, title: 'Review procedure',
      excerpt: 'Check current records before changing them.', state: { status: 'proposed' } },
  }
  const sources = { handbook: { id: 'handbook', title: 'Team handbook', content: '# Review procedure\nCheck current records before changing them.', imported_at_ms: now - 3 * HOUR, revision: 1 } }

  const task = (id, title, session, state, extra = {}) => ({ id, revision: 3, session, origin: null, attempt: null, archived: false, details: { title, rationale: 'Keeps the launch on track', description: 'Imported evidence only.' }, state, ...extra })
  const tasks = {
    owner: [
      task('press-date', 'Confirm the press date', '01900000-0000-7000-8000-0000000000a1', { status: 'waiting_for_input', request: 'q1', question: 'Which date should the press release use?' }),
      task('pricing-brief', 'Draft the pricing brief', '01900000-0000-7000-8000-0000000000a2', { status: 'reviewable', summary: 'Drafted a one-page brief with three tiers' }),
      task('vendor-list', 'Collect vendor contacts', '01900000-0000-7000-8000-0000000000a3', { status: 'completed', summary: 'Collected 12 contacts' }),
      task('faq', 'Write the launch FAQ', '01900000-0000-7000-8000-0000000000a4', { status: 'recorded' }),
      task('board-review', 'Wait for the board review', '01900000-0000-7000-8000-0000000000c1', { status: 'recorded' }, { origin: '01900000-0000-7000-8000-000000000002' }),
      task('offsite-hotels', 'Compare offsite hotels', '01900000-0000-7000-8000-0000000000a5', { status: 'completed', summary: 'Picked the lake hotel' }, { archived: true }),
    ],
  }

  // Work the Launch space's agent recorded, shown in Activity and in the panel beside that space's chat.
  const spaceTasks = {
    'launch-7f3a21': [
      task('support-macros', 'Draft the support macros', '01900000-0000-7000-8000-0000000000b1', { status: 'reviewable', summary: 'Drafted six macros for the launch week' }),
      task('press-list', 'Check the press list with Maya', '01900000-0000-7000-8000-0000000000b2', { status: 'waiting_for_input', request: 'q2', question: 'Should trade press get the embargoed copy?' }),
      task('venue', 'Book the launch venue', '01900000-0000-7000-8000-0000000000b3', { status: 'completed', summary: 'Booked the loft for April 14' }),
      task('press-kit', 'Draft the press kit outline', '01900000-0000-7000-8000-0000000000b4', { status: 'cancelled', reason: 'Folded into the press list' }),
    ],
  }

  // Task transcripts (host `task_conversation`): each turn ran in the task's own session. A settled turn lists the tools
  // it called under `steps`; a running one has them in its state.
  const taskTurns = {
    '01900000-0000-7000-8000-0000000000b1': [
      turn('t-b1-1', 'Draft support macros for launch week: refunds, shipping delays, login trouble, pricing, cancellations and press inquiries.', now - 5 * HOUR,
        done('Drafted six macros in **support/macros.md**:\n\n- Refunds\n- Shipping delays\n- Login trouble\n- Pricing\n- Cancellations\n- Press inquiries'),
      ),
      turn('t-b1-2', 'Make the refund one shorter', now - 4 * HOUR, done('Cut the refund macro to two sentences.')),
    ],
    '01900000-0000-7000-8000-0000000000b2': [
      turn('t-b2-1', 'Check the press list with Maya before the embargo.', now - 3 * HOUR, { status: 'waiting', kind: 'question', question: 'Should trade press get the embargoed copy?' }),
    ],
  }
  const taskSteps = { 't-b1-1': ['read_file', 'read_file', 'bash', 'bash', 'bash', 'write_file', 'github_push'], 't-b1-2': ['read_file', 'write_file'] }

  // An open to-do line the server found in an imported document (records `attention`), shown under Follow-ups.
  const attention = {
    'att-budget': { id: 'att-budget', title: 'Send the board the revised budget', origin: { kind: 'source', source: 'handbook', revision: 1, line: 4 },
      created_at_ms: now - 90 * MIN, due_at_ms: null, state: { status: 'open' } },
  }

  // An explicitly configured private review with one proposal waiting.
  const reviews = {
    '01900000-0000-7000-8000-000000000001': { revision: 4, cursor: 6, attempts: 1, requests: 2, phase: { status: 'scheduled', due_ms: now + 15 * MIN, waiting: 'no_new_human_messages' },
      pending: [{ id: '1-1', source_session: '01900000-0000-7000-8000-000000000001', request: 'o1-2', at_ms: now - 100 * MIN,
        draft: { seq: 4, entry: 0, excerpt: 'Make it shorter', title: 'Short vendor replies', summary: 'Keep vendor replies to one or two sentences',
          document: 'Vendor replies are one or two sentences; the owner asked for a shorter draft.', uncertainty: 'Asked once, for one vendor.' },
        publication: { status: 'editing' } }],
      last_review: { skipped: null, question: null }, alarm_ms: now + 15 * MIN, group: null },
  }

  // One sample of the owner's connected work (team/learning.rs), waiting for review of its private observation.
  const learning = { status: 'review', revision: 2, review: { evidence: 'Sampled 5 assigned issues in example/product.',
    sample: { account: 'release', total: 5, sampled: 5 },
    proposal: { sources: ['I_one', 'I_two'], uncertainty: 'Five issues are a small sample.',
      observation: { title: 'Release issues need a rollback note', summary: 'Assigned release issues usually ask for a rollback plan',
        document: 'Most assigned release issues ask for a rollback plan before merge.' } },
    memory: { status: 'editing' } } }

  // The owner's starter procedure offer (memory/store/guidance.rs `GuidancePreview::Offer`).
  const guidance = { 'prepare-followup': { status: 'offer', current: null,
    proposed: { pack: 'executive', id: 'prepare-followup', title: 'Prepare a follow-up', summary: 'Verify the source and destination before drafting a follow-up for review.',
      document: '# Prepare a follow-up\n\nCheck the source, then the destination, then draft for review with an independent readback.' },
    approval: { id: 'prepare-followup', change: { action: 'install' }, digest: 'g'.repeat(64) } } }

  const at = now - 8 * MIN, due = at + 4 * HOUR
  const checks = ['needs_attention', 'quiet', 'drafted', 'briefed', 'quiet', 'proposed', 'deferred', 'incomplete'].map((outcome, i) =>
    ({ revision: 87 - 10 * i, at_ms: at - 4 * HOUR * i, outcome, drafts: outcome === 'drafted' ? 2 : 0, waiting: i ? 0 : 1 }))
  const items = [
    ['hot', 'The venue needs a decision on the new launch date before Friday.', 'Launch / Venue hold', 'attention'],
    ['watching', 'The shipping forecast is due this afternoon. Check again after the update.', 'Operations / Forecast', 'revisit'],
    ['heads_up', 'The design team added an evening walkthrough for the release.', 'Calendar / Design review', 'finding'],
  ]
  const lines = items.map(([section, text], i) => ({ section, text, sources: [String(i + 1).repeat(64)] }))
  const review = items.map(([, , reference, kind], i) => ({ source: lines[i].sources[0], kind, reference, revision: 'v1', ref: i + 1,
    ...(kind === 'attention' ? { reason: 'decision' } : kind === 'revisit' ? { at_ms: due } : {}) }))
  const heartbeat = {
    setup: { source: { kind: 'reader' }, automatic: true, model: MODEL,
      defaults: { interval_ms: 4 * HOUR, attempts: 6, timeout_ms: 60000, pages: 4, page_items: 25, request_bytes: 500000 } },
    status: 'scheduled', revision: checks[0].revision, attempts: 8, requests: 6, alarm_ms: due, current: null,
    last_completed_ms: at, coverage: { at_ms: at, records: 28, pages: 2, digest: 'a'.repeat(64) },
    last: { outcome: checks[0].outcome, at_ms: at, review, briefing: { lines, markdown: lines.map(l => l.text).join('\n') } },
    grant: { remaining: 3, policy: { interval_ms: 4 * HOUR, feeds: { briefing: true, accounts: [{ account: 'operations' }, { account: 'calendar' }] } } },
    inbox: { [review[0].source]: { reason: 'decision', kind: 'source', reference: review[0].reference, revision: 'v1', at_ms: at } },
    findings: { [review[2].source]: { reference: review[2].reference, text: lines[2].text, revision: 'v1', at_ms: at } },
    muted: [], follow_ups: { waiting: 1, earliest_ms: due }, suggestions: {}, handoff: null,
  }
  return { heartbeat, checks, chats, spaces, workflows, memories, candidates, sources, tasks, spaceTasks, taskTurns, taskSteps, attention, reviews, learning, guidance, roles: { chat: MODEL, decision: 'claude-haiku-5-5', hand: MODEL }, names: {}, github: { maya: 'mayachen' }, signIns: { observed_since: new Date(now - 30 * 24 * HOUR).toISOString().slice(0, 10) } }
}
