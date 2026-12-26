'use strict';
// Memories: suggested memories, what is saved and manual notes. Rust decides what is suggested, who may read or write each
// audience and what each save records; this page shows that and sends only what the member chose.
// Suggestions come from two places. Imported documents: the desk record from `snapshot`, decided with `change`
// (accept_learning, accept_shared_learning, accept_correction, dismiss_learning). Chats on the hosted Worker: each private
// session's `memory_review` proposals, saved with `edit` then a separate `approve`, or dismissed. Connected work on the
// hosted Worker: the private observation in a `connection_learning` review, saved with `edit_memory` then `approve_memory`.
// Spaces: each open space's `space_learning` queue, where the space's agent files what a contributor asked it to remember,
// saved with `review` to the space's notes or the organization. Its saved notes come from `space_learning` `notes`.
// Saved notes use `memory_search`, `memory_read`, `memory_write` and `memory_forget`.
// Loaded after app.js and reuses its api, node, button, section, working, ago and setIcon.
(() => {
  ICONS.memory = '<path d="M7 4.5h10a1 1 0 0 1 1 1v14l-6-4-6 4v-14a1 1 0 0 1 1-1z"/>';
  const KIND = {preference: 'Preference', procedure: 'Procedure', reference: 'Reference', feedback: 'Feedback', observation: 'Observation', unspecified: 'Note'};
  const ORIGIN = {user_statement: 'Written by you', source_observation: 'Saved from a document', inference: 'Saved from a suggestion', member_review: 'Reviewed by'};
  const DISMISSED = 'Dismissed in Memories.';
  let desk = null, membership = null, me = '', people = {}, saved = null, chats = [], spaces = [], sample = null, problem = null, busy = null, open = false, writing = null;
  // Per card, by key: the member's edits and choices, the last refusal, the loaded document, and a pending forget.
  const forms = new Map(), errors = new Map(), details = new Map(), confirming = new Set();
  const page = document.getElementById('memories'), tab = document.getElementById('view-memories');

  // Audiences this member may read, and whether they may write each.
  function audiences() {
    const list = [{id: 'personal', write: true}], m = membership?.status === 'active' ? membership : null;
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
    try {
      // Hosts without chat review or connection learning refuse those reads; they then add no suggestions.
      const [snapshot, sessions, learning] = await Promise.all([api({op: 'snapshot'}), api({op: 'sessions'}).catch(() => ({entries: []})),
        api({op: 'connection_learning', control: {op: 'read'}}).catch(() => null)]);
      sample = learning?.status === 'review' && learning.review.proposal.observation && learning.review.memory?.status === 'editing' ? learning : null;
      desk = snapshot.desk; membership = snapshot.member?.membership || null; me = snapshot.member?.principal || ''; people = snapshot.people || {};
      const pages = await Promise.all(audiences().map(async ({id}) => {
        const entries = [];
        for (let after = null; ;) {
          const page = await api({op: 'memory_search', audience: id, query: '', after});
          entries.push(...page.entries.map(e => ({...e, audience: id})));
          if (!page.next) return entries;
          after = page.next;
        }
      }));
      // Each private chat on the hosted Worker keeps its own review. The local desk has no such review, and task and space
      // sessions are refused, so those chats add nothing.
      const reviews = await Promise.all((sessions.entries || []).filter(e => !e.space && !e.parent).map(e =>
        api({op: 'memory_review', session: e.session, command: {op: 'read'}}).then(r => ({session: e.session, title: e.title, revision: r.revision, pending: r.pending || []}), () => null)));
      chats = reviews.filter(Boolean);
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
      spaces = queues.filter(Boolean);
      saved = [...pages.flat(), ...spaces.flatMap(s => s.notes)].sort((a, b) => b.modified_at_ms - a.modified_at_ms); problem = null;
    } catch (error) { problem = error.message; }
    if (open) draw();
  }
  // One action at a time. A refusal stays on its card; reloading shows the current state, including newer revisions.
  async function act(key, action) {
    if (busy) return;
    busy = key; errors.delete(key); draw();
    try { await action(); forms.delete(key); confirming.delete(key); }
    catch (error) { errors.set(key, error.message); }
    busy = null; await load();
  }
  const refuse = (key, message) => { errors.set(key, message); draw(); };
  const change = command => api({op: 'change', revision: desk.revision, command});
  const review = (chat, command) => api({op: 'memory_review', session: chat.session, command});

  // Shared saves need the member's own evidence and uncertainty; the desk refuses them otherwise.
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
      if (k === 'preference' && state.audience !== 'personal') continue; // the desk keeps preferences personal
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
  const editToggle = state => { const b = button(state.editing ? 'Done editing' : 'Edit before saving', () => { state.editing = !state.editing; draw(); }); b.className = 'plain mem-more'; return b; };
  function cardHead(title, at, ...extra) {
    const head = node('div', 'wf-head'), name = node('div', 'wf-title');
    name.append(node('h3', undefined, title), ...extra);
    head.append(name); if (at) { const when = node('span', 'mem-when', ago(at)); when.title = new Date(at).toLocaleString(); head.append(when); }
    return head;
  }
  // The audience row of a suggestion, or the memory it replaces. Returns whether the save is shared.
  function audienceRow(item, actions, state, target) {
    if (target) {
      const line = node('p', 'mem-target');
      line.append(document.createTextNode('Replaces a saved memory visible to '), chip(state.audience), document.createTextNode('.'));
      item.append(line);
    } else actions.append(audiencePicker(state, () => { keepKind(state); state.onAudience?.(); draw(); }, true), node('span', 'mem-hint mem-grow', audienceHint(state.audience)));
    return state.audience !== 'personal';
  }

  // A suggestion from an imported document, saved as the member edits it.
  function deskSuggestion(candidate) {
    const key = `d:${candidate.id}`, inference = candidate.inference, item = node('article', 'wf-card mem-card'); item.dataset.suggestion = candidate.id;
    const state = formOf(key, () => ({audience: candidate.target ? spaceAudience(candidate.target.space) : 'personal', title: candidate.title,
      summary: inference ? inference.summary : firstLine(candidate.excerpt), document: inference ? inference.document : candidate.excerpt}));
    const source = desk.sources[candidate.source], from = source?.origin ? 'your chat' : source?.title || 'a removed document';
    item.append(cardHead(state.title, candidate.observed_at_ms, ...(candidate.target ? [node('span', 'wf-status', 'Update')] : [])));
    if (state.editing) item.append(textFields(state)); else item.append(node('p', 'mem-text', state.document));
    item.append(node('p', 'wf-hint', `From ${from}.${inference ? ' Suggested by the agent, not verified.' : ''}`));
    if (inference) item.append(node('p', 'wf-hint', `Uncertainty: ${inference.uncertainty}`));
    const status = candidate.state.status;
    if (status === 'proposed') item.append(editToggle(state));
    if (status === 'writing') { item.append(working('Saving…')); return item; }
    if (status === 'blocked') { const p = node('p', 'wf-detail error', candidate.state.reason); p.setAttribute('role', 'alert'); item.append(p); return item; }
    const actions = node('div', 'mem-actions'), shared = audienceRow(item, actions, state, candidate.target);
    if (candidate.target || shared) item.append(reviewFields(state, shared));
    item.append(...errorLine(key));
    const save = () => {
      const missing = !state.title.trim() || !state.summary.trim() ? 'Add a title and summary.'
        : (candidate.target || shared) && !state.uncertainty?.trim() ? 'Add what could be wrong.' : shared && !state.evidence?.trim() ? 'Add evidence its readers can see.' : null;
      if (missing) return refuse(key, missing);
      const base = {id: candidate.id, title: state.title.trim(), summary: state.summary.trim(), document: state.document};
      const review = {evidence: state.evidence || '', uncertainty: state.uncertainty || ''};
      act(key, () => change(candidate.target ? {op: 'accept_correction', ...base, ...review}
        : shared ? {op: 'accept_shared_learning', ...base, audience: state.audience, ...review} : {op: 'accept_learning', ...base}));
    };
    actions.append(actionButton('Dismiss', key, () => act(key, () => change({op: 'dismiss_learning', id: candidate.id, reason: DISMISSED}))),
      actionButton('Save', key, save, true));
    item.append(actions);
    return item;
  }

  // A suggestion the hosted reviewer drew from one of the member's private chats. The member's copy is saved with `edit`
  // and published by a separate `approve`; shared copies never include the chat excerpt unless the member writes it in.
  function chatSuggestion(chat, proposal) {
    const key = `h:${chat.session}:${proposal.id}`, draft = proposal.draft, target = draft.correction?.target, item = node('article', 'wf-card mem-card');
    item.dataset.suggestion = proposal.id;
    const publication = proposal.publication || {status: 'editing'}, copy = publication.copy;
    const quote = `In my chat: "${draft.excerpt}"`;
    const state = formOf(key, () => {
      const audience = copy?.audience || (target ? spaceAudience(target.space) : 'personal');
      const s = {audience, kind: copy?.kind || target?.kind || 'observation', title: copy?.title || draft.title, summary: copy?.summary || draft.summary,
        document: copy?.document || draft.document, evidence: copy?.evidence || (audience === 'personal' ? quote : ''), uncertainty: copy?.uncertainty || draft.uncertainty};
      // The private excerpt is only offered as evidence for a private save.
      s.onAudience = () => { if (s.audience !== 'personal' && s.evidence === quote) s.evidence = ''; if (s.audience === 'personal' && !s.evidence) s.evidence = quote; };
      return s;
    });
    item.append(cardHead(state.title, proposal.at_ms, ...(target ? [node('span', 'wf-status', 'Update')] : [])));
    if (state.editing) item.append(textFields(state), kindPicker(state, ['preference', 'procedure', 'reference', 'feedback', 'observation']));
    else item.append(node('p', 'mem-text', state.document));
    item.append(node('p', 'wf-hint', `From ${chat.title ? `your chat “${chat.title}”` : 'your chat'}: “${draft.excerpt}”. Suggested by the agent, not verified.`));
    if (draft.correction?.conflict) item.append(node('p', 'wf-hint', `Why it changes: ${draft.correction.conflict}`));
    if (publication.status !== 'writing') item.append(editToggle(state));
    item.append(...errorLine(key));
    const actions = node('div', 'mem-actions');
    if (publication.status === 'writing') {
      // The save may or may not have reached memory. Check reads only; Retry resends the same save.
      item.append(node('p', 'wf-hint', 'Saving did not confirm. Check whether it was saved before trying again.'));
      actions.append(actionButton('Check', key, () => act(key, () => review(chat, {op: 'reconcile', revision: chat.revision, id: proposal.id}))),
        actionButton('Retry save', key, () => act(key, () => review(chat, {op: 'retry_publication', revision: chat.revision, id: proposal.id})), true));
      item.append(actions); return item;
    }
    if (publication.conflict) item.append(node('p', 'wf-detail error', 'The saved memory changed since this was suggested. Check it under Saved, then save again to replace the newer version.'));
    // Every reviewed copy records evidence and uncertainty. A private save starts from the chat excerpt and the agent's
    // uncertainty, shown under Edit; a shared save asks the member for both.
    if (audienceRow(item, actions, state, target) || state.editing) item.append(reviewFields(state, true));
    const save = () => {
      const missing = !state.title.trim() || !state.summary.trim() || !state.document.trim() ? 'Add a title, summary and details.'
        : !state.evidence?.trim() || !state.uncertainty?.trim() ? 'Add evidence and what could be wrong.' : null;
      if (missing) return refuse(key, missing);
      act(key, async () => {
        let base = target && {id: target.id, revision: target.revision};
        // After a conflict the member was told to check the newer version, so the save replaces that one.
        if (base && publication.conflict) base.revision = (await api({op: 'memory_read', audience: state.audience, id: target.id})).revision;
        const copy = {audience: state.audience, target: base || null, kind: state.kind, title: state.title.trim(), summary: state.summary.trim(),
          document: state.document.trim(), evidence: state.evidence.trim(), uncertainty: state.uncertainty.trim()};
        const edited = await review(chat, {op: 'edit', revision: chat.revision, id: proposal.id, copy});
        await review(chat, {op: 'approve', revision: edited.revision, id: proposal.id});
      });
    };
    actions.append(actionButton('Dismiss', key, () => act(key, () => review(chat, {op: 'dismiss', revision: chat.revision, id: proposal.id}))),
      actionButton('Save', key, save, true));
    item.append(actions);
    return item;
  }

  // What a contributor asked a space's agent to remember. It saves to the space's notes, or to the organization when the
  // member may write there; a copy for the organization asks for evidence its readers can see.
  function spaceSuggestion(space, candidate) {
    const key = `p:${space.id}:${candidate.id}`, inference = candidate.inference, target = candidate.target, item = node('article', 'wf-card mem-card');
    item.dataset.suggestion = candidate.id;
    const quote = `In ${space.name}: “${candidate.excerpt}”`;
    const state = formOf(key, () => ({audience: 'project', title: candidate.title, summary: inference ? inference.summary : firstLine(candidate.excerpt),
      document: inference ? inference.document : candidate.excerpt, evidence: quote, uncertainty: inference?.uncertainty || ''}));
    const decide = decision => act(key, () => api({op: 'space_learning', space: space.id, command: {op: 'review', revision: space.revision, decision}}));
    item.append(cardHead(state.title, candidate.observed_at_ms, ...(target ? [node('span', 'wf-status', 'Update')] : [])));
    if (state.editing) item.append(textFields(state)); else item.append(node('p', 'mem-text', state.document));
    item.append(node('p', 'wf-hint', `From ${space.name}: “${candidate.excerpt}”`));
    const status = candidate.state.status;
    if (status === 'blocked') { const p = node('p', 'wf-detail error', candidate.state.reason); p.setAttribute('role', 'alert'); item.append(p); return item; }
    if (status === 'writing') {
      item.append(...errorLine(key));
      const actions = node('div', 'mem-actions');
      actions.append(actionButton('Check', key, () => act(key, () => api({op: 'space_learning', space: space.id, command: {op: 'reconcile', revision: space.revision, id: candidate.id}})), true));
      item.append(actions); return item;
    }
    item.append(editToggle(state));
    const actions = node('div', 'mem-actions');
    if (!target && writable('organization')) {
      const pick = node('label', 'mem-inline'), select = node('select');
      for (const [value, label] of [['project', space.name], ['organization', 'Organization']]) {
        const o = node('option', undefined, label); o.value = value; o.selected = value === state.audience; select.append(o);
      }
      select.addEventListener('change', () => {
        state.audience = select.value;
        if (state.audience === 'organization' && state.evidence === quote) state.evidence = '';
        if (state.audience === 'project' && !state.evidence) state.evidence = quote;
        draw();
      });
      pick.append(node('span', 'mem-hint', 'Visible to'), select); actions.append(pick);
    }
    actions.append(node('span', 'mem-hint mem-grow'));
    if (state.editing || state.audience === 'organization') item.append(reviewFields(state, true));
    item.append(...errorLine(key));
    const save = () => {
      if (!state.title.trim() || !state.summary.trim()) return refuse(key, 'Add a title and summary.');
      if (!state.evidence?.trim() || !state.uncertainty?.trim()) { state.editing = true; return refuse(key, 'Add evidence and what could be wrong.'); }
      const copy = {id: candidate.id, title: state.title.trim(), summary: state.summary.trim(), document: state.document,
        evidence: state.evidence.trim(), uncertainty: state.uncertainty.trim()};
      decide(target ? {op: 'accept_correction', ...copy} : {op: 'accept_shared_learning', ...copy, audience: state.audience});
    };
    actions.append(actionButton('Dismiss', key, () => decide({op: 'dismiss_learning', id: candidate.id, reason: DISMISSED})), actionButton('Save', key, save, true));
    item.append(actions);
    return item;
  }

  // The observation from one sample of the member's connected work. It is always private; the desk records the sampled
  // items as its evidence. Discarding the sample would also drop its guide suggestion, so this page offers no Dismiss.
  function sampleSuggestion(learning) {
    const key = 'c:sample', review = learning.review, observation = review.proposal.observation, memory = review.memory, item = node('article', 'wf-card mem-card');
    item.dataset.suggestion = 'connection';
    const state = formOf(key, () => ({audience: 'personal', kind: memory.copy?.kind || 'observation', title: memory.copy?.title || observation.title,
      summary: memory.copy?.summary || observation.summary, document: memory.copy?.document || observation.document, uncertainty: memory.copy?.uncertainty || review.proposal.uncertainty}));
    item.append(cardHead(state.title, null));
    if (state.editing) item.append(textFields(state), kindPicker(state, ['observation', 'reference']), reviewFields(state, false));
    else item.append(node('p', 'mem-text', state.document));
    item.append(node('p', 'wf-hint', `From a sample of your connected work (${review.proposal.sources.join(', ')}). Suggested by the agent, not verified.`), editToggle(state));
    if (memory.conflict) item.append(node('p', 'wf-detail error', 'A saved memory changed since this was suggested. Save again to keep this one as well.'));
    item.append(...errorLine(key));
    const actions = node('div', 'mem-actions');
    actions.append(node('span', 'mem-hint mem-grow', audienceHint('personal')));
    actions.append(actionButton('Save', key, () => {
      if (!state.title.trim() || !state.summary.trim() || !state.document.trim() || !state.uncertainty?.trim()) return refuse(key, 'Add a title, summary, details and what could be wrong.');
      act(key, async () => {
        const copy = {audience: 'personal', target: null, kind: state.kind, title: state.title.trim(), summary: state.summary.trim(), document: state.document.trim(),
          evidence: review.evidence || 'Sampled connected work.', uncertainty: state.uncertainty.trim()};
        const edited = await api({op: 'connection_learning', control: {op: 'edit_memory', revision: learning.revision, copy}});
        await api({op: 'connection_learning', control: {op: 'approve_memory', revision: edited.revision}});
      });
    }, true));
    item.append(actions);
    return item;
  }

  function savedItem(entry) {
    const key = `s:${entry.audience}:${entry.id}`, item = node('article', 'wf-card mem-card mem-saved'); item.dataset.memory = `${entry.audience}:${entry.id}`;
    const shown = details.get(`${key}:${entry.revision}`), state = forms.get(key);
    item.append(cardHead(entry.title, entry.modified_at_ms, chip(entry.audience, entry.space)));
    const origin = entry.provenance?.kind === 'member_review' ? `${ORIGIN.member_review} ${entry.provenance.principal === me ? 'you' : people[entry.provenance.principal] || entry.provenance.principal}` : ORIGIN[entry.provenance?.kind] || 'Origin unknown';
    const shared = entry.audience !== 'personal';
    if (state) {
      // Editing replaces this exact revision; a newer save by someone else makes the desk refuse it.
      item.append(textFields(state));
      if (shared) item.append(reviewFields(state, true));
      item.append(...errorLine(key));
      const actions = node('div', 'mem-actions'), cancel = button('Cancel', () => { forms.delete(key); errors.delete(key); draw(); }); cancel.className = 'secondary'; cancel.disabled = !!busy;
      const save = () => {
        if (!state.title.trim() || !state.summary.trim()) return refuse(key, 'Add a title and summary.');
        if (shared && (!state.evidence?.trim() || !state.uncertainty?.trim())) return refuse(key, 'Add evidence and what could be wrong.');
        act(key, () => api({op: 'memory_write', audience: entry.audience, id: entry.id, expected: entry.revision, request: state.request, at_ms: state.at_ms,
          title: state.title.trim(), summary: state.summary.trim(), document: (state.document || '').trim(), kind: entry.kind,
          review: shared ? {evidence: state.evidence.trim(), uncertainty: state.uncertainty.trim()} : null}));
      };
      actions.append(cancel, actionButton('Save changes', key, save, true)); item.append(actions);
      return item;
    }
    item.append(node('p', 'mem-text', entry.summary), node('p', 'wf-hint', `${KIND[entry.kind] || entry.kind} · ${origin}`));
    if (entry.space) return item; // a space's notes open in the space
    if (shown) item.append(node('p', 'mem-text mem-document', shown.document || 'No details.'));
    item.append(...errorLine(key));
    const read = async () => { const record = await api({op: 'memory_read', audience: entry.audience, id: entry.id}); return record.state.note || {document: ''}; };
    const links = node('div', 'mem-links'), link = (label, action) => { const b = button(label, action); b.className = 'plain mem-more'; b.disabled = !!busy; links.append(b); };
    link(shown ? 'Hide details' : 'Show details', async () => {
      if (shown) details.delete(`${key}:${entry.revision}`);
      else try { details.set(`${key}:${entry.revision}`, await read()); } catch (error) { errors.set(key, error.message); }
      draw();
    });
    if (writable(entry.audience)) {
      link('Edit', async () => {
        try { const note = await read(); forms.set(key, {title: note.title, summary: note.summary, document: note.document, request: fresh('edit'), at_ms: Date.now()}); errors.delete(key); }
        catch (error) { errors.set(key, error.message); }
        draw();
      });
      if (!confirming.has(key)) link('Forget', () => { confirming.add(key); draw(); });
    }
    item.append(links);
    if (confirming.has(key)) {
      // Forgetting removes the memory for everyone who can see it. Sources it came from are kept.
      const ask = node('div', 'mem-actions');
      ask.append(node('span', 'mem-hint mem-grow', shared ? `Forget this for everyone in ${audienceName(entry.audience)}? The documents and chats it came from are kept.`
        : 'Forget this memory? The documents and chats it came from are kept.'));
      const keep = button('Keep', () => { confirming.delete(key); draw(); }); keep.className = 'secondary'; keep.disabled = !!busy;
      const request = fresh('forget');
      ask.append(keep, actionButton('Forget', key, () => act(key, () => api({op: 'memory_forget', audience: entry.audience, id: entry.id, expected: entry.revision, request, at_ms: Date.now()})), true));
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
    if (!desk || !saved) { if (!problem) body.append(working('Loading memories…')); return; }
    const fromDesk = Object.values(desk.candidates).filter(c => c.current && ['proposed', 'writing', 'blocked'].includes(c.state.status))
      .sort((a, b) => b.observed_at_ms - a.observed_at_ms).map(deskSuggestion);
    const fromChats = chats.flatMap(chat => chat.pending.filter(p => p.publication?.status !== 'saved').map(p => [chat, p]))
      .sort(([, a], [, b]) => (b.at_ms || 0) - (a.at_ms || 0)).map(([chat, p]) => chatSuggestion(chat, p));
    const fromSpaces = spaces.flatMap(space => space.candidates.filter(c => c.current && ['proposed', 'writing', 'blocked'].includes(c.state.status)).map(c => [space, c]))
      .sort(([, a], [, b]) => b.observed_at_ms - a.observed_at_ms).map(([space, c]) => spaceSuggestion(space, c));
    const pending = [...(sample ? [sampleSuggestion(sample)] : []), ...fromChats, ...fromSpaces, ...fromDesk];
    page.querySelector('.wf-count').textContent = `${pending.length} to review, ${saved.length} saved`;
    body.append(section('Suggested'));
    if (!desk.learning_enabled) body.append(node('p', 'wf-hint wf-intro', 'Suggestions from documents are paused. Turn on learning in Workflows to get new ones.'));
    body.append(...(pending.length ? pending : [node('div', 'wf-empty', 'Nothing to review.')]));
    body.append(section('Saved'), ...(saved.length ? saved.map(savedItem) : [node('div', 'wf-empty', 'No saved memories yet.')]));
  }

  function show(on) {
    // One page replaces the chat at a time: leave Workflows the way All chats does.
    if (on && document.body.dataset.page === 'workflows') document.getElementById('view-all').click();
    open = on; page.hidden = !on; document.body.dataset.page = on ? 'memories' : '';
    if (on) document.getElementById('sidebar').hidden = true; // Leaving goes through All chats, which shows the sidebar again.
    document.querySelector('.chat').hidden = on;
    tab.classList.toggle('on', on); tab.setAttribute('aria-pressed', String(on));
    if (on) { draw(); load(); }
  }
  setIcon(tab.querySelector('[data-icon]'), 'memory');
  tab.addEventListener('click', () => { show(true); sessionStorage.setItem('desk-page', 'memories'); });
  document.getElementById('view-all').addEventListener('click', () => { if (open) { show(false); sessionStorage.removeItem('desk-page'); } });
  // Workflows hides the chat itself, so leaving for it must not show the chat again.
  document.getElementById('view-workflows').addEventListener('click', () => { if (open) { open = false; page.hidden = true; tab.classList.remove('on'); tab.setAttribute('aria-pressed', 'false'); } });
  page.querySelector('.mem-write').addEventListener('click', () => {
    const shared = writable('organization');
    if (!writing) writing = {audience: shared ? 'organization' : 'personal', kind: shared ? 'reference' : 'preference', title: '', summary: '', document: '', id: fresh('note'), request: fresh('write'), at_ms: Date.now()};
    draw(); page.querySelector('.mem-new input')?.focus();
  });
  page.querySelector('.wf-refresh').addEventListener('click', load);
  // Reloading the tab keeps this page open.
  if (sessionStorage.getItem('desk-page') === 'memories') show(true);
})();
