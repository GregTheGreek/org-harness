'use strict';
(() => {
  const control = (label, run, style = 'secondary') => {
    const b = button(label, run); b.className = style; return b;
  };
  const origin = chat => chat?.branch || chat?.recovery?.evidence;
  const point = chat => chat.branch?.request || chat.recovery?.evidence.recent.at(-1)?.request;
  function title(chat) {
    const from = origin(chat);
    if (!from) return;
    const source = chatOf(from.source);
    const label = chat.branch ? 'Branch' : 'Clean continuation';
    if (!source?.turns.length || source.digest !== from.source_digest) return label;
    const check = window.heartbeatView?.discussion(source);
    if (!check) return label + ' · ' + titleOf(source);
    return label + (check === '0' ? ' · Heartbeat' : ' · Heartbeat check ' + check);
  }
  function sourceNote(panel, chat) {
    const from = origin(chat), source = chatOf(from.source), request = point(chat);
    const note = node('div', 'thread-origin');
    note.append(node('strong', '', chat.branch ? 'Branched from an earlier answer' : 'Clean continuation'));
    if (source && !source.readError && source.digest === from.source_digest && source.turns.some(t => t.request === request)) {
      note.append(control('View original reply', async () => {
        await openChat(source.session);
        if (current !== source.session) return;
        const row = [...$('#thread').querySelectorAll('[data-reply]')].find(r => r.dataset.reply === request);
        if (row) { row.tabIndex = -1; row.focus(); row.scrollIntoView({block: 'center'}); }
      }, 'plain'));
    } else note.append(node('span', 'hint', 'Source unavailable'));
    if (source && source.digest === from.source_digest && source.revision > from.revision)
      note.append(node('div', 'origin-hint', 'The original Thread has changed since this review.'));
    if (source?.model && chat.model && source.model !== chat.model)
      note.append(node('div', 'origin-hint', 'This Thread uses ' + chat.model + '. The original used ' + source.model + '.'));
    if (!chat.turns.length) note.append(node('div', 'origin-hint', chat.branch
      ? 'The conversation through the selected answer is in context. Write a new message to continue.'
      : 'The first message will include your reviewed excerpts and references. Check earlier work before continuing.'));
    panel.append(note);
  }
  function thread(panel, chat) {
    if (chat?.kind !== 'private') return;
    if (origin(chat)) sourceNote(panel, chat);
    if (!chat.role || !chat.digest || !Number.isSafeInteger(chat.revision) || chat.recovery || isArchived(chat) || isRunning(chat) || outgoing().length || problem) return;
    let eligible = chat.backend !== 'pi';
    return (turn, row, shown) => {
      const {status, reason, answer} = turn.state;
      eligible = eligible && status === 'completed' && !!answer?.trim() && !!turn.prompt.trim() && !turn.images?.length && !generatedTurn(turn) &&
        !turn.corrections?.some(c => !['model_input', 'retained'].includes(c.status));
      if (eligible && shown) {
        const fork = iconButton('fork', 'Branch from here', () => review(chat, turn, false));
        fork.classList.add('fork'); row.append(fork);
      }
      if (turn !== chat.turns.at(-1) || status !== 'interrupted' || reason !== 'request_too_large' || generatedTurn(turn)) return;
      const child = chats.find(c => c.recovery?.evidence.source === chat.session && c.recovery.evidence.source_digest === chat.digest && point(c) === turn.request);
      row.querySelector('.status.error').textContent = 'This conversation exceeded the model’s request size limit. You can continue in a new private Thread with reviewed excerpts.';
      row.querySelector('.msg-body').append(child ? control('Open clean continuation', () => openChat(child.session))
        : control('Review clean continuation', () => review(chat, turn, true)));
    };
  }
  function excerpts(box, recovery) {
    const {recent, omitted_turns} = recovery.evidence;
    if (omitted_turns) box.append(node('div', 'hint', 'Earlier messages omitted · ' + omitted_turns));
    for (const item of recent) {
      box.append(node('div', 'carry-text', item.text));
      if (item.omitted_chars) box.append(node('div', 'hint', 'Characters omitted · ' + item.omitted_chars));
    }
    if (recovery.omitted_attachments) box.append(node('div', 'hint', 'Pinned documents omitted · ' + recovery.omitted_attachments));
  }
  function previewBody(preview, chat) {
    const content = node('div', 'carry-history');
    if (preview.branch) {
      for (const {role, content: text} of preview.branch.transcript)
        content.append(node('strong', '', role === 'assistant' ? 'Agent' : 'You'), node('div', 'carry-text', text));
    } else excerpts(content, preview.recovery);
    const setup = node('details', 'carry-settings');
    setup.append(node('summary', '', 'New Thread settings · ' + preview.role),
      node('div', '', 'Role revision · ' + preview.prompt_revision), node('div', '', 'Account · ' + preview.account),
      node('div', '', 'Preferences · ' + preview.preferences.length));
    for (const p of preview.preferences) setup.append(node('div', 'carry-text', p.state.note?.document || p.id));
    if (preview.catalog) {
      const details = node('details');
      details.append(node('summary', '', 'Catalog revision ' + preview.catalog.revision), node('pre', 'carry-text', JSON.stringify(preview.catalog.catalog, null, 2)));
      setup.append(details);
    }
    else setup.append(node('div', '', 'No catalog selected'));
    const model = models?.roles.chat || host.model;
    if (model) setup.append(node('div', '', 'Current chat model · ' + model));
    if (model && chat.model && model !== chat.model) return [
      node('p', '', 'The current chat model is ' + model + '. The original used ' + chat.model + '.'), content, setup,
    ];
    return [content, setup];
  }
  async function references(chat, form, live) {
    const add = (type, entry) => {
      const label = node('label'), box = node('input');
      box.type = 'checkbox'; box.name = type; box.value = entry.id; box.dataset.revision = entry.revision;
      const name = type === 'attachments' ? 'Pinned document · ' + entry.id : 'Saved file · ' + (entry.title || entry.id);
      label.append(box, node('span', '', name + ' · Revision ' + entry.revision));
      form.append(label);
    };
    for (const entry of chat.attachments || []) add('attachments', entry);
    let after = null;
    do {
      const page = await api({op: 'artifact_files', session: chat.session, after});
      if (!live()) return;
      for (const entry of page.entries) {
        if (entry.session !== chat.session || !Number.isSafeInteger(entry.revision)) throw new Error('Check the saved files in the source Thread.');
        add('artifacts', entry);
      }
      after = page.next;
    } while (after);
    if (form.children.length) form.prepend(node('strong', '', 'Optional references'), node('div', 'hint', 'Choose up to 20 references. File contents stay in the original Thread.'));
  }
  function selection(form) {
    const selected = [...form.querySelectorAll('input:checked')];
    const attachments = selected.filter(i => i.name === 'attachments').map(i => i.value).sort();
    const artifacts = selected.filter(i => i.name === 'artifacts').map(i => ({id: i.value, revision: Number(i.dataset.revision)}));
    return {attachments, artifacts};
  }
  function matchesSelection(chat, command, result) {
    const pins = result.attachments, files = result.recovery.artifacts;
    return pins.length === command.attachments.length && files.length === command.artifacts.length &&
      pins.every((pin, i) => pin.id === command.attachments[i] && chat.attachments.some(old =>
        old.id === pin.id && old.revision === pin.revision && old.digest === pin.digest)) &&
      files.every((file, i) => file.id === command.artifacts[i].id && file.revision === command.artifacts[i].revision);
  }
  async function review(chat, turn, recover) {
    const {session, revision, role, digest} = chat, {request} = turn;
    const dialog = $('#dialog'), box = node('div', 'carry-review'), refs = node('fieldset', 'carry-refs');
    const report = node('div'), status = node('div', 'status', 'Loading preview…'), actions = node('div', 'carry-actions');
    status.setAttribute('role', 'status'); refs.disabled = true;
    box.append(node('div', '', recover
      ? 'Review the excerpts for the first message in a new private Thread. Check earlier work before continuing. No request will run again.'
      : 'Start a private Thread with this conversation through the selected answer. Later messages, files and pending work stay here.'),
      refs, report, status, actions);
    openDialog(recover ? 'Clean continuation' : 'Branch from here', box);
    dialog.dataset.kind = 'continuation';
    const live = () => dialog.open && box.isConnected && current === session && !!token;
    const requireSource = () => {
      const source = chatOf(session);
      if (!live() || source?.revision !== revision || source.digest !== digest || source.role !== role || isRunning(source) || isArchived(source) || outgoing().length)
        throw new Error('The original Thread changed. Reload it before reviewing again.');
    };
    const reload = control('Reload source', () => { dialog.close(); openChat(session); });
    function fail(error, ...options) {
      if (!live()) return;
      status.className = 'status error'; status.textContent = error.message; actions.replaceChildren(...options, reload);
    }
    let destination;
    async function preview() {
      report.replaceChildren(); actions.replaceChildren(); refs.disabled = true;
      status.className = 'status'; status.textContent = 'Loading preview…';
      try {
        requireSource();
        const command = {destination, request, revision, ...(recover ? selection(refs) : {})};
        const op = recover ? 'conversation_recovery' : 'conversation_branch';
        const result = await api({op, session, command});
        requireSource();
        const from = origin(result);
        if (result.previous !== session || result.session !== destination || !result.digest || result.role !== role ||
            from?.source !== session || from.source_digest !== digest || from.revision !== revision || point(result) !== request ||
            (recover ? !result.recovery || result.branch || !matchesSelection(chat, command, result)
              : result.recovery || result.branch?.transcript.at(-1)?.role !== 'assistant' || result.branch.transcript.at(-1).content !== turn.state.answer))
          throw new Error('The preview does not match the selected reply.');
        report.replaceChildren(...previewBody(result, chat));
        status.textContent = '';
        const confirmed = {op, session, command: {...command, digest: result.digest}};
        const create = control(recover ? 'Create clean Thread' : 'Create branch', () => commit(confirmed), 'primary');
        actions.append(create);
      } catch (error) { fail(error); }
      finally { refs.disabled = false; }
    }
    async function openCreated(confirmed) {
      const {entries} = await api({op: 'sessions'});
      const entry = entries.find(e => e.session === destination);
      if (!entry || entry.digest !== confirmed.command.digest || entry.role !== role) throw new Error('Creation is not confirmed. Check the original Thread before trying again.');
      if (!live()) return;
      const result = await api({op: 'conversation', session: destination});
      const child = result.conversation.binding, from = origin(child);
      if (from?.source !== session || from.source_digest !== digest || from.revision !== revision || point(child) !== request || !!child.recovery !== recover)
        throw new Error('The new Thread did not match your review.');
      if (!live()) return;
      await applyPrivate(destination, result, entry);
      if (!live()) return;
      dialog.close();
      selectChat(destination);
    }
    async function commit(confirmed, checkOnly = false) {
      actions.replaceChildren(); refs.disabled = true;
      status.className = 'status'; status.textContent = checkOnly ? 'Checking creation…' : 'Creating Thread…';
      try {
        if (!checkOnly) {
          requireSource();
          const created = await api(confirmed);
          if (!created.created || created.session !== destination || created.digest !== confirmed.command.digest)
            throw new Error('Unexpected creation receipt.');
        }
        if (live()) await openCreated(confirmed);
      } catch (error) {
        const check = control('Check creation', () => commit(confirmed, true));
        const retry = control('Retry same creation', () => commit(confirmed));
        fail(error, checkOnly ? retry : check);
      }
    }
    try {
      requireSource();
      if (recover) {
        const receipt = await api({op: 'conversation_receipt', session, request});
        requireSource();
        if (receipt.session !== session || receipt.request !== request || receipt.revision !== revision || !receipt.latest || receipt.poll ||
            receipt.state.status !== 'interrupted' || receipt.state.reason !== 'request_too_large') throw new Error('The interruption changed. Reload the original Thread.');
        await references(chat, refs, live);
        requireSource();
        refs.onchange = () => {
          report.replaceChildren(); status.textContent = '';
          actions.replaceChildren(control('Review selection', preview, 'primary'));
        };
      }
      const fresh = await api({op: 'session_new', role, previous: session});
      if (!live()) return;
      if (!fresh.session || fresh.session === session || fresh.role !== role || fresh.previous !== session) throw new Error('No matching new Thread ID available.');
      destination = fresh.session;
      await preview();
    } catch (error) { fail(error); }
  }
  window.continuations = {title, thread};
})();
