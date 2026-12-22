'use strict';
// Experimental "Today" dashboard. Quick chat records an org-harness task and starts it in one step.
const $ = selector => document.querySelector(selector);
const node = (tag, className, text) => { const e = document.createElement(tag); if (className) e.className = className; if (text !== undefined) e.textContent = text; return e; };

const ICONS = {
  back: '<path d="M19 12H5M11 18l-6-6 6-6"/>',
  calendar: '<rect x="3.5" y="5" width="17" height="15" rx="3"/><path d="M3.5 10h17M8 3v4M16 3v4"/>',
  star: '<path d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"/>',
  home: '<path d="M4 10.5 12 4l8 6.5V19a1.5 1.5 0 0 1-1.5 1.5H15v-6H9v6H5.5A1.5 1.5 0 0 1 4 19z"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>', right: '<path d="m10 6 6 6-6 6"/>', left: '<path d="m14 6-6 6 6 6"/>', down: '<path d="m6 9 6 6 6-6"/>',
  bell: '<path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0"/>',
  inbox: '<path d="M3.5 13.5 6 6h12l2.5 7.5V18a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/><path d="M3.5 13.5H8l1.5 2.5h5l1.5-2.5h4.5"/>',
  list: '<path d="m4 6.5 1.5 1.5L8 5.5M4 12.5 5.5 14 8 11.5M11 7h9M11 13h9M4 18h.01M11 18h9"/>',
  board: '<rect x="4" y="4" width="16" height="16" rx="3"/><path d="M9 4v9M15 4v6"/>',
  sparkles: '<path d="M10 4.5 11.6 9 16 10.5 11.6 12 10 16.5 8.4 12 4 10.5 8.4 9zM17.5 3v3M16 4.5h3M17 15v4M15 17h4"/>',
  clock: '<circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/>',
  message: '<path d="M5 5h14a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 17H9l-4.5 3.5V6.5A1.5 1.5 0 0 1 5 5z"/>',
  decision: '<path d="M5 5h14a1.5 1.5 0 0 1 1.5 1.5v9A1.5 1.5 0 0 1 19 17H9l-4.5 3.5V6.5A1.5 1.5 0 0 1 5 5zM12 8.5V11.5M12 14h.01"/>',
  people: '<circle cx="9" cy="8.5" r="3.5"/><path d="M3 20a6 6 0 0 1 12 0M16 5.2a3.5 3.5 0 0 1 0 6.6M18 14.5a6 6 0 0 1 3 5.5"/>',
  servers: '<rect x="4" y="4" width="16" height="7" rx="2"/><rect x="4" y="13" width="16" height="7" rx="2"/><path d="M8 7.5h.01M8 16.5h.01"/>',
  laptop: '<rect x="5" y="5" width="14" height="10" rx="1.5"/><path d="M2.5 19h19"/>',
  monitor: '<rect x="3.5" y="4" width="17" height="12" rx="2"/><path d="M9 20h6M12 16v4"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  rocket: '<path d="M5 19c0-3 1-4.5 2.5-5.5M9.5 14.5l-4-4c2-4 5.5-6.5 13-7-.5 7.5-3 11-7 13zM14.5 9.5h.01M9 17l-2 3M7 9l-3 2"/>',
  brain: '<path d="M12 5v14M12 5a3 3 0 0 0-5.5 1.5A3 3 0 0 0 5 12a3 3 0 0 0 1.5 5.5A3 3 0 0 0 12 19M12 5a3 3 0 0 1 5.5 1.5A3 3 0 0 1 19 12a3 3 0 0 1-1.5 5.5A3 3 0 0 1 12 19"/>',
  sliders: '<path d="M4 7h10M18 7h2M4 17h2M10 17h10"/><circle cx="16" cy="7" r="2"/><circle cx="8" cy="17" r="2"/>',
  send: '<path d="M5 12h14M13 6l6 6-6 6"/>',
  spinner: '<path d="M20 12a8 8 0 1 1-8-8"/>',
};
const icon = name => `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name] || ''}</svg>`;
function paintIcons(root = document) { for (const el of root.querySelectorAll('[data-icon]')) if (!el.querySelector('svg')) el.insertAdjacentHTML('afterbegin', icon(el.dataset.icon)); }

