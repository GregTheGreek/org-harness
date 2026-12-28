'use strict';
// Threads, as in Amp: a space's overview and each task's own thread. A task runs in its own session on its own machine,
// and opens as a chat in the chat app, so it reads, answers and opens and closes exactly as a space's chat does; only its
// tool work folds into one line per turn. The overview lists a space's tasks by state and slides over the chat.
// Reads activity.js's data and the chat app's `window.chatApp`.
(() => {
  const app = window.chatApp, act = window.activity;
  if (!app || !act) return;
  const $ = selector => document.querySelector(selector);
  const node = (tag, className, text) => { const e = document.createElement(tag); if (className) e.className = className; if (text !== undefined) e.textContent = text; return e; };
  const ICONS = {
    back: '<path d="M14.5 6 8.5 12l6 6"/>',
    grid: '<rect x="4.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="4.5" width="6" height="6" rx="1.5"/><rect x="4.5" y="13.5" width="6" height="6" rx="1.5"/><rect x="13.5" y="13.5" width="6" height="6" rx="1.5"/>',
    gear: '<circle cx="12" cy="12" r="2.8"/><path d="M12 3.8v2.4M12 17.8v2.4M3.8 12h2.4M17.8 12h2.4M6.2 6.2l1.7 1.7M16.1 16.1l1.7 1.7M6.2 17.8l1.7-1.7M16.1 7.9l1.7-1.7"/>',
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
    if (s.status === 'running') return act.statusOf(task)[1];
    return (s.question || s.summary || s.instruction || s.reason || act.statusOf(task)[1]).split('\n')[0];
  };
  const placeOf = space => act.data()?.places.find(p => (space ? p.space === space : p.kind === 'private'));
  // As the server: contributors of an open space and the owner of a private task act on it; viewers only read.
  const canAct = place => act.canArchive(place);
  // A follow-up steers a task that has started and not been cancelled; a task that asked takes the answer instead.
  const FOLLOWS = ['running', 'reviewable', 'completed', 'waiting_for_action', 'waiting_for_input'];

  let page = null;                    // {kind: 'overview', space}, over the chat
  let closed = stored('overview-closed', ['Archived']);
  const fetchedAt = {};

  const overview = node('main', 'activity pane overview'); overview.id = 'overview'; overview.hidden = true; overview.setAttribute('aria-label', 'Space overview');
  const chatPane = $('main.chat');
  chatPane.after(overview);

  // Opening pushes a history entry on the same address, so Back, the browser's back and Safari's back swipe all close it.
  function go(next) { history.pushState({...(history.state || {}), threads: next}, '', location.href); show(next); }
  function back() { if (history.state?.threads) history.back(); else show(null); }
  function show(next) {
    if (next && !app.signedIn()) return;
    page = next;
    if (next && document.body.dataset.page) $('#view-all').click(); // leave Workflows or Memories first
    if (next) act.hide();
    settle();
    const to = next ? overview : chatPane, from = [overview, chatPane].find(pane => !pane.hidden);
    if (from && from !== to) move(from, to); else { (to === overview ? chatPane : overview).hidden = true; to.hidden = false; }
    render(); act.sync(); app.renderSidebar();
  }
  // The overview slides down over the chat and back up off it. The moving page floats over the other until it settles.
  let moving = null;
  function move(from, to) {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) { from.hidden = true; to.hidden = false; return; }
    const deeper = to === overview, top = deeper ? to : from, r = from.getBoundingClientRect();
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
  function slideIn() {
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    chatPane.classList.remove('sliding'); chatPane.classList.add('entering'); void chatPane.offsetWidth;
    chatPane.classList.add('sliding'); chatPane.classList.remove('entering');
    setTimeout(() => chatPane.classList.remove('sliding'), 300);
  }
  addEventListener('popstate', () => show(history.state?.threads || null));
  // Choosing a chat, a new thread or another page leaves the overview; those pages show themselves.
  $('#chats').addEventListener('click', e => { if (page && e.target.closest('.row-link, #new-chat')) close(); }, true);
  for (const id of ['#view-workflows', '#view-memories', '#view-activity']) $(id)?.addEventListener('click', () => { if (page) close(); }, true);
  function close() { settle(); page = null; overview.hidden = true; chatPane.hidden = false; }

  const found = chat => act.find(chat.session);
  function introduction(chat) {
    const task = found(chat)?.task;
    if (!task) return node('div', 'welcome', 'This Thread is unavailable.');
    const {title, rationale, description} = task.details;
    const panel = node('section', 'task-intro');
    panel.append(node('div', 'hint', 'Task · Revision ' + task.revision), node('h2', '', title));
    if (rationale) panel.append(node('h3', '', 'Why this matters'), node('p', '', rationale));
    if (description) panel.append(node('h3', '', 'Instructions'), node('p', '', description));
    return panel;
  }
  function ensure(session) {
    const hit = act.find(session);
    if (!hit) return null;
    const {place, task} = hit, origin = place.kind === 'space' ? `space:${place.space}` : task.origin;
    const chat = app.addChat({session, kind: 'task', task: task.id, space: place.space, turns: []});
    chat.title = task.details.title; chat.archived = task.archived;
    chat.parent = app.chats().some(c => c.session === origin) ? origin : undefined;
    // Activity can settle before the next transcript arrives. Stop both spinners, but never end a newer rerun.
    const live = chat.turns.find(turn => turn.state.status === 'running'), attempt = task.attempt;
    if (live && attempt && attempt.revision >= chat.turnRevision &&
        (attempt.revision > chat.turnRevision || attempt.state.status !== 'reserved')) {
      live.state = {...live.state, status: 'ended'};
      delete fetchedAt[chat.session];
    }
    // Setup can fail before a turn starts; the host can also lose confirmation after saving an answer.
    chat.runNotice = null;
    if (task.state.status === 'waiting_for_event') chat.runNotice = `Waiting for ${task.state.event} from ${task.state.source}.`;
    if (['waiting_for_reply', 'waiting_for_action'].includes(task.state.status)) chat.runNotice = act.statusOf(task)[1];
    if (task.state.status === 'running' && chat.turnRevision <= task.revision) {
      const status = chat.turnRevision === task.revision && chat.turns.at(-1)?.state.status;
      if (act.failed(task) && status !== 'interrupted') chat.runNotice = 'Run failed. Check what ran before trying again.';
      else if (!status || status === 'ended') chat.runNotice = act.statusOf(task)[1];
    }
    return chat;
  }
  function open(session) {
    const chat = ensure(session);
    if (!chat) return;
    if (page) close();
    act.hide();
    if (app.current() !== chat.session) slideIn();
    app.navigate(app.linkOf(chat.session));
  }
  async function change(place, task, next, images = {}) {
    const body = {id: task.id, revision: task.revision, change: next};
    await app.api(place.kind === 'space' ? {op: 'space_task_change', space: place.space, ...body, ...images} : {op: 'tasks', command: {command: 'change', ...body}, ...images});
    await act.load(true);
  }
  async function run(place, task, next) {
    try { await change(place, task, next); await load(ensure(task.session)); } catch (failure) { alert(failure.message); }
    app.render();
  }
  // The host stores what a person typed; an older host may still hand back its wrapper, which no one wrote.
  const said = prompt => /<resolved_events>/.test(prompt || '') ? '' : prompt || '';
  async function load(chat) {
    const hit = chat && found(chat);
    if (!hit) return;
    const result = await app.api({op: 'task_conversation', session: hit.task.session});
    if (result.revision > hit.task.revision) await act.load(true);
    const task = found(chat)?.task;
    if (!task || task.session !== hit.task.session) return;
    const revision = result.revision ?? (result.turns.length ? hit.task.revision : 0);
    if (revision < chat.turnRevision || (revision === chat.turnRevision && result.turns.at(-1)?.state.status === 'running' &&
        chat.turns.at(-1)?.state.status !== 'running')) return;
    chat.turnRevision = revision;
    fetchedAt[chat.session] = Date.now();
    // An image-only message is stored with the host's stand-in text, which no one typed; it shows as just its images.
    const turns = result.turns.map(turn => ({...turn, prompt: turn.images?.length && /^Sent (an image|\d+ images)\.$/.test(turn.prompt) ? '' : said(turn.prompt)}));
    // A start carries no words; the thread opens with what the task was asked to do, as a chat opens with its first message.
    if (turns[0] && !turns[0].prompt) {
      turns[0].prompt = task.details.description || task.details.title;
      turns[0].sender = 'Thread';
    }
    // A question the task asked outside a turn reads as its latest message, so its choices show as buttons.
    const {state} = task;
    if (!task.archived && state.status === 'waiting_for_input' && state.question && !turns.some(t => [t.state.answer, t.state.question].includes(state.question)))
      turns.push({request: state.request, prompt: '', at_ms: task.updated_ms || Date.now(), state: {status: 'completed', answer: state.question}});
    chat.turns = turns; ensure(task.session);
  }
  function render() { if (page) renderOverview(); }
  const sideButton = () => button('icon tv-side', 'Show sidebar', () => { $('#show-side').click(); render(); }, icon('panel'));
  const isOn = task => app.current() === task.session;

  // A space's overview: its name and goal, the last 14 days, and its threads by state.
  function renderOverview() {
    const place = placeOf(page.space), space = app.spaces().find(s => s.id === page.space);
    const top = node('header', 'chat-head tv-head ov-head');
    if ($('#sidebar').hidden) top.append(sideButton());
    top.append(button('icon tv-back', 'Back to conversation', back, icon('back')), node('span', 'grow'));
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
    const row = button(`${className} task-link${isOn(task) ? ' on' : ''}`, '', () => open(task.session));
    const text = node('span', 'row-text'); text.append(node('span', 'name', task.details.title), node('span', 'detail', lineOf(task)));
    row.append(ring(task), text);
    return row;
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

  // A space's title opens its overview.
  $('#title').addEventListener('click', () => { const {space} = app.where(); if (space) go({kind: 'overview', space}); });

  // The sidebar nests each chat's open threads under it, and "Need you" lists the threads waiting on the reader.
  function tasksOf(chat) {
    const place = placeOf(chat.space || null);
    if (!place) return [];
    return place.tasks.filter(t => !t.archived && (chat.kind === 'space' || t.origin === chat.session)).sort((a, b) => act.rank(a) - act.rank(b));
  }
  // What a thread's menu offers: [label, action, class] for the chat app's menu.
  function actions(chat) {
    const hit = found(chat);
    if (!hit || !canAct(hit.place)) return [];
    const {place, task} = hit, status = task.state.status, out = [];
    if (place.kind === 'space') out.push(['Overview', () => go({kind: 'overview', space: place.space})]);
    if (status === 'recorded' && !task.archived) out.push(['Start', () => run(place, task, {command: 'start'})]);
    if (status === 'reviewable' && !task.archived) out.push(['Accept', () => run(place, task, {command: 'accept'})]);
    out.push([task.archived ? 'Unarchive' : 'Archive', () => archive(chat, !task.archived)]);
    if (!task.archived && !['completed', 'cancelled'].includes(status)) out.push(['Cancel thread', () => { if (confirm(`Cancel “${task.details.title}”?`)) run(place, task, {command: 'cancel', reason: 'Cancelled from its thread'}); }, 'danger-text']);
    return out;
  }
  async function archive(chat, archived) {
    const hit = found(chat);
    if (!hit) return;
    const {place, task} = hit;
    try { await app.api({op: 'archive_task', ...(place.kind === 'space' ? {space: place.space} : {}), id: task.id, archived}); await act.load(true); ensure(task.session); }
    catch (failure) { alert(failure.message); }
    app.render();
  }
  // Why the box takes nothing now, as the chat app's notice above it, or null when it takes a message.
  function blocker(chat) {
    const hit = found(chat);
    if (!hit) return [act.data() ? 'This thread is not available.' : 'Opening…'];
    const {place, task} = hit, status = task.state.status;
    if (!canAct(place)) return ['You can read this thread, but not write in it.'];
    if (task.archived) return ['This thread is archived.', ['Unarchive', () => archive(chat, false)]];
    if (status === 'recorded') return ['Not started.', ['Start', () => run(place, task, {command: 'start'})]];
    if (!FOLLOWS.includes(status)) return [`${act.statusOf(task)[1]}.`];
    return null;
  }
  function target(chat) {
    const hit = chat && found(chat);
    if (!hit) return null;
    return {session: hit.task.session, revision: hit.task.revision, space: hit.place.space};
  }
  async function send(chat, job) {
    const hit = chat && found(chat);
    if (!hit || !job.task || hit.task.session !== job.task.session || hit.place.space !== job.task.space)
      throw new Error('This thread is not available.');
    const {place, task} = hit;
    if (job.answerTo && (task.state.status !== 'waiting_for_input' || task.state.request !== job.answerTo.request || task.revision !== job.answerTo.revision))
      throw new Error('The question changed. Check it before answering.');
    if (task.revision !== job.task.revision) throw new Error('The Thread changed. Check its latest messages before sending again.');
    // With images and no words, the host writes "Sent an image." as the person's text.
    await change(place, task, job.answerTo ? {command: 'answer', request: job.answerTo.request, answer: job.prompt} : {command: 'followup', message: job.prompt}, app.sentImages(job));
  }
  // Threads a chat started that its reply names by title, as cards that open each thread. Only the tasks this reader lists for the chat count.
  const plainTitle = text => String(text || '').toLowerCase().replace(/[*_"'\u201c\u201d]/g, '').replace(/\s+/g, ' ').trim();
  function namedIn(chat, answer) {
    const said = plainTitle(answer);
    return tasksOf(chat).filter(task => plainTitle(task.details.title) && said.includes(plainTitle(task.details.title))).map(task => {
      const card = node('button', 'thread-card'); card.type = 'button';
      const text = node('span', 'row-text');
      text.append(node('span', 'name', task.details.title), node('span', 'detail', act.statusOf(task)[1]));
      card.append(text, node('span', 'state', 'Open'));
      card.addEventListener('click', () => open(task.session));
      return card;
    });
  }
  window.threads = {
    reset() { if (page || moving) close(); overview.replaceChildren(); },
    named: (chat, answer) => namedIn(chat, answer),
    open, ensure, load, send, target, fold, actions, archive, blocker, introduction,
    pending(chat) {
      const hit = chat?.kind === 'task' && found(chat);
      return hit && act.needsYou(hit.place, hit.task) ? {request: hit.task.state.request, revision: hit.task.revision} : null;
    },
    asks: chat => found(chat)?.task.state.status === 'waiting_for_input',
    overview: space => go({kind: 'overview', space}),
    // Rows for the tasks under a sidebar chat, and whether any runs.
    live: chat => tasksOf(chat).some(t => act.statusOf(t)[0] === 'run'),
    rowsFor: chat => { const tasks = tasksOf(chat); return {rows: tasks.map(t => sideRow(t)), live: tasks.some(t => act.statusOf(t)[0] === 'run')}; },
    standalone() {
      return (placeOf(null)?.tasks || []).filter(t => !t.origin && !t.archived && !window.heartbeatView?.suggested(t))
        .sort((a, b) => act.rank(a) - act.rank(b));
    },
    sideRow,
    needing: () => (act.data()?.places || []).flatMap(p => p.tasks.filter(t => act.needsYou(p, t)).sort((a, b) => act.rank(a) - act.rank(b)).map(t => sideRow(t, p))),
    sync: () => {
      // A thread's address opened before the threads loaded opens once they and the chats have.
      const missing = app.missing();
      if (missing && app.ready() && ensure(missing)) app.open(missing);
      const current = app.current();
      if (current) ensure(current);
      render(); $('#title').classList.toggle('linkish', !!app.where().space && !page);
    },
  };
  function sideRow(task, place) {
    const wrap = node('div', `row task-row${isOn(task) ? ' on' : ''}`);
    const link = button('row-link task-link', '', () => { open(task.session); if (matchMedia('(max-width: 640px)').matches) app.showSidebar(false); });
    const text = node('span', 'row-text'); text.append(node('span', 'name', task.details.title), node('span', 'detail', place ? `${place.kind === 'space' ? place.name : 'Private'} · ${lineOf(task)}` : lineOf(task)));
    link.append(ring(task), text); wrap.append(link);
    return wrap;
  }

  // Follow a running thread closely; otherwise refresh now and then.
  setInterval(async () => {
    const session = app.current(), chat = app.chats().find(c => c.kind === 'task' && c.session === session), hit = chat && found(chat);
    if (document.hidden || !hit) return;
    const live = act.statusOf(hit.task)[0] === 'run';
    if (Date.now() - (fetchedAt[session] || 0) < (live ? 3000 : 15000)) return;
    fetchedAt[session] = Date.now();
    try { await act.load(); await load(chat); if (app.current() === session) app.render(); } catch (_) { /* try again next time */ }
  }, 1000);
})();
