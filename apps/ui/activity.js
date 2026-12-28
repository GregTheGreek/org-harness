'use strict';
// Activity: the work agents started, by where it lives and what started it. Reads the server's `activity`
// operation, which returns only the caller's private tasks and the tasks of spaces they belong to now.
// It shows task details, lifecycle and run receipts, never transcripts or model reasoning, and draws a
// parent only where the server recorded one. The chat app lends it `window.chatApp`; nothing else is shared.
(() => {
  const app = window.chatApp;
  if (!app) return;
  const $ = selector => document.querySelector(selector);
  const node = (tag, className, text) => { const e = document.createElement(tag); if (className) e.className = className; if (text !== undefined) e.textContent = text; return e; };
  const ICONS = {
    tree: '<circle cx="6" cy="5.5" r="2"/><circle cx="18" cy="12" r="2"/><circle cx="18" cy="19" r="2"/><path d="M6 7.5V17a2 2 0 0 0 2 2h8M6 10a2 2 0 0 0 2 2h8"/>',
    lock: '<rect x="5" y="10.5" width="14" height="9.5" rx="2"/><path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5"/>',
    knot: '<ellipse cx="12" cy="8.5" rx="3.4" ry="5.5"/><ellipse cx="12" cy="8.5" rx="3.4" ry="5.5" transform="rotate(120 12 12)"/><ellipse cx="12" cy="8.5" rx="3.4" ry="5.5" transform="rotate(240 12 12)"/>',
    chat: '<path d="M5 5.5h14a1.5 1.5 0 0 1 1.5 1.5v8a1.5 1.5 0 0 1-1.5 1.5h-7l-4.5 3.5v-3.5H5A1.5 1.5 0 0 1 3.5 15V7A1.5 1.5 0 0 1 5 5.5z"/>',
    person: '<circle cx="12" cy="8" r="3.5"/><path d="M5 19.5c1-3.5 3.8-5 7-5s6 1.5 7 5"/>',
    close: '<path d="m6.5 6.5 11 11M17.5 6.5l-11 11"/>',
    arrow: '<path d="M9 6l6 6-6 6"/>',
    panel: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M9.5 4.5v15"/>',
    start: '<path d="M8 5.8v12.4a.8.8 0 0 0 1.2.7l9.9-6.2a.8.8 0 0 0 0-1.4L9.2 5.1a.8.8 0 0 0-1.2.7z"/>',
    archive: '<rect x="3.5" y="5" width="17" height="4" rx="1"/><path d="M5 9v9a1.5 1.5 0 0 0 1.5 1.5h11A1.5 1.5 0 0 0 19 18V9M10 13h4"/>',
  };
  const icon = (name, className = 'act-icon') => { const e = node('span', className); e.insertAdjacentHTML('afterbegin', `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`); return e; };
  const button = (className, action, ...children) => { const b = node('button', className); b.type = 'button'; b.append(...children); b.addEventListener('click', action); return b; };

  let open = false, data = null, problem = null, loading = false, loadedAt = 0; // loading: the read under way, if any
  let filter = 'all', focus = null, selected = null; // filter: 'all' | 'private' | space ID; focus: a chat session, or null

  // A terminal receipt wins. Until it arrives the matching transcript may already have started or ended.
  function runOf(task) {
    const receipt = task.attempt?.revision === task.revision && task.attempt.state.status;
    if (task.state.status !== 'running' || receipt === 'finished' || receipt === 'failed') return receipt;
    const chat = app.chats().find(c => c.kind === 'task' && c.session === task.session && c.turnRevision === task.revision);
    const status = chat?.turns.at(-1)?.state.status;
    if (status === 'interrupted') return 'failed';
    if (status === 'completed') return 'finished';
    return status === 'running' ? 'reserved' : receipt;
  }
  // What a person needs to know about each lifecycle state, in their words.
  function statusOf(task) {
    const {state} = task, status = state.status;
    // The worker runs each revision once: a run that ended without a new state waits for a person.
    const run = runOf(task);
    if (status === 'running') return run === 'reserved' ? ['run', 'Running'] : run === 'failed' ? ['needs', 'Run failed'] : run === 'finished' ? ['wait', 'Run ended'] : ['run', 'Queued'];
    if (status === 'waiting_for_input') return ['needs', 'Waiting for an answer'];
    if (status === 'waiting_for_event') return ['wait', 'Waiting for an event'];
    if (status === 'waiting_for_action') return ['wait', 'Waiting for action verification'];
    if (status === 'waiting_for_reply') return ['wait', 'Waiting for a reply'];
    if (status === 'waiting_for_followup') return ['wait', `Check-in ${when(state.run_at_ms)}`];
    if (status === 'reviewable') return ['review', 'Result ready'];
    if (status === 'completed') return ['done', 'Done'];
    if (status === 'cancelled') return ['off', 'Cancelled'];
    return status === 'recorded' ? ['idle', 'Not started'] : ['wait', 'Status unavailable'];
  }
  const ORDER = {needs: 0, review: 1, run: 2, wait: 3, idle: 4, done: 5, off: 6};
  const rank = task => ORDER[statusOf(task)[0]] + (failed(task) ? -0.5 : 0);
  const failed = task => runOf(task) === 'failed';
  function when(ms) {
    const d = new Date(ms), today = new Date().toDateString() === d.toDateString();
    return today ? `at ${d.toLocaleTimeString([], {hour: '2-digit', minute: '2-digit'})}` : `on ${d.toLocaleDateString([], {month: 'short', day: 'numeric'})}`;
  }
  function ago(ms) {
    const minutes = Math.floor((Date.now() - ms) / 60000);
    if (minutes < 1) return 'just now';
    if (minutes < 60) return `${minutes}m ago`;
    if (minutes < 1440) return `${Math.floor(minutes / 60)}h ago`;
    return new Date(ms).toLocaleDateString([], {month: 'short', day: 'numeric'});
  }
  function lastRun(task) {
    const a = task.attempt?.state;
    if (!a) return ['recorded', 'running'].includes(task.state.status) ? 'Not run yet' : '';
    if (a.status === 'reserved') return `Run started ${ago(a.started_at_ms)}`;
    if (a.status === 'finished') return `Last run finished ${ago(a.finished_at_ms)}`;
    return `Last run failed ${ago(a.finished_at_ms)}`;
  }
  const pill = task => { const [tone, label] = statusOf(task), p = node('span', `act-pill ${tone}`); if (tone === 'run' && label === 'Running') p.append(node('span', 'spin')); p.append(document.createTextNode(label)); return p; };
  const placeName = place => place.kind === 'private' ? 'Private' : place.name;
  const placeKey = place => place.kind === 'private' ? 'private' : place.space;

  // Parents come only from recorded origins: the chat that recorded a task, or the task whose own session did.
  // Archived tasks, and the sub-tasks under them, leave the lists and counts; `archived` lists them apart.
  function treeOf(place) {
    const bySession = new Map(place.tasks.map(t => [t.session, t]));
    const children = new Map(), chats = new Map(), loose = [];
    for (const task of place.tasks.filter(t => !t.archived)) {
      const parent = task.origin && bySession.get(task.origin);
      if (parent && parent !== task) children.set(parent.id, [...(children.get(parent.id) || []), task]);
      else if (task.origin) chats.set(task.origin, [...(chats.get(task.origin) || []), task]);
      else loose.push(task);
    }
    const sort = list => list.sort((a, b) => rank(a) - rank(b) || a.details.title.localeCompare(b.details.title));
    for (const list of [...children.values(), ...chats.values(), loose]) sort(list);
    const groups = [...chats].map(([session, tasks]) => ({session, tasks})).sort((a, b) => Math.min(...a.tasks.map(rank)) - Math.min(...b.tasks.map(rank)));
    const archived = sort(place.tasks.filter(t => t.archived));
    return {groups, loose, children, bySession, archived};
  }
  // The tasks a place lists now: each chat's and each loose task, with everything under them.
  const shown = (place, tree = treeOf(place)) => [...tree.groups.flatMap(g => g.tasks), ...tree.loose].flatMap(t => [t, ...descendants(place, t, tree)]);
  // As the server's archive_task: a private task, or a task of an open space the caller contributes to.
  const canArchive = place => place.kind === 'private' || (place.role === 'contributor' && place.state === 'open');
  async function setArchived(place, task, archived) {
    try { await app.api({op: 'archive_task', ...(place.kind === 'space' ? {space: place.space} : {}), id: task.id, archived}); } catch (error) { problem = error.message; render(); return; }
    task.archived = archived; problem = null; render(); load();
  }
  function archiveButton(place, task) {
    const b = button(`icon act-archive${task.archived ? ' on' : ''}`, e => { e.stopPropagation(); setArchived(place, task, !task.archived); }, icon('archive', ''));
    b.title = task.archived ? 'Unarchive' : 'Archive'; b.setAttribute('aria-label', `${b.title} “${task.details.title}”`);
    return b;
  }
  // As the server's task start: an unstarted task the caller can act on, as for archive.
  const needsYou = (place, task) => !task.archived && canArchive(place) && task.state.status === 'waiting_for_input';
  const canStart = (place, task) => canArchive(place) && task.state.status === 'recorded' && !task.archived;
  async function start(place, task) {
    const change = {id: task.id, revision: task.revision, change: {command: 'start'}};
    try { await app.api(place.kind === 'space' ? {op: 'space_task_change', space: place.space, ...change} : {op: 'tasks', command: {command: 'change', ...change}}); } catch (error) { problem = error.message; render(); return; }
    task.state = {status: 'running', cause: {kind: 'start'}}; task.revision++; problem = null; render(); load();
  }
  function startButton(place, task) {
    const b = button('icon act-start', e => { e.stopPropagation(); start(place, task); }, icon('start', ''));
    b.title = 'Start'; b.setAttribute('aria-label', `Start “${task.details.title}”`);
    return b;
  }
  const chatTitle = session => { const chat = app.chats().find(c => c.session === session); return chat ? app.titleOf(chat) : null; };
  // Where an origin session opens: a private thread by its own session; in a space, the agent's session is not
  // a chat of its own, so it opens the space's chat.
  function originOf(place, session) {
    const key = place.kind === 'space' ? `space:${place.space}` : session, chat = app.chats().find(c => c.session === key);
    const title = place.kind === 'space' ? `${place.name} chat` : chat && app.titleOf(chat);
    return {title: title || 'A thread not in your list', open: chat ? () => goChat(key) : null};
  }
  const find = session => { for (const place of data?.places || []) { const task = place.tasks.find(t => t.session === session); if (task) return {place, task}; } return null; };
  // Every task under a task, by recorded origin, for counts and focus.
  function descendants(place, task, tree = treeOf(place)) { const kids = tree.children.get(task.id) || []; return kids.flatMap(k => [k, ...descendants(place, k, tree)]); }

  // `fresh` waits for a read that starts now, after a change, rather than one already under way.
  async function load(fresh = false) {
    if (!app.signedIn()) return;
    if (loading) { await loading; if (!fresh) return; }
    const request = loading = read();
    try { await request; return problem ? null : data; }
    finally { if (loading === request) loading = false; }
  }
  async function read() {
    const before = JSON.stringify([data, problem]);
    try { data = await app.api({op: 'activity'}); problem = null; } catch (error) { problem = error.message; }
    loadedAt = Date.now();
    // Redraw only on change, so focus, hover and scrolling survive the refresh.
    if (JSON.stringify([data, problem]) === before) return;
    if (!problem) app.retainTasks(new Set(data.places.flatMap(p => p.tasks.map(t => t.session))));
    if (selected && !find(selected)) selected = null; // access ended or the task was removed
    if (filter !== 'all' && !(data?.places || []).some(p => placeKey(p) === filter)) { filter = 'all'; focus = null; }
    window.heartbeatView?.tasksChanged();
    render();
    if (app.missing() || app.chats().some(c => c.kind === 'task' && c.session === app.current())) app.render(); else app.renderSidebar();
  }

  // The view sits in place of the chat; the sidebar stays, so choosing a chat there leaves this view.
  const view = node('main', 'activity'); view.id = 'activity'; view.hidden = true; view.setAttribute('aria-label', 'Activity');
  $('main.chat').after(view);
  const tab = button('rail-tab', () => { if (!open) show(); }); tab.id = 'view-activity'; tab.title = 'Activity'; tab.setAttribute('aria-label', 'Activity'); tab.append(icon('tree', ''));
  $('.rail nav').append(tab);
  const here = button('act-here', () => show({filter: 'private', focus: app.where().session}));
  here.id = 'activity-here'; here.append(icon('tree', ''), node('span', 'act-count'));
  $('#pin').before(here);
  for (const selector of ['#chats', '#new-chat']) $(selector).addEventListener('click', e => { if (open && e.target.closest('.row-link, #new-chat')) hide(); }, true);

  // Beside the chat, as in Amp's right rail: the work this thread or space started, by state. It shows titles and
  // states only and opens a task in Activity. Hidden below 1100px and whenever another page replaces the chat.
  const stored = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch (_) { return fallback; } };
  const store = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch (_) { /* display state only */ } };
  let detailsOpen = stored('details-open', true), closedGroups = stored('details-closed', ['Cancelled', 'Archived']);
  let archivedPlaces = stored('activity-archived-open', []); // places whose Archived group is open on the Activity page; closed by default
  const details = node('aside', 'details'); details.id = 'details'; details.setAttribute('aria-label', 'Work here');
  view.after(details);
  const toggle = button('icon details-toggle', () => { detailsOpen = !detailsOpen; store('details-open', detailsOpen); renderHere(); }, icon('panel', ''));
  toggle.id = 'details-toggle';
  $('#pin').after(toggle);
  const GROUPS = [['Running', ['run']], ['Waiting', ['needs', 'wait', 'idle']], ['Done', ['review', 'done']], ['Cancelled', ['off']]];
  function workHere(where) {
    if (where.space) { const place = data?.places.find(p => p.space === where.space); return place ? {place, tasks: shown(place), archived: treeOf(place).archived} : null; }
    const place = data?.places.find(p => p.kind === 'private');
    if (!place || !where.session) return null;
    const tree = treeOf(place), roots = tree.groups.find(g => g.session === where.session)?.tasks || [];
    return {place, tasks: roots.flatMap(t => [t, ...descendants(place, t, tree)]), archived: tree.archived.filter(t => { let at = t; while (tree.bySession.get(at.origin) && at !== tree.bySession.get(at.origin)) at = tree.bySession.get(at.origin); return at.origin === where.session; })};
  }
  function renderDetails(where) {
    // A thread's own work is its transcript, so it has no panel.
    const chat = app.chats().find(c => c.session === where.session), shown = app.signedIn() && !!chat && !!data && chat.kind !== 'task';
    toggle.hidden = !shown; details.hidden = !shown || !detailsOpen;
    toggle.title = detailsOpen ? 'Hide details' : 'Show details'; toggle.setAttribute('aria-label', toggle.title); toggle.setAttribute('aria-expanded', String(detailsOpen && shown));
    if (details.hidden) return;
    const work = workHere(where), tasks = work?.tasks || [], head = node('div', 'details-head');
    // The chevron only collapses the panel, as Amp's rail does. A task row opens that task in Activity.
    const collapse = button('icon details-collapse', () => { detailsOpen = false; store('details-open', detailsOpen); renderHere(); toggle.focus(); }, icon('arrow', ''));
    collapse.title = 'Hide details'; collapse.setAttribute('aria-label', collapse.title); collapse.setAttribute('aria-expanded', 'true');
    const name = where.space ? work?.place.name || app.titleOf(chat) : app.titleOf(chat);
    head.append(where.space ? button('details-title', () => window.threads.overview(where.space), node('h2', undefined, name)) : node('h2', undefined, name), collapse);
    const body = node('div', 'details-body');
    for (const [title, tones] of [...GROUPS, ['Archived']]) {
      const items = tones ? tasks.filter(t => tones.includes(statusOf(t)[0])).sort((a, b) => rank(a) - rank(b)) : work?.archived || [];
      if (!items.length) continue;
      const opened = !closedGroups.includes(title), section = node('div', `details-group${opened ? '' : ' closed'}`);
      const header = button('details-group-head', () => { closedGroups = opened ? [...closedGroups, title] : closedGroups.filter(g => g !== title); store('details-closed', closedGroups); renderHere(); });
      header.setAttribute('aria-expanded', String(opened));
      header.append(node('span', undefined, title), icon('arrow', 'act-icon chev'), node('span', 'line'), node('span', 'count', String(items.length)));
      section.append(header);
      if (opened) for (const task of items) {
        const [tone, label] = statusOf(task), text = node('span', 'act-task-text');
        text.append(node('span', 'name', task.details.title), node('span', `detail ${tone}`, failed(task) ? 'Run failed' : label));
        const item = button('details-item', () => window.threads.open(task.session));
        item.append(node('span', `ring ${failed(task) ? 'failed' : tone}`), text);
        const row = node('div', 'details-row'), actions = node('span', 'details-actions'); row.append(item);
        if (canStart(work.place, task)) actions.append(startButton(work.place, task));
        if (canArchive(work.place)) actions.append(archiveButton(work.place, task));
        if (actions.childElementCount) row.append(actions);
        section.append(row);
      }
      body.append(section);
    }
    if (!tasks.length) body.prepend(node('div', 'none', 'No work yet'));
    details.replaceChildren(head, body);
  }

  function show(options = {}) {
    if (!app.signedIn()) return;
    // Only one page replaces the chat at a time: leave Workflows or Memories the way All threads does.
    if (document.body.dataset.page) $('#view-all').click();
    filter = options.filter || 'all'; focus = options.focus || null; selected = options.selected || null; open = true;
    $('main.chat').hidden = true; view.hidden = false; render(); load();
  }
  // Workflows and Memories hide the chat themselves, so closing here must not show it again.
  for (const id of ['#view-workflows', '#view-memories']) $(id)?.addEventListener('click', () => { if (open) { open = false; view.hidden = true; render(); } });
  function hide() { open = false; view.hidden = true; $('main.chat').hidden = false; render(); }
  // Back and forward open the chat the address names, so they leave this view as choosing a chat does.
  addEventListener('popstate', () => { if (open) hide(); });
  function goChat(session) { hide(); app.open(session); }

  function render() {
    tab.className = `rail-tab${open ? ' on' : ''}`; tab.setAttribute('aria-pressed', String(open));
    // While this view is open, only Activity is marked.
    $('#view-all').classList.toggle('on', !open);
    renderHere();
    if (!open) return;
    const head = node('header', 'chat-head act-head');
    if ($('#sidebar').hidden) { const side = button('icon', () => { $('#show-side').click(); render(); }, icon('panel', '')); side.title = 'Show sidebar'; side.setAttribute('aria-label', side.title); head.append(side); }
    head.append(node('h1', undefined, 'Activity'));
    const close = button('icon', hide, icon('close', '')); close.title = 'Back to conversation'; close.setAttribute('aria-label', 'Back to conversation'); head.append(close);
    const chips = node('div', 'act-chips'), chip = (key, label, extra = {}) => {
      const on = filter === key && (extra.focus || null) === focus, b = button(`act-chip${on ? ' on' : ''}`, () => { filter = key; focus = extra.focus || null; selected = null; render(); });
      if (extra.icon) b.append(icon(extra.icon)); b.append(document.createTextNode(label)); b.setAttribute('aria-pressed', String(on)); chips.append(b);
    };
    chip('all', 'Everything');
    for (const place of data?.places || []) chip(placeKey(place), placeName(place), {icon: place.kind === 'private' ? 'lock' : 'knot'});
    if (focus) chip('private', `From “${chatTitle(focus) || 'this thread'}”`, {icon: 'chat', focus});
    const body = node('div', 'act-body'), list = node('div', 'act-list'), detail = node('aside', 'act-detail');
    list.append(chips);
    if (problem) list.append(node('div', 'status error', problem));
    else if (!data) list.append(node('div', 'none', 'Loading…'));
    else renderPlaces(list);
    body.append(list);
    const picked = selected && find(selected);
    if (picked) { renderDetail(detail, picked.place, picked.task); body.append(detail); body.classList.add('with-detail'); }
    else if (data) body.append(renderStats());
    const scrolled = [...view.querySelectorAll('.act-list, .act-detail')].map(e => [e.className, e.scrollTop]);
    view.replaceChildren(head, body);
    for (const [name, top] of scrolled) { const e = view.querySelector(`.${name.split(' ')[0]}`); if (e) e.scrollTop = top; }
  }

  // Amp's stats column: counts for what is shown, then messages per day in the chats you can open, over 14 days.
  function renderStats() {
    const pane = node('aside', 'act-stats'), places = data.places.filter(p => filter === 'all' || placeKey(p) === filter);
    const tasks = places.flatMap(p => shown(p));
    const counts = node('div', 'act-counts'), count = (n, label) => { const c = node('div', 'act-stat'); c.append(node('span', 'n', String(n)), node('span', 'hint', label)); counts.append(c); };
    count(places.reduce((n, p) => n + shown(p).filter(t => needsYou(p, t)).length, 0), 'Need you');
    count(tasks.filter(t => statusOf(t)[0] === 'run').length, 'Running');
    count(tasks.length, 'Threads');
    const DAY = 86400000, start = new Date(); start.setHours(0, 0, 0, 0);
    const days = Array.from({length: 14}, (_, i) => start.getTime() - (13 - i) * DAY), per = days.map(() => 0);
    const chats = app.chats().filter(c => filter === 'all' || (filter === 'private' ? !c.space : c.space === filter));
    for (const chat of chats) for (const turn of chat.turns) {
      const i = Math.floor((turn.at_ms - days[0]) / DAY);
      if (i >= 0 && i < 14) per[i]++;
    }
    const top = Math.max(1, ...per), total = per.reduce((a, b) => a + b, 0), chart = node('div', 'act-chart'), bars = node('div', 'act-bars');
    for (const [i, n] of per.entries()) {
      const bar = node('span', 'act-bar'); bar.style.height = `${n ? Math.max(8, Math.round(n / top * 100)) : 0}%`;
      bar.title = `${new Date(days[i]).toLocaleDateString([], {month: 'short', day: 'numeric'})}: ${n} message${n === 1 ? '' : 's'}`;
      bars.append(bar);
    }
    const legend = node('span', 'act-legend'); legend.append(node('span', 'swatch'), document.createTextNode(`${total} message${total === 1 ? '' : 's'}`));
    chart.append(bars, legend);
    pane.append(counts, node('div', 'act-stats-title', 'Last 14 days'), chart);
    return pane;
  }

  function renderPlaces(list) {
    const places = data.places.filter(p => filter === 'all' || placeKey(p) === filter);
    let listed = 0;
    for (const place of places) {
      const tree = treeOf(place), section = node('section', 'act-place'), head = node('div', 'act-place-head');
      head.append(node('h2', undefined, placeName(place)), node('span', 'line'));
      const flags = [place.role === 'viewer' ? 'view only' : '', place.state === 'archived' ? 'archived' : ''].filter(Boolean).join(' · ');
      if (flags) head.append(node('span', 'hint', flags));
      head.append(node('span', 'count', String(shown(place, tree).length)));
      section.append(head);
      let groups = tree.groups, loose = tree.loose;
      if (focus && place.kind === 'private') { groups = groups.filter(g => g.session === focus); loose = []; }
      for (const group of groups) section.append(renderGroup(place, tree, group));
      if (loose.length) {
        const g = node('div', 'act-group'), origin = node('div', 'act-origin muted');
        origin.append(icon('person'), node('span', 'act-origin-name', 'No recorded origin'));
        g.append(origin, renderTasks(place, tree, loose)); section.append(g);
      }
      if (!groups.length && !loose.length) section.append(node('div', 'none', focus ? 'No work from this thread yet' : 'No work yet'));
      if (tree.archived.length && !focus) {
        const key = placeKey(place), open = archivedPlaces.includes(key), g = node('div', `act-group act-archived${open ? '' : ' closed'}`);
        const toggle = button('act-origin muted act-archived-toggle', () => { archivedPlaces = open ? archivedPlaces.filter(k => k !== key) : [...archivedPlaces, key]; store('activity-archived-open', archivedPlaces); render(); });
        toggle.setAttribute('aria-expanded', String(open));
        const chev = node('span', 'chev'); chev.insertAdjacentHTML('afterbegin', '<svg viewBox="0 0 12 12" aria-hidden="true"><path d="M4 2.5 8 6l-4 3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>');
        toggle.append(chev, icon('archive'), node('span', 'act-origin-name', 'Archived'), node('span', 'hint', String(tree.archived.length)));
        g.append(toggle); if (open) g.append(renderTasks(place, tree, tree.archived)); section.append(g);
      }
      listed += groups.length + loose.length;
      list.append(section);
    }
    if (!places.length) list.append(node('div', 'none', 'Nothing to show.'));
    return listed;
  }
  function renderGroup(place, tree, group) {
    const g = node('div', 'act-group'), target = originOf(place, group.session);
    const origin = target.open ? button('act-origin', target.open) : node('div', 'act-origin');
    origin.append(icon('chat'), node('span', 'act-origin-name', target.title), node('span', 'hint', `started ${group.tasks.length} thread${group.tasks.length === 1 ? '' : 's'}`));
    if (target.open) { origin.title = 'Open this thread'; origin.append(icon('arrow', 'act-icon go')); }
    g.append(origin, renderTasks(place, tree, group.tasks));
    return g;
  }
  function renderTasks(place, tree, tasks) {
    const list = node('div', 'act-tree');
    for (const task of tasks) {
      const branch = node('div', 'act-branch'), row = button(`act-task${selected === task.session ? ' on' : ''}`, () => { selected = selected === task.session ? null : task.session; render(); });
      const text = node('span', 'act-task-text'), kids = tree.children.get(task.id) || [];
      const detail = [lastRun(task), kids.length ? `${kids.length} sub-thread${kids.length === 1 ? '' : 's'}` : ''].filter(Boolean).join(' · ');
      text.append(node('span', 'name', task.details.title)); if (detail) text.append(node('span', 'detail', detail));
      row.append(text, pill(task)); row.setAttribute('aria-expanded', String(selected === task.session));
      if (failed(task)) row.classList.add('failed');
      branch.append(row);
      if (kids.length) branch.append(renderTasks(place, tree, kids));
      list.append(branch);
    }
    return list;
  }

  function renderDetail(pane, place, task) {
    const tree = treeOf(place), parent = task.origin && tree.bySession.get(task.origin), {state} = task;
    const head = node('div', 'act-detail-head'), crumbs = node('div', 'act-crumbs');
    crumbs.append(icon(place.kind === 'private' ? 'lock' : 'knot'), node('span', undefined, placeName(place)));
    const add = (label, action) => { crumbs.append(node('span', 'slash', '/')); crumbs.append(action ? button('act-crumb', action, document.createTextNode(label)) : node('span', undefined, label)); };
    if (parent) add(parent.details.title, () => { selected = parent.session; render(); });
    else if (task.origin) { const target = originOf(place, task.origin); add(target.title, target.open); }
    const close = button('icon', () => { selected = null; render(); }, icon('close', '')); close.title = 'Close'; close.setAttribute('aria-label', 'Close details');
    head.append(crumbs);
    const thread = button('secondary act-open', () => window.threads.open(task.session), document.createTextNode('Open'));
    head.append(thread);
    if (canStart(place, task)) head.append(startButton(place, task));
    if (canArchive(place)) head.append(archiveButton(place, task));
    head.append(close);
    pane.append(head, node('h2', 'act-title', task.details.title));
    const line = node('div', 'act-line'); line.append(pill(task), node('span', 'hint', [task.archived ? 'Archived' : '', lastRun(task)].filter(Boolean).join(' · '))); pane.append(line);
    pane.append(node('p', 'act-scope', place.kind === 'private' ? 'Only you can see this thread.' : `Everyone in ${place.name} can see this thread.`));
    const block = (label, text, className = '') => { const b = node('div', `act-block ${className}`); b.append(node('div', 'act-label', label)); b.append(typeof text === 'string' ? app.markdown(text) : text); pane.append(b); };
    if (state.status === 'waiting_for_input') block('The agent asked', state.question, 'needs');
    if (state.status === 'waiting_for_followup') block(`Next check-in ${when(state.run_at_ms)}`, state.instruction);
    if (state.status === 'reviewable') block('Result', state.summary, 'result');
    if (state.status === 'waiting_for_event') block('Waiting for an event', `${state.source} · ${state.event}`);
    if (state.status === 'waiting_for_reply') block('Waiting for a reply', state.summary);
    if (state.status === 'completed') block(`Result${state.accepted_by ? `, accepted by ${state.accepted_by}` : ''}`, state.summary, 'result');
    if (state.status === 'cancelled') block('Cancelled', state.reason);
    if (state.status === 'running') {
      const cause = state.cause;
      if (cause.kind === 'input_answered') block(`Resumed after ${cause.answered_by || 'your'} answer`, `**${cause.question}**\n\n${cause.answer}`);
      if (cause.kind === 'user_followup') block('Resumed with a follow-up', cause.message);
      if (cause.kind === 'followup_due') block('Resumed for a scheduled check-in', cause.instruction);
    }
    if (task.attempt?.state.status === 'failed') block('Last run failed', task.attempt.state.reason, 'failed');
    block('Why', task.details.rationale);
    block('Instructions', task.details.description);
    const kids = tree.children.get(task.id) || [];
    if (kids.length) {
      const subs = node('div', 'act-subs');
      for (const kid of kids) { const b = button('act-sub', () => { selected = kid.session; render(); }, node('span', 'name', kid.details.title), pill(kid)); subs.append(b); }
      block(`Started ${kids.length} sub-thread${kids.length === 1 ? '' : 's'}`, subs);
    }
  }

  // The header button shows how much work the open chat or space started.
  function renderHere() {
    if (open) $('#view-all').classList.remove('on');
    const where = app.where(), count = here.querySelector('.act-count');
    let n = 0, label = 'Activity';
    if (where.session && !where.space) {
      const place = data?.places.find(p => p.kind === 'private');
      if (place) { const tree = treeOf(place); n = (tree.groups.find(g => g.session === where.session)?.tasks || []).reduce((sum, t) => sum + 1 + descendants(place, t, tree).length, 0); }
      label = 'Work this thread started';
    }
    // A space's top bar has no Activity button; its work shows in the panel beside the chat.
    here.hidden = !app.signedIn() || open || !where.session || !!where.space;
    count.textContent = n ? String(n) : ''; here.title = label; here.setAttribute('aria-label', `${label}${n ? `: ${n}` : ''}`);
    here.classList.toggle('live', !!n);
    renderDetails(where);
    window.threads?.sync();
  }

  // A chat can start several threads before it finishes replying.
  setInterval(() => {
    if (document.hidden || !app.signedIn()) return;
    const live = open || app.chats().some(app.isRunning) || data?.places.some(p => p.tasks.some(t => !t.archived && statusOf(t)[0] === 'run'));
    if (Date.now() - loadedAt > (live ? 3000 : 10000)) load();
  }, 1000);
  function reset() {
    data = selected = focus = problem = null; filter = 'all';
    view.replaceChildren(); details.replaceChildren();
    if (open) hide();
  }
  window.activity = {sync: renderHere, load, reset, data: () => data, find, statusOf, rank, failed, canArchive, needsYou, hide: () => { if (open) { open = false; view.hidden = true; render(); } }};
  if (app.signedIn()) load();
})();