// Access: the desk's private URL carries #token=…; keep it for this tab only.
let token = new URLSearchParams(location.hash.slice(1)).get('token');
if (token) { sessionStorage.setItem('desk-token', token); history.replaceState(null, '', location.pathname); }
token = token || sessionStorage.getItem('desk-token');

async function api(op) {
  const headers = {'Content-Type': 'application/json'};
  if (token) headers.Authorization = `Bearer ${token}`;
  let response;
  try { response = await fetch('/api', {method: 'POST', headers, body: JSON.stringify(op)}); }
  catch (_) { throw new Error('Desk is unreachable'); }
  const result = await response.json().catch(() => ({}));
  if (!response.ok) throw new Error(result.error || `Desk returned ${response.status}`);
  return result;
}

// Task IDs are UUIDv7 so the list can show when each chat was asked.
function uuid7() {
  const b = crypto.getRandomValues(new Uint8Array(16));
  let t = Date.now();
  for (let i = 5; i >= 0; i--) { b[i] = t % 256; t = Math.floor(t / 256); }
  b[6] = (b[6] & 0x0f) | 0x70; b[8] = (b[8] & 0x3f) | 0x80;
  const h = [...b].map(x => x.toString(16).padStart(2, '0')).join('');
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}
const askedAt = id => /^[0-9a-f]{8}-[0-9a-f]{4}-7/.test(id) ? parseInt(id.replace(/-/g, '').slice(0, 12), 16) : null;
const clockTime = ms => new Date(ms).toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'});
const sameDay = (a, b) => new Date(a).toDateString() === new Date(b).toDateString();

let tasks = [], pending = [], worker = {enabled: false}, offline = null;
const collapsed = new Set(['done']);
const fresh = new Set();

const GROUPS = [
  {key: 'needs', label: 'Needs you', dot: 'amber', states: ['waiting_for_input', 'reviewable']},
  {key: 'working', label: 'Working', dot: 'grey', states: ['recorded', 'running', 'waiting_for_followup']},
  {key: 'done', label: 'Done', dot: 'green', states: ['completed', 'cancelled']},
];
const ROLE = {executive: {name: 'Executive', initials: 'EX', cls: 'exec'}, 'business-development': {name: 'Business development', initials: 'BD', cls: 'bd'}};
const roleOf = task => (task.binding?.context?.operating_policy || '').startsWith('# Business development') ? ROLE['business-development'] : ROLE.executive;

function summaryOf(task) {
  const s = task.state;
  switch (s.status) {
    case 'recorded': return 'Recorded, not started yet';
    case 'running': return worker.enabled ? 'Working on it…' : 'Queued until a task worker runs (scripts/desk-tasks)';
    case 'waiting_for_input': return s.question;
    case 'waiting_for_followup': return `Checking back ${clockTime(s.run_at_ms)}: ${s.instruction}`;
    case 'reviewable': case 'completed': return s.summary;
    case 'cancelled': return s.reason;
    default: return task.details.description;
  }
}

function row(item) {
  const r = node('div', 'row');
  if (fresh.has(item.id)) { r.classList.add('fresh'); fresh.delete(item.id); }
  const role = item.role || ROLE.executive;
  r.append(node('div', `avatar ${role.cls}`, role.initials));
  const main = node('div', 'row-main'), title = node('div', 'row-title');
  title.append(node('strong', undefined, item.title), node('span', 'path', `${role.name} / ${item.source}`));
  main.append(title, node('div', 'summary', item.summary));
  r.append(main, node('span', 'time', item.at ? clockTime(item.at) : ''));
  const dot = node('span', `dot ${item.dot}`); if (item.live) dot.classList.add('pulse');
  r.append(dot); return r;
}

