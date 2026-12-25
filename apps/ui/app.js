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
  close: '<path d="M7 7l10 10M17 7 7 17"/>',
};
const setIcon = (e, name) => { e.replaceChildren(); e.insertAdjacentHTML('afterbegin', `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`); return e; };
const button = (text, action) => { const b = node('button', undefined, text); b.type = 'button'; b.addEventListener('click', action); return b; };

// Access: the desk's private URL carries #token=…; keep it for this tab only.
let token = new URLSearchParams(location.hash.slice(1)).get('token');
if (token) { sessionStorage.setItem('desk-token', token); history.replaceState(null, '', location.pathname); }
token = token || sessionStorage.getItem('desk-token');
// Edge session: a host that signs the browser in at its edge (for example Cloudflare Access) marks the page. No desk token exists then.
if (document.documentElement?.dataset.session === 'edge') token = 'edge';

let chats = [];           // {session, space, parent, origin, kind, title, turns}, most recent first. A space's chat has kind 'space' and holds people's messages; a chat with a parent is a thread its agent started.
let spaces = [];          // {id, name, goal, state, role, can_manage, members} for spaces this member belongs to
let current = null;       // selected session ID; null is an unsaved new chat
let host = {enabled: false};
let pending = null;       // the submission in flight or unconfirmed; retries reuse its IDs
let view = 'inbox', held = null; // held: why the open chat was in the inbox, so reading it does not make it vanish
let member = '', query = '', spacesEnabled = false, owner = false;
let plan = null;          // the owner's last `settings` reply: the model plan the desk host configured and its sign-in state
let sending = false, ready = false, reviewed = null, problem = null, authGeneration = 0;

// Pins and read markers are display state for this browser. They hold IDs only, never message text.
const stored = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch (_) { return fallback; } };
const store = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch (_) { /* display state only */ } };
let folded = stored('chat-folded', []), unfolded = stored('chat-unfolded', []);
let pins = stored('chat-pins', []), seen = stored('chat-seen', null);

