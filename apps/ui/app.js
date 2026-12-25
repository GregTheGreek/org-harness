'use strict';
// Basic chat over the desk's conversation API. Rust owns sessions, history, authorization and execution.
const $ = selector => document.querySelector(selector);
const node = (tag, className, text) => { const e = document.createElement(tag); if (className) e.className = className; if (text !== undefined) e.textContent = text; return e; };
const ICONS = {
  inbox: '<path d="M3.5 13.5 6 5.5h12l2.5 8V18a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 18z"/><path d="M3.5 13.5H8l1.5 2.5h5l1.5-2.5h4.5"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  compose: '<path d="M12 4.5H6A1.5 1.5 0 0 0 4.5 6v12A1.5 1.5 0 0 0 6 19.5h12a1.5 1.5 0 0 0 1.5-1.5v-6M18 3.5l2.5 2.5-8 8-3.5 1 1-3.5z"/>',
  panel: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M9.5 4.5v15"/>',
  pin: '<path d="M9 4h6l-.8 6 2.8 3.5H7L9.8 10zM12 13.5V20"/>',
  chats: '<path d="M4 6h4M4 12h4M4 18h4M11 6h9M11 12h9M11 18h9"/>',
  knot: '<ellipse cx="12" cy="8.5" rx="3.4" ry="5.5"/><ellipse cx="12" cy="8.5" rx="3.4" ry="5.5" transform="rotate(120 12 12)"/><ellipse cx="12" cy="8.5" rx="3.4" ry="5.5" transform="rotate(240 12 12)"/>',
  globe: '<circle cx="12" cy="12" r="8.5"/><ellipse cx="12" cy="12" rx="3.8" ry="8.5" transform="rotate(25 12 12)"/><ellipse cx="12" cy="12" rx="8.5" ry="3.6" transform="rotate(-20 12 12)"/>',
  down: '<path d="m7 10 5 5 5-5"/>',
  hand: '<path d="M8 12V6.5a1.5 1.5 0 0 1 3 0V11V5a1.5 1.5 0 0 1 3 0v6V6.5a1.5 1.5 0 0 1 3 0V14a6 6 0 0 1-6 6c-2.5 0-3.7-1-5-3l-2-3.5a1.4 1.4 0 0 1 2.3-1.5z"/>',
  plus: '<path d="M12 5.5v13M5.5 12h13"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  up: '<path d="M12 19V5M6 11l6-6 6 6"/>',
  stop: '<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor"/>',
};
const setIcon = (e, name) => { e.replaceChildren(); e.insertAdjacentHTML('afterbegin', `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`); return e; };
const button = (text, action) => { const b = node('button', undefined, text); b.type = 'button'; b.addEventListener('click', action); return b; };

// Access: the desk's private URL carries #token=…; keep it for this tab only.
let token = new URLSearchParams(location.hash.slice(1)).get('token');
if (token) { sessionStorage.setItem('desk-token', token); history.replaceState(null, '', location.pathname); }
token = token || sessionStorage.getItem('desk-token');
// Edge session: a host that signs the browser in at its edge (for example Cloudflare Access) marks the page. No desk token exists then.
if (document.documentElement?.dataset.session === 'edge') token = 'edge';

let chats = [];           // {session, space, parent, origin, kind, title, turns}, most recent first. A space has one main chat; a chat with a parent is a thread its agent started.
let spaces = [];          // {id, name, goal, role, members}; empty unless the host serves shared spaces
let draftSpace = null;    // space ID that an unsaved new chat belongs to
let current = null;       // selected session ID; null is an unsaved new chat
let host = {enabled: false};
let pending = null;       // the submission in flight or unconfirmed; retries reuse its IDs
let view = 'inbox', held = null; // held: why the open chat was in the inbox, so reading it does not make it vanish
let member = '', query = '', spacesEnabled = false;
let sending = false, ready = false, reviewed = null, problem = null, authGeneration = 0;

// Pins and read markers are display state for this browser. They hold IDs only, never message text.
const stored = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch (_) { return fallback; } };
const store = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch (_) { /* display state only */ } };
let folded = stored('chat-folded', []), unfolded = stored('chat-unfolded', []);
let pins = stored('chat-pins', []), seen = stored('chat-seen', null);