function items() {
  const live = tasks.map(task => ({
    id: task.binding.context.task, title: task.details.title, source: task.details.rationale,
    summary: summaryOf(task), status: task.state.status, at: askedAt(task.binding.context.task), role: roleOf(task),
    live: task.state.status === 'running' && worker.enabled,
  }));
  const known = new Set(live.map(i => i.id));
  return [...pending.filter(p => !known.has(p.id)), ...live].sort((a, b) => (b.at || 0) - (a.at || 0));
}

function render() {
  const all = items(), list = $('#chats');
  list.replaceChildren();
  $('#chat-count').textContent = all.length;
  if (offline) {
    const e = node('div', 'empty'); e.append(node('strong', undefined, 'Desk not connected'), document.createTextNode(offline)); list.append(e);
  } else if (!all.length) {
    const e = node('div', 'empty'); e.append(node('strong', undefined, 'Nothing delegated yet'));
    e.insertAdjacentHTML('beforeend', 'Press <kbd>+</kbd> or <kbd>⌘K</kbd>, ask a question, and get back to what you were doing.');
    list.append(e);
  }
  for (const group of GROUPS) {
    const members = all.filter(i => group.states.includes(i.status));
    if (!members.length) continue;
    const open = !collapsed.has(group.key);
    const head = node('button', 'group-head'); head.type = 'button'; head.setAttribute('aria-expanded', open);
    head.insertAdjacentHTML('beforeend', `<span class="chev">${icon('chevron')}</span>`);
    head.append(node('span', `dot ${group.dot}`), node('span', undefined, group.label), node('span', 'n', members.length));
    head.addEventListener('click', () => { open ? collapsed.add(group.key) : collapsed.delete(group.key); render(); });
    list.append(head);
    if (open) { const rows = node('div', 'rows'); for (const m of members) rows.append(row({...m, dot: group.dot})); list.append(rows); }
  }
  metrics(all);
}

function metrics(all) {
  const count = key => all.filter(i => GROUPS.find(g => g.key === key).states.includes(i.status)).length;
  const needs = count('needs'), working = count('working'), done = count('done');
  const bell = $('#needs-badge'); bell.querySelector('.badge')?.remove();
  if (needs) bell.append(node('span', 'badge', needs));

  const today = all.map(i => i.at).filter(at => at && sameDay(at, Date.now())).sort((a, b) => a - b);
  const ticks = $('#ticks'); ticks.replaceChildren();
  const perHour = Array(24).fill(0); for (const at of today) perHour[new Date(at).getHours()]++;
  const peak = Math.max(...perHour), hour = new Date().getHours();
  perHour.forEach((n, h) => ticks.append(node('span', h === hour && !n ? 'now' : n ? (n === peak ? 'peak' : 'on') : '')));
  if (today.length) {
    const span = Math.max(0, today.at(-1) - today[0]), m = Math.round(span / 60000);
    $('#worked').textContent = `${Math.floor(m / 60)}h ${m % 60}m`;
    $('#worked-meta').textContent = `First chat ${clockTime(today[0])} · last ${clockTime(today.at(-1))}`;
  } else { $('#worked').textContent = '0h 0m'; $('#worked-meta').textContent = 'No chats yet today'; }

  const asked = needs + done, pct = asked ? Math.round(done / asked * 100) : 0;
  $('#donut').style.setProperty('--pct', pct); $('#donut-pct').textContent = `${pct}%`;
  $('#decisions-made').textContent = done; $('#decisions-asked').textContent = `${asked} asked`;
  $('#chats-active').textContent = working + needs; $('#chats-total').textContent = all.length;

  const dock = $('#presence'); dock.replaceChildren();
  if (!working && !needs) { dock.append(node('span', 'idle', 'All quiet')); return; }
  const face = (role, n, tone) => { const a = node('span', `avatar ${role.cls}`, role.initials); a.title = role.name; const c = node('i', tone, n); a.append(c); return a; };
  if (working) { dock.insertAdjacentHTML('beforeend', `<span class="spinner">${icon('spinner')}</span>`); dock.append(face(ROLE.executive, working, 'green')); }
  if (needs) { dock.insertAdjacentHTML('beforeend', `<span class="divider">${icon('decision')}</span>`); dock.append(face(ROLE.executive, needs, 'amber')); }
}

