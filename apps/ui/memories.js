'use strict';
// Memories: suggested memories, what is saved and manual notes. Rust decides what is suggested, who may read or write each
// audience and what each save records; this page shows that and sends only what the member chose.
// Chats maintain scoped notes automatically. Explicit reviews, selected space posts, imports and connected work
// can still have suggestions. Load the reviews before listing notes so any older chat suggestions settle on this visit.
// Saved notes use `memory_search`, `memory_read`, `memory_write` and `memory_forget`.
// Follow-ups: open to-do lines the server found in imported documents (`snapshot` `visible_attention`), marked done or
// dismissed with `change` `attention`. Procedure upgrades: the owner's `guidance_preview` offer for each starter procedure,
// approved with `guidance_approve`. Chat review and learning run by default, so this page has no switch for them.
// Loaded after app.js and reuses its api, node, button, section, working, ago and setIcon.
(() => {
  ICONS.memory = '<path d="M7 4.5h10a1 1 0 0 1 1 1v14l-6-4-6 4v-14a1 1 0 0 1 1-1z"/>';
  const KIND = {preference: 'Preference', procedure: 'Procedure', reference: 'Reference', feedback: 'Feedback', observation: 'Observation', unspecified: 'Note'};
  const ORIGIN = {user_statement: 'Written by you', source_observation: 'Saved from a document', inference: 'Saved from a suggestion', member_review: 'Reviewed by'};
  const DISMISSED = 'Dismissed in Memories.';
  let records = null, membership = null, me = '', people = {}, saved = null, chats = [], spaces = [], sample = null, followUps = [], upgrades = [], problem = null, busy = null, open = false, writing = null;
  // Starter procedures a release can offer the owner (team.rs `starter`).
  const STARTERS = ['prepare-followup'];
  // Per card, by key: the member's edits and choices, the last refusal, the loaded document, and a pending forget.
  const forms = new Map(), errors = new Map(), details = new Map(), confirming = new Map();
  const page = document.getElementById('memories'), tab = document.getElementById('view-memories');
  let refresh = 0;

  // Audiences this member may read, and whether they may write each.
  function audiences(member = membership) {
    const list = [{id: 'personal', write: true}], m = member?.status === 'active' ? member : null;
    if (m?.project_access) list.push({id: 'project', write: m.project_access === 'write'});
    if (m?.organization_access) list.push({id: 'organization', write: m.organization_access === 'write'});
    return list;
  }
  const writable = id => audiences().some(a => a.id === id && a.write);
  const audienceName = id => id === 'personal' ? 'Only me' : id === 'project' ? `Project${membership?.project ? ` · ${membership.project}` : ''}` : 'Organization';
  const audienceHint = id => id === 'personal' ? 'Private to you. Other members and spaces never see it.'
    : id === 'project' ? `Everyone with access to the ${membership?.project || 'project'} project can read it.` : 'Every member of the organization can read it.';
  const spaceAudience = space => space?.visibility || 'personal';
  const chip = (id, space) => node('span', `mem-audience ${id}`, space ? space.name : audienceName(id));
  const fresh = prefix => `${prefix}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  const firstLine = text => (text.split('\n').find(line => line.trim()) || '').trim().slice(0, 200);
  const formOf = (key, init) => { if (!forms.has(key)) forms.set(key, init()); return forms.get(key); };

  // A failed page load shows at the top; a refused action shows on its own card.
  async function load() {
    if (!token || busy) return;
    const ticket = ++refresh;
    try {
      // Hosts without chat review or connection learning refuse those reads; they then add no suggestions.
      const [snapshot, sessions, learning] = await Promise.all([api({op: 'snapshot'}), api({op: 'sessions'}).catch(() => ({entries: []})),
        api({op: 'connection_learning', control: {op: 'read'}}).catch(() => null)]);
      if (ticket !== refresh) return;
      const member = snapshot.member?.membership || null;
      // Only the owner may adopt a starter procedure. An offer the owner declined on this device stays hidden until it changes.
      const offers = snapshot.member?.owner !== true ? [] : (await Promise.all(STARTERS.map(id => api({op: 'guidance_preview', id}).catch(() => null))))
        .filter(offer => offer?.status === 'offer' && localStorage.getItem(`declined-${offer.approval.digest}`) === null);
      // Each private thread on the hosted Worker keeps its own review. The local server has no such review, and task and space
      // sessions are refused, so those chats add nothing.
      const reviews = await Promise.all(sessions.entries.map(e =>
        api({op: 'memory_review', session: e.session, command: {op: 'read'}}).then(r => ({session: e.session, title: e.title, revision: r.revision, pending: r.pending || []}), () => null)));
      const pages = await Promise.all(audiences(member).map(async ({id}) => {
        const entries = [];
        for (let after = null; ;) {
          const page = await api({op: 'memory_search', audience: id, query: '', after});
          entries.push(...page.entries.map(e => ({...e, audience: id})));
          if (!page.next) return entries;
          after = page.next;
        }
      }));
      // Contributors review a space's queue. A space that refuses, such as one just archived, adds nothing.
      const queues = await Promise.all((snapshot.spaces || []).filter(s => s.role === 'contributor' && s.state === 'open').map(async s => {
        try {
          const queue = await api({op: 'space_learning', space: s.id, command: {op: 'read'}}), notes = [];
          for (let after = null; ;) {
            const page = await api({op: 'space_learning', space: s.id, command: {op: 'notes', after}});
            notes.push(...page.entries.map(e => ({...e, audience: 'space', space: s})));
            if (!page.next) break;
            after = page.next;
          }
          return {id: s.id, name: s.name, revision: queue.revision, candidates: Object.values(queue.candidates || {}), notes};
        } catch { return null; }
      }));
      if (ticket !== refresh) return;
      sample = learning?.status === 'review' && learning.review.proposal.observation && learning.review.memory?.status === 'editing' ? learning : null;
      records = snapshot.records; membership = member; me = snapshot.member?.principal || ''; people = snapshot.people || {};
      followUps = (snapshot.visible_attention || []).map(id => records.attention?.[id]).filter(item => item?.origin?.kind === 'source');
      upgrades = offers; chats = reviews.filter(Boolean); spaces = queues.filter(Boolean);
      saved = [...pages.flat(), ...spaces.flatMap(s => s.notes)].sort((a, b) => b.modified_at_ms - a.modified_at_ms); problem = null;
    } catch (error) { if (ticket !== refresh) return; problem = error.message; }
    if (open) draw();
  }
  // One action at a time. A refusal stays on its card; reloading shows the current state, including newer revisions.
  async function act(key, action) {
    if (busy) return;
    refresh++;
    busy = key; errors.delete(key); draw();
    try { await action(); forms.delete(key); confirming.delete(key); }
    catch (error) { if (token) errors.set(key, error.message); }
    busy = null; await load();
  }
  const refuse = (key, message) => { errors.set(key, message); draw(); };
  const change = command => api({op: 'change', revision: records.revision, command});
  const review = (chat, command) => api({op: 'memory_review', session: chat.session, command});

  // Shared saves need the member's own evidence and uncertainty; the server refuses them otherwise.
  function field(state, key, label, tag, placeholder) {
    const l = node('label', 'mem-field'), input = node(tag); input.placeholder = placeholder || ''; input.value = state[key] || '';
    if (tag === 'textarea') input.rows = 2;
    input.addEventListener('input', () => { state[key] = input.value; }); l.append(node('span', 'wf-label', label), input); return l;
  }
  function reviewFields(state, needsEvidence) {
    const wrap = node('div', 'mem-review');
    if (needsEvidence) wrap.append(field(state, 'evidence', 'Evidence', 'textarea', 'Why this is true, in words that are fine for its readers'));
    wrap.append(field(state, 'uncertainty', 'What could be wrong', 'textarea', 'Limits, assumptions or when it stops applying'));
    return wrap;
  }
  function textFields(state) {
    const wrap = node('div', 'mem-review');
    wrap.append(field(state, 'title', 'Title', 'input', 'Short name'), field(state, 'summary', 'Summary', 'input', 'One line the agent can recall'),
      field(state, 'document', 'Details', 'textarea', 'Anything else worth keeping'));
    return wrap;
  }
  // Inline on a suggestion's action row; a labeled field in a form.
  function audiencePicker(state, onChange, inline) {
    const wrap = node('label', inline ? 'mem-inline' : 'mem-field mem-picker'), select = node('select');
    for (const a of audiences().filter(a => a.write)) { const o = node('option', undefined, audienceName(a.id)); o.value = a.id; o.selected = a.id === state.audience; select.append(o); }
    select.addEventListener('change', () => { state.audience = select.value; onChange(); });
    wrap.append(node('span', inline ? 'mem-hint' : 'wf-label', inline ? 'Visible to' : 'Who can see it'), select);
    if (!inline) wrap.append(node('span', 'mem-hint', audienceHint(state.audience)));
    else select.title = audienceHint(state.audience);
    return wrap;
  }
  function kindPicker(state, kinds) {
    const wrap = node('label', 'mem-field mem-picker'), select = node('select');
    for (const k of kinds) {
      if (k === 'preference' && state.audience !== 'personal') continue; // the server keeps preferences personal
      const o = node('option', undefined, KIND[k]); o.value = k; o.selected = k === state.kind; select.append(o);
    }
    select.addEventListener('change', () => { state.kind = select.value; });
    wrap.append(node('span', 'wf-label', 'Kind'), select); return wrap;
  }
  const keepKind = state => { if (state.audience !== 'personal' && state.kind === 'preference') state.kind = 'reference'; };
  const errorLine = key => { if (!errors.has(key)) return []; const p = node('p', 'wf-detail error', errors.get(key)); p.setAttribute('role', 'alert'); return [p]; };
  function actionButton(label, key, action, primary) {
    const b = button(busy === key && primary ? 'Saving…' : label, action); b.className = primary ? 'primary' : 'secondary'; b.disabled = !!busy; return b;
  }
  async function readNote({audience, id, revision}) {
    const record = await api({op: 'memory_read', audience, id});
    if (record.id !== id || record.space.visibility !== audience || record.revision !== revision || record.state.state !== 'active')
      throw new Error('This memory changed. Refresh Memories to see the current version.');
    return record.state.note;
  }
  function compare(item, key, state, entry, save) {
    if (!entry || !writable(entry.audience)) {
      item.append(node('p', 'wf-detail error', 'The original memory is unavailable for editing. Refresh to check access.'));
      return;
    }
    if (state.compared?.revision !== entry.revision) {
      item.append(node('p', 'wf-detail', 'Review the current memory before replacing it. Your edits are kept here.'));
      return actionButton('Review current memory', key, async () => {
        try {
          const note = await readNote(entry);
          state.compared = {revision: entry.revision, note};
          errors.delete(key);
        } catch (error) { errors.set(key, error.message); }
        draw();
      });
    }
    const {note, revision} = state.compared;
    const current = node('div', 'mem-text mem-document');
    current.append(node('strong', '', `Saved · revision ${revision} · ${note.title}`), node('div', '', note.summary), node('div', '', note.document));
    item.append(current);
    return actionButton('Replace revision ' + revision, key, () => save(revision), true);
  }
  function cardHead(title, at, ...extra) {
    const head = node('div', 'wf-head'), name = node('div', 'wf-title');
    name.append(node('h3', undefined, title), ...extra);
    head.append(name); if (at) { const when = node('span', 'mem-when', ago(at)); when.title = new Date(at).toLocaleString(); head.append(when); }
    return head;
  }
  function sharedCopy(state, evidence, uncertainty, excerpt) {
    if (state.audience === 'personal') return;
    state.copies ||= new Map();
    if (!state.copies.has(state.audience)) {
      const {audience, title, summary, document, kind} = state;
      state.copies.set(audience, {audience, title, kind, evidence, uncertainty,
        summary: excerpt && summary === firstLine(excerpt) ? '' : summary, document: document === excerpt ? '' : document});
    }
    return state.copies.get(state.audience);
  }
  function proposal(key, {id, at, tags = [], quote, picker, kinds, notice, target, shared, onSave, onDismiss, dataset = 'suggestion'}) {
    const state = forms.get(key), item = node('article', 'wf-card mem-card'); item.dataset[dataset] = id;
    item.append(cardHead(shared ? 'Review shared copy' : state.title, at, ...tags));
    if (shared) {
      item.append(node('p', 'mem-quote', 'Source for your review · ' + quote), node('p', 'wf-hint', audienceHint(shared.audience)),
        textFields(shared), ...(kinds ? [kindPicker(shared, kinds)] : []), reviewFields(shared, true));
    } else if (state.editing) item.append(textFields(state), ...(kinds ? [kindPicker(state, kinds)] : []));
    else item.append(node('p', 'mem-text mem-clamp', state.summary || state.document));
    if (state.open) item.append(node('p', 'mem-text mem-document', state.document));
    if (quote && !shared) item.append(node('p', 'mem-quote', quote));
    if (notice) item.append(node('p', 'wf-detail error', notice));
    item.append(...errorLine(key));
    const actions = node('div', 'mem-actions');
    if (picker) actions.append(picker);
    actions.append(node('span', 'mem-grow'));
    const link = (label, toggle) => { const b = button(label, toggle); b.className = 'plain mem-link'; b.disabled = !!busy; actions.append(b); };
    if (kinds === false) link(state.open ? 'Hide' : 'Read', () => { state.open = !state.open; draw(); });
    else if (!shared) link(state.editing ? 'Done' : 'Edit', () => { state.editing = !state.editing; draw(); });
    if (onDismiss) actions.append(actionButton(onDismiss.label || 'Dismiss', key, onDismiss.run || onDismiss));
    const save = revision => {
      const copy = shared || state;
      if (!copy.title?.trim() || !copy.summary?.trim()) { state.editing = true; return refuse(key, 'Add a title and summary.'); }
      if (shared && (!shared.evidence?.trim() || !shared.uncertainty?.trim())) return refuse(key, 'Add evidence and what could be wrong.');
      onSave(copy, revision);
    };
    if (target) {
      const entry = saved.find(e => e.audience === state.audience && e.id === target.id);
      if (!shared && entry && state.compared?.revision === entry.revision && !state.editing)
        item.append(node('p', 'mem-text', state.document));
      const replace = compare(item, key, state, entry, save);
      if (replace) actions.append(replace);
    } else actions.append(actionButton('Save', key, () => save(), true));
    item.append(actions);
    return item;
  }
  const update = target => target ? [node('span', 'wf-status', 'Update')] : [];
  const quoted = (from, excerpt) => excerpt ? `${from}: “${excerpt}”` : from;
  const pick = state => audiencePicker(state, () => { keepKind(state); draw(); }, true);
  const blockedCard = (id, title, reason) => {
    const item = node('article', 'wf-card mem-card'); item.dataset.suggestion = id;
    const p = node('p', 'wf-detail error', reason); p.setAttribute('role', 'alert'); item.append(cardHead(title, null), p); return item;
  };

  function recordSuggestion(candidate) {
    const key = JSON.stringify(['document', candidate.id, candidate.source, candidate.source_revision]), inference = candidate.inference, source = records.sources[candidate.source];
    const from = source?.origin ? 'Your thread' : source?.title || 'A removed document';
    const state = formOf(key, () => ({audience: candidate.target ? spaceAudience(candidate.target.space) : 'personal', kind: 'reference', title: candidate.title,
      summary: inference ? inference.summary : firstLine(candidate.excerpt), document: inference ? inference.document : candidate.excerpt}));
    if (candidate.state.status === 'blocked') return blockedCard(candidate.id, state.title, candidate.state.reason);
    if (candidate.state.status === 'writing') { const item = blockedCard(candidate.id, state.title, ''); item.lastChild.replaceWith(working('Saving…')); return item; }
    return proposal(key, {id: candidate.id, at: candidate.observed_at_ms, tags: [...update(candidate.target), ...(candidate.target ? [chip(state.audience)] : [])],
      quote: quoted(from, candidate.excerpt), picker: candidate.target ? null : pick(state),
      shared: sharedCopy(state, 'Reviewed an imported suggestion.', 'Based on one source.', candidate.excerpt),
      onDismiss: () => act(key, () => change({op: 'dismiss_learning', id: candidate.id, reason: DISMISSED})),
      onSave: s => {
        const base = {id: candidate.id, title: s.title.trim(), summary: s.summary.trim(), document: s.document || s.summary};
        const review = {evidence: s.evidence || quoted(`In ${from}`, candidate.excerpt), uncertainty: s.uncertainty || inference?.uncertainty || 'Taken from one imported section.'};
        act(key, () => change(candidate.target ? {op: 'accept_correction', ...base, ...review}
          : s.audience !== 'personal' ? {op: 'accept_shared_learning', ...base, audience: s.audience, ...review} : {op: 'accept_learning', ...base}));
      }});
  }

  // A suggestion the hosted reviewer drew from one of the member's private threads, saved with `edit` then a separate
  // `approve`. A private save cites the chat excerpt; a shared one never carries it.
  function chatSuggestion(chat, proposed) {
    const draft = proposed.draft;
    const publication = proposed.publication || {status: 'editing'}, copy = publication.copy;
    const target = copy ? copy.target : draft.correction?.target;
    const key = JSON.stringify(['chat', chat.session, proposed.id, proposed.request, copy, publication.conflict]);
    const state = formOf(key, () => ({audience: copy?.audience || (target ? spaceAudience(target.space) : 'personal'), kind: copy?.kind || target?.kind || 'observation',
      title: copy?.title || draft.title, summary: copy?.summary || draft.summary, document: copy?.document || draft.document}));
    const run = command => review(chat, command);
    if (publication.status === 'writing') {
      // The save may or may not have reached memory. Check reads only; Retry resends the same save.
      const item = node('article', 'wf-card mem-card'), actions = node('div', 'mem-actions'); item.dataset.suggestion = proposed.id;
      actions.append(node('span', 'mem-grow'), actionButton('Check', key, () => act(key, () => run({op: 'reconcile', revision: chat.revision, id: proposed.id}))),
        actionButton('Retry save', key, () => act(key, () => run({op: 'retry_publication', revision: chat.revision, id: proposed.id})), true));
      item.append(cardHead(state.title, proposed.at_ms), node('p', 'wf-detail error', 'Saving did not confirm.'), ...errorLine(key), actions);
      return item;
    }
    return proposal(key, {id: proposed.id, at: proposed.at_ms, tags: [...update(target), ...(target ? [chip(state.audience)] : [])],
      quote: quoted(chat.title ? `Your thread “${chat.title}”` : 'Your thread', draft.excerpt), picker: target ? null : pick(state),
      shared: sharedCopy(state, copy?.audience === state.audience ? copy.evidence : 'Reviewed a suggestion from a private Thread.',
        copy?.audience === state.audience ? copy.uncertainty : 'Based on one conversation.', draft.excerpt),
      kinds: ['preference', 'procedure', 'reference', 'feedback', 'observation'],
      target, notice: publication.conflict ? 'The saved memory changed. Your proposal is still private.' : null,
      onDismiss: () => act(key, () => run({op: 'dismiss', revision: chat.revision, id: proposed.id})),
      onSave: (s, revision) => act(key, async () => {
        const base = target && {id: target.id, revision};
        const evidence = s.audience === 'personal' ? `In my thread: “${draft.excerpt}”` : s.evidence;
        const saved = {audience: s.audience, target: base || null, kind: s.kind, title: s.title.trim(), summary: s.summary.trim(),
          document: (s.document || s.summary).trim(), evidence, uncertainty: s.uncertainty || draft.uncertainty || 'Stated once in a thread.'};
        const edited = await run({op: 'edit', revision: chat.revision, id: proposed.id, copy: saved});
        await run({op: 'approve', revision: edited.revision, id: proposed.id});
      })});
  }

  // A contributor selected a post for review. Keep the space excerpt out of an organization copy.
  function spaceSuggestion(space, candidate) {
    const key = JSON.stringify(['space', space.id, candidate.id, candidate.source, candidate.source_revision]), inference = candidate.inference, target = candidate.target;
    const state = formOf(key, () => ({audience: target ? spaceAudience(target.space) : 'project', title: candidate.title, summary: inference ? inference.summary : firstLine(candidate.excerpt),
      document: inference ? inference.document : candidate.excerpt}));
    const decide = decision => act(key, () => api({op: 'space_learning', space: space.id, command: {op: 'review', revision: space.revision, decision}}));
    if (candidate.state.status === 'blocked') return blockedCard(candidate.id, state.title, candidate.state.reason);
    if (candidate.state.status === 'writing') {
      const item = node('article', 'wf-card mem-card'), actions = node('div', 'mem-actions'); item.dataset.suggestion = candidate.id;
      actions.append(node('span', 'mem-grow'), actionButton('Check', key, () => act(key, () => api({op: 'space_learning', space: space.id, command: {op: 'reconcile', revision: space.revision, id: candidate.id}})), true));
      item.append(cardHead(state.title, candidate.observed_at_ms), ...errorLine(key), actions); return item;
    }
    let picker = null;
    if (!target && writable('organization')) {
      picker = node('label', 'mem-inline'); const select = node('select');
      for (const [value, label] of [['project', space.name], ['organization', 'Organization']]) {
        const o = node('option', undefined, label); o.value = value; o.selected = value === state.audience; select.append(o);
      }
      select.addEventListener('change', () => { state.audience = select.value; draw(); });
      picker.append(node('span', 'mem-hint', 'Visible to'), select);
    }
    return proposal(key, {id: candidate.id, at: candidate.observed_at_ms, tags: update(target), quote: quoted(space.name, candidate.excerpt), picker,
      shared: state.audience === 'organization' && sharedCopy(state, 'Reviewed a Space suggestion.', 'Based on one Space discussion.'),
      onDismiss: () => decide({op: 'dismiss_learning', id: candidate.id, reason: DISMISSED}),
      onSave: s => {
        const copy = {id: candidate.id, title: s.title.trim(), summary: s.summary.trim(), document: s.document || s.summary,
          evidence: s.audience === 'organization' ? s.evidence : `In ${space.name}: “${candidate.excerpt}”`,
          uncertainty: s.uncertainty || inference?.uncertainty || 'Stated once in the space.'};
        decide(target ? {op: 'accept_correction', ...copy} : {op: 'accept_shared_learning', ...copy, audience: s.audience});
      }});
  }

  // The private observation from one sample of the member's connected work. Discarding the sample would also drop its
  // guide suggestion, so the card has no Dismiss.
  function sampleSuggestion(learning) {
    const key = 'c:' + learning.revision, sample = learning.review, observation = sample.proposal.observation, memory = sample.memory;
    const state = formOf(key, () => ({audience: 'personal', kind: memory.copy?.kind || 'observation', title: memory.copy?.title || observation.title,
      summary: memory.copy?.summary || observation.summary, document: memory.copy?.document || observation.document}));
    return proposal(key, {id: 'connection', tags: [chip('personal')], quote: `Your connected work: ${sample.proposal.sources.join(', ')}`, kinds: ['observation', 'reference'],
      notice: memory.conflict ? 'A saved memory changed since. Save again to keep this one too.' : null,
      onSave: s => act(key, async () => {
        const copy = {audience: 'personal', target: null, kind: s.kind, title: s.title.trim(), summary: s.summary.trim(), document: (s.document || s.summary).trim(),
          evidence: sample.evidence || 'Sampled connected work.', uncertainty: memory.copy?.uncertainty || sample.proposal.uncertainty};
        const edited = await api({op: 'connection_learning', control: {op: 'edit_memory', revision: learning.revision, copy}});
        await api({op: 'connection_learning', control: {op: 'approve_memory', revision: edited.revision}});
      })});
  }

  // An open to-do line from an imported document. Done and Dismiss only change this list; the document is unchanged.
  function followUpItem(item) {
    const key = `f:${item.id}`, card = node('article', 'wf-card mem-card'); card.dataset.followup = item.id;
    const source = records.sources[item.origin.source];
    card.append(cardHead(item.title, item.created_at_ms), node('p', 'mem-quote', `${source?.title || 'A removed document'}, line ${item.origin.line}`), ...errorLine(key));
    const decide = decision => act(key, () => change({op: 'attention', id: item.id, decision}));
    const actions = node('div', 'mem-actions');
    actions.append(node('span', 'mem-grow'), actionButton('Dismiss', key, () => decide({kind: 'dismiss', reason: DISMISSED})), actionButton('Done', key, () => decide({kind: 'resolve'}), true));
    card.append(actions);
    return card;
  }

  // A starter procedure the release offers the owner for the organization. Not now hides this exact offer on this device;
  // a later release offers again.
  function upgradeItem(offer) {
    const key = `g:${offer.approval.id}:${offer.approval.digest}`;
    formOf(key, () => ({title: offer.proposed.title, summary: offer.proposed.summary, document: offer.proposed.document}));
    return proposal(key, {id: offer.approval.id, dataset: 'upgrade', tags: [node('span', 'wf-status', offer.current ? 'Update' : 'New'), chip('organization')],
      quote: 'Starter procedure', kinds: false,
      onDismiss: {label: 'Not now', run: () => { localStorage.setItem(`declined-${offer.approval.digest}`, '1'); upgrades = upgrades.filter(o => o !== offer); draw(); }},
      onSave: s => {
        s.request ||= fresh('guide'); s.at_ms ||= Date.now();
        act(key, () => api({op: 'guidance_approve', approval: offer.approval, request: s.request, at_ms: s.at_ms,
          review: {evidence: 'Adopted by the owner from the bundled starter procedure.', uncertainty: 'Starter text; adjust it to how the team works.'}}));
      }});
  }

  function savedItem(entry) {
    const key = `s:${entry.audience}:${entry.id}`, item = node('article', 'wf-card mem-card mem-saved'); item.dataset.memory = `${entry.audience}:${entry.id}`;
    const shown = details.get(`${key}:${entry.revision}`), state = forms.get(key);
    item.append(cardHead(entry.title, entry.modified_at_ms, chip(entry.audience, entry.space)));
    const learned = entry.provenance?.kind === 'inference' && entry.provenance.sources?.some(s => s.reference.startsWith('message:'));
    const origin = learned ? 'Learned from conversation' : entry.provenance?.kind === 'member_review' ? `${ORIGIN.member_review} ${entry.provenance.principal === me ? 'you' : people[entry.provenance.principal] || entry.provenance.principal}` : ORIGIN[entry.provenance?.kind] || 'Origin unknown';
    const shared = entry.audience !== 'personal';
    if (state) {
      item.append(textFields(state));
      if (shared) item.append(reviewFields(state, true));
      item.append(...errorLine(key));
      const actions = node('div', 'mem-actions'), cancel = button('Cancel', () => { forms.delete(key); errors.delete(key); draw(); }); cancel.className = 'secondary'; cancel.disabled = !!busy;
      const save = expected => {
        if (!state.title.trim() || !state.summary.trim()) return refuse(key, 'Add a title and summary.');
        if (shared && (!state.evidence?.trim() || !state.uncertainty?.trim())) return refuse(key, 'Add evidence and what could be wrong.');
        if (state.revision !== expected) Object.assign(state, {revision: expected, request: fresh('edit'), at_ms: Date.now()});
        act(key, () => api({op: 'memory_write', audience: entry.audience, id: entry.id, expected, request: state.request, at_ms: state.at_ms,
          title: state.title.trim(), summary: state.summary.trim(), document: (state.document || '').trim(), kind: entry.kind,
          review: shared ? {evidence: state.evidence.trim(), uncertainty: state.uncertainty.trim()} : null}));
      };
      actions.append(cancel);
      if (state.revision === entry.revision && writable(entry.audience))
        actions.append(actionButton('Save changes', key, () => save(state.revision), true));
      else {
        const replace = compare(item, key, state, entry, save);
        if (replace) actions.append(replace);
      }
      item.append(actions);
      return item;
    }
    item.append(node('p', 'mem-text', entry.summary), node('p', 'wf-hint', `${KIND[entry.kind] || entry.kind} · ${origin}`));
    if (entry.space) return item; // a space's notes open in the space
    if (shown) item.append(node('p', 'mem-text mem-document', shown.document || 'No details.'));
    item.append(...errorLine(key));
    const links = node('div', 'mem-links'), link = (label, action) => { const b = button(label, action); b.className = 'plain mem-more'; b.disabled = !!busy; links.append(b); };
    link(shown ? 'Hide details' : 'Show details', async () => {
      if (shown) details.delete(`${key}:${entry.revision}`);
      else try { details.set(`${key}:${entry.revision}`, await readNote(entry)); errors.delete(key); } catch (error) { errors.set(key, error.message); }
      draw();
    });
    if (confirming.get(key)?.revision !== entry.revision || !writable(entry.audience)) confirming.delete(key);
    if (writable(entry.audience)) {
      link('Edit', async () => {
        try {
          const note = await readNote(entry);
          confirming.delete(key);
          forms.set(key, {title: note.title, summary: note.summary, document: note.document, revision: entry.revision, request: fresh('edit'), at_ms: Date.now()});
          errors.delete(key);
        }
        catch (error) { errors.set(key, error.message); }
        draw();
      });
      if (!confirming.has(key)) link('Forget', () => { confirming.set(key, {revision: entry.revision, request: fresh('forget'), at_ms: Date.now()}); draw(); });
    }
    item.append(links);
    if (confirming.has(key)) {
      // Forgetting removes the memory for everyone who can see it. Sources it came from are kept.
      const ask = node('div', 'mem-actions');
      ask.append(node('span', 'mem-hint mem-grow', shared ? `Forget this for everyone in ${audienceName(entry.audience)}? The original documents and conversations are kept.`
        : 'Forget this memory? The original documents and conversations are kept.'));
      const keep = button('Keep', () => { confirming.delete(key); draw(); }); keep.className = 'secondary'; keep.disabled = !!busy;
      const {revision, request, at_ms} = confirming.get(key);
      ask.append(keep, actionButton('Forget', key, () => act(key, () => api({op: 'memory_forget', audience: entry.audience, id: entry.id, expected: revision, request, at_ms})), true));
      item.append(ask);
    }
    return item;
  }

  function composer() {
    const form = node('form', 'wf-card mem-card mem-new'), draft = writing;
    form.append(node('h3', undefined, 'New memory'), textFields(draft));
    const row = node('div', 'mem-row'); row.append(audiencePicker(draft, () => { keepKind(draft); draw(); }), kindPicker(draft, ['preference', 'procedure', 'reference', 'feedback']));
    form.append(row);
    if (draft.audience !== 'personal') form.append(reviewFields(draft, true));
    form.append(...errorLine('new'));
    const actions = node('div', 'mem-actions'), cancel = button('Cancel', () => { writing = null; errors.delete('new'); draw(); }); cancel.className = 'secondary';
    const submit = node('button', 'primary', busy === 'new' ? 'Saving…' : 'Save memory'); submit.type = 'submit'; submit.disabled = !!busy;
    actions.append(cancel, submit); form.append(actions);
    form.addEventListener('submit', e => {
      e.preventDefault();
      const shared = draft.audience !== 'personal';
      if (!draft.title?.trim() || !draft.summary?.trim()) return refuse('new', 'Add a title and summary.');
      if (shared && (!draft.evidence?.trim() || !draft.uncertainty?.trim())) return refuse('new', 'Add evidence and what could be wrong.');
      // The draft keeps its IDs, so retrying after a lost reply cannot save the note twice.
      act('new', async () => {
        await api({op: 'memory_write', audience: draft.audience, id: draft.id, expected: null, request: draft.request, at_ms: draft.at_ms,
          title: draft.title.trim(), summary: draft.summary.trim(), document: (draft.document || '').trim(), kind: draft.kind,
          review: shared ? {evidence: draft.evidence.trim(), uncertainty: draft.uncertainty.trim()} : null});
        writing = null;
      });
    });
    return form;
  }

  function draw() {
    const body = page.querySelector('.wf-body'); body.replaceChildren();
    if (problem) { const p = node('div', 'status error', problem); p.setAttribute('role', 'alert'); body.append(p); }
    if (writing) body.append(composer());
    if (!records || !saved) { if (!problem) body.append(working('Loading memories…')); return; }
    const fromRecords = Object.values(records.candidates).filter(c => c.current && ['proposed', 'writing', 'blocked'].includes(c.state.status))
      .sort((a, b) => b.observed_at_ms - a.observed_at_ms).map(recordSuggestion);
    const fromChats = chats.flatMap(chat => chat.pending.filter(p => p.publication?.status !== 'saved').map(p => [chat, p]))
      .sort(([, a], [, b]) => (b.at_ms || 0) - (a.at_ms || 0)).map(([chat, p]) => chatSuggestion(chat, p));
    const fromSpaces = spaces.flatMap(space => space.candidates.filter(c => c.current && ['proposed', 'writing', 'blocked'].includes(c.state.status)).map(c => [space, c]))
      .sort(([, a], [, b]) => b.observed_at_ms - a.observed_at_ms).map(([space, c]) => spaceSuggestion(space, c));
    const pending = [...upgrades.map(upgradeItem), ...(sample ? [sampleSuggestion(sample)] : []), ...fromChats, ...fromSpaces, ...fromRecords];
    page.querySelector('.wf-count').textContent = (pending.length ? `${pending.length} to review, ` : '') + `${saved.length} saved`;
    if (pending.length) body.append(section('Suggested'), ...pending);
    if (followUps.length) body.append(section('Follow-ups from your documents'), ...followUps.sort((a, b) => b.created_at_ms - a.created_at_ms).map(followUpItem));
    body.append(section('Saved'), ...(saved.length ? saved.map(savedItem) : [node('div', 'wf-empty', 'No saved memories yet.')]));
  }

  function show(on) {
    // One page replaces the chat at a time: leave Workflows the way All threads does.
    if (on && document.body.dataset.page === 'workflows') document.getElementById('view-all').click();
    open = on; page.hidden = !on; document.body.dataset.page = on ? 'memories' : '';
    if (on) document.getElementById('sidebar').hidden = true; // Leaving goes through All threads, which shows the sidebar again.
    document.querySelector('.chat').hidden = on;
    tab.classList.toggle('on', on); tab.setAttribute('aria-pressed', String(on));
    if (on) { draw(); load(); }
  }
  setIcon(tab.querySelector('[data-icon]'), 'memory');
  window.memoriesView = {reset() {
    refresh++;
    if (open) show(false);
    records = membership = saved = writing = sample = busy = problem = null;
    people = {}; me = ''; chats = []; spaces = []; upgrades = []; followUps = [];
    forms.clear(); errors.clear(); details.clear(); confirming.clear();
    page.querySelector('.wf-body').replaceChildren();
    page.querySelector('.wf-count').textContent = '';
  }};
  tab.addEventListener('click', () => { if (token) { show(true); sessionStorage.setItem('remorse-page', 'memories'); } });
  document.getElementById('view-all').addEventListener('click', () => { if (open) { show(false); sessionStorage.removeItem('remorse-page'); } });
  // Workflows hides the chat itself, so leaving for it must not show the chat again.
  document.getElementById('view-workflows').addEventListener('click', () => { if (open) { open = false; page.hidden = true; tab.classList.remove('on'); tab.setAttribute('aria-pressed', 'false'); } });
  page.querySelector('.mem-write').addEventListener('click', () => {
    const shared = writable('organization');
    if (!writing) writing = {audience: shared ? 'organization' : 'personal', kind: shared ? 'reference' : 'preference', title: '', summary: '', document: '', id: fresh('note'), request: fresh('write'), at_ms: Date.now()};
    draw(); page.querySelector('.mem-new input')?.focus();
  });
  page.querySelector('.wf-refresh').addEventListener('click', load);
  // Reloading the tab keeps this page open.
  if (token && sessionStorage.getItem('remorse-page') === 'memories') show(true);
})();