function lock() {
  authGeneration++; token = null; sessionStorage.removeItem('desk-token');
  chats = []; spaces = []; current = null; pending = null; $('#dialog').close?.(); $('#dialog').replaceChildren(); sending = false; ready = false; spacesEnabled = false; held = null; reviewed = null; host = {enabled: false}; member = ''; query = '';
  owner = false; plan = null; planLink = null; planProblem = null; planBusy = false; planConfirm = null; planCode = ''; clearTimeout(planTimer);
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
const currentSpace = () => spaceOf(chatOf(current)?.space);
// A space's chat is people talking to each other. Only a message that mentions @agent asks the agent; its reply rides on that message.
const spaceKey = id => `space:${id}`;
const isSpaceChat = chat => chat?.kind === 'space';
// Reads a space's messages after the ones already shown, page by page, again from the first reply still running.
async function spaceTurns(id, known = []) {
  const live = known.findIndex(t => t.state.status === 'running'), turns = live < 0 ? [...known] : known.slice(0, live);
  for (let after = turns.at(-1)?.seq || 0; ;) {
    const page = await api({op: 'space_messages', space: id, after});
    turns.push(...page.messages.map(m => ({request: m.request, sender: m.sender, prompt: m.text, at_ms: m.at_ms, seq: m.seq, mention: !!m.mention, state: m.reply || {status: 'completed'}})));
    if (page.next == null) return turns;
    after = page.next;
  }
}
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
    host = snapshot.foreground || {enabled: false}; member = snapshot.member?.principal || ''; owner = snapshot.member?.owner === true;
    // Only the owner may read or change the model plan; other members never send `settings`.
    if (owner && !plan) await loadPlan();
    // One unreadable chat must not hide the others.
    const loaded = await Promise.all(page.entries.map(({session, space, parent, origin, kind, title}) => api({op: 'conversation', session}).then(r => r.conversation.turns, () => []).then(turns => ({session, space, parent, origin, kind, title, turns}))));
    // A space the member just lost drops out of the list instead of failing the others.
    const shared = await Promise.all((snapshot.spaces || []).map(s => spaceTurns(s.id, chatOf(spaceKey(s.id))?.turns).then(turns => ({session: spaceKey(s.id), space: s.id, kind: 'space', turns}), () => null)));
    if (!token) return;
    spacesEnabled = Array.isArray(snapshot.spaces); spaces = snapshot.spaces || []; chats = [...loaded, ...shared.filter(Boolean)]; sortChats(); ready = true;
    if (current?.startsWith('space:') && !chatOf(current)) current = null; // removed from that space
    if (!seen) { seen = Object.fromEntries(chats.filter(c => c.turns.length).map(c => [c.session, c.turns.at(-1).request])); store('chat-seen', seen); }
    problem = null;
  } catch (error) { problem = error.message; }
  if (!quiet) render(true);
}
async function loadChat(session, space) {
  if (isSpaceChat(chatOf(session))) { const chat = chatOf(session); chat.turns = await spaceTurns(chat.space, chat.turns); sortChats(); return; }
  const result = await api({op: 'conversation', session});
  host = result.host;
  const chat = chatOf(session);
  const {turns} = result.conversation;
  if (chat) chat.turns = turns; else chats.push({session, space, turns});
  sortChats();
}
async function openChat(session) {
  if (pending) return;
  const root = rootOf(chatOf(session));
  if (root !== rootOf(chatOf(current))) held = root ? inboxGroup(root) : null;
  current = session; reviewed = null; problem = null; render(true); $('#message').focus();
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
    if (job.space) {
      // A picked suggestion names the message it answers, so a newer question to the agent makes it stale.
      const answered = job.choice ? chatOf(job.session)?.turns.find(t => t.request === job.answering)?.seq : undefined;
      await api({op: 'space_send', space: job.space, request: job.request, text: job.prompt, ...(answered ? {after: answered} : {})});
      pending = null;
      await loadChat(job.session);
      return;
    }
    if (!job.session) {
      job.review = job.review || await api({op: 'session_new', role: 'executive', previous: null});
      const {session, digest} = job.review;
      await api({op: 'session_create', session, role: 'executive', previous: null, digest});
      job.session = current = session;
    }
    await api({op: 'conversation_send', session: job.session, request: job.request, prompt: job.prompt, after: job.after, acknowledge: job.acknowledge});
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
    // A picked choice is not put back: its card returns, and the box may hold a draft.
    if (!job.choice && !chatOf(job.session)?.turns.some(t => t.request === job.request)) $('#message').value = job.prompt;
  } catch (error) { problem = error.message; }
  render(true);
}
async function stop(turn) {
  const space = isSpaceChat(chatOf(current)) && chatOf(current).space;
  try { await api(space ? {op: 'space_stop', space, request: turn.request} : {op: 'conversation_stop', session: current, request: turn.request}); await loadChat(current); }
  catch (error) { problem = error.message; }
  render();
}