async function refresh() {
  try {
    const snapshot = await api({op: 'snapshot'});
    tasks = snapshot.tasks || []; worker = snapshot.task_worker || {enabled: false}; offline = null;
  } catch (error) { offline = error.message; }
  render();
}

// Quick chat: ask, close immediately, hand off in the background.
const quick = $('#quick'), question = $('#question');
function openQuick(text = '') {
  if (quick.open) return;
  quick.classList.remove('leaving'); question.value = text; quick.showModal(); question.focus(); syncSend();
}
function closeQuick() {
  if (!quick.open) return;
  quick.classList.add('leaving');
  setTimeout(() => { quick.close(); quick.classList.remove('leaving'); }, 170);
}
const syncSend = () => { quick.querySelector('button[type=submit]').disabled = !question.value.trim(); };
question.addEventListener('input', syncSend);
question.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); quick.querySelector('form').requestSubmit(); } });
quick.addEventListener('cancel', e => { e.preventDefault(); closeQuick(); });
quick.addEventListener('click', e => { if (e.target === quick) closeQuick(); });
$('#quick-form').addEventListener('submit', e => { e.preventDefault(); const text = question.value.trim(); if (text) { closeQuick(); delegate(text); } });
$('#ask').addEventListener('click', () => openQuick());
document.addEventListener('keydown', e => { if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); openQuick(); } });

function titleOf(text) {
  const line = text.split('\n').find(l => l.trim()).trim();
  return line.length > 80 ? `${line.slice(0, 79).trimEnd()}…` : line;
}

async function delegate(text) {
  const id = uuid7(), title = titleOf(text);
  const placeholder = {id, title, source: 'Quick chat', summary: 'Handing off…', status: 'running', at: askedAt(id), role: ROLE.executive, live: true};
  pending.push(placeholder); fresh.add(id); render();
  try {
    const task = await api({op: 'tasks', command: {command: 'create', id, role: 'executive', details: {title, rationale: 'Quick chat', description: text}}});
    await api({op: 'tasks', command: {command: 'change', id, revision: task.revision, change: {command: 'start'}}});
    toast(worker.enabled ? 'Delegated. It’s in Working.' : 'Delegated. Queued until a task worker runs.');
  } catch (error) {
    toast(`Couldn’t hand that off: ${error.message}`, 'Edit & retry', () => openQuick(text));
  } finally {
    pending = pending.filter(p => p.id !== id);
    await refresh();
  }
}

let toastTimer;
function toast(message, action, onAction) {
  const t = $('#toast'); t.replaceChildren(node('span', undefined, message));
  if (action) { const b = node('button', undefined, action); b.type = 'button'; b.addEventListener('click', () => { t.classList.remove('show'); onAction(); }); t.append(b); }
  t.classList.add('show'); clearTimeout(toastTimer); toastTimer = setTimeout(() => t.classList.remove('show'), action ? 8000 : 3000);
}

function tick() {
  const now = new Date();
  if (!$('#today-date').classList.contains('focus')) $('#today-date').textContent = now.toLocaleDateString([], {weekday: 'short', month: 'short', day: 'numeric'});
  $('#clock').textContent = now.toLocaleTimeString();
  $('#date-short').textContent = now.toLocaleDateString();
}

paintIcons(); tick(); setInterval(tick, 1000);
refresh(); setInterval(() => { if (!document.hidden) refresh(); }, 5000);
