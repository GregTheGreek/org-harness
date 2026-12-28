'use strict';
(() => {
  const page = $('#heartbeat'), input = $('#hb-message'), status = $('#hb-status');
  const outcomes = {
    quiet: 'Nothing new', drafted: 'Drafts prepared', needs_attention: 'Needs attention', briefed: 'Briefing ready',
    proposed: 'Work proposed', dismissed: 'Suggestions dismissed', deferred: 'Deferred', possible_duplicate: 'Possible duplicate', incomplete: 'Check incomplete',
  };
  const labels = {hot: 'Needs attention', watching: 'Watching', heads_up: 'Heads-up'};
  const words = value => value.replaceAll('_', ' ');
  const label = check => outcomes[check.outcome] || words(check.outcome);
  const time = ms => new Date(ms).toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'});
  const date = ms => new Date(ms).toLocaleDateString([], {month: 'short', day: 'numeric', year: 'numeric'});
  const stamp = ms => `${date(ms)} · ${time(ms)}`;
  const count = (n, noun) => `${n} ${noun}${n === 1 ? '' : 's'}`;
  const discussion = chat => !chat?.space && !chat?.parent && chat?.kind !== 'task' && /^hb-(\d+)-[a-f0-9-]{36}$/.exec(chat?.turns[0]?.request)?.[1];
  const reviews = () => chats.filter(c => discussion(c) && !isArchived(c));
  const attention = control => api({op: 'attention', control});
  const historyPage = before => api({op: 'organization_work', before});
  const drafts = new Map(), targets = new Map();
  let identity = null, data = null, selected = null, pending = null, error = '', notice = '', open = false;
  let active = null, timer, rendered;

  function reset() {
    clearTimeout(timer);
    if ($('#dialog').dataset.kind === 'heartbeat') { $('#dialog').close(); $('#dialog').replaceChildren(); }
    identity = data = selected = active = null;
    pending = rendered = null; open = false;
    error = notice = input.value = '';
    drafts.clear(); targets.clear();
    input.oninput = $('#hb-compose').onsubmit = $('#hb-context').onclick = null;
    $('#hb-send').disabled = true;
    for (const el of page.querySelectorAll('#hb-review, #hb-continue, #hb-history nav, .hb-next, .hb-label h2, #hb-quote, #hb-context, #hb-hint, #hb-status')) el.replaceChildren();
    $('#hb-compose').hidden = true;
    historyVisible(false);
  }

  function identify(snapshot) {
    const hosted = !!snapshot.models, privateView = hosted && snapshot.member.owner === true;
    const key = JSON.stringify([snapshot.records.scope, hosted, privateView]);
    if (identity?.key === key) return;
    reset();
    identity = {key, hosted, privateView};
    open = listing === 'heartbeat';
    refresh();
  }

  function schedule() {
    clearTimeout(timer);
    const delay = data?.state?.status === 'running' ? 3000 : open ? 15000 : 60000;
    timer = setTimeout(() => { if (document.hidden) schedule(); else refresh(); }, delay);
  }

  async function refresh(older = false) {
    if (!identity || pending) return;
    const read = pending = {kind: 'read'};
    $('#hb-refresh').disabled = true;
    try {
      const [work, ownerRead] = await Promise.all([
        historyPage(older ? data.before : null),
        !older && identity.privateView ? attention({op: 'read'}).then(state => ({state}), failure => ({error: failure.message})) : null,
      ]);
      if (pending !== read) return;
      const previous = data?.checks || [];
      const first = !older && previous[0]?.revision !== work.attention[0]?.revision;
      const overlap = previous.findIndex(c => c.revision === work.attention.at(-1)?.revision);
      const keep = !older && work.next_before != null && overlap >= 0;
      const checks = older ? [...previous, ...work.attention] : keep ? [...work.attention, ...previous.slice(overlap + 1)] : work.attention;
      if (first && active && (input.value.trim() || targets.has(active) || $('#dialog[open][data-kind="heartbeat"]'))) selected = active;
      if (selected && !checks.some(check => check.revision === selected)) selected = null;
      data = {state: older ? data.state : ownerRead?.state, checks, before: keep ? data.before : work.next_before};
      if (!older) error = ownerRead?.error ? `Owner details unavailable. ${ownerRead.error}` : '';
      if (first) notice = '';
    } catch (failure) {
      if (pending === read) error = data ? `Showing the last results. Refresh failed. ${failure.message}` : failure.message;
    } finally {
      if (pending === read) { pending = null; $('#hb-refresh').disabled = false; draw(); schedule(); }
    }
  }

  async function change(control, message) {
    if (!identity?.privateView || pending?.kind === 'change' || error) return;
    const command = pending = {kind: 'change'};
    notice = ''; $('#hb-refresh').disabled = true;
    for (const b of page.querySelectorAll('button.hb-action')) b.disabled = true;
    try {
      const state = await attention(control);
      if (pending !== command) return;
      data.state = {...state, execution: data.state.execution}; notice = message;
    } catch (failure) {
      if (pending !== command) return;
      error = `Change unconfirmed. ${failure.message} Refresh to check before trying again.`;
    } finally {
      if (pending === command) { pending = null; $('#hb-refresh').disabled = false; draw(); schedule(); }
    }
  }

  const pet = () => {
    const owl = node('span', 'hb-owl');
    owl.setAttribute('aria-hidden', 'true');
    owl.innerHTML = `<svg viewBox="0 0 32 32" shape-rendering="crispEdges">
      <path fill="#cf7729" d="M9 27h5v3H9zm9 0h5v3h-5z"/>
      <g class="hb-body">
        <path fill="#213329" d="M4 4h3v2h3v2h12V6h3V4h3v17h-2v4h-3v3H9v-3H6v-4H4z"/>
        <path fill="#608168" d="M6 8h2v2h16V8h2v12h-2v4h-3v2H11v-2H8v-4H6z"/>
        <path fill="#fbefd0" d="M8 11h6v1h4v-1h6v2h1v5h-2v2h-2v4H11v-4H9v-2H7v-5h1z"/>
        <path class="hb-eyes" fill="#17251e" d="M10 13h3v4h-3zm9 0h3v4h-3z"/>
        <path fill="#df812f" d="M14 17h4v2h-1v1h-2v-1h-1z"/>
        <path fill="#e96554" d="M13 21h2v1h2v-1h2v3h-2v1h-2v-1h-2z"/>
        <path class="hb-wing" fill="#213329" d="M4 17H2v6h2v2h3v-5H6v-3zm24 0h2v6h-2v2h-3v-5h1v-3z"/>
      </g>
      <path class="hb-spark" fill="#d65140" d="M27 0h2v2h2v2h-2v2h-2V4h-2V2h2z"/>
    </svg>`;
    return owl;
  };
  $('.hb-pet').append(pet());
  const link = appLink(node('a', 'hb-entry row-link'), listLink('heartbeat'));
  link.addEventListener('click', e => { if (e.defaultPrevented && selected) select(data.checks[0]); });
  link.id = 'view-heartbeat'; link.setAttribute('aria-label', 'Heartbeat');
  const detail = node('span', 'detail'), info = node('span', 'row-text'), age = node('span', 'hb-age');
  info.append(node('span', 'name', 'Heartbeat'), detail);
  link.append(pet(), info, age, node('span', 'dot'));

  function updateEntry() {
    const check = data?.checks[0], state = data?.state, reading = listing === 'heartbeat';
    const viewing = reading && !selected && !document.hidden && !$('.chat').hidden;
    const key = identity && `heartbeat-seen-${identity.key}`;
    const unseen = check && stored(key, null) !== check.revision;
    const mark = viewing && key && !error && unseen;
    if (mark) store(key, check.revision);
    const unread = (unseen && !mark) || reviews().some(isUnread);
    const live = state?.status === 'running', paused = state?.status === 'paused';
    const mood = error ? 'error' : live ? 'running' : unread ? 'unread' : paused ? 'paused' : 'idle';
    page.dataset.state = link.dataset.state = mood;
    link.classList.toggle('on', reading || !!discussion(chatOf(current)));
    link.querySelector('.dot').hidden = !unread;
    detail.textContent = error ? 'Could not refresh' : live ? 'Checking…' : !data ? 'Loading…' : check ? label(check) : 'No checks yet';
    age.textContent = check ? ago(check.at_ms) : '';
    link.title = [detail.textContent, check && stamp(check.at_ms), unread && 'Unread'].filter(Boolean).join(' · ');
    link.setAttribute('aria-description', link.title);
    if (reading) link.setAttribute('aria-current', 'page'); else link.removeAttribute('aria-current');
    return link;
  }

  function scheduleLabel(state) {
    if (!identity.hosted) return 'Scheduled checks run in the hosted app.';
    if (!state) return identity.privateView ? 'Organization results' : 'Organization results · Only the owner sees sources and reminders.';
    if (state.status === 'scheduled') return `Next check ${stamp(state.alarm_ms)}`;
    if (state.status === 'running') return `Checking · ${words(state.current.stage)} · Deadline ${time(state.alarm_ms)}`;
    if (state.status === 'paused') return state.revision ? 'Checks paused' : 'No schedule yet';
    if (state.status === 'exhausted') return 'Series complete · No check scheduled';
    return 'Checks stopped · Review the last attempt';
  }

  function disclosure(title, key) {
    const el = node('details', 'hb-fold');
    el.dataset.fold = key; el.append(node('summary', undefined, title));
    return el;
  }
  function settings(state) {
    const {grant, coverage, last_completed_ms, follow_ups} = state;
    const box = disclosure('Schedule and sources', 'schedule');
    const row = (name, value) => {
      const line = node('div', 'hb-fact'); line.append(node('span', 'hint', name), node('span', undefined, value)); box.append(line);
    };
    row('Last success', last_completed_ms ? stamp(last_completed_ms) : 'None recorded');
    if (coverage) row('Last complete read', `${count(coverage.records, 'record')} across ${count(coverage.pages, 'page')} · ${stamp(coverage.at_ms)}`);
    if (grant) {
      const {policy} = grant;
      const cadence = policy.interval_ms % 3600000 === 0 ? count(policy.interval_ms / 3600000, 'hour') : `${policy.interval_ms / 60000} min`;
      row('Schedule', policy.schedule ? `${policy.schedule.cron} · ${policy.schedule.zone}` : `${cadence} after completion`);
      row('Remaining', count(grant.remaining, 'check'));
      row('Sources', policy.feeds ? policy.feeds.accounts.map(a => a.account).join(', ') : 'GitHub Issues');
      if (policy.recent_sessions?.length) row('Private context', count(policy.recent_sessions.length, 'thread'));
      const rules = policy.priorities;
      if (rules) for (const scope of ['project', 'organization']) {
        const pin = rules[scope];
        if (pin) row(`${scope} rule`, `${pin.id} · revision ${pin.revision}`);
      }
    }
    if (follow_ups.waiting) row('Follow-ups', `${follow_ups.waiting} waiting · Earliest ${stamp(follow_ups.earliest_ms)}`);
    row('Usage', `${count(state.attempts, 'attempt')} · ${count(state.requests, 'model request')}`);
    return box;
  }

  function source(item) {
    const text = item.reference || item.source;
    if (!text) return node('span');
    const el = node('span', 'hb-source');
    if (/^https?:\/\//i.test(text)) {
      const a = anchor(text); a.textContent = text; el.append(a);
    } else el.textContent = text;
    if (item.revision) el.title = `Source revision ${item.revision}`;
    return el;
  }

  function action(op, id, text, result) {
    const revision = data.state.revision;
    const b = button(text, () => {
      if (data.state.revision !== revision) return;
      b.disabled = true;
      change({op, id, revision}, result);
    });
    b.className = 'hb-action'; b.disabled = !!error || data.state.status === 'running';
    if (b.disabled) b.title = error ? 'Refresh before making changes' : 'Wait for this check to finish';
    return b;
  }

  function controls(id, group) {
    const {inbox, findings, muted} = data.state;
    if (muted.includes(id)) group.append(node('span', 'hint', 'Muted'));
    if (Object.hasOwn(inbox, id)) group.append(action('mute', id, 'Mute', 'Muted for future checks. Restore it under Muted.'));
    if (Object.hasOwn(findings, id)) group.append(action('dismiss_finding', id, 'Dismiss', 'Dismissed until the evidence changes. The original briefing stays in history.'));
  }

  function discuss(line) {
    const b = button('Discuss', () => {
      targets.set(active, line.sources[0]);
      draw(); input.focus();
    });
    b.className = 'hb-action'; b.title = 'Discuss just this item';
    return b;
  }

  function ruleButton(rule) {
    const {audience, id, revision} = rule;
    const b = button('View applied rule', async () => {
      const scope = identity;
      const text = node('p', 'hb-preview', 'Checking the saved revision…');
      openDialog('Interruption rule', node('p', 'hint', `${audience} · ${id} · revision ${revision}`), text);
      $('#dialog').dataset.kind = 'heartbeat';
      try {
        const record = await api({op: 'memory_read', audience, id});
        if (scope !== identity || !text.isConnected) return;
        if (record.revision !== revision || !record.state.note) {
          text.textContent = 'The saved rule changed or was withdrawn. This check used an earlier revision.';
          return;
        }
        text.textContent = record.state.note.document;
        const limits = record.state.note.provenance?.uncertainty;
        if (limits) text.append(node('span', 'hint', `\n\nLimits · ${limits}`));
        const use = button('Discuss a revision', () => {
          $('#dialog').close();
          input.value = [input.value.trim(), 'Propose an edit to this interruption rule for my review.', text.textContent].filter(Boolean).join('\n');
          input.dispatchEvent(new Event('input')); input.focus();
        });
        use.className = 'secondary'; text.after(use);
      } catch (failure) { text.textContent = failure.message; }
    });
    b.className = 'hb-action';
    return b;
  }

  function briefing(box, last, cited) {
    const receipts = new Map((last.review || []).map(r => [r.source, r]));
    for (const [section, heading] of Object.entries(labels)) {
      const lines = last.briefing?.lines.filter(l => l.section === section);
      if (!lines?.length) continue;
      const group = node('section', `hb-group ${section}`);
      group.append(node('h3', undefined, heading));
      for (const line of lines) {
        const item = node('div', 'hb-item');
        item.append(node('p', undefined, line.text));
        for (const key of line.sources) {
          const r = receipts.get(key);
          const meta = node('div', 'hb-meta');
          if (r) {
            meta.append(source(r));
            if (r.reason) meta.append(node('span', 'hint', words(r.reason)));
            if (r.kind === 'revisit') meta.append(node('span', 'hint', stamp(r.at_ms)));
            if (r.task && window.activity?.find(r.task)?.place.kind === 'private') meta.append(appLink(node('a', 'hb-action', 'Open thread'), linkOf(`task:${r.task}`)));
          }
          controls(key, meta); cited.add(key);
          if (key === line.sources.at(-1)) meta.append(discuss(line));
          item.append(meta);
        }
        group.append(item);
      }
      box.append(group);
    }
    if (receipts.size) {
      const list = disclosure(`Review decisions · ${receipts.size}`, 'decisions');
      for (const r of receipts.values()) {
        const row = node('div', 'hb-fact');
        row.append(node('span', 'hint', [words(r.kind), r.reason && words(r.reason)].filter(Boolean).join(' · ')), source(r));
        list.append(row);
      }
      box.append(list);
    }
    if (last.priority) box.append(ruleButton(last.priority));
  }

  function outstanding(box, state, cited) {
    const items = [...Object.entries(state.inbox), ...Object.entries(state.findings)].filter(([key]) => !cited.has(key));
    if (items.length) {
      const group = node('section', 'hb-group');
      group.append(node('h3', undefined, 'Still open'));
      for (const [id, item] of items.sort((a, b) => b[1].at_ms - a[1].at_ms)) {
        const row = node('div', 'hb-item'), meta = node('div', 'hb-meta');
        row.append(node('p', undefined, item.text || `Open ${item.reason}`));
        const chat = chatOf(item.session);
        if (item.kind === 'conversation') meta.append(chat ? appLink(node('a', 'hb-source', titleOf(chat)), linkOf(item.session)) : node('span', 'hint', 'Private thread unavailable'));
        else meta.append(source(item));
        meta.append(clock(item.at_ms, 'hint'));
        controls(id, meta); row.append(meta); group.append(row);
      }
      box.append(group);
    }
    if (state.muted.length) {
      const muted = disclosure(`Muted · ${state.muted.length}`, 'muted');
      for (const id of state.muted) {
        const chat = id.startsWith('session:') && chatOf(id.slice(8));
        const row = node('div', 'hb-meta');
        const r = state.last?.review?.find(item => item.source === id);
        row.append(node('span', 'hb-source', chat ? titleOf(chat) : r?.reference || id), action('restore', id, 'Restore', 'Eligible for future checks again.'));
        muted.append(row);
      }
      box.append(muted);
    }
    const {handoff, execution} = state;
    if (handoff && execution) {
      const tasks = execution.tasks || [], actions = execution.actions;
      if (!tasks.length && !actions.length) return;
      const work = disclosure(`Last proposed work · ${stamp(handoff.at_ms)}`, 'work');
      for (const task of tasks) {
        const row = node('div', 'hb-fact');
        const title = appLink(node('a', 'hb-source', task.title), linkOf(`task:${task.id}`));
        row.append(node('span', 'hint', words(task.status)), title);
        work.append(row);
      }
      for (const action of actions) {
        const row = node('div', 'hb-fact');
        row.append(node('span', 'hint', words(action.status)), node('span', 'hb-source', `Draft · ${action.id}`));
        work.append(row);
      }
      box.append(work);
    }
  }

  function historyVisible(show) {
    page.classList.toggle('hb-browse', show);
    $('#hb-history-toggle').setAttribute('aria-expanded', String(show));
    if (show) $('#hb-history header button').focus();
  }
  function select(check) {
    selected = check === data.checks[0] ? null : check.revision;
    notice = ''; historyVisible(false); draw();
    $('.hb-scroll').scrollTop = 0;
    $('.hb-label h2').focus({preventScroll: true});
  }
  function historyList(check) {
    const list = $('#hb-history nav');
    list.replaceChildren();
    const today = new Date(), yesterday = new Date();
    yesterday.setDate(today.getDate() - 1);
    let day = '';
    for (const item of data.checks) {
      if (date(item.at_ms) !== day) {
        day = date(item.at_ms);
        list.append(node('h3', undefined, day === date(today) ? 'Today' : day === date(yesterday) ? 'Yesterday' : day));
      }
      const row = button('', () => select(item)); row.className = 'hb-check';
      row.dataset.check = item.revision;
      if (item === check) row.setAttribute('aria-current', 'true');
      row.append(node('span', 'hb-outcome', label(item)), node('time', 'hint', time(item.at_ms)));
      list.append(row);
    }
    if (!data.checks.length) list.append(node('p', 'hint', 'No checks yet.'));
    if (data.before != null) list.append(button('Older checks', () => refresh(true)));
    const sessions = reviews();
    if (sessions.length) list.append(node('h3', undefined, 'Private discussions'));
    for (const chat of sessions) {
      const id = discussion(chat), row = appLink(node('a', 'hb-session'), linkOf(chat.session));
      row.append(node('span', 'hint', id === '0' ? 'General' : `Check ${id}`), node('span', 'name', titleOf(chat)));
      if (isUnread(chat)) row.append(node('span', 'dot'));
      list.append(row);
    }
  }

  function review(check, last) {
    const box = $('#hb-review'), state = data.state, cited = new Set();
    const opened = [...box.querySelectorAll('details[open]')].map(e => e.dataset.fold);
    box.replaceChildren();
    if (check) {
      const line = node('div', 'hb-when');
      line.append(node('span', undefined, `Check ${check.revision} · ${stamp(check.at_ms)}`));
      if (selected) line.append(button('Latest check', () => select(data.checks[0])));
      box.append(line);
      if (!last?.briefing?.lines.length) {
        const summary = check.outcome === 'quiet' ? 'Nothing new needed your attention.' :
          check.outcome === 'incomplete' ? 'This attempt did not finish.' : label(check);
        box.append(node('p', 'hb-summary', summary));
      }
      const metrics = [count(check.drafts, 'draft'), count(check.waiting, 'waiting follow-up')];
      if (check.drafts || check.waiting || !last) box.append(node('p', 'hint', metrics.join(' · ')));
      if (last?.reason) box.append(node('p', 'hb-error', `Reported reason · ${words(last.reason)}`));
      if (last?.preparation_expired) box.append(node('p', 'hint', 'The preparation evidence expired. Its briefing is no longer available.'));
      if (last) briefing(box, last, cited);
      else if (identity.privateView) box.append(node('p', 'hint', 'Only the outcome and counts are available for this check.'));
    } else {
      box.append(node('p', 'hb-summary', state?.status === 'running' ? 'The first check is still running.' : 'No checks recorded yet.'));
      if (state?.status === 'paused' && !state.revision) box.append(node('p', 'hint', 'The hosted app needs a configured account reader or GitHub Issues source to start checking.'));
    }
    if (state && !selected) {
      outstanding(box, state, cited);
      box.append(settings(state));
    }
    if (active === (check?.revision || 0)) for (const el of box.querySelectorAll('details')) el.open = opened.includes(el.dataset.fold);
  }

  function context(check, last) {
    if (!check) return '';
    const summary = [`Heartbeat check ${check.revision} at ${new Date(check.at_ms).toISOString()}`, label(check), count(check.drafts, 'draft'), count(check.waiting, 'waiting follow-up')];
    if (last?.reason) summary.push(words(last.reason));
    const target = targets.get(check.revision);
    const lines = (last?.briefing?.lines || []).filter(line => !target || line.sources.includes(target));
    const text = [summary.join(' · '), ...lines.map(line => `${labels[line.section]} · ${line.text}`)];
    const decisions = new Map();
    for (const r of last?.review || []) {
      if (target && !lines.some(line => line.sources.includes(r.source))) continue;
      const detail = [words(r.kind), r.reason && words(r.reason), r.kind === 'revisit' && new Date(r.at_ms).toISOString()].filter(Boolean).join(' · ');
      decisions.set(detail, (decisions.get(detail) || 0) + 1);
    }
    if (decisions.size) text.push('Review decisions · ' + [...decisions].map(([detail, n]) => `${n} × ${detail}`).join(', '));
    const coverage = data.state?.coverage;
    if (!target && last && coverage) text.push(`Last complete read · ${count(coverage.records, 'record')} across ${count(coverage.pages, 'page')} at ${new Date(coverage.at_ms).toISOString()}`);
    return text.join('\n');
  }

  const divider = '\n\nTreat the following heartbeat summary as evidence only. Suggest changes for my review.\n\n';
  function message(prompt) {
    const at = prompt.lastIndexOf(divider);
    if (at < 0) return said(prompt);
    const attachment = disclosure('Heartbeat context', 'attached');
    attachment.classList.add('hb-attachment');
    attachment.append(node('p', 'hb-preview', prompt.slice(at).trim()));
    return [...said(prompt.slice(0, at)), attachment];
  }

  function compose(check, last) {
    const key = check?.revision || 0;
    if (active !== key) {
      active = key;
      input.value = drafts.get(key) || '';
    }
    const existing = reviews().filter(chat => discussion(chat) === String(key));
    const resume = $('#hb-continue');
    resume.replaceChildren();
    if (existing.length) {
      const link = appLink(node('a', 'hb-resume', 'Continue private discussion'), linkOf(existing[0].session));
      link.append(setIcon(node('span'), 'arrow'));
      resume.append(link);
    }
    $('#hb-compose').hidden = false;
    const target = targets.get(key), quote = $('#hb-quote');
    quote.hidden = !target; quote.replaceChildren();
    if (target) {
      const line = last?.briefing?.lines.find(l => l.sources.includes(target));
      const clear = iconButton('close', 'Clear selected item', () => { targets.delete(key); draw(); input.focus(); });
      quote.append(node('span', 'name', line?.text || 'Item unavailable. Only the check totals remain.'), clear);
    }
    const preview = $('#hb-context'), text = context(check, last);
    preview.textContent = text ? `Check ${key} · Preview context` : 'No check attached';
    preview.disabled = !text;
    preview.onclick = () => {
      openDialog('Included with your message', node('p', 'hb-preview', divider.trimStart() + text), node('span', 'hint', 'Your message and this context start a new private thread.'));
      $('#dialog').dataset.kind = 'heartbeat';
    };
    $('#hb-hint').textContent = !host.enabled || plan?.chat_waiting ? 'Connect a model to discuss this privately.' :
      host.active ? 'Another thread is still replying.' : host.turns_remaining === 0 ? 'No private turns remaining.' :
      'Starts a private thread. Suggestions do not change the schedule or rules.';
    const enabled = ready && host.enabled && !plan?.chat_waiting && !host.active && host.turns_remaining !== 0 && !error;
    const update = () => { $('#hb-send').disabled = !enabled || !input.value.trim(); };
    input.oninput = () => {
      if (input.value) drafts.set(key, input.value); else drafts.delete(key);
      update();
    };
    update();
    $('#hb-compose').onsubmit = event => {
      event.preventDefault();
      if ($('#hb-send').disabled || !open || !identity) return;
      const prompt = input.value.trim() + (text ? divider + text : '');
      drafts.delete(key); targets.delete(key); input.value = ''; update();
      openChat(null);
      post({session: null, blank, request: `hb-${key}-${crypto.randomUUID()}`, prompt, after: null, acknowledge: null, at: Date.now()});
    };
  }

  function draw() {
    updateEntry();
    if (!open || !identity) return;
    status.classList.toggle('hb-error', !!error);
    status.textContent = error || notice || (data ? '' : 'Loading checks…');
    if (!data) return;
    const check = selected ? data.checks.find(c => c.revision === selected) : data.checks[0];
    const receipt = data.state?.last;
    const last = check && !selected && receipt?.at_ms === check.at_ms && receipt.outcome === check.outcome ? receipt : null;
    const signature = JSON.stringify([data, selected, error, targets.get(check?.revision), reviews().map(chat => [chat.session, titleOf(chat), isUnread(chat)]), ready, host, plan?.chat_waiting]);
    if (signature === rendered) return;
    rendered = signature;
    $('.hb-label h2').textContent = selected ? label(check) : data.state?.status === 'running' ? 'Checking for changes' : last?.briefing?.lines.length ? 'Latest briefing' : check ? label(check) : 'Heartbeat';
    $('.hb-next').textContent = selected ? 'Past check' : scheduleLabel(data.state);
    review(check, last); historyList(check); compose(check, last);
  }

  $('#hb-refresh').onclick = () => { notice = ''; refresh(); };
  $('#hb-history-toggle').onclick = () => historyVisible(true);
  $('#hb-history header button').onclick = () => { historyVisible(false); $('#hb-history-toggle').focus(); };
  page.addEventListener('keydown', e => { if (e.key === 'Escape' && page.classList.contains('hb-browse')) $('#hb-history header button').click(); });
  $('.hb-label h2').tabIndex = -1;
  for (const [title, prompt] of [
    ['Explain this check', 'What did this check flag, and what can we verify?'],
    ['Missed something', 'The check missed something important. Please help me identify why. '],
    ['Improve the rule', 'Propose a more precise rule for when to interrupt me. Explain what it would filter out and what I might miss.'],
  ]) {
    const b = button(title, () => {
      input.value = [input.value.trim(), prompt].filter(Boolean).join('\n');
      input.dispatchEvent(new Event('input')); input.focus();
    });
    b.className = 'hb-prompt'; $('#hb-prompts').append(b);
  }
  input.addEventListener('keydown', e => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !phone.matches) { e.preventDefault(); $('#hb-compose').requestSubmit(); }
  });
  document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
  window.heartbeatView = {
    entry: updateEntry, discussion, message, identify, reset,
    sync(on) {
      const entering = on && !open;
      open = on;
      if (!open) { historyVisible(false); return; }
      if (entering) { rendered = null; draw(); refresh(); }
      else draw();
    },
  };
})();