function lock() {
  authGeneration++; token = null; sessionStorage.removeItem('desk-token');
  chats = []; spaces = []; draftSpace = null; current = null; pending = null; $('#dialog').close?.(); $('#dialog').replaceChildren(); sending = false; ready = false; spacesEnabled = false; held = null; reviewed = null; host = {enabled: false}; member = ''; query = '';
  $('#message').value = ''; $('#search').value = ''; problem = 'Access expired. Open a fresh private desk URL.';
  render();
}
const UNREACHABLE = 'The desk is unreachable.';
async function api(op) {
  if (!token) throw new Error('Open a private desk URL to sign in.');
  const generation = authGeneration;
  let response;
  try { response = await fetch('/api', {method: 'POST', headers: {'Content-Type': 'application/json', Authorization: `Bearer ${token}`}, body: JSON.stringify(op)}); }
  catch (_) { throw new Error(UNREACHABLE); }
  if (generation !== authGeneration) throw new Error('Signed out.');
  if (response.status === 401 || response.status === 403) { lock(); throw new Error(problem); }
  const result = await response.json().catch(() => ({}));
  if (generation !== authGeneration) throw new Error('Signed out.');
  if (!response.ok) throw new Error(result.error || `The desk returned ${response.status}.`);
  return result;
}

const chatOf = session => chats.find(c => c.session === session);
const lastTurn = () => chatOf(current)?.turns.at(-1);
const isRunning = chat => !!chat?.turns.some(t => t.state.status === 'running');
const threadsOf = chat => chats.filter(c => c.parent === chat.session).reverse();
const hasLiveThreads = chat => threadsOf(chat).some(isRunning);
const rootOf = chat => chat && (chatOf(chat.parent) || chat);
const spaceOf = id => spaces.find(s => s.id === id);
const currentSpace = () => spaceOf(current ? chatOf(current)?.space : draftSpace);
// In a space, people talk to each other; the agent answers only when it is mentioned.
const AGENT = /(^|\s)@agent\b/i;
const isUnread = chat => !chat.parent && chat.session !== current && chat.turns.length > 0 && !isRunning(chat) && seen?.[chat.session] !== chat.turns.at(-1).request;
// The inbox holds only what wants attention: failed replies and mentions, then new messages, then work in progress.
function inboxGroup(chat) {
  const last = chat.turns.at(-1), unread = isUnread(chat);
  if (!last) return null;
  if (last.state.status === 'interrupted' && last.state.reason !== 'cancelled') return 'needs';
  const fresh = unread ? chat.turns.slice(chat.turns.findIndex(t => t.request === seen?.[chat.session]) + 1) : [];
  if (member && fresh.some(t => t.sender && t.sender !== member && t.prompt.toLowerCase().includes(`@${member.toLowerCase()}`))) return 'needs';
  if (unread) return 'new';
  return isRunning(chat) || hasLiveThreads(chat) ? 'working' : null;
}
function markSeen() {
  const last = lastTurn();
  if (!last || isRunning(chatOf(current)) || document.hidden || seen?.[current] === last.request) return;
  seen = {...seen, [current]: last.request}; store('chat-seen', seen);
}
const titleOf = chat => chat?.title || (!chat?.parent && spaceOf(chat?.space)?.name) || chat?.turns[0]?.prompt.trim().split('\n')[0].slice(0, 80) || 'New chat';
const sortChats = () => chats.sort((a, b) => (b.turns.at(-1)?.at_ms || 0) - (a.turns.at(-1)?.at_ms || 0));

