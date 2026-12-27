'use strict';
// Threads, as in Amp: a space's overview and each task's own thread. A task runs in its own session on its own machine,
// so it reads as a thread: its transcript comes from the host's `task_conversation`, and its box sends a follow-up, or
// the answer when the task asked something. The overview lists a space's tasks by state. Both slide in over the chat
// and leave with Back, the browser's back or a swipe back. Reads activity.js's data and the chat app's `window.chatApp`.
(() => {
  const app = window.chatApp, act = window.activity;
  if (!app || !act) return;
  const $ = selector => document.querySelector(selector);
  const node = (tag, className, text) => { const e = document.createElement(tag); if (className) e.className = className; if (text !== undefined) e.textContent = text; return e; };
  const ICONS = {
    back: '<path d="M14.5 6 8.5 12l6 6"/>',
    grid: '<rect x="4.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="4.5" y="13.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="13.5" width="6" height="6" rx="1.5"/>',
    gear: '<circle cx="12" cy="12" r="2.8"/><path d="M12 3.8v2.4M12 17.8v2.4M3.8 12h2.4M17.8 12h2.4M6.2 6.2l1.7 1.7M16.1 16.1l1.7 1.7M6.2 17.8l1.7-1.7M16.1 7.9l1.7-1.7"/>',
    more: '<circle cx="6" cy="12" r="1.2" fill="currentColor"/><circle cx="12" cy="12" r="1.2" fill="currentColor"/><circle cx="18" cy="12" r="1.2" fill="currentColor"/>',
    up: '<path d="M12 19V5M6 11l6-6 6 6"/>',
    chev: '<path d="m9.5 6.5 5.5 5.5-5.5 5.5"/>',
    panel: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M9.5 4.5v15"/>',
  };
  const icon = name => { const e = node('span', 'tv-icon'); e.insertAdjacentHTML('afterbegin', `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`); return e; };
  const button = (className, label, action, ...children) => {
    const b = node('button', className); b.type = 'button'; b.append(...children); b.addEventListener('click', action);
    if (label) { b.title = label; b.setAttribute('aria-label', label); }
    return b;
  };
  const stored = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch (_) { return fallback; } };
  const store = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch (_) { /* display state only */ } };

  // Amp's groups: Running, Idle, Scheduled, then Archived, which starts closed.
  const GROUPS = ['Running', 'Idle', 'Scheduled', 'Archived'];
  const groupOf = task => task.archived ? 'Archived' : task.state.status === 'waiting_for_followup' ? 'Scheduled' : act.statusOf(task)[0] === 'run' ? 'Running' : 'Idle';
  const toneOf = task => task.archived ? 'off' : act.failed(task) ? 'failed' : act.statusOf(task)[0];
  const ring = task => { const r = node('span', `ring ${toneOf(task)}`); r.setAttribute('aria-hidden', 'true'); return r; };
  const lineOf = task => {
    const s = task.state;
    if (act.failed(task)) return 'Run failed';
    return (s.question || s.summary || s.instruction || s.reason || (s.cause?.kind === 'user_followup' ? s.cause.message : '') || act.statusOf(task)[1]).split('\n')[0];
  };
  const needsYou = task => !task.archived && ['needs', 'review'].includes(act.statusOf(task)[0]);
  const placeOf = space => act.data()?.places.find(p => (space ? p.space === space : p.kind === 'private'));
  // As the desk: contributors of an open space and the owner of a private task act on it; viewers only read.
  const canAct = place => act.canArchive(place);
  // A follow-up steers a task that has started and not been cancelled; a task that asked takes the answer instead.
  const FOLLOWS = ['running', 'reviewable', 'completed', 'waiting_for_action', 'waiting_for_input'];

  let page = null;                    // {kind: 'overview', space} or {kind: 'task', id}
  let turns = null, turnsOf = null, problem = null, fetchedAt = 0, fetching = false, error = '';
  let closed = stored('overview-closed', ['Archived']);

  const overview = node('main', 'activity pane overview'); overview.id = 'overview'; overview.hidden = true; overview.setAttribute('aria-label', 'Space overview');
  const view = node('main', 'activity pane task-view'); view.id = 'task-view'; view.hidden = true; view.setAttribute('aria-label', 'Thread');
  $('main.chat').after(overview, view);

  // The thread's parts: the header and transcript redraw on each poll; the box stays, so typing and focus survive.
  const head = node('header', 'chat-head tv-head'), scroll = node('div', 'scroll'), thread = node('div', 'tv-thread');
  scroll.append(thread); scroll.setAttribute('role', 'log'); scroll.setAttribute('aria-label', 'Messages');
  const foot = node('div', 'tv-foot'), actions = node('div', 'tv-actions'), card = node('form', 'tv-card'), box = node('textarea'), send = node('button', 'tv-send'), note = node('div', 'status error tv-error');
  box.rows = 1; send.type = 'submit'; send.setAttribute('aria-label', 'Send'); send.append(icon('up'));
  note.setAttribute('role', 'alert'); card.append(box, send); foot.append(note, actions, card);
  const sheet = node('div', 'sheet'); sheet.id = 'task-sheet'; sheet.setAttribute('role', 'menu'); sheet.setAttribute('aria-label', 'Thread actions'); sheet.hidden = true;
  view.append(head, scroll, foot, sheet);

  // Opening pushes a history entry on the same address, so Back, the browser's back and Safari's back swipe all close it.
  function go(next) { history.pushState({...(history.state || {}), threads: next}, '', location.href); show(next); }
  function back() { if (history.state?.threads) history.back(); else show(null); }
  function show(next) {
    const before = page; page = next;
    if (next && document.body.dataset.page) $('#view-all').click(); // leave Workflows or Memories first
    if (next) act.hide();
    const chat = $('main.chat'), to = !next ? chat : next.kind === 'task' ? view : overview;
    settle();
    const from = [view, overview, chat].find(pane => !pane.hidden);
    for (const pane of [overview, view, chat]) if (pane !== to && pane !== from) pane.hidden = true;
    if (from && from !== to) move(from, to); else to.hidden = false;
    showSheet(false);
    if (next?.kind === 'task' && turnsOf !== next.id) { turns = null; turnsOf = next.id; problem = null; error = ''; box.value = ''; fetchTurns(); }
    render(); act.sync(); app.renderSidebar();
    if (next?.kind === 'task' && before?.id !== next.id) requestAnimationFrame(() => { scroll.scrollTop = scroll.scrollHeight; });
  }
  // The chat sits under the overview, and the overview under a thread. Going deeper, the new page slides in over the last;
  // going back, the page being left slides off the one it uncovers. The moving page floats over the other until it settles.
  const depth = pane => pane === view ? 2 : pane === overview ? 1 : 0;
  let moving = null;
  function move(from, to) {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) { from.hidden = true; to.hidden = false; return; }
    const deeper = depth(to) > depth(from), top = deeper ? to : from, r = from.getBoundingClientRect();
    Object.assign(top.style, {position: 'fixed', left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px`, margin: '0', zIndex: '9'});
    to.hidden = false;
    top.classList.add(deeper ? 'entering' : 'floating');
    requestAnimationFrame(() => requestAnimationFrame(() => { top.classList.remove('entering'); if (!deeper) top.classList.add('gone'); }));
    moving = {from, top, timer: setTimeout(settle, 300)};
  }
  function settle() {
    if (!moving) return;
    const {from, top, timer} = moving; moving = null; clearTimeout(timer);
    from.hidden = true; top.removeAttribute('style'); top.classList.remove('entering', 'floating', 'gone');
  }
  addEventListener('popstate', () => show(history.state?.threads || null));
  // Choosing a chat, a new chat or another page leaves the thread; those pages show themselves.
  $('#chats').addEventListener('click', e => { if (page && e.target.closest('.row-link:not(.task-link), #new-chat') ) close(); }, true);
  $('#new-chat').addEventListener('click', () => { if (page) close(); }, true);
  for (const id of ['#view-workflows', '#view-memories', '#view-activity']) $(id)?.addEventListener('click', () => { if (page) { settle(); page = null; overview.hidden = view.hidden = true; } }, true);
  function close() { settle(); page = null; overview.hidden = view.hidden = true; $('main.chat').hidden = false; showSheet(false); }

  async function fetchTurns() {
    const found = page?.kind === 'task' && act.find(page.id);
    if (!found || fetching) return;
    fetching = true; const id = page.id;
    try { const result = await app.api({op: 'task_conversation', session: found.task.session}); if (turnsOf === id) { turns = result.turns; problem = null; } }
    catch (failure) { if (turnsOf === id) problem = failure.message; }
    fetching = false; fetchedAt = Date.now();
    if (page?.kind === 'task' && page.id === id) render();
  }
  async function change(place, task, next) {
    const body = {id: task.id, revision: task.revision, change: next};
    await app.api(place.kind === 'space' ? {op: 'space_task_change', space: place.space, ...body} : {op: 'tasks', command: {command: 'change', ...body}});
    await act.load(true); fetchTurns();
  }
  async function run(place, task, next, done) {
    error = ''; render();
    try { await change(place, task, next); done?.(); } catch (failure) { error = failure.message; }
    render();
  }

  function render() {
    if (page?.kind === 'overview') renderOverview();
    if (page?.kind === 'task') renderTask();
  }
  const sideButton = () => { const b = button('icon tv-side', 'Show sidebar', () => { $('#show-side').click(); render(); }, icon('panel')); return b; };

  // A space's overview: its name and goal, the last 14 days, and its threads by state.
  function renderOverview() {
    const place = placeOf(page.space), space = app.spaces().find(s => s.id === page.space);
    const top = node('header', 'chat-head tv-head ov-head');
    if ($('#sidebar').hidden) top.append(sideButton());
    top.append(button('icon tv-back', 'Back to chat', back, icon('back')), node('span', 'grow'));
    const body = node('div', 'scroll ov-scroll'), inner = node('div', 'ov-inner'), title = node('div', 'ov-title');
    title.append(node('h1', undefined, space?.name || place?.name || 'Space'));
    if (space) title.append(button('icon ov-gear', 'Space settings', () => app.showSpace(space), icon('gear')));
    inner.append(title);
    if (space?.goal) inner.append(node('p', 'ov-goal', space.goal));
    const tasks = place?.tasks || [];
    inner.append(chart(tasks));
    if (!act.data()) inner.append(node('div', 'none', 'Loading…'));
    else if (!tasks.length) inner.append(node('div', 'none', 'No threads yet'));
    for (const group of GROUPS) {
      const items = tasks.filter(t => groupOf(t) === group).sort((a, b) => act.rank(a) - act.rank(b));
      if (!items.length) continue;
      const opened = !closed.includes(group), section = node('section', 'ov-group');
      const toggle = button(`ov-group-head${opened ? '' : ' closed'}`, '', () => { closed = opened ? [...closed, group] : closed.filter(g => g !== group); store('overview-closed', closed); render(); });
      toggle.setAttribute('aria-expanded', String(opened));
      toggle.append(node('span', undefined, group), icon('chev'), node('span', 'line'), node('span', 'count', String(items.length)));
      section.append(toggle);
      if (opened) for (const task of items) section.append(taskRow(task, 'ov-row'));
      inner.append(section);
    }
    body.append(inner);
    const kept = overview.querySelector('.ov-scroll')?.scrollTop || 0;
    overview.replaceChildren(top, body); body.scrollTop = kept;
  }
  // Messages per day in the space's chat, as Amp's small chart, with what its threads shipped, archived and left open.
  function chart(tasks) {
    const DAY = 86400000, start = new Date(); start.setHours(0, 0, 0, 0);
    const days = Array.from({length: 14}, (_, i) => start.getTime() - (13 - i) * DAY), per = days.map(() => 0);
    for (const turn of app.chats().find(c => c.session === `space:${page.space}`)?.turns || []) {
      const i = Math.floor((turn.at_ms - days[0]) / DAY); if (i >= 0 && i < 14) per[i]++;
    }
    const top = Math.max(1, ...per), wrap = node('div', 'ov-chart'), bars = node('div', 'ov-bars');
    for (const [i, n] of per.entries()) {
      const bar = node('span'); bar.style.height = `${n ? Math.max(10, Math.round(n / top * 100)) : 4}%`;
      bar.title = `${new Date(days[i]).toLocaleDateString([], {month: 'short', day: 'numeric'})}: ${n}`; bars.append(bar);
    }
    const legend = node('ul', 'ov-legend'), count = (n, label, tone) => { const li = node('li', tone); li.append(node('span', 'n', String(n)), document.createTextNode(` ${label}`)); legend.append(li); };
    count(tasks.filter(t => !t.archived && t.state.status === 'completed').length, 'shipped', 'done');
    count(tasks.filter(t => t.archived).length, 'archived', 'off');
    count(tasks.filter(t => !t.archived && !['completed', 'cancelled'].includes(t.state.status)).length, 'open', 'open');
    wrap.append(bars, legend);
    return wrap;
  }
  function taskRow(task, className) {
    const row = button(`${className} task-link${page?.kind === 'task' && page.id === task.id ? ' on' : ''}`, '', () => go({kind: 'task', id: task.id}));
    const text = node('span', 'row-text'); text.append(node('span', 'name', task.details.title), node('span', 'detail', lineOf(task)));
    row.append(ring(task), text);
    return row;
  }

  // One task as a thread: Amp's centred header, the transcript with tool work folded, and the box.
  function renderTask() {
    const found = act.find(page.id);
    head.replaceChildren();
    if ($('#sidebar').hidden) head.append(sideButton());
    head.append(button('icon tv-back', 'Back', back, icon('back')));
    if (!found) {
      head.append(node('span', 'grow'));
      thread.replaceChildren(node('div', 'none', act.data() ? 'This thread is not available.' : 'Loading…'));
      foot.hidden = true; return;
    }
    const {place, task} = found, status = task.state.status, label = act.statusOf(task)[1];
    const pill = node('div', 'tv-pill'), sub = node('span', 'tv-sub');
    sub.append(ring(task), document.createTextNode(`${place.kind === 'space' ? place.name : 'Private'} · ${task.archived ? 'Archived' : act.failed(task) ? 'Run failed' : label}`));
    pill.append(node('span', 'tv-title', task.details.title), sub);
    head.append(pill);
    const home = place.kind === 'space' ? () => go({kind: 'overview', space: place.space}) : task.origin && app.chats().some(c => c.session === task.origin) ? () => { close(); app.open(task.origin); } : null;
    if (home) head.append(button('icon tv-home', place.kind === 'space' ? `${place.name} overview` : 'Open the chat', home, icon('grid')));
    const more = button('icon tv-more', 'More', () => showSheet(sheet.hidden), icon('more'));
    more.id = 'task-more'; more.setAttribute('aria-haspopup', 'menu'); more.setAttribute('aria-expanded', String(!sheet.hidden));
    head.append(more);

    const pinned = scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 40;
    thread.replaceChildren(...transcript(task));
    if (pinned) scroll.scrollTop = scroll.scrollHeight;

    const acts = canAct(place) && !task.archived;
    foot.hidden = !acts; note.textContent = error; actions.replaceChildren();
    if (status === 'recorded') actions.append(button('primary tv-start', '', () => run(place, task, {command: 'start'}), document.createTextNode('Start')));
    if (status === 'reviewable') actions.append(button('secondary tv-accept', '', () => run(place, task, {command: 'accept'}), document.createTextNode('Accept')));
    card.hidden = !FOLLOWS.includes(status);
    box.placeholder = status === 'waiting_for_input' ? 'Answer' : 'Message'; box.setAttribute('aria-label', status === 'waiting_for_input' ? 'Answer the thread' : 'Follow up in the thread');
    send.disabled = !box.value.trim();
  }
  function transcript(task) {
    const out = [], {state} = task;
    if (problem) out.push(node('div', 'status error', problem));
    else if (!turns) out.push(node('div', 'none', 'Loading…'));
    else if (!turns.length) out.push(node('div', 'none', state.status === 'recorded' ? 'Not started' : 'No messages yet'));
    for (const turn of turns || []) {
      out.push(prompt(turn.prompt));
      const s = turn.state, reply = node('div', 'tv-reply'), steps = turn.steps || s.steps || [];
      if (steps.length) reply.append(fold(steps, s.status === 'running'));
      if (s.status === 'completed' && s.answer) reply.append(app.markdown(s.answer));
      if (s.status === 'waiting') reply.append(app.markdown(s.question));
      if (s.status === 'running') {
        if (s.partial?.trim()) reply.append(app.markdown(s.partial));
        if (!steps.length) { const w = node('div', 'status'); w.append(node('span', 'spin'), node('span', undefined, 'Working…')); reply.append(w); }
      }
      if (s.status === 'interrupted') {
        if (s.partial?.trim()) reply.append(app.markdown(s.partial));
        reply.append(node('div', 'status error', 'Stopped'));
      }
      if (reply.childElementCount) out.push(reply);
    }
    // What the task waits on now: its question, or its result for review.
    if (!task.archived && state.status === 'waiting_for_input' && !turns?.some(t => t.state.question === state.question)) { const b = node('div', 'tv-state needs'); b.append(app.markdown(state.question)); out.push(b); }
    if (state.status === 'reviewable' || state.status === 'completed') { const b = node('div', 'tv-state done'); b.append(app.markdown(state.summary)); out.push(b); }
    if (act.failed(task)) out.push(node('div', 'status error', task.attempt.state.reason || 'Run failed'));
    return out;
  }
  // A long instruction shows its first lines; a tap shows the rest.
  function prompt(text) {
    const line = node('div', 'tv-prompt'), bubble = node('div', 'tv-bubble', text);
    line.append(bubble);
    if (text.split('\n').length > 6 || text.length > 480) {
      bubble.classList.add('clamped');
      const more = button('plain tv-show', '', () => { bubble.classList.toggle('clamped'); more.textContent = bubble.classList.contains('clamped') ? 'Show more' : 'Show less'; }, document.createTextNode('Show more'));
      line.append(more);
    }
    return line;
  }
  // Amp's folded tool line: "Ran 5 tools" closed, or "Running 2 tools" while the turn works. Open, it lists them in order.
  function fold(steps, live) {
    const details = node('details', `tv-steps${live ? ' live' : ''}`), summary = node('summary');
    const n = steps.length, noun = n === 1 ? 'tool' : 'tools';
    if (live) summary.append(node('span', 'spin'));
    summary.append(document.createTextNode(`${live ? 'Running' : 'Ran'} ${n} ${noun}`), icon('chev'));
    const runs = steps.reduce((all, name) => { const last = all.at(-1); if (last?.name === name) last.n++; else all.push({name, n: 1}); return all; }, []);
    const list = node('ol'); list.append(...runs.map(({name, n}) => node('li', undefined, n > 1 ? `${name} ×${n}` : name)));
    details.append(summary, list);
    details.open = openSteps.has(steps.join('\0'));
    details.addEventListener('toggle', () => { const key = steps.join('\0'); if (details.open) openSteps.add(key); else openSteps.delete(key); });
    return details;
  }
  const openSteps = new Set();

  card.addEventListener('submit', async e => {
    e.preventDefault();
    const found = act.find(page?.id), text = box.value.trim();
    if (!found || !text) return;
    const {place, task} = found, asked = task.state.status === 'waiting_for_input';
    send.disabled = true;
    await run(place, task, asked ? {command: 'answer', request: task.state.request, answer: text} : {command: 'followup', message: text}, () => { box.value = ''; resize(); });
  });
  const resize = () => { box.style.height = 'auto'; box.style.height = `${Math.min(box.scrollHeight, 200)}px`; send.disabled = !box.value.trim(); };
  box.addEventListener('input', resize);
  box.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !matchMedia('(pointer: coarse)').matches) { e.preventDefault(); card.requestSubmit(); } });

  // The thread's actions: a menu under the header on wider screens and a sheet from the bottom on a phone.
  function showSheet(open) {
    const more = $('#task-more');
    if (sheet.hidden === !open) return;
    sheet.hidden = !open; more?.setAttribute('aria-expanded', String(open));
    if (!open) { sheet.replaceChildren(); return; }
    const {place, task} = act.find(page.id), status = task.state.status, acts = canAct(place);
    const item = (label, action, className) => { const b = button(className || '', '', () => { showSheet(false); more?.focus(); action(); }, document.createTextNode(label)); b.setAttribute('role', 'menuitem'); sheet.append(b); };
    if (acts && status === 'recorded' && !task.archived) item('Start', () => run(place, task, {command: 'start'}));
    if (acts && status === 'reviewable' && !task.archived) item('Accept', () => run(place, task, {command: 'accept'}));
    if (acts) item(task.archived ? 'Unarchive' : 'Archive', async () => {
      error = '';
      try { await app.api({op: 'archive_task', ...(place.kind === 'space' ? {space: place.space} : {}), id: task.id, archived: !task.archived}); await act.load(true); }
      catch (failure) { error = failure.message; }
      render();
    });
    if (acts && !task.archived && !['completed', 'cancelled'].includes(status)) item('Cancel thread', () => { if (confirm(`Cancel “${task.details.title}”?`)) run(place, task, {command: 'cancel', reason: 'Cancelled from its thread'}); }, 'danger-text');
    if (!sheet.childElementCount) { sheet.hidden = true; more?.setAttribute('aria-expanded', 'false'); return; }
    sheet.firstChild.focus();
  }
  addEventListener('keydown', e => { if (e.key === 'Escape' && !sheet.hidden) { showSheet(false); $('#task-more')?.focus(); } });
  addEventListener('pointerdown', e => { if (!sheet.hidden && !sheet.contains(e.target) && !e.target.closest('#task-more')) showSheet(false); }, true);

  // A space's title opens its overview.
  $('#title').addEventListener('click', () => { const {space} = app.where(); if (space) go({kind: 'overview', space}); });

  // The sidebar nests each chat's open threads under it, and "Need you" lists the threads waiting on the reader.
  function tasksOf(chat) {
    const place = chat.space && !chat.parent ? placeOf(chat.space) : !chat.space ? placeOf(null) : null;
    if (!place) return [];
    return place.tasks.filter(t => !t.archived && (place.kind === 'space' || t.origin === chat.session)).sort((a, b) => act.rank(a) - act.rank(b));
  }
  window.threads = {
    open: id => go({kind: 'task', id}),
    overview: space => go({kind: 'overview', space}),
    // Rows for the tasks under a sidebar chat, and whether any runs.
    rowsFor: chat => { const tasks = tasksOf(chat); return {rows: tasks.map(t => sideRow(t)), live: tasks.some(t => act.statusOf(t)[0] === 'run')}; },
    needing: () => (act.data()?.places || []).flatMap(p => p.tasks.filter(needsYou).sort((a, b) => act.rank(a) - act.rank(b)).map(t => sideRow(t, p))),
    sync: () => { if (page) { if (page.kind === 'task' && turns && Date.now() - fetchedAt > 2000) fetchTurns(); render(); } $('#title').classList.toggle('linkish', !!app.where().space && !page); },
  };
  function sideRow(task, place) {
    const wrap = node('div', `row task-row${page?.kind === 'task' && page.id === task.id ? ' on' : ''}`);
    const link = button('row-link task-link', '', () => { go({kind: 'task', id: task.id}); if (matchMedia('(max-width: 640px)').matches) app.showSidebar(false); });
    const text = node('span', 'row-text'); text.append(node('span', 'name', task.details.title), node('span', 'detail', place ? `${place.kind === 'space' ? place.name : 'Private'} · ${lineOf(task)}` : lineOf(task)));
    link.append(ring(task), text); wrap.append(link);
    return wrap;
  }

  // Follow a running thread closely; otherwise refresh now and then.
  setInterval(() => {
    if (document.hidden || page?.kind !== 'task') return;
    const found = act.find(page.id), live = found && act.statusOf(found.task)[0] === 'run';
    if (Date.now() - fetchedAt > (live ? 3000 : 15000)) { fetchTurns(); act.load(); }
  }, 1000);
})();
