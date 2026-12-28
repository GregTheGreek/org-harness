'use strict';
(() => {
  const app = window.chatApp;
  const invoke = (label, run, style = 'secondary') => {
    const b = button(label, run); b.className = style; return b;
  };
  const clock = command => app.api({op: 'member_clock', command});
  const standing = (assignment, control) => app.api({op: 'standing', assignment, control});
  const writer = (space, command) => app.api({op: 'space_writer', space, command});
  const systemZone = () => Intl.DateTimeFormat().resolvedOptions().timeZone;
  const pending = rows => (rows || []).filter(a => a.state.status === 'pending_review');
  const active = state => ['scheduled', 'running'].includes(state.status);
  const text = value => node('div', 'review-body', value);
  const line = (label, value) => {
    const row = node('div', 'review-line');
    row.append(node('span', '', label), node('span', '', value));
    return row;
  };
  const tools = (...buttons) => {
    const actions = node('div', 'review-tools'); actions.append(...buttons); return actions;
  };
  const field = (label, value, multi = false) => {
    const input = node(multi ? 'textarea' : 'input');
    input.setAttribute('aria-label', label); input.value = value;
    if (multi) input.rows = 7;
    const wrap = node('label', '', label); wrap.append(input);
    return {input, wrap};
  };
  let who, ready, hosted, learning, drafts = [], endorsed = [], plans = [], currentSpaceId, shared = [], refresh = 0;
  const reset = () => {
    files = null;
    refresh++; who = ready = hosted = learning = currentSpaceId = null; drafts = []; shared = []; endorsed = []; plans = [];
    if ($('#dialog').dataset.kind === 'decision') $('#dialog').close();
  };
  async function initClock() {
    const current = await clock({op: 'read'});
    const zone = systemZone();
    if (current.revision === 0 && !current.zone && zone && app.signedIn())
      await clock({op: 'confirm', revision: 0, zone});
  }
  async function schedules() {
    const rows = [];
    let after = null;
    do {
      const page = await app.api({op: 'standing_list', page: {limit: 25, after}});
      rows.push(...page.items);
      after = page.next;
    } while (after);
    return rows.filter(p => !['empty', 'revoked'].includes(p.status));
  }
  function identify(snapshot) {
    if (who !== snapshot.member.principal) reset();
    who = snapshot.member.principal; hosted = !!snapshot.models;
    learning = snapshot.records?.learning_enabled;
    drafts = pending(snapshot.actions); endorsed = snapshot.reviewed_copies || [];
    if (hosted && !ready) ready = initClock().catch(() => { ready = null; });
    const ticket = ++refresh;
    if (hosted) schedules().then(rows => {
      if (ticket !== refresh) return;
      plans = rows; links();
    }).catch(() => { if (ticket === refresh) { plans = []; links(); } });
    currentSpaceId = null; shared = [];
  }
  function sheet(title) {
    const box = node('div', 'review-sheet');
    openDialog(title, box); $('#dialog').dataset.kind = 'decision';
    return box;
  }
  function action(box, label, fn, style) {
    return invoke(label, async () => {
      const buttons = [...box.querySelectorAll('button')].filter(b => !b.disabled);
      buttons.forEach(b => b.disabled = true);
      box.querySelector('.review-error')?.remove();
      try { await fn(); }
      catch (error) {
        const problem = node('div', 'review-error', error.message);
        problem.setAttribute('role', 'alert'); box.append(problem);
      } finally { buttons.forEach(b => b.disabled = false); }
    }, style);
  }
  async function complete(box, note) {
    box.replaceChildren(node('div', '', note), tools(invoke('Done', () => $('#dialog').close(), 'primary')));
    await loadChats(true); app.render();
    window.heartbeatView?.draftChanged();
  }
  const delivery = {
    executing: 'The writer claimed this message. Delivery is in progress.',
    outcome_unknown: 'The writer attempted delivery. The outcome is unknown.',
    rejected: 'The provider rejected this message.',
    accepted: 'The provider accepted this message. Verification is pending.',
    verified: 'Delivery verified.',
    dismissed: 'This message was dismissed.',
    expired: 'This authorization has expired.',
  };
  async function authorization(space, {id, revision}) {
    const box = sheet('Message authorization');
    box.textContent = 'Checking authorization…';
    const current = async () => {
      const {actions} = await writer(space, {op: 'list'});
      const row = actions.find(a => a.id === id);
      if (row?.revision === revision && row.state.status === 'approved') return row;
      box.textContent = delivery[row?.state.status] || 'This authorization has changed.';
    };
    try {
      const row = await current();
      if (!row) return;
      const {expires_at_ms: expires, actor} = row.state.review;
      box.replaceChildren(line('Account', row.message.account), line('To', recipient(row.message)), line('Revision', revision),
        line('Authorized by', actor), line('Valid until', new Date(expires).toLocaleString()), text(row.message.body));
      if (expires <= Date.now()) {
        box.append(node('div', 'hint', 'This authorization has expired.'));
        return;
      }
      box.append(node('div', 'hint', 'You can withdraw authorization until the writer claims this message.'),
        tools(action(box, 'Withdraw authorization', async () => {
          try {
            await writer(space, {op: 'dismiss', id, revision, reason: 'Authorization withdrawn before dispatch'});
          } catch (error) {
            if (await current()) throw error;
            return;
          }
          await complete(box, 'Authorization withdrawn.');
        })));
    } catch (error) { box.textContent = error.message; }
  }
  async function draft(row, space) {
    const box = sheet('Review draft'), {id, revision} = row;
    box.textContent = 'Loading current draft…';
    const read = () => space ? writer(space, {op: 'preview', id, revision}) : app.api({op: 'copy_preview', id, revision});
    let review;
    try { review = await read(); }
    catch (error) {
      if (!space) { box.textContent = error.message; return; }
      try {
        row = pending((await writer(space, {op: 'list'})).actions).find(a => a.id === id && a.revision === revision);
      } catch { row = null; }
      if (!row) { box.textContent = 'This draft changed or is no longer available.'; return; }
    }
    if (review && (review.preview?.id !== id || review.preview.revision !== revision)) {
      box.textContent = 'This preview does not match the selected draft. Refresh and review it again.';
      return;
    }
    const {message, route} = review?.preview || row;
    const {destination: dest, body} = message, envelope = dest.envelope;
    const direct = dest.kind === 'new_message';
    const approved = !space && endorsed.includes(id);
    box.replaceChildren(line('Account', message.account), line('Revision', revision));
    if (direct) box.append(line('To', dest.recipient));
    else {
      box.append(line('Conversation', dest.conversation), line('Reply to', dest.parent_message));
      if (envelope) {
        box.append(line('To', envelope.source.to.join(', ')), line('Reply all', envelope.reply_all ? 'Yes' : 'No'));
        if (envelope.cc.length) box.append(line('Cc', envelope.cc.join(', ')));
        for (const file of envelope.attachments) box.append(line('Attachment', file.filename + ' · revision ' + file.revision));
      }
    }
    box.append(text(body));
    if (review?.preview?.payload_digest) {
      const details = node('details');
      details.append(node('summary', '', 'Draft details'), line('Draft', id));
      if (review.origin) details.append(line('Origin', review.origin));
      if (review.task) details.append(line('Task', review.task));
      details.append(line('Digest', review.preview.payload_digest)); box.append(details);
    }
    const controls = tools(action(box, 'Dismiss draft', async () => {
      const change = {id, revision, reason: 'Dismissed during draft review'};
      if (space) await writer(space, {op: 'dismiss', ...change});
      else await app.api({op: 'dismiss_action', ...change});
      await complete(box, 'Draft dismissed.');
    }, 'plain'));
    if (!space || !envelope) controls.append(invoke('Edit', () => {
      const content = field('Message', body, true);
      const recipient = direct && field('To', dest.recipient);
      const save = action(box, 'Save revision', async () => {
        const change = {id, revision, body: content.input.value};
        if (space) await writer(space, {op: 'revise', ...change, destination: direct ? {kind: dest.kind, recipient: recipient.input.value} : dest});
        else await app.api(direct ? {op: 'revise', ...change, recipient: recipient.input.value} : {op: 'revise_reply', ...change});
        await complete(box, 'Revision saved. Review the new wording before approving it.');
      }, 'primary');
      box.replaceChildren(line('Account', message.account), ...(direct ? [recipient.wrap] : [line('Conversation', dest.conversation)]),
        content.wrap, tools(invoke('Cancel', () => draft(row, space)), save));
      content.input.focus();
    }));
    if (space && route?.status === 'connected' && review?.grant_expires_at_ms > Date.now()) {
      box.append(line('Connection', route.connection_revision), line('Valid until', new Date(review.grant_expires_at_ms).toLocaleString()),
        node('div', 'hint', 'Approval authorizes this exact message for the Space writer until the time shown. Delivery is separate.'));
      controls.append(action(box, 'Authorize message', async () => {
        await writer(space, {op: 'approve', preview: review.preview, expires_at_ms: review.grant_expires_at_ms});
        await complete(box, 'Authorization recorded. No message was dispatched.');
      }, 'primary'));
    } else if (space) box.append(node('div', 'hint', 'No current writer authorization is available for this Space.'));
    else {
      box.append(node('div', 'hint', approved ? 'Wording approved. Sending remains disabled.' : 'Approval covers the wording only. Nothing will be sent.'));
      if (!approved) controls.append(action(box, 'Approve wording', async () => {
        await app.api({op: 'endorse', id, revision});
        await complete(box, 'Wording approved. Nothing was sent.');
      }, 'primary'));
    }
    box.append(controls);
  }
  async function schedule(id) {
    const box = sheet('Recurring report');
    box.textContent = 'Loading schedule…';
    let state;
    try { state = await standing(id, {op: 'read'}); }
    catch (error) { box.textContent = error.message; return; }
    const {revision, status} = state;
    const review = state.review || state.grant?.review;
    if (!review) { box.textContent = 'This schedule is no longer available.'; return; }
    const {assignment, execution, local, warning, proof} = review;
    const {instruction, procedure, expected, accounts, schedule: timing, budget} = assignment;
    box.replaceChildren(text(instruction), line('Procedure', procedure + ' · ' + expected), line('Model', execution.provider + ' · ' + execution.model),
      line('Accounts', accounts.length ? accounts.join(', ') : 'None'), line('Time zone', timing.zone),
      line('Cron', timing.cron), line('Clock changes', 'Skip missing times · use the ' + timing.fold + ' repeat'));
    for (const pin of assignment.memory) box.append(line('Memory', pin.id + ' · revision ' + pin.revision));
    if (status === 'preview') {
      box.append(line('Next dates', local.slice(0, budget.runs).join('\n')));
      if (warning) box.append(node('strong', '', warning === 'high_frequency' ? 'Frequent runs. Check the dates and limits.' : warning.replaceAll('_', ' ')));
    } else {
      box.append(line('Status', status), line('Runs so far', state.runs));
      if (state.grant) box.append(line('Remaining', state.grant.remaining));
      if (state.due_ms) box.append(line('Next run', new Date(state.due_ms).toLocaleString(undefined, {timeZone: timing.zone})));
    }
    box.append(line('Run limit', budget.runs), line('Per run', [budget.timeout_ms / 1000 + ' seconds', budget.max_tokens + ' output tokens',
      budget.request_bytes.toLocaleString() + ' request bytes', budget.pages ? budget.pages + (budget.pages === 1 ? ' page of ' : ' pages of ') + budget.page_items : 'No account reads'].join(' · ')));
    if (state.last && state.runs && status !== 'running') {
      const result = node('div');
      result.append(action(box, 'View last report', async () => {
        const receipt = await standing(id, {op: 'run', number: state.runs});
        result.replaceChildren(line('Last run', receipt.result.status));
        if (receipt.result.message) result.append(text(receipt.result.message));
      }));
      box.append(result);
    }
    const change = (label, op, message, css) => action(box, label, async () => {
      const result = await standing(id, {op, revision, ...(op === 'approve' ? {proof} : {})});
      if (op === 'approve' && result.status !== 'scheduled') throw new Error('Schedule unconfirmed. Reopen to check the current status.');
      await complete(box, message);
    }, css);
    const actions = tools(change(status === 'preview' ? 'Decline' : 'Retire', 'revoke', 'Schedule retired.', 'plain'));
    if (active(state)) actions.append(change('Pause schedule', 'pause', 'Schedule paused.'));
    else {
      actions.append(action(box, 'Refresh preview', async () => {
        const profile = await clock({op: 'read'});
        if (!profile.zone) throw new Error('Set a time zone in Settings first.');
        await standing(id, {op: 'preview', revision, assignment: {...assignment, schedule: {...timing, ...profile}}});
        await schedule(id);
      }));
      if (status === 'preview') actions.append(change('Approve schedule', 'approve', 'Schedule approved.', 'primary'));
    }
    box.append(actions);
  }
  function clockPanel() {
    const box = sheet('Time zone');
    clock({op: 'read'}).then(profile => {
      const zone = field('Time zone', profile.zone || systemZone() || '');
      const choices = node('datalist'); choices.id = 'zones';
      for (const name of ['UTC', ...(Intl.supportedValuesOf?.('timeZone') || [])]) choices.append(new Option(name));
      zone.input.setAttribute('list', 'zones');
      box.append(zone.wrap, choices, node('div', 'hint', 'Used for local dates and scheduled work. After changing it, check your schedules and refresh any pending previews.'),
        tools(action(box, 'Save time zone', async () => {
          await clock({op: 'confirm', revision: profile.revision, zone: zone.input.value.trim()});
          await complete(box, 'Time zone saved.');
        }, 'primary')));
    }).catch(error => { box.textContent = error.message; });
  }
  function item(title, subtitle, open) {
    const row = invoke(title, open, 'review-item');
    row.append(node('small', '', subtitle)); return row;
  }
  function recipient(message) {
    const dest = message.destination;
    return dest.recipient || dest.envelope?.source.to.join(', ') || dest.conversation;
  }
  async function manage() {
    const box = sheet('Drafts and schedules');
    box.append(node('h3', '', 'Private drafts'));
    for (const row of drafts) box.append(item(recipient(row.message), row.message.account + (endorsed.includes(row.id) ? ' · Wording approved' : ' · Needs review'), () => draft(row)));
    if (!drafts.length) box.append(node('div', 'hint', 'No pending drafts.'));
    if (!hosted) return;
    box.append(node('h3', '', 'Recurring reports'));
    try {
      const rows = await schedules();
      for (const row of rows) box.append(item(row.assignment, row.status, () => schedule(row.assignment)));
      if (!rows.length) box.append(node('div', 'hint', 'Ask for a recurring report in a private thread to preview a schedule.'));
    } catch (error) { box.append(node('div', 'review-error', error.message)); }
  }
  function links() {
    const group = $('#review-links');
    if (!group || !app.signedIn()) return;
    group.replaceChildren();
    const {session, space} = group.dataset;
    const rows = space ? (space === currentSpaceId ? shared : []) : drafts.filter(a => a.origin === session || (group.dataset.task && a.task === group.dataset.task));
    for (const row of rows) {
      if (!space && endorsed.includes(row.id)) continue;
      if (space && delivery[row.state.status]) {
        group.append(node('div', 'hint', recipient(row.message) + ' · ' + delivery[row.state.status]));
        continue;
      }
      if (space && row.state.status === 'approved') {
        if (row.state.review.expires_at_ms > Date.now())
          group.append(invoke('Authorized message · ' + recipient(row.message), () => authorization(space, row)));
        continue;
      }
      group.append(invoke('Review draft · ' + recipient(row.message), () => draft(row, space)));
    }
    if (!space && !group.dataset.task) for (const row of plans.filter(p => p.status === 'preview' && session && p.origin === session))
      group.append(invoke('Review schedule · ' + row.assignment, () => schedule(row.assignment)));
  }
  let files;
  const fileRequest = (space, op, fields) => app.api(space
    ? {op: 'space_artifact', space, command: {op, ...fields}}
    : {op: op === 'files' ? 'artifact_files' : 'artifact_download', ...fields});
  function downloadCard(view, entry) {
    const {id, revision, title, bytes, kind} = entry;
    const wrap = node('div', 'file-row'), problem = node('div', 'review-error');
    problem.setAttribute('role', 'alert');
    const get = invoke('Download', async () => {
      get.disabled = true;
      problem.textContent = '';
      try {
        const {info, base64, filename} = await fileRequest(view.space, 'download', {id, revision});
        if (files !== view || !get.isConnected) return;
        if (info.id !== id || info.session !== entry.session || info.revision !== revision ||
            info.body_digest !== entry.body_digest || info.account !== entry.account) throw new Error('This file changed. Reopen the Thread.');
        const data = Uint8Array.from(atob(base64), c => c.charCodeAt(0));
        if (data.length !== bytes) throw new Error('The download was incomplete.');
        const link = document.createElement('a');
        link.download = filename;
        link.href = URL.createObjectURL(new Blob([data], {type: 'application/octet-stream'}));
        document.body.append(link);
        link.click();
        link.remove();
        setTimeout(() => URL.revokeObjectURL(link.href), 0);
      } catch (error) { problem.textContent = error.message; }
      finally { get.disabled = false; }
    });
    get.setAttribute('aria-label', 'Download ' + title + ', revision ' + revision);
    const details = node('div', 'file-info');
    details.append(node('strong', '', title), node('span', 'hint', kind.toUpperCase() + ' · Revision ' + revision + ' · ' + bytes.toLocaleString() + ' bytes'));
    wrap.append(details, get, problem);
    return wrap;
  }
  async function loadFiles(view, session, after = null) {
    const page = node('div', 'file-page');
    view.panel.append(page);
    try {
      const result = await fileRequest(view.space, 'files', {session, after});
      if (files !== view) return;
      for (const entry of result.entries) {
        if (entry.session !== session) throw new Error('File does not belong to this Thread.');
        page.append(downloadCard(view, entry));
      }
      if (result.next) {
        const more = invoke('More files', () => { more.remove(); loadFiles(view, session, result.next); });
        page.append(more);
      }
    } catch {
      if (files !== view) return;
      page.append(invoke('Retry loading files', () => { page.remove(); loadFiles(view, session, after); }, 'plain'));
    }
  }
  function attachFiles(thread, chat) {
    const last = chat?.turns.at(-1);
    if (!last) { files = null; return; }
    const key = JSON.stringify([who, chat.session, last.request, last.state.status, chat.turnRevision]);
    if (key !== files?.key) {
      files = {key, space: chat.space, panel: node('div', 'thread-files')};
      const sessions = chat.kind === 'space' ? new Set(chat.turns.map(t => t.replySession).filter(Boolean)) : [chat.session];
      for (const session of sessions) loadFiles(files, session);
    }
    thread.append(files.panel);
  }
  function attach(thread, chat, space) {
    if (!who) return;
    attachFiles(thread, chat);
    const group = node('div', 'review-links'); group.id = 'review-links';
    const spaceId = chat?.space || '';
    const room = space || app.spaces().find(s => s.id === spaceId);
    group.dataset.space = spaceId;
    group.dataset.session = chat?.session || '';
    if (chat?.kind === 'task') group.dataset.task = chat.task;
    thread.append(group);
    if (currentSpaceId !== room?.id) {
      shared = []; currentSpaceId = room?.id;
      if (room?.role === 'contributor' && room.state === 'open') {
        const ticket = refresh;
        writer(room.id, {op: 'list'}).then(result => {
          if (ticket !== refresh || currentSpaceId !== room.id) return;
          shared = result.actions.filter(a => ['pending_review', 'approved', 'executing', 'outcome_unknown', 'accepted'].includes(a.state.status)); links();
        }).catch(() => { if (currentSpaceId === room.id) { shared = []; links(); } });
      }
    }
    links();
  }
  const connected = control => app.api({op: 'connection_learning', control});
  async function accountAccess() {
    const box = sheet('Account access');
    try {
      const {accounts, items} = await connected({op: 'permissions'});
      if (!accounts.length) { box.textContent = 'No accounts need permission.'; return; }
      box.append(node('div', '', 'Allow one read of up to ' + items + ' recent items from the selected account. Remorse retains a private thread and can save observations for you. This grants no permission to send messages.'));
      for (const {account, configuration} of accounts) {
        box.append(line('Account', account), line('Configuration', configuration),
          tools(action(box, 'Allow and retain · ' + account, async () => {
            const state = await connected({op: 'sample', account, configuration, command: {op: 'retain'}});
            const note = {quiet: 'No new observation.', review: 'Sample complete.', running: 'Sample running.'}[state.status];
            await complete(box, 'Permission recorded. ' + (note || 'Sample unconfirmed. Check the connection before retrying.'));
          }, 'primary')));
      }
    } catch (error) { box.textContent = error.message; }
  }
  window.decisions = {identify, attach, reset, reviewDraft: row => draft(row), clockReady: () => ready, settings(form) {
    const actions = tools(invoke('Drafts and schedules', manage), invoke('Time zone', clockPanel));
    form.append(actions);
    if (hosted && learning) connected({op: 'permissions'}).then(({accounts}) => {
      if (accounts.length) actions.append(invoke('Account access', accountAccess));
    }).catch(() => {});
  }};
})();