async function loadChats(quiet = false) {
  try {
    const [snapshot, page] = await Promise.all([api({op: 'snapshot'}), api({op: 'sessions'})]);
    host = snapshot.foreground || {enabled: false}; member = snapshot.member?.principal || '';
    // One unreadable chat must not hide the others.
    const loaded = await Promise.all(page.entries.map(({session, space, parent, origin, kind, title}) => api({op: 'conversation', session}).then(r => r.conversation.turns, () => []).then(turns => ({session, space, parent, origin, kind, title, turns}))));
    if (!token) return;
    spacesEnabled = Array.isArray(snapshot.spaces); spaces = snapshot.spaces || []; chats = loaded; sortChats(); ready = true;
    if (!seen) { seen = Object.fromEntries(chats.filter(c => c.turns.length).map(c => [c.session, c.turns.at(-1).request])); store('chat-seen', seen); }
    problem = null;
  } catch (error) { problem = error.message; }
  if (!quiet) render(true);
}
async function loadChat(session, space) {
  const result = await api({op: 'conversation', session});
  host = result.host;
  const chat = chatOf(session);
  const {turns} = result.conversation;
  if (chat) chat.turns = turns; else chats.push({session, space, turns});
  sortChats();
}
async function openChat(session, space = null) {
  if (pending) return;
  const root = rootOf(chatOf(session));
  if (root !== rootOf(chatOf(current))) held = root ? inboxGroup(root) : null;
  current = session; draftSpace = space; reviewed = null; problem = null; render(true); $('#message').focus();
  if (!session) return;
  try { await loadChat(session); } catch (error) { problem = error.message; }
  render(true);
}

// A lost response can hide accepted work, so a retry resends the same session and request IDs.
async function submit() {
  if (!pending || sending) return;
  const job = pending, generation = authGeneration;
  sending = true; problem = null; render(true);
  try {
    if (!job.session) {
      job.review = job.review || await api({op: 'session_new', role: 'executive', previous: null, ...(job.space ? {space: job.space} : {})});
      const {session, digest} = job.review;
      await api({op: 'session_create', session, role: 'executive', previous: null, digest});
      job.session = current = session;
    }
    await api({op: 'conversation_send', session: job.session, request: job.request, prompt: job.prompt, after: job.after, acknowledge: job.acknowledge, ...(job.space ? {mention: job.thread || AGENT.test(job.prompt)} : {})});
    pending = null; reviewed = null;
    await loadChat(job.session, job.space);
  } catch (error) { if (generation === authGeneration) problem = error.message; }
  finally { if (generation === authGeneration) { sending = false; render(true); } }
}
// Check the saved chat before letting the person edit and send again.
async function discard() {
  const job = pending;
  if (!job || sending) return;
  try {
    if (job.session) await loadChat(job.session, job.space);
    pending = null; problem = null;
    if (!chatOf(job.session)?.turns.some(t => t.request === job.request)) $('#message').value = job.prompt;
  } catch (error) { problem = error.message; }
  render(true);
}
async function stop(turn) {
  try { await api({op: 'conversation_stop', session: current, request: turn.request}); await loadChat(current); }
  catch (error) { problem = error.message; }
  render();
}

const REASON = {cancelled: 'You stopped this reply.', failed: 'This reply failed before it finished.', host_restarted: 'The desk restarted before this reply finished.'};
const STAGE = {thinking: 'Thinking…', tool: 'Using a tool…', compacting: 'Condensing the conversation…'};