// Agents offer choices in their own words: a reply that ends with a question and a numbered list.
// Turns carry only reply text, so this reads that shape. Anything else stays an ordinary reply.
const plainText = text => text.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*_`]/g, '').trim();
function choicesOf(text) {
  const lines = (text || '').trimEnd().split('\n'), items = [];
  let i = lines.length - 1, more = [];
  for (; i >= 0; i--) {
    const item = lines[i].match(/^ {0,3}(\d+)[.)]\s+(.+)/);
    if (item) { items.unshift({n: Number(item[1]), text: item[2], more}); more = []; }
    else if (/^\s{2,}\S/.test(lines[i])) more = [lines[i].replace(/^\s*(?:[-*+]\s+)?/, ''), ...more];
    else if (lines[i].trim()) break;
  }
  if (more.length || items.length < 2 || items.length > 6 || items.some((item, k) => item.n !== k + 1)) return null;
  const asked = plainText(lines[i] || '').replace(/:$/, '').split(/(?<=[.!])\s+/).at(-1);
  if (!asked.endsWith('?')) return null;
  const options = items.map(({text, more}) => {
    const recommended = /[([]\s*recommended\s*[)\]]/i.test(text), clean = text.replace(/\s*[*_]*[([]\s*recommended\s*[)\]][*_]*/ig, '').trim();
    const [, label, detail = ''] = clean.match(/^\*\*(.+?)\*\*[\s:.–—-]*(.*)$/) || clean.match(/^(.+?)\s+[–—-]\s+(.+)$/) || [, clean];
    return {label: plainText(label), detail: plainText([detail, ...more].join(' ')), recommended};
  });
  return options.every(o => o.label) ? {question: asked, options} : null;
}
const mentionsAgent = text => /(^|\s)@agent\b/i.test(text);
// A space's main chat reaches the agent only through @Agent, so a pick there says it the way a person would.
const addressed = () => currentSpace() && !chatOf(current)?.parent;
// The turn a reply would answer: the last one, or in a space the latest agent exchange, past people's chatter.
function askingTurn() {
  const turns = chatOf(current)?.turns || [];
  if (!addressed()) return turns.at(-1);
  return turns.findLast(t => t.state.answer || t.state.status !== 'completed' || mentionsAgent(t.prompt));
}
// The open chat's offer. A private chat's owner answers it; in a space anyone who may write there can, never a viewer.
function offerOf(blocked) {
  const turn = askingTurn(), space = currentSpace();
  if (blocked || pending || !turn || turn.state.status !== 'completed' || dismissed.includes(`${current}/${turn.request}`)) return null;
  if (space ? space.role === 'viewer' : turn.sender && turn.sender !== member) return null;
  const found = choicesOf(turn.state.answer);
  return found && {...found, session: current, request: turn.request, key: `${current}/${turn.request}`};
}
let dismissed = stored('chat-dismissed', []); // chat/turn IDs only
function dismiss(offer) { dismissed = [...dismissed, offer.key].slice(-200); store('chat-dismissed', dismissed); render(); $('#message').focus(); }
// A pick is a regular reply in the chat it was offered in, sent only while that offer still stands.
// `answering` names the turn it answers, for hosts that refuse a pick once a newer agent exchange exists.
function choose(offer, option) {
  if (pending || current !== offer.session || offerOf(false)?.key !== offer.key) { render(); return; }
  pending = {session: current, space: currentSpace()?.id, thread: !!chatOf(current)?.parent, request: crypto.randomUUID(), prompt: `${addressed() ? '@Agent ' : ''}${option.label}`, choice: true, answering: offer.request, after: lastTurn()?.request || null, acknowledge: null};
  submit();
}
// Replies that only acknowledge, such as "Got it" or "Sure, thanks", say nothing the thread needs. They stay in history.
const perfunctory = text => !text.trim() || (text.length <= 60 && /^(?:(?:ok(?:ay)?|got it|sure|noted|will do|understood|on it|sounds good|thanks|thank you|acknowledged|👍)[\s.!,]*)+$/i.test(plainText(text)));
// A pick shows as one compact line instead of a message bubble.
function pickedLine(turn, label) {
  const line = node('div', `picked${turn.sender && turn.sender !== member ? ' theirs-pick' : ''}`);
  line.append(setIcon(node('span'), 'check'), node('span', undefined, turn.sender && turn.sender !== member ? `${nameOf(turn.sender)} chose ${label}` : label));
  line.title = turn.prompt; return line;
}
function renderChoices(offer) {
  const box = $('#choices'), own = $('#own');
  box.hidden = own.hidden = !offer;
  if (!offer) { box.dataset.offer = ''; return; }
  own.textContent = String(offer.options.length + 1);
  if (box.dataset.offer === offer.key) return; // keep focus and hover while the same offer stays up
  box.dataset.offer = offer.key; box.setAttribute('aria-label', offer.question);
  const head = node('div', 'choices-head');
  head.append(node('div', 'notice-text', offer.question), iconButton('close', 'Dismiss suggestions', () => dismiss(offer)));
  box.replaceChildren(head, ...offer.options.map((option, k) => {
    const b = button('', () => choose(offer, option)), text = node('span', 'choice-text'); b.className = 'option choice';
    text.append(node('span', undefined, option.label)); if (option.detail) text.append(node('span', 'hint', option.detail));
    b.append(node('span', 'n', String(k + 1)), text); if (option.recommended) b.append(node('span', 'rec', 'Recommended'));
    return b;
  }));
}
const UNAVAILABLE = 'The agent did not answer: no model is connected here, it was busy with another reply, or this host does not run agents in spaces. Mention @agent again to retry.';
const REASON = {cancelled: 'You stopped this reply.', failed: 'This reply failed before it finished.', host_restarted: 'The desk restarted before this reply finished.'};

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
  return last.sender && last.sender !== member ? `${nameOf(last.sender)}: ${plain(last.prompt)}` : chat.turns.length > 1 || isSpaceChat(chat) ? `You: ${plain(last.prompt)}` : '';
}
function row(chat, where) {
  const unread = isUnread(chat), space = !chat.parent && spaceOf(chat.space), threads = threadsOf(chat), failed = chat.turns.at(-1)?.state.status === 'interrupted';
  const wrap = node('div', `row${chat.session === current ? ' on' : ''}${unread ? ' new' : ''}`);
  const link = button('', () => openChat(chat.session)); link.className = 'row-link'; link.disabled = !!pending;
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
  const card = button('', () => openChat(thread.session)), text = node('span', 'row-text'); card.className = 'thread-card'; card.disabled = !!pending;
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
      if (main && !pinned.includes(main)) list.append(...row(main));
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
  dialog.dataset.kind = ''; dialog.replaceChildren(head, ...content); if (!dialog.open) dialog.showModal();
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
  openDialog('New space', node('p', 'hint', 'A shared chat for colleagues, like a channel. Members see its whole history. Mention @agent to ask the agent; it answers for everyone. Your private chats stay private.'),
    dialogForm([['name', 'Name', 'Bridge round'], ['goal', 'Goal', 'What are we trying to get done?']], 'Create space', async ({name, goal}) => {
      const made = await api({op: 'space_create', name, goal});
      await loadChats(); $('#dialog').close(); openChat(spaceKey(made.id));
    }));
}
function showSpace(space) {
  const people = node('div', 'people');
  const change = async (principal, role) => { await api({op: 'space_member', space: space.id, principal, role}); await loadChats(); const updated = spaceOf(space.id); if (updated) showSpace(updated); else $('#dialog').close(); };
  for (const {principal, role} of space.members) {
    const line = node('div', 'person'); line.append(avatar(principal), node('span', 'name', nameOf(principal)), node('span', 'hint', principal === space.owner ? 'owner' : role));
    if (space.can_manage && principal !== space.owner) { const remove = button('Remove', () => change(principal, null).catch(error => { remove.title = error.message; })); remove.className = 'plain'; line.append(remove); }
    people.append(line);
  }
  const content = [node('p', 'hint', space.goal), people];
  if (space.can_manage && space.state === 'open') content.push(dialogForm([['principal', 'Add someone', 'Member name']], 'Add to space', ({principal}) => change(principal, 'contributor')));
  openDialog(space.name, ...content);
}

// Model plan: the owner-only `settings`, `settings_sign_in`, `settings_complete` and `settings_sign_out` commands.
// The desk host fixes the provider, model and any relay; the UI shows what the host reports and never picks a plan.
let planLink = null, planProblem = null, planBusy = false, planConfirm = null, planCode = '', planTimer = null;
const PLAN = {chatgpt: 'ChatGPT', codex: 'ChatGPT', claude: 'Claude'};
// How sign-in finishes depends on the host, and the reply shows which:
// device: the hosted Worker's ChatGPT plan gives a code to enter at OpenAI, then finishes when `settings` is polled.
// code: the hosted Worker's Claude plan wants the code Anthropic shows pasted back. Only the hosted vault reports account.state for Claude.
// redirect: the local desk listens on its own computer for the provider's redirect and finishes by itself.
const flowOf = p => p.provider === 'codex' ? 'device' : p.provider === 'claude' && typeof p.account?.state === 'string' ? 'code' : 'redirect';
const planPending = p => p?.sign_in?.state === 'pending' || (flowOf(p) === 'code' && p?.account?.state === 'pending');
function planState(p) {
  if (!p) return ['unknown', planProblem ? 'Status unavailable' : 'Checking…'];
  if (!p.subscription_selected) return host.enabled ? ['ok', 'Uses a key from setup'] : ['off', 'Not using a plan'];
  if (planPending(p)) return ['wait', 'Signing in…'];
  if (p.account?.signed_in === null) return ['unknown', 'Status unknown'];
  if (p.account?.signed_in && p.chat_error) return ['wait', 'Chat did not start'];
  return p.account?.signed_in ? ['ok', 'Connected'] : ['off', 'Not connected'];
}
async function loadPlan() {
  try { setPlan(await api({op: 'settings'})); } catch (error) { planProblem = error.message; }
}
function setPlan(next) {
  const was = plan?.account?.signed_in === true && !planPending(plan);
  // The local desk reports a finished sign-in as `done` until its chat loads the credential; one more request does that.
  // A desk without plan chat keeps `done`, so poll for it only once.
  const done = next.sign_in?.state === 'done' && plan?.sign_in?.state !== 'done';
  plan = next;
  if (next.sign_in?.authorization_url) planLink = next.sign_in.authorization_url;
  if (!planPending(next)) { planLink = null; planCode = ''; }
  planProblem = next.sign_in?.state === 'failed' ? next.sign_in.error : null;
  clearTimeout(planTimer);
  // Polling lets the host finish the sign-in: the hosted device code exchange runs on `settings`.
  if (done || (planPending(next) && flowOf(next) !== 'code'))
    planTimer = setTimeout(() => planCommand('settings'), done ? 0 : Math.max(1000, next.sign_in?.poll_after_ms || 2000));
  // Chat starts only once the host loads the new credential, so read the snapshot again after a change.
  if (was !== (next.account?.signed_in === true && !planPending(next)) && ready) loadChats(true).then(() => render());
}
async function planCommand(op, extra = {}) {
  const generation = authGeneration, quiet = op === 'settings';
  if (!quiet) { planBusy = true; planConfirm = null; planProblem = null; renderPlan(); }
  try { setPlan(await api({op, ...extra})); }
  catch (error) { if (generation === authGeneration) planProblem = error.message; }
  if (generation !== authGeneration) return;
  planBusy = false; renderPlan(); render();
}
function showPlan() { openDialog('Model'); $('#dialog').dataset.kind = 'plan'; renderPlan(); planCommand('settings'); }
function renderPlan() {
  const dialog = $('#dialog');
  if (!dialog.open || dialog.dataset.kind !== 'plan') return;
  const p = plan, [tone, label] = planState(p), name = !p ? 'Model plan' : p.subscription_selected ? `${PLAN[p.provider] || p.provider} plan` : `${p.backend || 'Configured'} backend`;
  const head = dialog.querySelector('.dialog-head'), body = node('div', 'plan');
  const line = node('div', 'plan-state'); line.append(node('span', `led ${tone}`), node('strong', undefined, name), node('span', 'hint', label));
  if (host.model) line.append(node('span', 'hint', `· ${host.model}`));
  body.append(line);
  const say = (text, className = 'hint') => body.append(node('p', className, text));
  const actions = node('div', 'plan-actions'), act = (text, action, primary) => { const b = button(text, action); b.className = primary ? 'primary' : 'secondary'; b.disabled = planBusy; actions.append(b); return b; };
  if (p) {
    const flow = flowOf(p), local = flow === 'redirect', signedIn = p.account?.signed_in;
    if (flow === 'device') say('ChatGPT replies go through a relay that whoever deployed this host runs separately. This page cannot check it. If replies fail after you connect, ask them to check the relay.', 'hint note');
    if (p.warning && flow !== 'device') say(p.warning, 'hint note');
    if (!p.subscription_selected) say(`This desk's chat uses ${p.backend || 'another backend'} with a key from setup, not a plan sign-in. Change that with scripts/setup on the desk's computer, then restart the desk.`);
    else if (planPending(p)) {
      if (flow === 'device') {
        const where = node('p'); inline(where, `Open ${p.sign_in.verification_url} and enter this code:`); body.append(where);
        const code = node('div', 'plan-code'), copy = iconButton('copy', 'Copy code', async () => { try { await navigator.clipboard.writeText(p.sign_in.user_code); setIcon(copy, 'check'); } catch (_) { copy.title = 'Copy failed'; } });
        code.append(node('code', undefined, p.sign_in.user_code), copy); body.append(code, working(`Waiting for ChatGPT… The code expires at ${new Date(p.sign_in.expires_at).toLocaleTimeString([], {hour: '2-digit', minute: '2-digit'})}.`));
        act('Cancel sign-in', () => planCommand('settings_sign_out'));
      } else if (flow === 'code') {
        const steps = node('ol', 'plan-steps');
        const open = node('li'); if (planLink) { const a = node('a', undefined, 'Open the Anthropic sign-in page'); a.href = planLink; a.target = '_blank'; a.rel = 'noopener noreferrer'; open.append(a, document.createTextNode(' and approve access.')); } else open.textContent = 'This sign-in link was opened earlier. If you no longer have it, start again for a new one.';
        steps.append(open, node('li', undefined, 'Copy the code Anthropic shows you.'), node('li', undefined, 'Paste it here.')); body.append(steps);
        const form = node('form', 'dialog-form'), field = node('input'); field.required = true; field.placeholder = 'Paste the code'; field.setAttribute('aria-label', 'Sign-in code'); field.autocomplete = 'off'; field.value = planCode;
        field.addEventListener('input', () => { planCode = field.value; });
        const finish = node('button', 'primary', 'Finish'); finish.type = 'submit'; finish.disabled = planBusy; form.append(field, finish);
        form.addEventListener('submit', e => { e.preventDefault(); planCommand('settings_complete', {code: field.value.trim()}); });
        body.append(form);
        act('Start again', () => planCommand('settings_sign_in')); act('Cancel sign-in', () => planCommand('settings_sign_out'));
      } else {
        const where = node('p'); const a = node('a', undefined, 'Open the sign-in page'); a.href = planLink || '#'; a.target = '_blank'; a.rel = 'noopener noreferrer';
        where.append(a, document.createTextNode(` in a browser on the computer running the desk. ${p.provider === 'claude' ? 'Anthropic' : 'OpenAI'} sends you back to the desk there, and this updates by itself.`)); body.append(where, working('Waiting for sign-in…'));
        say(`Using another computer? Run org-harness-local login${p.provider === 'claude' ? ' claude' : ''} on the desk's computer instead and paste the address the browser ends on. A started sign-in cannot be cancelled here; it expires on its own.`);
      }
    } else if (signedIn === null) {
      say(p.chat_error || p.account?.error?.message || 'The desk cannot confirm the sign-in.', 'status error');
      act('Check again', () => planCommand('settings'), true); act('Sign in again', () => planCommand('settings_sign_in'));
    } else if (planConfirm) {
      say(planConfirm === 'settings_sign_out'
        ? `Chat stops for everyone on this desk until someone connects again.${local ? ' This removes the credential file below for every program that uses it.' : ''}`
        : 'This replaces the current sign-in. Chat stops until you finish the new one.');
      act(planConfirm === 'settings_sign_out' ? 'Disconnect' : 'Reconnect', () => planCommand(planConfirm), true); act('Keep connected', () => { planConfirm = null; renderPlan(); });
    } else if (signedIn) {
      if (p.chat_error) say(p.chat_error, 'status error');
      else if (!host.enabled && !p.chat_waiting) say('Signed in, but this desk was started without chat. Restart it with scripts/desk-chat to use it here.');
      if (p.account?.email) say(`Signed in as ${p.account.email}${p.account.plan ? ` (${p.account.plan})` : ''}.`);
      act('Reconnect', () => { planConfirm = 'settings_sign_in'; renderPlan(); }); act('Disconnect', () => { planConfirm = 'settings_sign_out'; renderPlan(); });
    } else {
      say(flow === 'device' ? 'Connect a ChatGPT plan. You will get a code to enter on OpenAI\'s site.' : flow === 'code' ? 'Connect a Claude plan. You will sign in on Anthropic\'s site and paste back a code.' : `Connect a ${PLAN[p.provider]} plan. Sign-in opens ${PLAN[p.provider] === 'Claude' ? 'Anthropic' : 'OpenAI'}'s site and must finish in a browser on the computer running the desk.`);
      act('Connect', () => planCommand('settings_sign_in'), true);
    }
    if (local && p.subscription_selected) say(`Credential file: ${p.credential_file}`, 'hint small');
  }
  if (planProblem) say(planProblem, 'status error');
  if (actions.children.length) body.append(actions);
  dialog.replaceChildren(head, body);
}
function render(jump = false) {
  const scroll = $('#scroll'), follow = jump || scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 80;
  const chat = chatOf(current), last = lastTurn(), running = isRunning(chat), space = currentSpace();
  markSeen(); renderSidebar(); window.activity?.sync();

  const parent = chat?.parent && rootOf(chat), crumb = $('#crumb');
  $('#title').textContent = chat ? titleOf(chat) : 'New chat';
  crumb.textContent = parent ? titleOf(parent) : space ? 'Spaces' : 'Private'; crumb.disabled = !parent || !!pending; crumb.title = parent ? 'Back to the main chat' : '';
  const faces = $('#members'); faces.hidden = !space; faces.replaceChildren(...(space?.members || []).slice(0, 4).map(m => avatar(m.principal)));
  if (space?.members.length > 4) faces.append(node('span', 'more', `+${space.members.length - 4}`));
  // The owner's model button opens the plan; others see only the model name.
  const model = $('#model'), [tone, label] = planState(plan);
  model.replaceChildren(); model.disabled = !owner; model.className = owner ? 'model-button' : '';
  if (owner) { model.append(node('span', `led ${tone}`), node('span', undefined, tone === 'ok' && host.model ? host.model : label)); model.title = 'Model plan'; }
  else model.textContent = host.enabled && !space ? host.model || '' : '';
  $('#new-chat').disabled = !token || !!pending;
  const pin = $('#pin'), isPinned = pins.includes(current);
  pin.hidden = !chat || !!parent; pin.className = `icon${isPinned ? ' on' : ''}`; pin.title = isPinned ? 'Unpin chat' : 'Pin chat'; pin.setAttribute('aria-pressed', String(isPinned));

  const thread = $('#thread'); thread.replaceChildren(); times = [];
  // Replies stay condensed: no thinking or tool steps, picks as one line, bare acknowledgments hidden.
  let asked = null; // choices from the latest agent answer, to recognise a pick
  for (const turn of chat?.turns || []) {
    const {status, answer, partial, reason} = turn.state;
    const picked = asked?.options.find(o => o.label === turn.prompt.replace(/^@agent\s+/i, '').trim());
    if (answer || status !== 'completed' || mentionsAgent(turn.prompt)) asked = null;
    if (picked) thread.append(pickedLine(turn, picked.label));
    else if (turn.sender && turn.sender !== member) {
      const theirs = node('div', 'theirs'), body = node('div', 'theirs-body');
      body.append(node('div', 'sender', nameOf(turn.sender)), bubble('bubble', turn.prompt), meta(turn.prompt, turn.at_ms)); theirs.append(avatar(turn.sender), body); thread.append(theirs);
    } else thread.append(bubble('mine', turn.prompt), meta(turn.prompt, turn.at_ms, true));
    const shown = status === 'completed' && answer && !perfunctory(answer);
    if (shown) { thread.append(markdown(answer)); asked = choicesOf(answer); }
    if (status === 'running') thread.append(working('Working…'));
    if (status === 'interrupted') {
      thread.append(node('div', 'status error', REASON[reason] || 'This reply did not finish.'));
      if (partial) { const more = node('details', 'partial'); more.append(node('summary', undefined, 'Show what it wrote before stopping'), markdown(partial)); thread.append(more); }
    }
    if (status === 'unavailable') thread.append(node('div', 'status', UNAVAILABLE));
    const started = chat ? threadsOf(chat).filter(c => c.origin === turn.request) : [];
    if (started.length) { const cards = node('div', 'thread-cards'); cards.append(...started.map(threadCard)); thread.append(cards); }
    if (shown) thread.append(meta(answer));
  }
  if (pending && !chat?.turns.some(t => t.request === pending.request)) thread.append(pending.choice ? pickedLine({prompt: pending.prompt}, pending.prompt.replace(/^@agent\s+/i, '')) : bubble('mine', pending.prompt), sending ? working('Sending…') : node('div', 'status', 'Not confirmed'));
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
  else if (space && space.state !== 'open') tell('This space is archived. You can read it, but not write in it.');
  else if (!ready || (running && !space) || sending) { /* the thread already shows progress */ }
  else if (space) blocked = false;
  else if (!host.enabled || (owner && plan?.chat_waiting)) tell('No model is connected, so messages cannot be sent yet.', ...(owner ? [['Connect model', showPlan]] : []));
  else if (host.active && !space) tell('Another chat is still replying.');
  // The hosted Worker sets no per-process message limit, so only a reported 0 blocks sending.
  else if (host.turns_remaining === 0) tell('The message limit is used up. Restart the desk to continue.');
  else if (needsReview) tell('The last reply stopped early, but some work may have been done. Check it before you continue.', ['Continue', () => { reviewed = last.request; render(); }]);
  else blocked = false;
  const offer = offerOf(blocked); renderChoices(offer);

  const typed = !!$('#message').value.trim();
  // In a space, others keep writing while the agent works, so Stop shows only when the box is empty.
  const stops = running && !(space && typed) && space?.role !== 'viewer';
  $('#message').placeholder = parent ? 'Message this thread' : space ? 'Message everyone, or type @agent to ask the agent' : 'Type a message';
  const send = setIcon($('#send'), stops ? 'stop' : 'up');
  send.title = stops ? 'Stop' : 'Send'; send.setAttribute('aria-label', send.title);
  send.disabled = stops ? false : blocked || !typed;
  if (offer) $('#message').placeholder = addressed() ? 'Type your own answer, with @Agent' : 'Type your own answer';
  if (follow) scroll.scrollTop = scroll.scrollHeight;
}