// Small Markdown subset, built as DOM nodes so model output can never inject markup.
function inline(parent, text) {
  const pattern = /`([^`\n]+)`|\*\*([^*\n]+)\*\*|\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)|(https?:\/\/[^\s<>)]*[^\s<>).,;:!?])/g;
  let from = 0;
  for (const m of text.matchAll(pattern)) {
    if (m.index > from) parent.append(document.createTextNode(text.slice(from, m.index)));
    if (m[1]) parent.append(node('code', undefined, m[1]));
    else if (m[2]) parent.append(node('strong', undefined, m[2]));
    else { const a = node('a', undefined, m[3] || m[5]); a.href = m[4] || m[5]; a.target = '_blank'; a.rel = 'noopener noreferrer'; parent.append(a); }
    from = m.index + m[0].length;
  }
  if (from < text.length) parent.append(document.createTextNode(text.slice(from)));
  return parent;
}
function markdown(text) {
  const root = node('div', 'reply');
  let para = [], list = null, code = null;
  const flush = () => { if (para.length) root.append(inline(node('p'), para.join('\n'))); para = []; };
  for (const line of text.split('\n')) {
    if (code) { if (/^\s*```/.test(line)) { root.append(code.block); code = null; } else { code.lines.push(line); code.body.textContent = code.lines.join('\n'); } continue; }
    if (/^\s*```/.test(line)) { flush(); list = null; code = {block: node('pre'), body: node('code'), lines: []}; code.block.append(code.body); continue; }
    const item = line.match(/^\s*(?:[-*+]|(\d+)[.)])\s+(.*)/), heading = line.match(/^#{1,6}\s+(.*)/);
    if (item) {
      flush(); const tag = item[1] ? 'ol' : 'ul';
      if (list?.tag !== tag) { list = {tag, el: node(tag)}; if (item[1]) list.el.start = Number(item[1]); root.append(list.el); }
      list.el.append(inline(node('li'), item[2])); continue;
    }
    if (!line.trim()) { flush(); continue; }
    list = null;
    if (heading) { flush(); root.append(inline(node('h3'), heading[1])); continue; }
    para.push(line);
  }
  flush(); if (code) root.append(code.block);
  return root;
}

function ago(at) {
  const minutes = Math.floor((Date.now() - at) / 60000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}h ago`;
  return new Date(at).toLocaleDateString([], {month: 'short', day: 'numeric'});
}
let times = [];
function meta(text, at, right) {
  const line = node('div', `meta${right ? ' right' : ''}`), copy = setIcon(button('', async () => {
    try { await navigator.clipboard.writeText(text); setIcon(copy, 'check'); setTimeout(() => setIcon(copy, 'copy'), 1200); } catch (_) { copy.title = 'Copy failed'; }
  }), 'copy');
  copy.className = 'icon'; copy.title = 'Copy'; copy.setAttribute('aria-label', 'Copy message');
  if (at) { const time = node('span', undefined, ago(at)); time.title = new Date(at).toLocaleString(); times.push([time, at]); line.append(time); }
  line.append(copy); return line;
}
const working = text => { const line = node('div', 'status'); line.append(node('span', 'spin'), node('span', undefined, text)); return line; };

const nameOf = principal => principal ? principal[0].toUpperCase() + principal.slice(1) : '';
const hueOf = id => [...id].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7);
const gradient = id => { const hue = hueOf(id); return `linear-gradient(160deg, hsl(${hue} 65% 62%), hsl(${(hue + 50) % 360} 60% 45%))`; };
function avatar(principal) { const a = node('span', 'avatar', nameOf(principal)[0]); a.title = nameOf(principal); a.style.background = gradient(principal); return a; }
// A person's message, with mentions in bold.
function bubble(className, text) {
  const b = node('div', className);
  for (const part of text.split(/(@[a-z][\w-]*)/i)) b.append(/^@[a-z]/i.test(part) ? node('strong', undefined, part) : document.createTextNode(part));
  return b;
}