const message = $('#message');
const grow = () => { message.style.height = 'auto'; message.style.height = `${message.scrollHeight}px`; };
message.addEventListener('input', () => { grow(); render(); });
message.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (message.value.trim()) $('#composer').requestSubmit(); } });
// Choices take keys only when focus is on the card, or from an empty box with arrow keys, so typing never picks one.
const choiceButtons = () => [...$('#choices').querySelectorAll('.choice')];
message.addEventListener('keydown', e => {
  if ($('#choices').hidden || e.isComposing) return;
  if (e.key === 'Escape') $('#choices .icon').click();
  else if (e.key === 'ArrowUp' && !message.value) { e.preventDefault(); choiceButtons().at(-1).focus(); }
});
$('#choices').addEventListener('keydown', e => {
  const list = [...choiceButtons(), message], at = list.indexOf(document.activeElement), n = Number(e.key);
  if (e.key === 'Escape') $('#choices .icon').click();
  else if (n >= 1 && n <= list.length) { e.preventDefault(); n === list.length ? message.focus() : list[n - 1].click(); }
  else if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && at >= 0) { e.preventDefault(); list[Math.max(0, at + (e.key === 'ArrowDown' ? 1 : -1))].focus(); }
});
$('#composer').addEventListener('submit', e => {
  e.preventDefault();
  const last = lastTurn();
  if ($('#send').disabled) return;
  const live = chatOf(current)?.turns.find(t => t.state.status === 'running');
  if (live && !(currentSpace() && message.value.trim())) { stop(live); return; }
  if (pending) return;
  pending = {session: current, space: currentSpace()?.id, request: crypto.randomUUID(), prompt: message.value.trim(), after: last?.request || null, acknowledge: last?.state.status === 'interrupted' ? last.request : null};
  message.value = ''; grow(); submit();
});
$('#new-chat').addEventListener('click', () => openChat(null));
for (const name of ['inbox', 'all']) $(`#view-${name}`).addEventListener('click', () => { view = name; query = $('#search').value = ''; $('#search').hidden = true; showSidebar(true); renderSidebar(); });
$('#model').addEventListener('click', showPlan);
$('#members').addEventListener('click', () => { const space = currentSpace(); if (space) showSpace(space); });
$('#crumb').addEventListener('click', () => { const chat = chatOf(current); if (chat?.parent) openChat(chat.parent); });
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
  // Other people write in spaces at any time: follow the open space every second and look for news elsewhere every few seconds.
  const shared = spacesEnabled && ready && !document.hidden && !pending && ticks % 3 === 0;
  const open = isSpaceChat(chatOf(current)) && !document.hidden && !pending;
  if (polling || sending || !token || !(live || host.active || shared || open)) return;
  polling = true;
  // Redraw only on change, so reading, selecting text and scrolling are not disturbed.
  const shape = () => JSON.stringify([chats, spaces, host, problem]), before = shape();
  try {
    if (shared || !(live || open)) await loadChats(true);
    else { if (live) await loadChat(live.session); if (open) await loadChat(current); }
    if (problem === UNREACHABLE) problem = null;
  } catch (error) { problem = error.message; }
  polling = false; if (shape() !== before) render();
}, 1000);
setInterval(() => { for (const [e, at] of times) e.textContent = ago(at); }, 30000);

for (const e of document.querySelectorAll('[data-icon]')) setIcon(e, e.dataset.icon);
// The activity view (activity.js) is separate; it reads through this API and opens chats here.
window.chatApp = {api, markdown, titleOf, chats: () => chats, signedIn: () => !!token, open: openChat,
  where: () => ({session: current, space: chatOf(current)?.space || null})};
if (!token) problem = 'Open a private desk URL to sign in.';
render(); if (token) loadChats();