const toggled = (list, id) => list.includes(id) ? list.filter(x => x !== id) : [...list, id];
const iconButton = (name, label, action) => { const b = setIcon(button('', action), name); b.className = 'icon'; b.title = label; b.setAttribute('aria-label', label); return b; };
const mark = (name, id) => { const e = setIcon(node('span', 'mark'), name); e.style.color = `hsl(${hueOf(id)} 55% 46%)`; return e; };
// One line on where the chat stands.
function latest(chat) {
  const last = chat.turns.at(-1); if (!last) return '';
  const {status, answer} = last.state, plain = text => text.replace(/[*`#]|\[([^\]]*)\]\([^)]*\)/g, '$1').trim().split('\n')[0];
  if (isRunning(chat)) return 'Agent is working…';
  if (status === 'interrupted') return last.state.reason === 'cancelled' ? 'Stopped' : 'Reply failed';
  if (answer) return plain(answer);
  return last.sender && last.sender !== member ? `${nameOf(last.sender)}: ${plain(last.prompt)}` : chat.turns.length > 1 ? `You: ${plain(last.prompt)}` : '';
}
function row(chat, where) {
  const unread = isUnread(chat), space = !chat.parent && spaceOf(chat.space), threads = threadsOf(chat), failed = chat.turns.at(-1)?.state.status === 'interrupted';
  const wrap = node('div', `row${chat.session === current ? ' on' : ''}${unread ? ' new' : ''}`);
  const link = button('', () => openChat(chat.session, chat.space)); link.className = 'row-link'; link.disabled = !!pending;
  if (chat.session === current) link.setAttribute('aria-current', 'true');
  const icon = mark(space ? 'knot' : chat.kind === 'hand' ? 'hand' : 'globe', space ? space.id : chat.session), text = node('span', 'row-text'), detail = [where, latest(chat)].filter(Boolean).join(' · ');
  if (unread) { const d = node('span', 'dot'); d.title = 'Unread'; icon.append(d); }
  text.append(node('span', 'name', titleOf(chat))); if (detail) text.append(node('span', 'detail', detail));
  link.append(icon, text); wrap.append(link);
  if (isRunning(chat)) { const s = node('span', 'spin'); s.title = 'Agent is working'; wrap.append(s); }
  else if (chat.parent) wrap.append(node('span', `state${failed ? ' failed' : ''}`, failed ? 'Failed' : 'Done'));
  if (!threads.length) return [wrap];
  // Threads start open in the full list and closed in the inbox and search.
  const tree = view === 'all' && !query.trim(), open = tree ? !folded.includes(chat.session) : unfolded.includes(chat.session);
  const toggle = button('', () => {
    if (tree) { folded = toggled(folded, chat.session); store('chat-folded', folded); } else { unfolded = toggled(unfolded, chat.session); store('chat-unfolded', unfolded); }
    renderSidebar();
  });
  toggle.className = `threads-toggle${open ? ' open' : ''}`; toggle.title = `${open ? 'Hide' : 'Show'} threads`;
  toggle.setAttribute('aria-expanded', String(open)); toggle.setAttribute('aria-label', `${toggle.title} for ${titleOf(chat)}`);
  toggle.append(node('span', hasLiveThreads(chat) ? 'live' : undefined, String(threads.length)), setIcon(node('span'), 'down')); wrap.append(toggle);
  if (!open) return [wrap];
  const list = node('div', 'tree');
  for (const thread of threads) { const branch = node('div', 'branch'); branch.append(...row(thread)); list.append(branch); }
  return [wrap, list];
}
// Where the main chat started a thread, show it as a card that opens the thread.
function threadCard(thread) {
  const card = button('', () => openChat(thread.session, thread.space)), text = node('span', 'row-text'); card.className = 'thread-card'; card.disabled = !!pending;
  text.append(node('span', 'name', titleOf(thread)), node('span', 'detail', latest(thread)));
  card.append(mark(thread.kind === 'hand' ? 'hand' : 'globe', thread.session), text, isRunning(thread) ? node('span', 'spin') : node('span', 'state', 'Open'));
  return card;
}
function section(title, action) { const head = node('div', 'section'); head.append(node('span', undefined, title), node('span', 'line')); if (action) head.append(action); return head; }

const GROUPS = [['needs', 'Needs you'], ['new', 'New'], ['working', 'Working'], ['open', 'Open']];
function renderInbox(list) {
  const active = rootOf(chatOf(current));
  const placed = chats.filter(c => !c.parent).map(c => [c, c === active ? held || inboxGroup(c) || 'open' : inboxGroup(c)]);
  for (const [key, title] of GROUPS) {
    const members = placed.filter(([, group]) => group === key).map(([c]) => c);
    if (members.length) list.append(section(title), ...members.flatMap(c => row(c)));
  }
  if (ready && !placed.some(([, group]) => group && group !== 'open')) list.append(node('div', 'none', 'You are all caught up.'));
}
function renderAll(list) {
  const roots = chats.filter(c => !c.parent), pinned = roots.filter(c => pins.includes(c.session)), rest = roots.filter(c => !pins.includes(c.session));
  const alone = rest.filter(c => !spaceOf(c.space));
  if (pinned.length) list.append(section('Pinned'), ...pinned.flatMap(c => row(c)));
  if (spacesEnabled) {
    list.append(section('Spaces', iconButton('plus', 'New space', newSpace)));
    for (const space of spaces) {
      const main = roots.find(c => c.space === space.id);
      if (main) { if (!pinned.includes(main)) list.append(...row(main)); continue; }
      const wrap = node('div', `row${!current && draftSpace === space.id ? ' on' : ''}`), link = button('', () => openChat(null, space.id)); link.className = 'row-link'; link.disabled = !!pending;
      link.append(mark('knot', space.id), node('span', 'name', space.name)); wrap.append(link); list.append(wrap);
    }
    if (!spaces.length) list.append(node('div', 'none', 'No spaces yet'));
  }
  const start = iconButton('plus', 'New chat', () => openChat(null)); start.disabled = !token || !!pending;
  list.append(section(spacesEnabled ? 'Independent chats' : 'Chats', start), ...alone.flatMap(c => row(c)));
  if (ready && !alone.length) list.append(node('div', 'none', 'No chats yet'));
}
function renderSidebar() {
  const list = $('#chats'), needle = query.trim().toLowerCase(); list.replaceChildren();
  if (needle) {
    const found = chats.filter(c => [titleOf(c), ...c.turns.flatMap(t => [t.prompt, t.state.answer || ''])].join('\n').toLowerCase().includes(needle));
    list.append(...found.flatMap(c => row(c, c.parent && titleOf(rootOf(c))))); if (!found.length) list.append(node('div', 'none', 'No matches'));
  } else if (view === 'inbox') renderInbox(list); else renderAll(list);
  $('#view-title').textContent = view === 'inbox' ? 'Inbox' : 'All chats';
  for (const name of ['inbox', 'all']) { const tab = $(`#view-${name}`); tab.className = `rail-tab${view === name ? ' on' : ''}`; tab.setAttribute('aria-pressed', String(view === name)); }
  const count = chats.filter(c => ['needs', 'new'].includes(inboxGroup(c))).length;
  $('#unread').hidden = !count; $('#unread').textContent = count || '';
  $('#me').textContent = member.slice(0, 1).toUpperCase(); $('#me').title = member;
}
function openDialog(title, ...content) {
  const dialog = $('#dialog'), close = button('Close', () => dialog.close()); close.className = 'plain';
  const head = node('div', 'dialog-head'); head.append(node('h2', undefined, title), close);
  dialog.replaceChildren(head, ...content); if (!dialog.open) dialog.showModal();
}
function dialogForm(fields, label, save) {
  const form = node('form', 'dialog-form'), error = node('div', 'status error'), inputs = {}; error.setAttribute('role', 'alert');
  for (const [key, text, placeholder] of fields) {
    const wrap = node('label', undefined, text), input = node('input'); input.required = true; input.placeholder = placeholder; inputs[key] = input; wrap.append(input); form.append(wrap);
  }
  const submitButton = node('button', 'primary', label); submitButton.type = 'submit'; form.append(error, submitButton);
  form.addEventListener('submit', async e => {
    e.preventDefault(); submitButton.disabled = true; error.textContent = '';
    try { await save(Object.fromEntries(Object.entries(inputs).map(([key, input]) => [key, input.value.trim()]))); }
    catch (failure) { error.textContent = failure.message; submitButton.disabled = false; }
  });
  return form;
}
function newSpace() {
  openDialog('New space', node('p', 'hint', 'One shared chat where people and the agent work together. Members see all of it, including threads the agent starts. Your private chats stay private.'),
    dialogForm([['name', 'Name', 'Bridge round'], ['goal', 'Goal', 'What are we trying to get done?']], 'Create space', async ({name, goal}) => {
      const made = await api({op: 'space_create', name, goal});
      await loadChats(); $('#dialog').close(); openChat(null, made.id);
    }));
}
function showSpace(space) {
  const people = node('div', 'people');
  for (const {principal, role} of space.members) { const line = node('div', 'person'); line.append(avatar(principal), node('span', 'name', nameOf(principal)), node('span', 'hint', role)); people.append(line); }
  const content = [node('p', 'hint', space.goal), people];
  if (space.role === 'owner') content.push(dialogForm([['principal', 'Add someone', 'Member name']], 'Add to space', async ({principal}) => {
    await api({op: 'space_member', space: space.id, principal, role: 'contributor'});
    await loadChats(); const updated = spaceOf(space.id); if (updated) showSpace(updated);
  }));
  openDialog(space.name, ...content);
}
function render(jump = false) {
  const scroll = $('#scroll'), follow = jump || scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 80;
  const chat = chatOf(current), last = lastTurn(), running = isRunning(chat), space = currentSpace();
  markSeen(); renderSidebar();

  const parent = chat?.parent && rootOf(chat), crumb = $('#crumb');
  $('#title').textContent = chat ? titleOf(chat) : space ? space.name : 'New chat';
  crumb.textContent = parent ? titleOf(parent) : space ? 'Spaces' : 'Private'; crumb.disabled = !parent || !!pending; crumb.title = parent ? 'Back to the main chat' : '';
  const faces = $('#members'); faces.hidden = !space; faces.replaceChildren(...(space?.members || []).slice(0, 4).map(m => avatar(m.principal)));
  if (space?.members.length > 4) faces.append(node('span', 'more', `+${space.members.length - 4}`));
  $('#model').textContent = host.enabled ? host.model || '' : '';
  $('#new-chat').disabled = !token || !!pending;
  const pin = $('#pin'), isPinned = pins.includes(current);
  pin.hidden = !chat || !!parent; pin.className = `icon${isPinned ? ' on' : ''}`; pin.title = isPinned ? 'Unpin chat' : 'Pin chat'; pin.setAttribute('aria-pressed', String(isPinned));

  const thread = $('#thread'); thread.replaceChildren(); times = [];
  for (const turn of chat?.turns || []) {
    const {status, answer, partial, stage, reason} = turn.state, text = answer || partial;
    if (turn.sender && turn.sender !== member) {
      const theirs = node('div', 'theirs'), body = node('div', 'theirs-body');
      body.append(node('div', 'sender', nameOf(turn.sender)), bubble('bubble', turn.prompt), meta(turn.prompt, turn.at_ms)); theirs.append(avatar(turn.sender), body); thread.append(theirs);
    } else thread.append(bubble('mine', turn.prompt), meta(turn.prompt, turn.at_ms, true));
    if (text) thread.append(markdown(text));
    if (status === 'running') thread.append(working(STAGE[stage] || 'Working…'));
    if (status === 'interrupted') thread.append(node('div', 'status error', REASON[reason] || 'This reply did not finish.'));
    const started = chat ? threadsOf(chat).filter(c => c.origin === turn.request) : [];
    if (started.length) { const cards = node('div', 'thread-cards'); cards.append(...started.map(threadCard)); thread.append(cards); }
    if (text && status !== 'running') thread.append(meta(text));
  }
  if (pending && !chat?.turns.some(t => t.request === pending.request)) thread.append(bubble('mine', pending.prompt), sending ? working('Sending…') : node('div', 'status', 'Not confirmed'));
  if (!thread.children.length) {
    const welcome = node('div', 'welcome', space ? space.name : 'What can I help with?');
    if (space) welcome.append(node('p', 'hint', space.goal)); thread.append(welcome);
  }

  const needsReview = last?.state.status === 'interrupted' && reviewed !== last.request;
  const notice = $('#notice'); notice.replaceChildren();
  const tell = (text, ...options) => {
    notice.append(node('div', 'notice-text', text));
    options.forEach(([label, action], i) => { const b = button('', action); b.className = 'option'; b.append(node('span', 'n', String(i + 1)), node('span', undefined, label)); notice.append(b); });
  };
  let blocked = true;
  if (pending && !sending) tell(problem || 'Not confirmed.', ['Retry', submit], ['Edit', discard]);
  else if (problem) tell(problem, ...(token ? [['Reload', () => loadChats()]] : []));
  else if (space?.role === 'viewer') tell('You can read this space, but not write in it.');
  else if (!ready || (running && !space) || sending) { /* the thread already shows progress */ }
  else if (!host.enabled) tell('No model is connected, so messages cannot be sent yet.');
  else if (host.active && !space) tell('Another chat is still replying.');
  else if (!host.turns_remaining) tell('The message limit is used up. Restart the desk to continue.');
  else if (needsReview) tell('The last reply stopped early, but some work may have been done. Check it before you continue.', ['Continue', () => { reviewed = last.request; render(); }]);
  else blocked = false;

  const typed = !!$('#message').value.trim();
  // In a space, others keep writing while the agent works, so Stop shows only when the box is empty.
  const stops = running && !(space && typed) && space?.role !== 'viewer';
  $('#message').placeholder = parent ? 'Message this thread' : space ? 'Message everyone, or type @Agent to ask the agent' : 'Type a message';
  const send = setIcon($('#send'), stops ? 'stop' : 'up');
  send.title = stops ? 'Stop' : 'Send'; send.setAttribute('aria-label', send.title);
  send.disabled = stops ? false : blocked || !typed;
  if (follow) scroll.scrollTop = scroll.scrollHeight;
}

const message = $('#message');
const grow = () => { message.style.height = 'auto'; message.style.height = `${message.scrollHeight}px`; };
message.addEventListener('input', () => { grow(); render(); });
message.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (message.value.trim()) $('#composer').requestSubmit(); } });
$('#composer').addEventListener('submit', e => {
  e.preventDefault();
  const last = lastTurn();
  if ($('#send').disabled) return;
  const live = chatOf(current)?.turns.find(t => t.state.status === 'running');
  if (live && !(currentSpace() && message.value.trim())) { stop(live); return; }
  if (pending) return;
  pending = {session: current, space: currentSpace()?.id, thread: !!chatOf(current)?.parent, request: crypto.randomUUID(), prompt: message.value.trim(), after: last?.request || null, acknowledge: last?.state.status === 'interrupted' ? last.request : null};
  message.value = ''; grow(); submit();
});
$('#new-chat').addEventListener('click', () => openChat(null));
for (const name of ['inbox', 'all']) $(`#view-${name}`).addEventListener('click', () => { view = name; query = $('#search').value = ''; $('#search').hidden = true; showSidebar(true); renderSidebar(); });
$('#members').addEventListener('click', () => { const space = currentSpace(); if (space) showSpace(space); });
$('#crumb').addEventListener('click', () => { const chat = chatOf(current); if (chat?.parent) openChat(chat.parent, chat.space); });
$('#pin').addEventListener('click', () => { pins = pins.includes(current) ? pins.filter(id => id !== current) : [...pins, current]; store('chat-pins', pins); render(); });
const search = $('#search');
search.addEventListener('input', () => { query = search.value; renderSidebar(); });
$('#search-toggle').addEventListener('click', () => { search.hidden = !search.hidden; search.value = query = ''; renderSidebar(); if (!search.hidden) search.focus(); });
const showSidebar = show => { $('#sidebar').hidden = !show; $('#show-side').hidden = show; };
$('#hide-side').addEventListener('click', () => showSidebar(false));
$('#show-side').addEventListener('click', () => showSidebar(true));

// Follow replies while they are written, including in chats that are not open.
let polling = false, ticks = 0;
setInterval(async () => {
  const live = chats.find(isRunning);
  ticks++;
  // Other people and agents write in spaces at any time, so look for their messages and new threads too.
  const shared = spacesEnabled && ready && !document.hidden && !pending && ticks % 3 === 0;
  if (polling || sending || !token || !(live || host.active || shared)) return;
  polling = true;
  // Redraw only on change, so reading, selecting text and scrolling are not disturbed.
  const shape = () => JSON.stringify([chats, spaces, host, problem]), before = shape();
  try {
    if (live && !shared) await loadChat(live.session); else await loadChats(true);
    if (problem === UNREACHABLE) problem = null;
  } catch (error) { problem = error.message; }
  polling = false; if (shape() !== before) render();
}, 1000);
setInterval(() => { for (const [e, at] of times) e.textContent = ago(at); }, 30000);

for (const e of document.querySelectorAll('[data-icon]')) setIcon(e, e.dataset.icon);
if (!token) problem = 'Open a private desk URL to sign in.';
render(); if (token) loadChats();
