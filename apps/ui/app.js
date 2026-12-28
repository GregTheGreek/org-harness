'use strict';
// Basic chat over the server's conversation API. Rust owns sessions, history, authorization and execution.
const $ = selector => document.querySelector(selector);
const node = (tag, className, text) => { const e = document.createElement(tag); if (className) e.className = className; if (text !== undefined) e.textContent = text; return e; };
const ICONS = {
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  compose: '<path d="M12 4.5H6A1.5 1.5 0 0 0 4.5 6v12A1.5 1.5 0 0 0 6 19.5h12a1.5 1.5 0 0 0 1.5-1.5v-6M18 3.5l2.5 2.5-8 8-3.5 1 1-3.5z"/>',
  panel: '<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M9.5 4.5v15"/>',
  pin: '<path d="M9 4h6l-.8 6 2.8 3.5H7L9.8 10zM12 13.5V20"/>',
  chats: '<path d="M4 6h4M4 12h4M4 18h4M11 6h9M11 12h9M11 18h9"/>',
  knot: '<ellipse cx="12" cy="8.5" rx="3.4" ry="5.5"/><ellipse cx="12" cy="8.5" rx="3.4" ry="5.5" transform="rotate(120 12 12)"/><ellipse cx="12" cy="8.5" rx="3.4" ry="5.5" transform="rotate(240 12 12)"/>',
  globe: '<circle cx="12" cy="12" r="8.5"/><ellipse cx="12" cy="12" rx="3.8" ry="8.5" transform="rotate(25 12 12)"/><ellipse cx="12" cy="12" rx="8.5" ry="3.6" transform="rotate(-20 12 12)"/>',
  down: '<path d="m7 10 5 5 5-5"/>',
  plus: '<path d="M12 5.5v13M5.5 12h13"/>',
  copy: '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/><path d="M15.5 8.5v-2a2 2 0 0 0-2-2h-7a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h2"/>',
  fork: '<circle cx="6" cy="5" r="2.5"/><circle cx="6" cy="19" r="2.5"/><circle cx="18" cy="5" r="2.5"/><path d="M6 8v8m12-8c0 6-12 2-12 8"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  up: '<path d="M12 19V5M6 11l6-6 6 6"/>',
  stop: '<rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor"/>',
  close: '<path d="M7 7l10 10M17 7 7 17"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  clip: '<path d="m19.5 11.5-7.4 7.4a4.6 4.6 0 0 1-6.5-6.5l7.8-7.8a3.1 3.1 0 0 1 4.4 4.4l-7.8 7.8a1.5 1.5 0 0 1-2.2-2.2l7.1-7.1"/>',
  robot: '<rect x="5" y="8" width="14" height="11" rx="3"/><path d="M12 8V5M9.5 13v1M14.5 13v1M9.5 16.5h5"/><circle cx="12" cy="4" r="1"/>',
  more: '<circle cx="6" cy="12" r="1.2" fill="currentColor"/><circle cx="12" cy="12" r="1.2" fill="currentColor"/><circle cx="18" cy="12" r="1.2" fill="currentColor"/>',
  bold: '<path d="M7.5 5h5.25a3.25 3.25 0 0 1 0 6.5H7.5zM7.5 11.5h6a3.25 3.25 0 0 1 0 6.5h-6z"/>',
  italic: '<path d="M10.5 5H18M6 19h7.5M14.25 5l-4.5 14"/>',
  code: '<path d="m8.5 7.5-4.5 4.5 4.5 4.5M15.5 7.5l4.5 4.5-4.5 4.5"/>',
  bullets: '<circle cx="5" cy="7" r="1" fill="currentColor"/><circle cx="5" cy="12" r="1" fill="currentColor"/><circle cx="5" cy="17" r="1" fill="currentColor"/><path d="M9.5 7h10M9.5 12h10M9.5 17h10"/>',
  numbers: '<path d="M10 7h9.5M10 12h9.5M10 17h9.5M4 5.5 5.5 4.5v5M3.8 14.3a1.3 1.3 0 1 1 2.2 1L3.8 18h2.6"/>',
  mic: '<path d="M12 3.75a3 3 0 0 0-3 3v5.25a3 3 0 0 0 6 0V6.75a3 3 0 0 0-3-3Z"/><path d="M6 11.25a6 6 0 0 0 12 0M12 17.25v3"/>',
  link: '<path d="M10.5 13.5a3.75 3.75 0 0 0 5.3 0l2.9-2.9a3.75 3.75 0 0 0-5.3-5.3l-.9.9M13.5 10.5a3.75 3.75 0 0 0-5.3 0l-2.9 2.9a3.75 3.75 0 0 0 5.3 5.3l.9-.9"/>',
  archive: '<rect x="4" y="5" width="16" height="4" rx="1"/><path d="M5.5 9v9a1.5 1.5 0 0 0 1.5 1.5h10a1.5 1.5 0 0 0 1.5-1.5V9M10 13h4"/>',
  people: '<circle cx="9" cy="8.5" r="3"/><path d="M3.5 19a5.5 5.5 0 0 1 11 0"/><circle cx="16.5" cy="9.5" r="2.5"/><path d="M16 14.2a4.5 4.5 0 0 1 4.5 4.8"/>',
};
const setIcon = (e, name) => { e.replaceChildren(); e.insertAdjacentHTML('afterbegin', `<svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`); return e; };
const button = (text, action) => { const b = node('button', undefined, text); b.type = 'button'; b.addEventListener('click', action); return b; };

// Access: the server's private URL carries #token=…; keep it for this tab only.
let token = new URLSearchParams(location.hash.slice(1)).get('token');
if (token) { sessionStorage.setItem('remorse-token', token); history.replaceState(null, '', location.pathname + location.search); }
token = token || sessionStorage.getItem('remorse-token');
// Edge session: a host that signs the browser in at its edge (for example Cloudflare Access) marks the page. No local token exists then.
if (document.documentElement?.dataset.session === 'edge') token = 'edge';

let chats = [];           // {session, space, parent, kind, title, archived, turns}, most recent first. A space's chat has kind 'space' and holds people's messages; a chat with a parent is a thread its agent started.
let spaces = [];          // {id, name, goal, state, role, can_manage, members} for spaces this member belongs to
let current = null;       // session ID or Space key; null starts a private Thread
let host = {enabled: false};
let outbox = [];          // messages in flight or unconfirmed, oldest first; a retry reuses each one's IDs
let member = '', query = '', spacesEnabled = false, owner = false;
let names = {}, email = ''; // display names of active members by principal; the hosted Worker adds the member's sign-in email
let plan = null;          // the owner's last `settings` reply: the model plan the server host configured and its sign-in state
let models = null;        // the hosted Worker's {available, roles}: the models its plan serves and the one each role uses
let blank = 0, ready = false, reviewed = null, problem = null, authGeneration = 0;

// Thread URLs name a session. A task ID is only unique inside its scope.
const linkOf = session => location.pathname + (!session ? '' : session.startsWith('space:') ? `?space=${encodeURIComponent(session.slice(6))}` : `?thread=${encodeURIComponent(session)}`);
const LISTS = {spaces: 'Spaces', threads: 'Private threads', heartbeat: 'Heartbeat'};
// On a phone the rail and the sidebar form one drawer over the open page; choosing anything in it closes it.
const phone = matchMedia('(max-width: 640px)');
const listLink = name => `${location.pathname}?view=${name}`;
function linked() {
  const params = new URLSearchParams(location.search), space = params.get('space'), session = params.get('thread');
  return space ? `space:${space}` : session && !session.includes(':') ? session : null;
}
function listed() { const name = new URLSearchParams(location.search).get('view'); return !linked() && Object.hasOwn(LISTS, name || '') ? name : null; }
const showLink = (replace = false) => { const href = listing ? listLink(listing) : linkOf(current); if (location.pathname + location.search !== href) history[replace ? 'replaceState' : 'pushState'](null, '', href); };
let missing = linked();   // the chat or space the address names that is not open: still loading, or unavailable to this member
let listing = listed();   // the list page shown in place of a chat, if any

// Pins and read markers are display state for this browser. They hold IDs only, never message text.
const stored = (key, fallback) => { try { return JSON.parse(localStorage.getItem(key)) ?? fallback; } catch (_) { return fallback; } };
const store = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch (_) { /* display state only */ } };
let unfolded = stored('chat-unfolded', []), closedSections = stored('sections-closed', []);
let pins = stored('chat-pins', []), seen = stored('chat-seen', null);
let archivedOpen = stored('archived-open', false) === true; // a list page's Archived section; closed until a member opens it
// Which side the signed-in member's own messages sit on, per member in this browser: left like everyone else's (default) or right.
let sides = stored('chat-own-side', {});

function lock() {
  authGeneration++; token = null; sessionStorage.removeItem('remorse-token');
  clearDrafts(); chats = []; spaces = []; names = {}; email = ''; current = null; missing = null; listing = null; outbox.forEach(j => release(j.images)); outbox = []; $('#dialog').close?.(); $('#dialog').replaceChildren(); ready = false; spacesEnabled = false; reviewed = null; host = {enabled: false}; member = ''; query = '';
  owner = false; plan = null; planLink = null; planProblem = null; planBusy = false; planConfirm = null; planCode = ''; clearTimeout(planTimer);
  models = openai = null; openaiBusy = false; openaiProblem = null; openaiConfirm = false; clearTimeout(openaiTimer);
  window.heartbeatView?.reset();
  window.decisions?.reset();
  answered.clear();
  window.activity?.reset();
  window.threads?.reset();
  window.memoriesView?.reset();
  window.workflowsView?.reset();
  sessionStorage.removeItem('remorse-page');
  if (!phone.matches) showSidebar(true);
  $('#message').value = ''; $('#search').value = ''; problem = 'Access expired. Open a fresh private sign-in link.';
  render();
}
const UNREACHABLE = 'The server is unreachable.';
async function api(op) {
  if (!token) throw new Error('Open a private sign-in link to sign in.');
  const generation = authGeneration;
  let response;
  try { response = await fetch('/api', {method: 'POST', headers: {'Content-Type': 'application/json', Authorization: `Bearer ${token}`}, body: JSON.stringify(op)}); }
  catch (_) { throw new Error(UNREACHABLE); }
  if (generation !== authGeneration) throw new Error('Signed out.');
  if (response.status === 401 || response.status === 403) { lock(); throw new Error(problem); }
  const result = await response.json().catch(() => ({}));
  if (generation !== authGeneration) throw new Error('Signed out.');
  if (!response.ok) throw new Error(result.error || `The server returned ${response.status}.`);
  if (op.op === 'snapshot') {
    const scope = JSON.stringify(result.records.scope);
    if (sessionScope && scope !== sessionScope) { lock(); throw new Error(problem); }
    sessionScope = scope;
  }
  return result;
}

const chatOf = session => chats.find(c => c.session === session);
const lastTurn = () => chatOf(current)?.turns.at(-1);
// The open chat's messages in the outbox. A new chat's first message stays with the blank chat it was written in.
const outgoing = () => listing || missing ? [] : outbox.filter(job => job.session ? job.session === current : !current && job.blank === blank);
// A space reply is live while its host starts it and while it runs.
const isLive = turn => turn.state.status === 'running' || turn.state.status === 'starting';
const isRunning = chat => !!chat?.turns.some(isLive);
const rootOf = chat => chat && (chatOf(chat.parent) || chat);
const spaceOf = id => spaces.find(s => s.id === id);
const currentSpace = () => isSpaceChat(chatOf(current)) ? spaceOf(chatOf(current).space) : undefined;
// A space's chat is people talking to each other. Only a message that mentions @agent asks the agent; its reply rides on that message.
const spaceKey = id => `space:${id}`;
const isSpaceChat = chat => chat?.kind === 'space';
// Archived chats and spaces leave the sidebar and list under Archived on their list page.
const isArchived = chat => isSpaceChat(chat) ? spaceOf(chat.space)?.state === 'archived' : !!chat?.archived;
// A message the agent is still considering is read again until the agent replies or stays quiet. One it has not read yet
// shows nothing until it does. A mention that came in while the agent was busy waits quietly too, until the reply that answers it.
const SEEN = ['running', 'waiting', 'interrupted'];
const isConsidered = turn => ['considering', 'pending', 'queued'].includes(turn.state.status);
// Reads a space's messages after the ones already shown, page by page, again from the first reply still starting, running or considered.
async function spaceTurns(id, known = []) {
  const live = known.findIndex(t => isLive(t) || isConsidered(t)), turns = live < 0 ? [...known] : known.slice(0, live);
  for (let after = turns.at(-1)?.seq || 0; ;) {
    const page = await api({op: 'space_messages', space: id, after});
    // A message the agent read and left to people stays chatter, marked as read.
    turns.push(...page.messages.map(m => ({request: m.request, sender: m.sender, replySession: m.reply_session, prompt: m.text, images: m.images, at_ms: m.at_ms, seq: m.seq, mention: !!m.mention, state: m.reply?.status === 'considered' ? {status: 'completed', considered: true} : m.reply || {status: 'completed'}})));
    if (page.next == null) return turns;
    after = page.next;
  }
}
const isUnread = chat => chat.kind !== 'task' && chat.session !== current && chat.turns.length > 0 && !isRunning(chat) && seen?.[chat.session] !== chat.turns.at(-1).request;
function markSeen() {
  const last = lastTurn();
  if (!last || isRunning(chatOf(current)) || document.hidden || seen?.[current] === last.request) return;
  seen = {...seen, [current]: last.request}; store('chat-seen', seen);
}
const titleOf = chat => chat?.title || (!chat?.parent && spaceOf(chat?.space)?.name) || chat?.turns[0]?.prompt.trim().split('\n')[0].slice(0, 80) || window.continuations?.title(chat) || (chat?.readError ? 'Thread unavailable' : 'New thread');
const sortChats = () => chats.sort((a, b) => (b.turns.at(-1)?.at_ms || 0) - (a.turns.at(-1)?.at_ms || 0));

async function loadChats(quiet = false) {
  try {
    const [snapshot, page] = await Promise.all([api({op: 'snapshot'}), api({op: 'sessions'})]);
    host = snapshot.foreground || {enabled: false}; member = snapshot.member?.principal || ''; owner = snapshot.member?.owner === true;
    names = snapshot.people || {}; email = snapshot.member?.email || ''; models = snapshot.models || null;
    window.heartbeatView?.identify(snapshot);
    window.decisions?.identify(snapshot);
    // Only the owner may read or change the model plan; other members never send `settings`.
    if (owner && !plan) await loadPlan();
    // One unreadable chat must not hide the others.
    const loaded = await Promise.all(page.entries.map(async ({session, archived, role, digest}) => {
      const result = await api({op: 'conversation', session}).catch(() => null);
      if (!result) return {session, kind: 'private', archived, role, digest, turns: [], readError: true};
      return {session, kind: 'private', archived, role, digest, ...await privateState(session, result)};
    }));
    // A space the member just lost drops out of the list instead of failing the others.
    const shared = await Promise.all((snapshot.spaces || []).map(s => spaceTurns(s.id, chatOf(spaceKey(s.id))?.turns).then(turns => ({session: spaceKey(s.id), space: s.id, kind: 'space', turns}), () => null)));
    if (!token) return;
    spacesEnabled = Array.isArray(snapshot.spaces); spaces = snapshot.spaces || []; chats = [...loaded, ...shared.filter(Boolean), ...chats.filter(c => c.kind === 'task')]; sortChats(); ready = true;
    if (current && !chatOf(current) && !outgoing().some(job => job.sending)) { missing = current; current = null; }
    if (missing && chatOf(missing)) { current = missing; missing = null; reviewed = null; }
    if (!seen) { seen = Object.fromEntries(chats.filter(c => c.turns.length).map(c => [c.session, c.turns.at(-1).request])); store('chat-seen', seen); }
    problem = null;
  } catch (error) { if (token) problem = error.message; }
  if (!quiet) render(true);
}
async function loadChat(session, registration) {
  if (chatOf(session)?.kind === 'task') { await window.threads.load(chatOf(session)); return; }
  if (isSpaceChat(chatOf(session))) { const chat = chatOf(session); chat.turns = await spaceTurns(chat.space, chat.turns); sortChats(); return; }
  await applyPrivate(session, await api({op: 'conversation', session}), registration);
}
async function applyPrivate(session, result, registration) {
  if (result.conversation.binding.session !== session) throw new Error('The reply belongs to another Thread.');
  const update = await privateState(session, result);
  if (!token) return;
  host = result.host;
  const chat = chatOf(session);
  if (registration) Object.assign(update, {role: registration.role, digest: registration.digest, archived: !!registration.archived});
  if (chat) Object.assign(chat, update); else chats.push({session, kind: 'private', ...update});
  sortChats();
}
async function privateState(session, {conversation: {turns, revision, binding}, host}) {
  const checkQueue = !!turns.length && (session === current || session === missing || outbox.some(j => j.session === session && j.queue));
  const [question, queue] = await Promise.all([
    pendingQuestion(session, turns),
    checkQueue ? api({op: 'conversation_queue', session, command: {op: 'list'}}).catch(() => null) : undefined,
  ]);
  const previous = chatOf(session)?.queue;
  const queueError = checkQueue && (!Number.isSafeInteger(queue?.revision) || !Array.isArray(queue?.items));
  return {turns, revision, branch: binding?.branch, recovery: binding?.recovery, attachments: binding?.context?.attachments,
    backend: host?.backend, model: host?.model, readError: false, ...question, continuation: host?.continuation,
    queue: queueError ? null : previous?.revision > queue?.revision ? previous : queue, queueError};
}
const answered = new Set();
async function pendingQuestion(session, turns) {
  const live = turns.find(t => t.state.status === 'running');
  if (models && live) {
    try {
      let after = null;
      do {
        const page = await api({op: 'conversation_question', session, command: {op: 'pending', after}});
        const question = page.pending.find(q => q.ticket.request === live.request && !answered.has(draftKey(session, q.id)));
        if (question) return {question, questionError: false};
        after = page.next;
      } while (after);
    } catch {
      const prior = chatOf(session)?.question;
      return {question: prior?.ticket.request === live.request ? prior : null, questionError: true};
    }
  }
  return {question: null, questionError: false};
}
function questionOf(chat) {
  const question = isSpaceChat(chat) ? chat.turns.find(t => isLive(t) && t.state.question)?.state.question : isRunning(chat) && chat?.question;
  return question && !answered.has(draftKey(chat.session, question.id)) ? question : null;
}
// Everyone sees the question; only the chat's owner, or in a space the contributor who asked the agent, answers it.
const answersQuestion = (chat, question) => !isSpaceChat(chat) || (spaceOf(chat.space)?.role === 'contributor' && chat.turns.find(t => t.request === question.ticket.request)?.sender === member);
function questionAction(chat) {
  if (isArchived(chat)) return;
  const response = outbox.find(j => j.session === chat.session && j.question);
  if (response) return response.sending ? undefined : 'Check answer delivery';
  const question = questionOf(chat);
  if (question && answersQuestion(chat, question)) return 'Needs your answer';
}
// `answer` null cancels: the reply goes on without it.
function answerQuestion(session, question, answer) {
  const chat = chatOf(session);
  if (session !== current || questionOf(chat)?.id !== question.id || !answersQuestion(chat, question) || outgoing().some(j => j.question)) return;
  post({session, space: chat.space, request: question.ticket.request, question: question.id, answer});
}
async function deliverAnswer(job) {
  const {session, space, request, question: id, answer} = job;
  let receipt;
  if (!job.offered) {
    job.offered = true;
    const command = answer === null ? {op: 'cancel', id} : {op: 'answer', id, answer};
    receipt = await api(space ? {op: 'space_question', space, request, command} : {op: 'conversation_question', session, command});
  } else if (space) {
    await loadChat(session);
    if (questionOf(chatOf(session))?.id === id) return true;
    throw new Error('The Space no longer shows this question. Check the reply before continuing.');
  } else {
    receipt = await api({op: 'conversation_question', session, command: {op: 'read', id}});
  }
  if (receipt.id !== id || receipt.ticket?.request !== request) throw new Error('The receipt did not match this question.');
  if (receipt.state.status === 'pending') {
    await loadChat(session);
    return true;
  }
  const confirmed = answer === null ? receipt.state.status === 'cancelled' : receipt.state.status === 'answered' && receipt.state.answer === answer;
  if (!confirmed) throw new Error('The question closed with a different outcome. Check the reply before continuing.');
  const key = draftKey(session, id);
  answered.add(key);
  drafts.delete(key);
  if (draft.key === key) { message.value = ''; grow(); }
  return true;
}
function selectChat(session) {
  if (!session) blank++;
  if (phone.matches) { if (document.body.dataset.page) $('#view-all').click(); showSidebar(false); }
  current = session; missing = null; listing = null; reviewed = null; problem = null; showLink(); render(true);
  if (!phone.matches) $('#message').focus(); // a phone would raise its keyboard over the chat
}
async function openChat(session) {
  selectChat(session);
  if (!session) return;
  try { await loadChat(session); } catch (error) { if (session === current) problem = error.message; }
  render(true);
}

// A message shows in its chat at once and sends in the background, so the rest of the app stays usable meanwhile.
// Messages to one chat go in the order they were written. A lost response can hide accepted work, so a retry
// resends the same session and request IDs.
function post(job) {
  if (!outbox.includes(job)) {
    if (chatOf(job.session)?.kind === 'task') job.task = window.threads.target(chatOf(job.session));
    outbox.push(job);
  }
  if (job.sending || job.editing) return;
  const earlier = outbox.slice(0, outbox.indexOf(job)).filter(j => j.sending && (j.session ? j.session === job.session : j.blank === job.blank && !job.session));
  job.sending = true; job.problem = null;
  job.done = Promise.allSettled(earlier.map(j => j.done)).then(() => deliver(job));
  render(true);
}
async function deliver(job) {
  const generation = authGeneration;
  let sent = false;
  try {
    if (job.question) { sent = await deliverAnswer(job); return; }
    if (job.queue) { sent = await deliverQueued(job); return; }
    if (job.correction) {
      const {session, request, after, prompt} = job;
      if (!job.offered) {
        job.offered = true;
        const receipt = await api(job.revision === undefined ? {op: 'conversation_steer', session, request, after, prompt}
          : {op: 'conversation_promote_now', session, request, after, revision: job.revision});
        if (receipt.request !== request || receipt.after !== after) throw new Error('The correction receipt did not match this reply.');
      }
      await loadChat(session);
      sent = hasCorrection(job);
      if (!sent) job.problem = 'No matching correction receipt yet. Check the reply before sending anything else.';
      return;
    }
    if (Object.hasOwn(job, 'task')) await window.threads.send(chatOf(job.session), job);
    else if (job.space) {
      if (job.choice && !job.sequence) throw new Error('This reply is missing its original message. Refresh the Space.');
      await api({op: 'space_send', space: job.space, request: job.request, text: job.prompt, ...(job.choice ? {after: job.sequence} : {}), ...sentImages(job)});
    } else {
      if (!job.session) {
        job.review = job.review || await api({op: 'session_new', role: 'executive', previous: null});
        const {session, digest} = job.review;
        await api({op: 'session_create', session, role: 'executive', previous: null, digest});
        // The new chat takes the place of the blank one it was written in, in the page and in history.
        if (!current && !listing && !missing && job.blank === blank) { current = session; showLink(true); }
        const key = draftKey(job.blank);
        if (draft.key === key) draft.key = draftKey(session);
        if (drafts.has(key)) {
          const pending = drafts.get(key);
          drafts.delete(key); pending.key = draftKey(session); drafts.set(pending.key, pending);
        }
        job.session = session;
      }
      await window.decisions?.clockReady();
      await api({op: 'conversation_send', session: job.session, request: job.request, prompt: job.prompt, after: job.after, acknowledge: job.acknowledge, ...sentImages(job)});
    }
    sent = true; release(job.images);
    if (job.session === current && !job.space) reviewed = null;
    await loadChat(job.session, job.review);
    if (!isRunning(chatOf(job.session))) window.activity?.load(true);
  } catch (error) { if (generation === authGeneration) { if (sent) problem = error.message; else job.problem = error.message; } }
  finally {
    if (generation === authGeneration) {
      job.sending = false;
      if (sent) outbox = outbox.filter(j => j !== job);
      render(true);
    }
  }
}
// Check the saved chat before letting the person edit and send again.
async function discard(job) {
  if (job.sending || job.editing) return;
  job.editing = true;
  try {
    if (job.queue) await checkQueueChange(job);
    else if (job.session) await loadChat(job.session);
    const chat = chatOf(job.session);
    if (job.queue && job.prompt !== undefined && !chat?.queue) throw new Error('Check the queue before editing this message.');
    outbox = outbox.filter(j => j !== job);
    // A picked choice is not put back: its card returns. A draft in the box stays after the returned text, and its images join the returned ones.
    const editable = job.queue ? job.prompt !== undefined && !queuedReceipt(job)
      : !job.question && !job.choice && !Object.hasOwn(job, 'task') && !job.correction && !chat?.turns.some(t => t.request === job.request);
    if (editable) restoreMessage(job);
    else release(job.images);
  } catch (error) { job.problem = error.message; }
  finally { job.editing = false; }
  render(true);
}
const correctionStatus = {
  retained: 'Saved privately · This reply could not take it',
  uncertain: 'Delivery unknown · Check before continuing',
  accepted: 'Accepted · Model delivery unconfirmed',
  model_input: 'Included in model input',
};
function correctionNote(prompt, status) {
  const note = node('div', status === 'model_input' ? 'correction confirmed' : 'correction');
  note.append(node('div', 'receipt', 'Correction · ' + (correctionStatus[status] || 'Delivery unknown')), document.createTextNode(prompt));
  return note;
}
function hasCorrection(job) {
  return !!chatOf(job.session)?.turns.find(t => t.request === job.after)?.corrections?.some(c => c.request === job.request && c.prompt === job.prompt);
}
function queuedReceipt({session, queue: command}) {
  const chat = chatOf(session), {request, prompt, op} = command;
  const item = chat?.queue?.items.find(m => m.request === request);
  if (op === 'delete') return !!chat?.queue && !item;
  if (op === 'promote') return chat?.turns.some(t => t.request === request);
  return item?.prompt === prompt || chat?.turns.some(t => t.request === request && t.prompt === prompt ||
    t.corrections?.some(c => c.request === request && c.prompt === prompt));
}
async function checkQueueChange(job) {
  await loadChat(job.session);
  if (queuedReceipt(job)) return true;
  if (job.queue.op !== 'delete' && chatOf(job.session)?.queue?.revision > job.queue.revision) await loadChat(job.session);
  return queuedReceipt(job);
}
async function deliverQueued(job) {
  const {session, queue: command} = job;
  if (!job.offered) {
    if (command.op === 'send_next' || command.op === 'promote') await window.decisions?.clockReady();
    job.offered = true;
    await api({op: 'conversation_queue', session, command, ...sentImages(job)});
  }
  if (!await checkQueueChange(job)) throw new Error('No matching update yet. Check the queue and reply before continuing.');
  release(job.images);
  if (command.op === 'promote' && session === current) reviewed = null;
  return true;
}
const generatedTurn = turn => /^(org-(research|action|machine|task)-|subagent-completion:)/.test(turn.request);
function canFollow(chat, turn) {
  return chat?.kind === 'private' && !isArchived(chat) && turn?.state.status === 'running' && !generatedTurn(turn) &&
    !chat.questionError && !questionOf(chat) && !outgoing().length && !problem;
}
function canCorrect(chat, turn) {
  return !!models && canFollow(chat, turn) && !turn.corrections?.some(c => c.status === 'accepted' || c.status === 'uncertain');
}
function canCorrectDraft(chat, turn) {
  return canCorrect(chat, turn) && !draft.images.length && !draft.pending && (draft.reply === undefined || draft.reply === turn.request);
}
function queueDraft(op, session, after, revision) {
  const prompt = message.value.trim(), images = draft.images, chat = chatOf(session);
  if (session !== current || !canFollow(chat, lastTurn()) || after !== lastTurn().request || draft.reply !== after || revision !== chat.queue?.revision) return;
  if (!models && (images.length || op === 'send_next')) return;
  if (!prompt && !images.length || draft.pending || images.length > IMAGE_LIMIT) return;
  const request = crypto.randomUUID();
  stopDictation(); message.value = ''; draft.images = []; draft.error = null; grow();
  post({session, request, prompt, images, queue: {op, request, after, revision, prompt}});
  message.focus();
}
function renderQueue(chat, last, blocked) {
  const panel = $('#queued'), {session, queue} = chat || {};
  if (chat?.kind !== 'private' || !last || missing || listing) {
    panel.replaceChildren(); delete panel.dataset.key; return;
  }
  const pending = outgoing().find(j => j.queue && j.prompt !== undefined);
  const active = isRunning(chat), stopped = last.state.status === 'interrupted';
  const next = queue?.items.filter(m => m.send_next && m.after === last.request) || [];
  const writable = !isArchived(chat) && !outgoing().length && !problem;
  const waiting = !active && !stopped && next.length > 0, steer = canCorrect(chat, last);
  const key = JSON.stringify([session, last.request, last.state.status, queue?.revision, chat.queueError, chat.continuation,
    isArchived(chat), writable, blocked, steer, pending?.request, pending?.sending, pending && queuedReceipt(pending)]);
  if (panel.dataset.key === key) return waiting;
  panel.dataset.key = key; panel.replaceChildren();
  if (chat.queueError) {
    const reload = button('Reload queue', () => openChat(session)); reload.className = 'secondary';
    panel.append(node('span', 'status', 'Could not check queued messages.'), reload);
  }
  for (const item of queue?.items || []) {
    const {prompt, request, after, images} = item, {revision} = queue;
    const row = node('div', 'queued-item'), content = node('div'), actions = node('div', 'queued-actions');
    const position = next.indexOf(item);
    const label = !item.send_next ? 'Saved draft' : position < 0 || stopped || isArchived(chat) || chat.continuation === 'review_required'
      ? 'On hold' : active && position === 0 ? 'Sends next' : 'Queued';
    const order = next.length > 1 && position >= 0 ? ' · ' + (position + 1) + ' of ' + next.length : '';
    const count = images?.length;
    content.append(node('div', 'queued-label', label + order + (count ? ' · ' + count + (count === 1 ? ' image' : ' images') : '')));
    if (prompt) content.append(node('div', 'queued-text', prompt));
    row.append(content);
    const action = (label, job) => {
      const b = button(label, () => {
        if (current !== session || outgoing().length || lastTurn()?.request !== last.request || chatOf(session)?.queue?.revision !== revision) return;
        post({session, request, at: Date.now(), ...job});
      });
      b.className = 'secondary'; actions.append(b);
    };
    if (writable) {
      if (after === last.request && !count && steer)
        action('Use as correction', {correction: true, after, revision, prompt});
      if (!active && !blocked && (!next.length || position === 0))
        action(next.length > 1 ? 'Resume queue' : 'Send now', {queue: {op: 'promote', request, revision, after: last.request, acknowledge: stopped ? last.request : null}});
      action('Remove', {queue: {op: 'delete', request, revision}});
      row.append(actions);
    }
    panel.append(row);
  }
  if (pending && !queuedReceipt(pending)) {
    const row = node('div', 'queued-item'), content = node('div');
    content.append(node('div', 'queued-label', pending.sending ? 'Saving…' : 'Not confirmed'), node('div', 'queued-text', pending.prompt), ...pictures(pending.images.map(i => i.preview)));
    row.append(content); panel.append(row);
  }
  return waiting;
}
async function stop(turn) {
  const session = current, space = isSpaceChat(chatOf(session)) && chatOf(session).space;
  try { await api(space ? {op: 'space_stop', space, request: turn.request} : {op: 'conversation_stop', session, request: turn.request}); await loadChat(session); }
  catch (error) { if (current === session) problem = error.message; }
  render();
}

// Agents offer choices in their own words: a reply that ends with a question and a numbered list.
// Turns carry only reply text, so this reads that shape. Anything else stays an ordinary reply.
const plainText = text => text.replace(/\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/[*_`]/g, '').trim();
// A thread waiting on the reader offers its numbered options even when the line above them is not a question.
function choicesOf(text, asking = false) {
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
  if (!asked.endsWith('?') && !asking) return null;
  const options = items.map(({text, more}) => {
    const recommended = /[([]\s*recommended\s*[)\]]/i.test(text), clean = text.replace(/\s*[*_]*[([]\s*recommended\s*[)\]][*_]*/ig, '').trim();
    const [, label, detail = ''] = clean.match(/^\*\*(.+?)\*\*[\s:.–—-]*(.*)$/) || clean.match(/^(.+?)\s+[–—-]\s+(.+)$/) || [, clean];
    return {label: plainText(label), detail: plainText([detail, ...more].join(' ')), recommended};
  });
  return options.every(o => o.label) ? {question: asked, options} : null;
}
const mentionsAgent = text => /(^|\s)@agent\b/i.test(text);
// A space's parent thread reaches the agent only through @Agent, so a pick there says it the way a person would.
const addressed = () => isSpaceChat(chatOf(current));
// The turn a reply would answer: the last one, or in a space the latest agent exchange, past people's chatter.
function askingTurn() {
  const turns = chatOf(current)?.turns || [];
  if (!addressed()) return turns.at(-1);
  return turns.findLast(t => t.state.answer || t.state.status !== 'completed' || mentionsAgent(t.prompt));
}
// The open chat's offer. A private thread's owner answers it; in a space anyone who may write there can, never a viewer.
function offerOf(blocked) {
  const turn = askingTurn(), space = currentSpace();
  if (blocked || outgoing().length || !turn || turn.state.status !== 'completed' || dismissed.includes(`${current}/${turn.request}`)) return null;
  if (space ? space.role === 'viewer' : turn.sender && turn.sender !== member) return null;
  const chat = chatOf(current), found = !turn.state.suggestions?.length && choicesOf(turn.state.answer, chat?.kind === 'task' && turn === chat.turns.at(-1) && window.threads.asks(chat));
  return found && {...found, session: current, request: turn.request, key: `${current}/${turn.request}`};
}
let dismissed = stored('chat-dismissed', []); // chat/turn IDs only
function dismiss(offer) { dismissed = [...dismissed, offer.key].slice(-200); store('chat-dismissed', dismissed); render(); $('#message').focus(); }
function choose(offer, option) {
  if (current !== offer.session || offerOf(false)?.key !== offer.key) { render(); return; }
  pickReply(current, askingTurn(), option.label);
}
function pickReply(session, turn, text) {
  if (session !== current || outgoing().length || askingTurn()?.request !== turn.request) { render(); return; }
  post({session, blank, space: currentSpace()?.id, request: crypto.randomUUID(), prompt: `${addressed() ? '@Agent ' : ''}${text}`,
    choice: true, answerTo: window.threads.pending(chatOf(session)), sequence: turn.seq, after: turn.request, acknowledge: null, at: Date.now()});
}
// Plain buttons under a reply: suggested replies, or the choices of the agent's question.
function replyButtons(texts, pick) {
  const box = node('div', 'suggestions');
  box.append(...texts.map(text => { const b = button(text, () => pick(text)); b.className = 'secondary'; return b; }));
  return box;
}
// Replies that only acknowledge, such as "Got it" or "Sure, thanks", say nothing the thread needs. They stay in history.
const perfunctory = text => !text.trim() || (text.length <= 60 && /^(?:(?:ok(?:ay)?|got it|sure|noted|will do|understood|on it|sounds good|thanks|thank you|acknowledged|👍)[\s.!,]*)+$/i.test(plainText(text)));
// A pick shows as one compact line instead of the message text.
function pickedLine(prompt, label) {
  const line = node('div', 'picked');
  line.append(setIcon(node('span'), 'check'), node('span', undefined, label));
  line.title = prompt; return line;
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
// Why the agent did not take a mention, as the host recorded it, and what to do next.
const UNAVAILABLE = {
  no_model: () => owner ? 'No model is signed in. Connect a plan with the model button above, then mention @agent again.' : 'No model is signed in. Ask the organization owner to connect a plan.',
  model_unconfirmed: () => 'The host could not confirm the model sign-in. Ask the organization owner to check the model plan.',
  too_long: () => 'The messages since the last reply are too long for one request. Mention @agent again with less.',
  turn_limit: () => 'The agent reached its reply limit on this host. Ask the organization owner to raise it.',
  failed: () => 'The reply failed to start. Mention @agent again; if it repeats, ask the organization owner to check the host logs.',
};
const unavailable = reason => (UNAVAILABLE[reason] || UNAVAILABLE.failed)();
const REASON = {cancelled: 'You stopped this reply.', failed: 'This reply failed before it finished.', host_restarted: 'The server restarted before this reply finished.', budget_exhausted: 'This reply used up its model request budget.', request_too_large: 'The model couldn’t fit this conversation in one request. Try fewer images or less text, or start a new Thread with a short summary.', recovery_required: 'The agent could not recover from an earlier failed reply. Ask the organization owner to check the host logs.'};

// GitHub-flavoured Markdown for chat messages. It builds DOM nodes, so no message can inject markup or raw HTML;
// links open only http(s) and mailto addresses, and remote images show as links instead of loading.
const ESCAPABLE = /[!-/:-@[-`{-~]/, SPACE = /\s/, PUNCT = /[\p{P}\p{S}]/u;
const LINK_TAIL = /^\(\s*(<[^<>\n]*>|(?:[^\s()\\]|\\.|\((?:[^\s()\\]|\\.)*\))*)(?:\s+(?:"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|\((?:[^()\\]|\\.)*\)))?\s*\)/;
function anchor(href) { const a = node('a'); a.href = href; a.target = '_blank'; a.rel = 'noopener noreferrer'; return a; }
// The end of the [label] that opens at i, skipping escapes and code spans, or -1.
function labelEnd(text, i) {
  for (let depth = 0, j = i; j < text.length; j++) {
    if (text[j] === '\\') j++;
    else if (text[j] === '`') { const run = text.slice(j).match(/^`+/)[0], end = text.indexOf(run, j + run.length); if (end > 0) j = end + run.length - 1; }
    else if (text[j] === '[') depth++;
    else if (text[j] === ']' && --depth === 0) return j;
  }
  return -1;
}
// Appends text's inline Markdown to parent: code, emphasis, strikethrough, links and coloured mentions.
function inline(parent, text, inLink = false) {
  const toks = []; let buf = '', i = 0;
  const put = t => { if (buf) toks.push({text: buf}); buf = ''; toks.push(t); };
  while (i < text.length) {
    const c = text[i], rest = text.slice(i), before = text[i - 1] || ' ';
    let m;
    if (c === '\\' && ESCAPABLE.test(text[i + 1] || '')) { buf += text[i + 1]; i += 2; continue; }
    if (c === '\\' && text[i + 1] === '\n') { i++; continue; } // a hard break; the newline already breaks the line
    if (c === '`') {
      const run = rest.match(/^`+/)[0], close = new RegExp(`(?<!\`)${run}(?!\`)`, 'g'); close.lastIndex = i + run.length;
      const end = close.exec(text);
      if (!end) { buf += run; i += run.length; continue; }
      let code = text.slice(i + run.length, end.index).replace(/\n/g, ' ');
      if (/^ .* $/.test(code) && code.trim()) code = code.slice(1, -1);
      put({el: node('code', undefined, code)}); i = end.index + run.length; continue;
    }
    if (!inLink && c === '<' && (m = rest.match(/^<((?:https?:\/\/|mailto:)[^\s<>]+)>/i))) { const a = anchor(m[1]); a.textContent = m[1]; put({el: a}); i += m[0].length; continue; }
    if (!inLink && (c === '[' || (c === '!' && text[i + 1] === '['))) {
      const open = c === '!' ? i + 1 : i, close = labelEnd(text, open), tail = close > 0 && text.slice(close + 1).match(LINK_TAIL);
      if (tail) {
        const label = text.slice(open + 1, close), url = tail[1].replace(/^<|>$/g, '').replace(/\\(.)/g, '$1');
        const href = /^(?:https?:\/\/|mailto:)/i.test(url) ? url : null, target = href ? anchor(href) : document.createDocumentFragment();
        if (c === '!') target.append(label || url); else inline(target, label, true);
        put({el: target}); i = close + 1 + tail[0].length; continue;
      }
    }
    if (!inLink && /[hw]/i.test(c) && !/[\p{L}\p{N}]/u.test(before) && (m = rest.match(/^(?:https?:\/\/|www\.)[^\s<]*[^\s<?!.,:*_~'"]/i))) {
      let url = m[0];
      while (url.endsWith(')') && url.split('(').length < url.split(')').length) url = url.slice(0, -1);
      const a = anchor(/^www\./i.test(url) ? `https://${url}` : url); a.textContent = url; put({el: a}); i += url.length; continue;
    }
    if ((m = rest.match(/^(\*+|_+|~+)/))) {
      const run = m[0], after = text[i + run.length] || ' ';
      const left = !SPACE.test(after) && (!PUNCT.test(after) || SPACE.test(before) || PUNCT.test(before));
      const right = !SPACE.test(before) && (!PUNCT.test(before) || SPACE.test(after) || PUNCT.test(after));
      const open = c === '_' ? left && (!right || PUNCT.test(before)) : left, close = c === '_' ? right && (!left || PUNCT.test(after)) : right;
      const strike = c !== '~' || run.length === 2;
      put({ch: c, n: run.length, open: open && strike, close: close && strike}); i += run.length; continue;
    }
    buf += c; i++;
  }
  if (buf) toks.push({text: buf});
  // Pair delimiter runs into <em>, <strong> and <del>, as CommonMark's emphasis algorithm does.
  for (let k = 0; k < toks.length; k++) {
    const closer = toks[k];
    while (closer.ch && closer.close && closer.n) {
      let j = k - 1;
      for (; j >= 0; j--) {
        const o = toks[j];
        if (o.ch !== closer.ch || !o.open || !o.n) continue;
        if (o.ch === '~' ? o.n === closer.n : !((o.close || closer.open) && (o.n + closer.n) % 3 === 0 && (o.n % 3 || closer.n % 3))) break;
      }
      if (j < 0) break;
      const opener = toks[j], use = closer.ch === '~' ? 2 : opener.n >= 2 && closer.n >= 2 ? 2 : 1;
      const el = node(closer.ch === '~' ? 'del' : use === 2 ? 'strong' : 'em');
      emit(el, toks.splice(j + 1, k - j - 1, {el})); opener.n -= use; closer.n -= use; k = j + 2;
    }
  }
  emit(parent, toks);
  return parent;
}
function emit(parent, toks) {
  for (const t of toks) {
    if (t.el) parent.append(t.el);
    else if (t.ch) parent.append(t.ch.repeat(t.n));
    else inked(parent, t.text, named);
  }
}

const FENCE = /^( {0,3})(`{3,}|~{3,})[ \t]*([^`]*)$/, HEADING = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))??(?:[ \t]+#+)?[ \t]*$/;
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/, SETEXT = /^ {0,3}(=+|-+)[ \t]*$/, QUOTE = /^ {0,3}> ?/;
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])(?:([ \t]+)(.*)|$)/, DELIMITER = /^ {0,3}\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;
// A line that ends a paragraph: a list starts mid-paragraph only with a bullet or "1.", and not when empty.
function interrupts(line) {
  const item = line.match(ITEM);
  return FENCE.test(line) || HEADING.test(line) || RULE.test(line) || QUOTE.test(line) || !!(item?.[4]?.trim() && (!/\d/.test(item[2]) || parseInt(item[2]) === 1));
}
// A table row's cells, split on pipes that are not escaped.
function cells(line) {
  const out = [''];
  for (let s = line.trim().replace(/^\|/, ''), i = 0; i < s.length; i++) {
    if (s[i] === '\\' && s[i + 1] === '|') { out[out.length - 1] += '|'; i++; } else if (s[i] === '|') out.push(''); else out[out.length - 1] += s[i];
  }
  if (out.length > 1 && !out.at(-1).trim()) out.pop();
  return out.map(cell => cell.trim());
}
function codeBlock(text) {
  const box = node('div', 'code'), pre = node('pre');
  pre.append(node('code', undefined, text)); box.append(pre, copyButton(text, 'Copy code', 'code-copy'));
  return box;
}
// Markdown lines as block elements: paragraphs, headings, rules, code, quotes, lists and tables.
function blocks(lines) {
  const out = []; let para = [];
  const flush = () => { if (para.length) out.push(inline(node('p'), para.join('\n'))); para = []; };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]; let m;
    if (!line.trim()) { flush(); continue; }
    if ((m = line.match(FENCE))) {
      flush(); const [, indent, fence] = m, body = [];
      for (i++; i < lines.length && !new RegExp(`^ {0,3}${fence[0]}{${fence.length},}[ \\t]*$`).test(lines[i]); i++) body.push(lines[i].replace(new RegExp(`^ {0,${indent.length}}`), ''));
      out.push(codeBlock(body.join('\n'))); continue;
    }
    if ((m = line.match(HEADING))) { flush(); out.push(inline(node(`h${m[1].length}`), m[2] || '')); continue; }
    if (para.length && (m = line.match(SETEXT))) { out.push(inline(node(m[1][0] === '=' ? 'h1' : 'h2'), para.join('\n'))); para = []; continue; }
    if (RULE.test(line)) { flush(); out.push(node('hr')); continue; }
    if (QUOTE.test(line)) {
      flush(); const inner = [];
      for (; i < lines.length; i++) {
        if (QUOTE.test(lines[i])) inner.push(lines[i].replace(QUOTE, ''));
        else if (lines[i].trim() && inner.at(-1)?.trim() && !interrupts(lines[i])) inner.push(lines[i]); // a lazy continuation
        else break;
      }
      i--; const quote = node('blockquote'); quote.append(...blocks(inner)); out.push(quote); continue;
    }
    const head = cells(line);
    if (line.includes('|') && lines[i + 1]?.includes('|') && DELIMITER.test(lines[i + 1]) && cells(lines[i + 1]).length === head.length) {
      flush();
      const align = cells(lines[i + 1]).map(d => d.endsWith(':') ? (d.startsWith(':') ? 'center' : 'right') : d.startsWith(':') ? 'left' : '');
      const row = (tag, values) => { const tr = node('tr'); tr.append(...align.map((a, k) => { const c = inline(node(tag), values[k] || ''); if (a) c.style.textAlign = a; return c; })); return tr; };
      const table = node('table'), thead = node('thead'), tbody = node('tbody'), wrap = node('div', 'table');
      thead.append(row('th', head));
      for (i += 2; i < lines.length && lines[i].trim() && !interrupts(lines[i]); i++) tbody.append(row('td', cells(lines[i])));
      i--; table.append(thead); if (tbody.children.length) table.append(tbody); wrap.append(table); out.push(wrap); continue;
    }
    if ((m = line.match(ITEM)) && (!para.length || interrupts(line))) {
      flush(); i = list(lines, i, out) - 1; continue;
    }
    para.push(line.trim().replace(/\\$/, ''));
  }
  flush(); return out;
}
// Reads the list that starts at line i into out and returns the line after it. Items hold their own blocks.
function list(lines, i, out) {
  const first = lines[i].match(ITEM), ordered = /\d/.test(first[2]), marker = first[2].at(-1);
  const el = node(ordered ? 'ol' : 'ul'), items = []; let loose = false;
  if (ordered && parseInt(first[2]) !== 1) el.start = parseInt(first[2]);
  while (i < lines.length) {
    const m = lines[i].match(ITEM);
    if (!m || /\d/.test(m[2]) !== ordered || m[2].at(-1) !== marker || RULE.test(lines[i])) break;
    if (items.length && !lines[i - 1].trim()) loose = true;
    const gap = m[3] ? (m[3].length > 4 ? 1 : m[3].length) : 1, width = m[1].length + m[2].length + gap;
    const body = [m[3] ? lines[i].slice(m[1].length + m[2].length + gap) : ''];
    let fenced = !!FENCE.test(body[0]), blank = false;
    for (i++; i < lines.length; i++) {
      const line = lines[i];
      if (!line.trim()) { body.push(''); blank = true; continue; }
      if (line.match(/^ */)[0].length >= width) {
        const inner = line.slice(width);
        if (blank && !fenced && !/^\s/.test(inner) && body.some(l => l.trim())) loose = true;
        if (FENCE.test(inner)) fenced = !fenced;
        body.push(inner); blank = false; continue;
      }
      if (!blank && !fenced && !interrupts(line) && !ITEM.test(line)) { body.push(line); continue; } // a lazy continuation
      break;
    }
    while (body.length && !body.at(-1).trim()) body.pop();
    const li = node('li'), task = body[0].match(/^\[([ xX])\][ \t]+/);
    if (task) body[0] = body[0].slice(task[0].length);
    li.append(...blocks(body)); items.push(li);
    if (task) { const box = node('input'); box.type = 'checkbox'; box.disabled = true; box.checked = task[1] !== ' '; li.className = 'task'; (li.firstChild?.tagName === 'P' ? li.firstChild : li).prepend(box); }
  }
  // A tight list shows its items' paragraphs as bare lines.
  if (!loose) for (const li of items) for (const p of [...li.children].filter(c => c.tagName === 'P')) p.replaceWith(...p.childNodes);
  el.append(...items); out.push(el);
  return i;
}
function markdown(text, className = 'reply') {
  const root = node('div', `md ${className}`);
  root.append(...blocks(text.replace(/\r\n?/g, '\n').split('\n')));
  return root;
}

function ago(at) {
  const minutes = Math.floor((Date.now() - at) / 60000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}h ago`;
  return new Date(at).toLocaleDateString([], {month: 'short', day: 'numeric'});
}
// A message's clock time; older days add the date, and the gutter of a grouped message shows the time alone.
function clock(at, className, short) {
  const date = new Date(at), today = date.toDateString() === new Date().toDateString();
  const text = short ? date.toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'}).replace(/\s?[AP]M$/i, '')
    : today ? date.toLocaleTimeString([], {hour: 'numeric', minute: '2-digit'}) : date.toLocaleString([], {month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit'});
  const time = node('time', className, text); time.dateTime = date.toISOString(); time.title = date.toLocaleString(); return time;
}
function copyButton(text, label = 'Copy message', className = 'copy') {
  const copy = iconButton('copy', label, async () => {
    try { await navigator.clipboard.writeText(text); setIcon(copy, 'check'); setTimeout(() => setIcon(copy, 'copy'), 1200); } catch (_) { copy.title = 'Copy failed'; }
  });
  copy.classList.add(className); return copy;
}
const STAGE = {thinking: 'Thinking…', tool: 'Using a tool…', compacting: 'Compacting the conversation…'};
const working = text => { const line = node('div', 'status'); line.append(node('span', 'spin'), node('span', undefined, text)); return line; };

const nameOf = principal => names[principal] || (principal ? principal[0].toUpperCase() + principal.slice(1) : '');
const hueOf = id => [...id].reduce((n, c) => (n * 31 + c.charCodeAt(0)) % 360, 7);
const gradient = id => { const hue = hueOf(id); return `linear-gradient(160deg, hsl(${hue} 65% 62%), hsl(${(hue + 50) % 360} 60% 45%))`; };
function avatar(principal) {
  if (principal === 'agent') { const a = setIcon(node('span', 'avatar agent'), 'robot'); a.title = 'Agent'; return a; }
  const a = node('span', 'avatar', nameOf(principal)[0]); a.title = nameOf(principal); a.style.background = gradient(principal); return a;
}
// Mentions name principals; a member who chose a name shows by that name.
const named = text => text.replace(/@([a-z][\w-]*)/gi, (mention, principal) => Object.hasOwn(names, principal) ? `@${names[principal]}` : mention);
// A mention names the agent or a known member; other @words stay plain text.
const mentionable = principal => { const p = principal.toLowerCase(); return p === 'agent' || p === member.toLowerCase() || Object.keys(names).some(k => k.toLowerCase() === p) || spaces.some(s => s.members?.some(m => m.principal.toLowerCase() === p)); };
// Fills an element with text, colouring each mention; show turns a mention into what the reader sees.
function inked(e, text, show = part => part) {
  for (const part of text.split(/(?<=^|\s)(@[a-z][\w-]*)/i)) {
    if (!/^@[a-z]/i.test(part) || !mentionable(part.slice(1))) { e.append(document.createTextNode(part)); continue; }
    const at = node('span', `at${part.slice(1).toLowerCase() === member.toLowerCase() ? ' me' : ''}`, show(part));
    if (at.textContent !== part) at.title = part;
    e.append(at);
  }
  return e;
}
// A person's message, in Markdown like a reply, with mentions coloured and a mention of the reader in bold.
const messageText = text => markdown(text, 'msg-text');
// A message's text, which an image-only message does not have, or its pick.
const said = (prompt, picked) => picked ? [pickedLine(prompt, picked.label)] : prompt.trim() ? [messageText(prompt)] : [];
// A message's images, by URL. Each opens full size.
function pictures(urls) {
  if (!urls?.length) return [];
  const strip = node('div', 'msg-images');
  for (const url of urls) {
    const open = button('', () => viewImage(url)), img = node('img'); open.className = 'msg-image'; open.setAttribute('aria-label', 'Open image');
    img.src = url; img.alt = ''; open.append(img); strip.append(open);
  }
  return [strip];
}
const imageUrls = (chat, ids) => ids?.map(id => isSpaceChat(chat) ? `/images/space/${encodeURIComponent(chat.space)}/${id}` : chat.kind === 'task' ? `/images/thread/${encodeURIComponent(chat.session)}/${id}` : `/images/chat/${encodeURIComponent(chat.session)}/${id}`);
function viewImage(url) {
  const dialog = $('#dialog'), img = node('img'); img.src = url; img.alt = '';
  dialog.dataset.kind = 'image'; dialog.replaceChildren(img); if (!dialog.open) dialog.showModal();
}
$('#dialog').addEventListener('click', e => { if (e.currentTarget.dataset.kind === 'image') e.currentTarget.close(); });

// Images for the next message. The host takes up to four of at most 256 KB each (Host.imagePolicy), so a larger one is
// redrawn as JPEG at no more than 1568 px on its long edge, the most detail either model reads, then smaller until it fits.
// `url` is the data URL sent; `preview` is a blob URL that shows it until the message is sent.
const IMAGE_LIMIT = 4, IMAGE_BYTES = 256 * 1024, IMAGE_EDGE = 1568, IMAGE_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
const drafts = new Map();
const emptyDraft = key => ({key, text: '', images: [], pending: 0, error: null});
let draft = emptyDraft(null), sessionScope = null, stopDictation = () => {};
const draftKey = (session, question) => JSON.stringify([session, question]);
function clearDrafts() {
  stopDictation();
  for (const saved of drafts.values()) release(saved.images);
  drafts.clear(); release(draft.images); draft = emptyDraft(null); sessionScope = null;
}
function selectDraft(question) {
  const key = !token || listing || missing ? null : draftKey(current ?? (outgoing().length ? blank : null), question?.id);
  if (key === draft.key) return;
  stopDictation();
  draft.text = message.value;
  if (draft.key && (draft.text || draft.images.length || draft.pending || draft.error)) drafts.set(draft.key, draft);
  draft = drafts.get(key) || emptyDraft(key);
  drafts.delete(key);
  message.value = draft.text; grow();
}
function restoreMessage(job) {
  const key = draftKey(job.session);
  const target = key === draft.key ? draft : drafts.get(key) || emptyDraft(key);
  const text = target === draft ? message.value : target.text;
  if (job.queue) target.reply = job.queue.after;
  target.text = [job.prompt, text].filter(Boolean).join('\n');
  target.images = [...(job.images || []), ...target.images];
  if (target === draft) { message.value = target.text; grow(); }
  else drafts.set(key, target);
}
const sentImages = job => job.images?.length ? {images: job.images.map(i => i.url)} : {};
const release = images => images?.forEach(i => URL.revokeObjectURL(i.preview));
const dataUrlOf = blob => new Promise((resolve, reject) => { const r = new FileReader(); r.onload = () => resolve(r.result); r.onerror = () => reject(r.error); r.readAsDataURL(blob); });
async function shrink(file) {
  const bitmap = await createImageBitmap(file);
  try {
    let scale = Math.min(1, IMAGE_EDGE / Math.max(bitmap.width, bitmap.height));
    if (file.size <= IMAGE_BYTES && scale === 1) return file;
    const canvas = node('canvas'), g = canvas.getContext('2d');
    for (let step = 0; step < 6; step++, scale *= 0.75) {
      canvas.width = Math.max(1, Math.round(bitmap.width * scale)); canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      g.fillStyle = '#FFFFFF'; g.fillRect(0, 0, canvas.width, canvas.height); g.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      for (const quality of [0.85, 0.7]) {
        const blob = await new Promise(resolve => canvas.toBlob(resolve, 'image/jpeg', quality));
        if (blob && blob.size <= IMAGE_BYTES) return blob;
      }
    }
    throw new Error('Image too large');
  } finally { bitmap.close(); }
}
// Adds the image files among `files`; false when there are none, so a paste or drop of anything else goes on as usual.
function attachFiles(files) {
  const images = [...files].filter(f => f.type.startsWith('image/'));
  if (!images.length) return false;
  const target = draft, generation = authGeneration;
  target.error = null;
  const room = IMAGE_LIMIT - target.images.length - target.pending;
  if (images.length > room) target.error = `Attach up to ${IMAGE_LIMIT} images.`;
  const chosen = images.slice(0, Math.max(0, room));
  target.pending += chosen.length;
  (async () => {
    for (const file of chosen) {
      try {
        if (!IMAGE_TYPES.includes(file.type)) throw new Error('Unsupported type');
        const blob = await shrink(file), url = await dataUrlOf(blob);
        if (generation !== authGeneration) return;
        target.images.push({url, preview: URL.createObjectURL(blob)});
      } catch (_) { target.error = 'Images must be PNG, JPEG, GIF or WebP.'; }
      target.pending--;
      if (target === draft) render();
    }
  })();
  render();
  return true;
}
function renderAttached(enabled) {
  const strip = $('#attached'), attached = draft.images, key = attached.map(i => i.preview).join(' ');
  for (const control of [$('#attach'), ...$('#format').children]) control.disabled = !enabled;
  strip.hidden = !attached.length;
  if (strip.dataset.key === key) return;
  strip.dataset.key = key;
  strip.replaceChildren(...attached.map(image => {
    const thumb = node('div', 'thumb'), img = node('img'); img.src = image.preview; img.alt = '';
    const remove = iconButton('close', 'Remove image', () => { draft.images = draft.images.filter(i => i !== image); release([image]); draft.error = null; render(); message.focus(); });
    thumb.append(img, remove);
    return thumb;
  }));
}

const toggled = (list, id) => list.includes(id) ? list.filter(x => x !== id) : [...list, id];
const iconButton = (name, label, action) => { const b = setIcon(button('', action), name); b.className = 'icon'; b.title = label; b.setAttribute('aria-label', label); return b; };
const mark = (name, id) => { const e = setIcon(node('span', 'mark'), name); e.style.color = `hsl(${hueOf(id)} 55% 46%)`; return e; };
// One line on where the chat stands.
function latest(chat, action = questionAction(chat)) {
  const last = chat.turns.at(-1); if (!last) return '';
  const {status, answer} = last.state, plain = text => text.replace(/[*`#]|\[([^\]]*)\]\([^)]*\)/g, '$1').trim().split('\n')[0];
  if (action) return action;
  if (questionOf(chat)) return 'Waiting for an answer';
  if (isRunning(chat)) return 'Agent is working…';
  if (status === 'waiting') return plain(last.state.question);
  if (status === 'interrupted') return last.state.reason === 'cancelled' ? 'Stopped' : 'Reply failed';
  if (answer) return plain(answer);
  const said = last.prompt.trim() ? named(plain(last.prompt)) : 'Image';
  return last.sender && last.sender !== member ? `${nameOf(last.sender)}: ${said}` : chat.turns.length > 1 || isSpaceChat(chat) ? `You: ${said}` : '';
}
function row(chat, where, compact = false) {
  const unread = isUnread(chat), space = isSpaceChat(chat) && spaceOf(chat.space), failed = chat.turns.at(-1)?.state.status === 'interrupted';
  const wrap = node('div', `row${chat.session === current ? ' on' : ''}${unread ? ' new' : ''}`);
  const link = button('', () => openChat(chat.session)); link.className = 'row-link';
  if (chat.session === current) link.setAttribute('aria-current', 'true');
  const action = questionAction(chat);
  const icon = mark(space ? 'knot' : 'globe', space ? space.id : chat.session), text = node('span', 'row-text'), detail = [where, latest(chat, action)].filter(Boolean).join(' · ');
  if (unread) { const d = node('span', 'dot'); d.title = 'Unread'; icon.append(d); }
  text.append(node('span', 'name', titleOf(chat))); if (detail) text.append(node('span', 'detail', detail));
  link.append(icon, text); wrap.append(link);
  // A private parent thread shows an archive button at its top right on hover or keyboard focus; the More menu still has it too.
  if (!space && !isArchived(chat) && manageable(chat)) {
    const archive = iconButton('archive', 'Archive', e => { e.stopPropagation(); setArchived(chat, true); });
    archive.classList.add('row-archive'); archive.setAttribute('aria-label', 'Archive thread'); wrap.append(archive);
  }
  if (action && !unread) wrap.append(node('span', 'dot'));
  else if (isRunning(chat) && !questionOf(chat)) { const s = node('span', 'spin'); s.title = 'Agent is working'; wrap.append(s); }
  else if (chat.parent) wrap.append(node('span', `state${failed ? ' failed' : ''}`, failed ? 'Failed' : 'Done'));
  if (compact || query.trim()) return [wrap];
  const tasks = window.threads?.rowsFor(chat);
  if (!tasks?.rows.length) return [wrap];
  const open = unfolded.includes(chat.session);
  const toggle = button('', () => {
    unfolded = toggled(unfolded, chat.session);
    store('chat-unfolded', unfolded);
    renderSidebar();
  });
  toggle.className = `threads-toggle${open ? ' open' : ''}`; toggle.title = `${open ? 'Hide' : 'Show'} threads`;
  toggle.setAttribute('aria-expanded', String(open)); toggle.setAttribute('aria-label', `${toggle.title} for ${titleOf(chat)}`);
  toggle.append(node('span', tasks.live ? 'live' : undefined, String(tasks.rows.length)), setIcon(node('span'), 'down')); wrap.append(toggle);
  if (!open) return [wrap];
  const list = node('div', 'tree');
  for (const task of tasks.rows) { const branch = node('div', 'branch'); branch.append(task); list.append(branch); }
  return [wrap, list];
}
function threadCard(thread) {
  const card = appLink(node('a', 'thread-card'), linkOf(thread.session)), text = node('span', 'row-text');
  text.append(node('span', 'name', titleOf(thread)), node('span', 'detail', latest(thread)));
  card.append(isSpaceChat(thread) ? mark('knot', thread.space) : mark('globe', thread.session), text, isRunning(thread) ? node('span', 'spin') : node('span', 'state', 'Open'));
  return card;
}
// A plain click on an app link navigates in place; a modified or middle click, or the context menu, opens it the browser's way.
function appLink(a, href) {
  a.href = href;
  a.addEventListener('click', e => { if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return; e.preventDefault(); navigate(a.getAttribute('href')); });
  return a;
}
// A section's title opens and closes it, as in Amp. Closed, it keeps its title with a dot for work running in it,
// a dot for unread chats and how many chats it holds.
function sideSection(title, items, action, tasks = false) {
  const open = !closedSections.includes(title), head = node('div', `section${open ? '' : ' closed'}`);
  const toggle = button('', () => { closedSections = toggled(closedSections, title); store('sections-closed', closedSections); renderSidebar(); });
  toggle.className = 'section-toggle'; toggle.setAttribute('aria-expanded', String(open)); toggle.append(node('span', undefined, title));
  if (!open && items.some(c => tasks ? window.activity.statusOf(c)[0] === 'run' : isRunning(c) || window.threads?.live(c))) { const d = node('span', 'sum-dot running'); d.title = 'Agent is working'; toggle.append(d); }
  if (!open && !tasks && items.some(isUnread)) { const d = node('span', 'sum-dot unread'); d.title = 'Unread'; toggle.append(d); }
  head.append(toggle, node('span', 'line'));
  if (!open && items.length) head.append(node('span', 'count', String(items.length)));
  if (action) head.append(action);
  return {head, open};
}
function section(title, action) { const head = node('div', 'section'); head.append(node('span', undefined, title), node('span', 'line')); if (action) head.append(action); return head; }
function addSection(list, title, items, action, empty) {
  const {head, open} = sideSection(title, items, action); list.append(head);
  if (!open) return;
  list.append(...items.flatMap(c => row(c)));
  if (empty && !items.length) list.append(node('div', 'none', empty));
}

// Only show questions the current member can resolve.
let needOnly = false;
function renderAll(list) {
  if (ready && token && window.heartbeatView) list.append(window.heartbeatView.entry());
  const need = window.threads?.needing() || [];
  for (const chat of chats) if (questionAction(chat))
    need.push(...row(chat, window.heartbeatView?.discussion(chat) ? 'Heartbeat' : '', true));
  if (needOnly && !need.length) needOnly = false;
  if (need.length) {
    const chip = button('', () => { needOnly = !needOnly; renderSidebar(); }); chip.className = `need-chip${needOnly ? ' on' : ''}`;
    chip.setAttribute('aria-pressed', String(needOnly)); chip.append(node('span', 'n', String(need.length)), document.createTextNode(' Need you'));
    list.append(chip);
    if (needOnly) { list.append(...need); return; }
  }
  const roots = chats.filter(c => !isArchived(c) && c.kind !== 'task' && (!window.heartbeatView?.discussion(c) || pins.includes(c.session))), pinned = roots.filter(c => pins.includes(c.session)), rest = roots.filter(c => !pins.includes(c.session));
  const alone = rest.filter(c => !spaceOf(c.space)), open = spaces.filter(s => s.state !== 'archived');
  if (pinned.length) addSection(list, 'Pinned', pinned);
  if (spacesEnabled) {
    const mains = open.map(space => roots.find(c => c.space === space.id)).filter(main => main && !pinned.includes(main));
    addSection(list, 'Spaces', mains, iconButton('plus', 'New space', newSpace), open.length ? '' : 'No spaces yet');
  }
  const start = iconButton('plus', 'New thread', () => openChat(null)); start.disabled = !token;
  const tracked = window.threads?.standalone() || [];
  addSection(list, spacesEnabled ? 'Private threads' : 'Threads', alone, start, ready && !tracked.length ? 'No threads yet' : '');
  if (tracked.length) {
    const section = sideSection('Tracked tasks', tracked, null, true);
    list.append(section.head);
    if (section.open) for (const task of tracked) list.append(window.threads.sideRow(task));
  }
}
function renderSidebar() {
  const list = $('#chats'), needle = query.trim().toLowerCase(); list.replaceChildren();
  if (needle) {
    const found = chats.filter(c => [titleOf(c), ...c.turns.flatMap(t => [t.prompt, t.state.answer || ''])].join('\n').toLowerCase().includes(needle));
    list.append(...found.flatMap(c => row(c, c.parent && titleOf(rootOf(c)))));
    for (const task of window.threads?.standalone() || [])
      if (!chatOf(task.session) && task.details.title.toLowerCase().includes(needle)) list.append(window.threads.sideRow(task));
    if (!list.children.length) list.append(node('div', 'none', 'No matches'));
  } else renderAll(list);
  $('#me').textContent = nameOf(member).slice(0, 1).toUpperCase(); $('#me').title = nameOf(member); $('#me').disabled = !member;
  $('#view-team').hidden = !owner;
}
function openDialog(title, ...content) {
  const dialog = $('#dialog'), close = button('Close', () => dialog.close()); close.className = 'plain';
  const head = node('div', 'dialog-head'); head.append(node('h2', undefined, title), close);
  dialog.dataset.kind = ''; dialog.replaceChildren(head, ...content); if (!dialog.open) dialog.showModal();
  // A dialog that asks for input starts in its first field (New space's name, Share's member name), not on Close.
  dialog.querySelector('.dialog-form input:not([readonly])')?.focus();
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
// Teammates: owner only. The host reports the first and last UTC day each configured teammate signed in, or null.
const today = () => new Date().toISOString().slice(0, 10);
function seenLabel(day) {
  if (!day) return 'Not seen yet';
  if (day === today()) return 'Active today';
  const date = new Date(`${day}T00:00:00Z`), year = date.getUTCFullYear() !== new Date().getUTCFullYear();
  return `Last seen ${date.toLocaleDateString([], {month: 'short', day: 'numeric', ...(year ? {year: 'numeric'} : {}), timeZone: 'UTC'})}`;
}
async function showTeam() {
  let result;
  try { result = await api({op: 'teammate_sign_ins'}); }
  catch (error) { openDialog('Teammates', node('div', 'status error', error.message)); return; }
  const people = node('div', 'people');
  // The signed-in owner comes first; opening this list means they are active today.
  for (const {email: address, principal, last_seen} of [{email, principal: member, last_seen: today()}, ...result.teammates]) {
    const line = node('div', 'person'), who = node('span', 'who'), name = node('span', 'name', nameOf(principal));
    if (principal === member) name.append(node('span', 'hint', ' (you)'));
    who.append(name); if (address) who.append(node('span', 'hint', address));
    line.append(avatar(principal), who, node('span', 'seen hint', seenLabel(last_seen))); people.append(line);
  }
  openDialog('Teammates', people);
}
// Personal settings: the signed-in member's own profile. Owner-only host settings stay in their own dialogs.
function showSettings() {
  const form = node('form', 'dialog-form'), label = node('label', undefined, 'Name'), input = node('input'), error = node('div', 'status error'), save = node('button', 'primary', 'Save');
  input.value = names[member] || ''; input.placeholder = nameOf(member); input.maxLength = 64; input.autocomplete = 'name';
  error.setAttribute('role', 'alert'); save.type = 'submit'; label.append(input); form.append(label);
  if (email) { const line = node('label', undefined, 'Email'), shown = node('input'); shown.value = email; shown.readOnly = true; line.append(shown); form.append(line); }
  // Applies at once and stays in this browser; Save is only for the name.
  const side = node('div', 'side-setting'), choices = node('div', 'segmented');
  choices.setAttribute('role', 'group'); choices.setAttribute('aria-label', 'Your messages');
  for (const [value, text] of [['left', 'Left'], ['right', 'Right']]) {
    const choice = button(text, () => { sides = {...sides, [member]: value}; store('chat-own-side', sides); for (const b of choices.children) b.setAttribute('aria-pressed', String(b === choice)); render(); });
    choice.setAttribute('aria-pressed', String((sides[member] || 'left') === value)); choices.append(choice);
  }
  side.append(node('span', undefined, 'Your messages'), choices); form.append(side);
  window.decisions?.settings(form);
  // The member's own GitHub account, which the agent pushes with. Hidden when the host has no GitHub App.
  const github = node('div', 'side-setting github-setting'); github.hidden = true; form.append(github);
  const showGithub = ({available, login}) => {
    github.hidden = !available; github.replaceChildren(node('span', undefined, 'GitHub'));
    const control = node('span', 'github-account');
    const act = login ? button('Disconnect', async () => {
      error.textContent = '';
      try { showGithub(await api({op: 'github_disconnect'})); } catch (failure) { error.textContent = failure.message; }
    }) : button('Connect', () => location.assign('/github/connect'));
    act.className = login ? 'plain' : 'secondary';
    if (login) control.append(node('span', undefined, '@' + login));
    control.append(act); github.append(control);
  };
  api({op: 'github'}).then(showGithub, () => {});
  const actions = node('div', 'settings-actions');
  // Cloudflare Access signs the browser in at the edge, and signs it out at its logout path.
  if (token === 'edge') { const out = node('a', 'plain', 'Sign out'); out.href = '/cdn-cgi/access/logout'; actions.append(out); }
  actions.append(save); form.append(error, actions);
  form.addEventListener('submit', async e => {
    e.preventDefault(); save.disabled = true; error.textContent = '';
    try { await api({op: 'profile_set', name: input.value}); await loadChats(); $('#dialog').close(); }
    catch (failure) { error.textContent = failure.message; save.disabled = false; }
  });
  openDialog('Settings', form); input.focus();
}
function newSpace() {
  openDialog('New space',
    dialogForm([['name', 'Name', 'Bridge round'], ['goal', 'Goal', 'What are we trying to get done?']], 'Create space', async ({name, goal}) => {
      const made = await api({op: 'space_create', name, goal});
      await loadChats(); $('#dialog').close(); openChat(spaceKey(made.id));
    }));
}
function showSpace(space) {
  const people = node('div', 'people'), problem = node('div', 'status error'); problem.setAttribute('role', 'alert');
  const change = async (principal, role) => { await api({op: 'space_member', space: space.id, principal, role}); await loadChats(); const updated = spaceOf(space.id); if (updated) showSpace(updated); else $('#dialog').close(); };
  const act = (label, principal, role) => { const b = button(label, () => { b.disabled = true; problem.textContent = ''; change(principal, role).catch(error => { problem.textContent = error.message; b.disabled = false; }); }); b.className = 'plain'; return b; };
  const person = (principal, label, action) => { const line = node('div', 'person'); line.append(avatar(principal), node('span', 'name', nameOf(principal)), node('span', 'hint', label)); if (action) line.append(action); return line; };
  for (const {principal, role} of space.members)
    people.append(person(principal, principal === space.owner ? 'owner' : role, space.can_manage && principal !== space.owner ? act('Remove', principal, null) : null));
  const sharing = space.can_manage && space.state === 'open';
  const content = [node('p', 'hint', space.goal), node('h3', undefined, `In this space (${space.members.length})`), people];
  if (sharing) {
    // Everyone this person may add is listed as soon as Share opens; nothing to type or expand first.
    const candidates = space.candidates || [];
    content.push(node('h3', undefined, `Can add (${candidates.length})`));
    if (candidates.length) { const more = node('div', 'people'); for (const principal of candidates) more.append(person(principal, 'not in this space', act('Add', principal, 'contributor'))); content.push(more); }
    else content.push(node('p', 'hint', 'Everyone on the team is already in this space.'));
    content.push(problem, dialogForm([['principal', token === 'edge' ? 'Or add by member name or sign-in email' : 'Or add by member name', token === 'edge' ? 'odyslam or name@example.com' : 'odyslam']], 'Add to space', ({principal}) => {
      // The hosted Worker maps a sign-in email to its teammate; a local server knows only member names.
      if (token !== 'edge' && !/^[A-Za-z0-9._-]+$/.test(principal)) throw new Error(`"${principal}" is not a member name. Pick a teammate above, or enter a name such as odyslam.`);
      return change(principal, 'contributor');
    }));
  } else content.push(problem);
  openDialog(sharing ? `Share ${space.name}` : space.name, ...content);
}

// The Archived heading opens and closes its list, with a chevron and how many it holds. Closed by default; the choice is kept per browser.
function archivedHead(count, list) {
  const head = node('h3', 'list-head'), toggle = button('', () => {
    archivedOpen = !archivedOpen; store('archived-open', archivedOpen);
    toggle.setAttribute('aria-expanded', String(archivedOpen)); list.hidden = !archivedOpen; head.classList.toggle('closed', !archivedOpen);
  });
  toggle.className = 'archived-toggle'; toggle.setAttribute('aria-controls', 'archived-list'); toggle.setAttribute('aria-expanded', String(archivedOpen));
  const chev = node('span', 'chev'); chev.innerHTML = '<svg viewBox="0 0 12 12" aria-hidden="true"><path d="M4 2.5 8 6l-4 3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></svg>';
  toggle.append(chev, node('span', undefined, 'Archived'), node('span', 'archived-count', String(count)));
  head.classList.toggle('closed', !archivedOpen); head.append(toggle); return head;
}
// Archive and delete: a member's own private thread, or a space its owner or the organization owner manages.
// Archiving is undone from the same menu or the chat's notice; delete asks first.
const manageable = chat => !!chat && chat.kind !== 'task' && (isSpaceChat(chat) ? !!spaceOf(chat.space)?.can_manage : !spaceOf(chat.space));
const chatMenu = $('#chat-menu');
function showMenu(open) {
  if (chatMenu.hidden === !open) return;
  chatMenu.hidden = !open; $('#more').setAttribute('aria-expanded', String(open));
  if (!open) { chatMenu.replaceChildren(); return; }
  const chat = chatOf(current), archived = isArchived(chat), space = currentSpace();
  const item = (label, action, className) => { const b = button(label, () => { showMenu(false); action(); }); b.setAttribute('role', 'menuitem'); if (className) b.className = className; return b; };
  // One menu, as in Amp: a space's settings (members and goal) first, then archive and delete for those who manage it.
  if (chat?.kind === 'task') { chatMenu.append(...window.threads.actions(chat).map(a => item(...a))); chatMenu.firstChild?.focus(); return; }
  if (space) chatMenu.append(item('Space settings', () => showSpace(space)));
  // On a phone the header keeps only the title; the sheet holds the overview and the pin too.
  if (phone.matches && space) chatMenu.prepend(item('Overview', () => window.threads?.overview(space.id)));
  if (phone.matches && !$('#pin').hidden) chatMenu.append(item(pins.includes(current) ? 'Unpin' : 'Pin', () => $('#pin').click()));
  if (manageable(chat)) chatMenu.append(item(archived ? 'Unarchive' : 'Archive', () => setArchived(chat, !archived)), item('Delete', () => confirmDelete(chat), 'danger-text'));
  chatMenu.firstChild.focus();
}
async function setArchived(chat, archived) {
  if (chat?.kind === 'task') { await window.threads.archive(chat, archived); return; }
  const space = isSpaceChat(chat) && spaceOf(chat.space);
  try { await api(space ? {op: 'archive_space', id: space.id, revision: space.revision, archived} : {op: 'archive_session', session: chat.session, archived}); problem = null; await loadChats(true); }
  catch (error) { problem = error.message; }
  render();
}
function confirmDelete(chat) {
  const space = isSpaceChat(chat) && spaceOf(chat.space), error = node('div', 'status error confirm-error'), actions = node('div', 'confirm-actions');
  const cancel = button('Cancel', () => $('#dialog').close()), remove = button('Delete', async () => {
    remove.disabled = true; error.textContent = '';
    try {
      await api(space ? {op: 'delete_space', id: space.id, revision: space.revision} : {op: 'delete_session', session: chat.session});
      const shown = current === chat.session;
      pins = pins.filter(id => id !== chat.session); store('chat-pins', pins);
      $('#dialog').close(); await loadChats(true);
      if (shown) navigate(listLink(space ? 'spaces' : 'threads')); else render();
    } catch (failure) { error.textContent = failure.message; remove.disabled = false; }
  });
  error.setAttribute('role', 'alert'); cancel.className = 'secondary'; remove.className = 'danger'; actions.append(cancel, remove);
  openDialog(space ? 'Delete space?' : 'Delete thread?', node('p', undefined, `“${space ? space.name : titleOf(chat)}” will be deleted ${space ? 'for everyone' : 'for good'}.`), error, actions);
  cancel.focus();
}

// Model plan: the owner-only `settings`, `settings_sign_in`, `settings_complete` and `settings_sign_out` commands.
// The host fixes the available connections and any relay. Only the owner can select role models.
let planLink = null, planProblem = null, planBusy = false, planConfirm = null, planCode = '', planTimer = null;
const PLAN = {chatgpt: 'ChatGPT', codex: 'ChatGPT', claude: 'Claude'};
// How sign-in finishes depends on the host, and the reply shows which:
// device: the hosted Worker's ChatGPT plan gives a code to enter at OpenAI, then finishes when `settings` is polled.
// code: the hosted Worker's Claude plan wants the code Anthropic shows pasted back. Only the hosted vault reports account.state for Claude.
// redirect: the local server listens on its own computer for the provider's redirect and finishes by itself.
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
  // The local server reports a finished sign-in as `done` until its chat loads the credential; one more request does that.
  // A server without plan chat keeps `done`, so poll for it only once.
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
async function setRole(key, model) {
  planBusy = true; planProblem = null; renderPlan();
  try { models = await api({op: 'model_roles', roles: {...models.roles, [key]: model}}); host = {...host, model: models.roles.chat}; }
  catch (error) { planProblem = error.message; }
  planBusy = false; renderPlan(); render();
}
// OpenAI beside the host's plan (Settings.ts): an API key, or a ChatGPT device sign-in when the host has a relay.
let openai = null, openaiBusy = false, openaiProblem = null, openaiConfirm = false, openaiTimer = null;
const openaiShown = () => models?.providers?.length > 1;
async function openaiCommand(op, extra = {}) {
  if (openaiBusy) return;
  const generation = authGeneration;
  clearTimeout(openaiTimer);
  openaiBusy = true; openaiConfirm = false; openaiProblem = null;
  if (op !== 'settings') renderPlan();
  try {
    openai = await api({op, provider: 'codex', ...extra});
    openaiProblem = openai.sign_in?.state === 'failed' ? openai.sign_in.error : null;
    if (openai.sign_in?.state === 'pending') openaiTimer = setTimeout(() => openaiCommand('settings'), Math.max(1000, openai.sign_in.poll_after_ms || 2000));
    // Connecting or disconnecting changes which models the role pickers offer.
    if (models.available.some(name => name.startsWith('gpt-')) !== openai.account.signed_in) models = await api({op: 'model_roles'});
  } catch (error) { if (generation === authGeneration) openaiProblem = error.message; }
  if (generation !== authGeneration) return;
  openaiBusy = false; renderPlan(); render();
}
function deviceCode(body, signIn) {
  const link = node('a', undefined, 'Open ChatGPT'); link.href = signIn.verification_url; link.target = '_blank'; link.rel = 'noopener noreferrer';
  const code = node('div', 'plan-code'), copy = iconButton('copy', 'Copy code', async () => { try { await navigator.clipboard.writeText(signIn.user_code); setIcon(copy, 'check'); } catch (_) { copy.title = 'Copy failed'; } });
  code.append(node('code', undefined, signIn.user_code), copy, link); body.append(code);
}
function renderOpenai(body) {
  const o = openai, pending = o?.sign_in?.state === 'pending', signedIn = o?.account?.signed_in;
  const [tone, label] = planState(o);
  const section = node('div', 'plan-provider'), line = node('div', 'plan-state');
  line.append(node('span', `led ${tone}`), node('strong', undefined, 'OpenAI'), node('span', 'hint', label));
  section.append(line);
  const actions = node('div', 'plan-actions'), act = (text, action, primary) => { const b = button(text, action); b.className = primary ? 'primary' : 'secondary'; b.disabled = openaiBusy || planBusy; actions.append(b); };
  if (signedIn === null || (!o && openaiProblem)) act('Check again', () => openaiCommand('settings'));
  else if (pending) {
    deviceCode(section, o.sign_in);
    act('Cancel sign-in', () => openaiCommand('settings_sign_out'));
  } else if (o && openaiConfirm) {
    section.append(node('p', undefined, models.personal ? 'Disconnect your ChatGPT account?' : 'Disconnect OpenAI for everyone?'));
    act('Disconnect', () => openaiCommand('settings_sign_out'), true); act('Keep connected', () => { openaiConfirm = false; renderPlan(); });
  } else if (o && signedIn) act('Disconnect', () => { openaiConfirm = true; renderPlan(); });
  else if (o && o.method === 'key') {
    // The key goes to the host once and is never shown again: the field clears on connect and the reply carries no key.
    const form = node('form', 'dialog-form'), field = node('input'); field.type = 'password'; field.required = true; field.placeholder = 'OpenAI API key';
    field.setAttribute('aria-label', 'OpenAI API key'); field.autocomplete = 'off'; field.spellcheck = false; field.disabled = openaiBusy || planBusy;
    const connect = node('button', 'primary', openaiBusy ? 'Connecting…' : 'Connect'); connect.type = 'submit'; connect.disabled = field.disabled; form.append(field, connect);
    form.addEventListener('submit', e => { e.preventDefault(); const key = field.value.trim(); field.value = ''; openaiCommand('settings_sign_in', {key}); });
    section.append(form);
  } else if (o) act('Connect ChatGPT', () => openaiCommand('settings_sign_in'), true);
  if (openaiProblem) { const error = node('p', 'status error', openaiProblem); error.setAttribute('role', 'alert'); section.append(error); }
  if (actions.children.length) (openaiConfirm || pending ? section : line).append(actions);
  body.append(section);
}
function showPlan() {
  openDialog('Model'); $('#dialog').dataset.kind = 'plan'; planConfirm = null; openaiConfirm = false;
  // A late status response rebuilds the form. Wait for both providers before accepting input.
  planBusy = true;
  if (openaiShown()) openaiCommand('settings');
  renderPlan(); planCommand('settings');
}
$('#dialog').addEventListener('close', () => {
  const field = $('#dialog .plan-provider input'); if (field) field.value = '';
});
function renderPlan() {
  const dialog = $('#dialog');
  if (!dialog.open || dialog.dataset.kind !== 'plan') return;
  const p = plan, [tone, label] = planState(p), name = !p ? 'Model plan' : p.subscription_selected ? `${PLAN[p.provider] || p.provider} plan` : `${p.backend || 'Configured'} backend`;
  const head = dialog.querySelector('.dialog-head'), body = node('div', 'plan');
  const line = node('div', 'plan-state'); line.append(node('span', `led ${tone}`), node('strong', undefined, name), node('span', 'hint', label));
  if (host.model && !models) line.append(node('span', 'hint', `· ${host.model}`));
  // Each role picks one of the models the plan serves.
  if (models) {
    const roles = node('div', 'roles');
    for (const [key, label] of [['chat', 'Chat'], ['decision', 'Decision'], ['hand', 'Hand']]) {
      const row = node('label', 'role', label), pick = node('select');
      const available = models.personal && key !== 'chat' ? models.available.filter(name => !name.startsWith('gpt-')) : models.available;
      const groups = Object.groupBy(available, name => name.startsWith('gpt-') ? 'OpenAI' : 'Claude');
      for (const [group, names] of Object.entries(groups)) {
        const parent = Object.keys(groups).length > 1 ? node('optgroup') : pick; if (parent !== pick) { parent.label = group; pick.append(parent); }
        for (const name of names) { const option = node('option', undefined, name); option.value = name; parent.append(option); }
      }
      if (!available.includes(models.roles[key])) {
        const pinned = node('option', undefined, models.roles[key]); pinned.disabled = true; pick.append(pinned);
      }
      pick.value = models.roles[key]; pick.disabled = planBusy || openaiBusy;
      pick.addEventListener('change', () => setRole(key, pick.value));
      row.append(pick); roles.append(row);
    }
    body.append(roles);
  }
  body.append(line);
  const say = (text, className = 'hint') => body.append(node('p', className, text));
  const actions = node('div', 'plan-actions'), act = (text, action, primary) => { const b = button(text, action); b.className = primary ? 'primary' : 'secondary'; b.disabled = planBusy; actions.append(b); return b; };
  if (p) {
    const flow = flowOf(p), local = flow === 'redirect', signedIn = p.account?.signed_in;
    if (p.warning && local) say(p.warning, 'hint note');
    if (!p.subscription_selected) say(`Chat on this server uses ${p.backend || 'another backend'} with a key from setup, not a plan sign-in. Change that with scripts/setup on the server's computer, then restart the server.`);
    else if (planPending(p)) {
      if (flow === 'device') {
        deviceCode(body, p.sign_in);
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
        where.append(a, document.createTextNode(` in a browser on the computer running the server. ${p.provider === 'claude' ? 'Anthropic' : 'OpenAI'} sends you back to the server there, and this updates by itself.`)); body.append(where, working('Waiting for sign-in…'));
        say(`Using another computer? Run remorse-local login${p.provider === 'claude' ? ' claude' : ''} on the server's computer instead and paste the address the browser ends on. A started sign-in cannot be cancelled here; it expires on its own.`);
      }
    } else if (signedIn === null) {
      say(p.chat_error || p.account?.error?.message || 'The server cannot confirm the sign-in.', 'status error');
      act('Check again', () => planCommand('settings'), true); act('Sign in again', () => planCommand('settings_sign_in'));
    } else if (planConfirm) {
      say(!local ? `${planConfirm === 'settings_sign_out' ? 'Disconnect' : 'Reconnect'} ${PLAN[p.provider]} for everyone?` : planConfirm === 'settings_sign_out'
        ? `Chat stops for everyone on this server until someone connects again.${local ? ' This removes the credential file below for every program that uses it.' : ''}`
        : 'This replaces the current sign-in. Chat stops until you finish the new one.');
      act(planConfirm === 'settings_sign_out' ? 'Disconnect' : 'Reconnect', () => planCommand(planConfirm), true); act('Keep connected', () => { planConfirm = null; renderPlan(); });
    } else if (signedIn) {
      if (p.chat_error) say(p.chat_error, 'status error');
      else if (!host.enabled && !p.chat_waiting) say('Signed in, but this server was started without chat. Restart it with scripts/serve-chat to use it here.');
      if (p.account?.email) say(`Signed in as ${p.account.email}${p.account.plan ? ` (${p.account.plan})` : ''}.`);
      act('Reconnect', () => { planConfirm = 'settings_sign_in'; renderPlan(); }); act('Disconnect', () => { planConfirm = 'settings_sign_out'; renderPlan(); });
    } else {
      if (local) say(`Connect a ${PLAN[p.provider]} plan. Sign-in opens ${PLAN[p.provider] === 'Claude' ? 'Anthropic' : 'OpenAI'}'s site and must finish in a browser on the computer running the server.`);
      act('Connect', () => planCommand('settings_sign_in'), true);
    }
    if (local && p.subscription_selected) say(`Credential file: ${p.credential_file}`, 'hint small');
  }
  if (planProblem) say(planProblem, 'status error');
  if (actions.children.length) (openaiShown() && !planConfirm && !planPending(p) ? line : body).append(actions);
  if (openaiShown()) renderOpenai(body);
  dialog.replaceChildren(head, body);
}
function render(jump = false) {
  const scroll = $('#scroll'), follow = jump || scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 80;
  const chat = chatOf(current), last = lastTurn(), running = isRunning(chat), space = currentSpace();
  outbox = outbox.filter(job => !job.correction || job.sending || !hasCorrection(job));
  markSeen(); renderSidebar(); window.activity?.sync();

  const parent = chatOf(chat?.parent), crumb = $('#crumb'), inSpaces = !!chat?.space || !!missing?.startsWith('space:');
  $('#title').textContent = listing ? LISTS[listing] : chat ? titleOf(chat) : missing ? (ready && (missing.startsWith('space:') || window.activity?.data()) ? 'Unavailable' : 'Opening…') : 'New thread';
  // Each crumb above the current page is a link to that page; a list page is the top, so it has none.
  crumb.textContent = parent ? titleOf(parent) : inSpaces ? 'Spaces' : 'Private'; crumb.href = parent ? linkOf(parent.session) : listLink(inSpaces ? 'spaces' : 'threads');
  crumb.title = parent ? (isSpaceChat(parent) ? 'Back to the space' : 'Back to the parent thread') : inSpaces ? 'All spaces' : 'All private threads';
  crumb.hidden = $('.chat-head .slash').hidden = !!listing;
  $('#share').hidden = !(space?.can_manage && space.state === 'open') || chat?.kind === 'task';
  // The owner's model button opens the plan; others see only the model name.
  const activeModel = models ? chat?.model || models.roles.chat : host.model;
  const usesOpenAI = openaiShown() && activeModel?.startsWith('gpt-');
  const waiting = usesOpenAI ? !models.available.includes(activeModel) : plan?.chat_waiting;
  const model = $('#model'), [tone, label] = usesOpenAI ? (waiting ? ['off', 'Not connected'] : ['ok', 'Connected']) : planState(plan);
  model.replaceChildren(); model.disabled = !owner; model.className = owner ? 'model-button' : '';
  if (owner) { model.append(node('span', `led ${tone}`), node('span', undefined, tone === 'ok' && activeModel ? activeModel : label)); model.title = 'Model plan'; }
  else model.textContent = host.enabled && !space ? activeModel || '' : '';
  $('#new-chat').disabled = !token;
  const pin = $('#pin'), isPinned = pins.includes(current);
  pin.hidden = !chat || chat.kind === 'task' || isArchived(chat); pin.className = `icon${isPinned ? ' on' : ''}`; pin.title = isPinned ? 'Unpin thread' : 'Pin thread'; pin.setAttribute('aria-pressed', String(isPinned));
  $('#more').hidden = chat?.kind === 'task' ? !window.threads.actions(chat).length : !space && !manageable(chat); if ($('#more').hidden) showMenu(false);

  const heartbeat = listing === 'heartbeat', discussion = window.heartbeatView?.discussion(chat);
  $('#heartbeat').hidden = !heartbeat; scroll.hidden = heartbeat;
  window.heartbeatView?.sync(heartbeat);
  if (discussion) {
    crumb.textContent = 'Heartbeat'; crumb.href = listLink('heartbeat'); crumb.title = 'Back to Heartbeat';
    $('#title').textContent = discussion === '0' ? 'Private discussion' : `Check ${discussion} · Private discussion`;
  }
  $('.chat').classList.toggle('hb-discussion', !!discussion);
  const thread = $('#thread'); thread.replaceChildren();
  const continuation = window.continuations?.thread(thread, chat);
  // Compact rows: one header per run of messages from the same sender within five minutes; later rows show their time on hover.
  // A member who chose the right side in Settings sees their own messages mirrored: avatar on the right, then their time.
  let previous = null;
  const right = sides[member] === 'right';
  const row = (who, at, content, copy) => {
    const more = previous?.who === who && at && previous.at && at - previous.at < 300000, own = right && who === me;
    const line = node('div', `msg${more ? ' more' : ''}${own ? ' own' : ''}`), body = node('div', 'msg-body');
    if (more) line.append(clock(at, 'msg-gutter', true));
    else if (own) { line.append(avatar(who)); if (at) { const head = node('div', 'msg-head'); head.append(clock(at)); body.append(head); } }
    else {
      const head = node('div', 'msg-head'); head.append(node('span', 'msg-name', who === 'agent' ? 'Agent' : nameOf(who)));
      if (at) head.append(clock(at)); line.append(avatar(who)); body.append(head);
    }
    body.append(...content); line.append(body); if (copy) line.append(copyButton(copy));
    previous = {who, at}; thread.append(line);
  };
  const me = member || 'you';
  // Running replies show their stage and streamed text; picks show as one line, bare acknowledgments hidden.
  let asked = null; // choices from the latest agent answer, to recognise a pick
  let suggested = null; // the latest reply's suggested replies, until someone writes after it
  for (const turn of chat?.turns || []) {
    const {status, answer, partial, reason} = turn.state;
    const picked = asked?.options.find(o => o.label === turn.prompt.replace(/^@agent\s+/i, '').trim());
    if (answer || status !== 'completed' || mentionsAgent(turn.prompt)) asked = null;
    // A thread's turn that no person started, such as a scheduled check-in, shows only the agent's side.
    if (turn.prompt.trim() || turn.images?.length || chat.kind !== 'task') {
      const parts = discussion && turn === chat.turns[0] ? window.heartbeatView.message(turn.prompt) : said(turn.prompt, picked);
      const corrections = (turn.corrections || []).map(c => correctionNote(c.prompt, c.status));
      const author = turn.sender ?? (chat.kind === 'task' && chat.space ? 'Unknown member' : me);
      row(author, turn.at_ms, [...parts, ...pictures(imageUrls(chat, turn.images)), ...corrections], picked || !turn.prompt.trim() ? null : turn.prompt);
    }
    // Only a completed pass or an actual reply earns a read receipt.
    if (isSpaceChat(chat) && (SEEN.includes(status) || turn.state.considered || (status === 'completed' && (turn.mention || answer)))) {
      const mark = setIcon(node('span', 'seen'), 'robot'); mark.title = 'Seen by the agent'; mark.setAttribute('aria-label', mark.title);
      thread.lastChild.classList.add('seen-by-agent'); thread.lastChild.append(mark);
    }
    const shown = status === 'completed' && answer && !perfunctory(answer), reply = [];
    // A thread's work folds into one line per turn, as Amp's "Ran 5 tools".
    const tools = chat.kind === 'task' && (turn.steps || turn.state.steps || []);
    if (tools?.length) reply.push(window.threads.fold(tools, status === 'running'));
    if (shown) { reply.push(markdown(answer)); asked = choicesOf(answer); }
    if (status === 'waiting') reply.push(markdown(turn.state.question));
    if ((shown || status === 'waiting') && turn.state.suggestions?.length && turn === chat.turns.at(-1)) reply.push(suggested = replyButtons(turn.state.suggestions, text => pickReply(chat.session, turn, text)));
    if (status === 'starting') reply.push(working('Starting…'));
    const question = status === 'running' && questionOf(chat)?.ticket.request === turn.request && questionOf(chat);
    if (question) {
      reply.push(markdown(question.ticket.prompt.question));
      if (answersQuestion(chat, question) && !outgoing().some(j => j.question)) {
        const row = replyButtons(question.ticket.prompt.choices, choice => answerQuestion(chat.session, question, choice)), skip = button('Skip', () => answerQuestion(chat.session, question, null));
        skip.className = 'plain'; row.append(skip); reply.push(row);
      }
    }
    else if (status === 'running') {
      // A running reply shows what the harness reports: its stage and the text streamed so far.
      reply.push(working(STAGE[turn.state.stage] || 'Working…'));
      // Tool calls show by name only, latest last; repeats of one tool in a row fold into "×n".
      const steps = (turn.state.steps || []).reduce((runs, name) => { const last = runs.at(-1); if (last?.name === name) last.n++; else runs.push({name, n: 1}); return runs; }, []);
      if (steps.length && !tools) { const list = node('ol', 'steps'); list.append(...steps.slice(-8).map(({name, n}) => node('li', undefined, n > 1 ? name + ' ×' + n : name))); reply.push(list); }
      if (turn.state.partial?.trim()) { const live = node('div', 'live'); live.append(markdown(turn.state.partial)); reply.push(live); }
    }
    if (status === 'interrupted') {
      reply.push(node('div', 'status error', REASON[reason] || 'This reply did not finish.'));
      if (partial) { const more = node('details', 'partial'); more.append(node('summary', undefined, 'Show what it wrote before stopping'), markdown(partial)); reply.push(more); }
    }
    if (status === 'unavailable') reply.push(node('div', 'status error', unavailable(reason)));
    const namedThreads = shown && chat && window.threads ? window.threads.named(chat, answer) : [];
    if (namedThreads.length) { const links = node('div', 'thread-cards'); links.append(...namedThreads); reply.push(links); }
    if (reply.length) {
      row('agent', null, reply, shown ? answer : null);
      if (chat.kind === 'private') thread.lastChild.dataset.reply = turn.request;
    }
    continuation?.(turn, reply.length ? thread.lastChild : null, shown);
  }
  if (chat?.runNotice) row('agent', null, [node('div', 'status', chat.runNotice)]);
  // Messages still sending show like sent ones, dimmed; one the server did not confirm says so.
  for (const job of outgoing().filter(j => !j.question && !j.queue && !chat?.turns.some(t => t.request === j.request))) {
    row(me, job.at, [...(job.choice ? [pickedLine(job.prompt, job.prompt.replace(/^@agent\s+/i, ''))] : said(job.prompt)), ...pictures(job.images?.map(i => i.preview)), ...(job.sending ? [] : [node('div', 'status', 'Not confirmed')])]);
    if (job.sending) thread.lastChild.classList.add('sending');
  }
  if (heartbeat) {
    if (!ready || !token) $('#hb-status').textContent = problem || 'Opening…';
  } else if (listing) {
    const spaced = listing === 'spaces', items = spaced ? spaces.map(s => chatOf(spaceKey(s.id))).filter(Boolean) : chats.filter(c => c.kind === 'private');
    const top = node('div', 'list-top'), add = button(spaced ? 'New space' : 'New thread', () => spaced ? newSpace() : openChat(null)); add.className = 'secondary';
    top.append(node('p', 'hint', spaced ? 'Everyone in a space can read its history.' : 'Only you can read these threads.'));
    if (!spaced || spacesEnabled) top.append(add);
    const active = items.filter(c => !isArchived(c)), archived = items.filter(isArchived);
    const cards = node('div', 'thread-cards'); cards.append(...active.map(threadCard));
    if (ready) thread.append(top, active.length ? cards : node('div', 'none', spaced ? (spacesEnabled ? 'No spaces yet' : 'This server has no spaces.') : 'No private threads yet'));
    if (ready && archived.length) { const old = node('div', 'thread-cards'); old.id = 'archived-list'; old.hidden = !archivedOpen; old.append(...archived.map(threadCard)); thread.append(archivedHead(archived.length, old), old); }
  } else if (missing && ready) {
    // One message whether the chat was deleted or is someone else's, so a link reveals nothing about it.
    const kind = missing.startsWith('space:') ? 'space' : 'thread', lost = node('div', 'welcome', `This ${kind} is not available`);
    lost.append(node('p', 'hint', `It may have been deleted, or it is not shared with ${nameOf(member) || 'you'}. Check you are signed in with the right account, or choose a thread from the list.`));
    thread.append(lost);
  } else if (chat?.readError) {
    thread.append(node('div', 'welcome', 'This Thread could not be loaded.'));
  } else if (!thread.children.length && chat?.kind === 'task') {
    thread.append(window.threads.introduction(chat));
  } else if (!thread.children.length && !missing) {
    const welcome = node('div', 'welcome', space ? space.name : 'What can I help with?');
    if (space) welcome.append(node('p', 'hint', space.goal)); thread.append(welcome);
  }

  if (!listing && !missing && token && ready) window.decisions?.attach(thread, chat, space);
  const needsReview = last?.state.status === 'interrupted' && reviewed !== last.request;
  const notice = $('#notice'); notice.replaceChildren();
  const tell = (text, ...options) => {
    notice.append(node('div', 'notice-text', text));
    options.forEach(([label, action], i) => { const b = button('', action); b.className = 'option'; b.append(node('span', 'n', String(i + 1)), node('span', undefined, label)); notice.append(b); });
  };
  let blocked = true;
  const asking = questionOf(chat), typesAnswer = !!asking && !asking.ticket.prompt.choices.length && answersQuestion(chat, asking);
  selectDraft(typesAnswer ? asking : null);
  const response = outgoing().find(j => j.question);
  $('#message').readOnly = !!response && asking?.id === response.question;
  const unsent = outgoing().find(j => !j.sending), sendingHere = outgoing().some(j => j.sending);
  if (response?.sending) tell('Waiting for confirmation…');
  else if (response) tell('Question response unconfirmed. ' + response.problem, ['Check delivery', () => post(response)], ['Dismiss', () => discard(response)]);
  else if (unsent?.correction) tell(unsent.problem || 'Correction unconfirmed.', ['Check delivery', () => post(unsent)], ['Dismiss', () => discard(unsent)]);
  else if (unsent?.queue) tell('Queue update unconfirmed. ' + unsent.problem, ['Check delivery', () => post(unsent)], [unsent.prompt === undefined ? 'Dismiss' : 'Edit', () => discard(unsent)]);
  else if (unsent) tell(unsent.problem || 'Not confirmed.', ['Retry', () => post(unsent)], [unsent.task || unsent.choice ? 'Dismiss' : 'Edit', () => discard(unsent)]);
  else if (problem) tell(problem, ...(token ? [['Reload', () => loadChats()]] : []));
  else if (missing || listing) { /* the thread says it is opening or unavailable, or lists chats; nothing can be sent */ }
  else if (chat?.readError) tell('Reload this Thread before replying.', ['Reload', () => openChat(chat.session)]);
  else if (space?.role === 'viewer') tell('You can read this space, but not write in it.');
  else if (space && space.state !== 'open') tell('This space is archived.', ...(space.can_manage ? [['Unarchive', () => setArchived(chat, false)]] : []));
  else if (chat?.kind === 'task') { const why = window.threads.blocker(chat); if (why) tell(...why); else blocked = false; }
  else if (isArchived(chat)) tell('This thread is archived.', ['Unarchive', () => setArchived(chat, false)]);
  else if (chat?.questionError && !asking) tell('Could not check for a question. Waiting to reconnect…');
  // An open question from the running reply takes a typed answer; a closed one takes only its buttons.
  else if (typesAnswer) blocked = false;
  else if (!ready || (running && !space) || (sendingHere && !space)) { /* the thread already shows progress */ }
  else if (space) blocked = false;
  else if (!host.enabled || (owner && waiting)) tell('No model is connected, so messages cannot be sent yet.', ...(owner ? [['Connect model', showPlan]] : []));
  else if (host.active && !space) tell('Another thread is still replying.');
  // The hosted Worker sets no per-process message limit, so only a reported 0 blocks sending.
  else if (host.turns_remaining === 0) tell('The message limit is used up. Restart the server to continue.');
  else if (needsReview) tell('The last reply stopped early, but some work may have been done. Check it before you continue.', ['Continue', () => { reviewed = last.request; render(); }]);
  else blocked = false;
  if (draft.images.length > IMAGE_LIMIT) notice.append(node('div', 'notice-text error', `Remove images to send up to ${IMAGE_LIMIT}.`));
  else if (draft.error) notice.append(node('div', 'notice-text error', draft.error));
  if (draft.pending) notice.append(node('div', 'notice-text', 'Preparing images…'));
  if (renderQueue(chat, last, blocked)) blocked = true;
  const reply = running ? last?.request : null;
  if (!message.value.trim() && !draft.images.length && !draft.pending) draft.reply = undefined;
  else if (chat?.kind === 'private' && !chat.readError && !typesAnswer && draft.reply === undefined && (running || !sendingHere)) draft.reply = reply;
  const changed = draft.reply !== undefined && draft.reply !== reply;
  if (changed && (!blocked || canFollow(chat, last))) {
    tell('The reply changed while you were writing. Your draft is still here.',
      [running ? 'Use with current reply' : 'Keep as new message', () => { draft.reply = reply; render(); message.focus(); }]);
    blocked = true;
  }
  const following = !changed && canFollow(chat, last) && !!chat.queue;
  renderAttached((!blocked || following && !!models) && !listing && !missing && !asking);
  const offer = offerOf(blocked); renderChoices(offer);
  // Whoever could answer the reply may pick a suggestion: the chat's owner, or a space's contributors.
  if (suggested && (blocked || outgoing().length || (space ? space.role === 'viewer' : last.sender && last.sender !== member))) suggested.remove();

  $('.foot').hidden = !!listing || !!missing; // nothing to send on a list page or an unavailable link
  // A message needs text or an image.
  const typed = !!$('#message').value.trim() || (draft.images.length > 0 && !asking);
  // In a space, others keep writing while the agent works, so Stop shows only when the box is empty.
  // A space reply that is still starting has nothing to stop yet.
  const stops = chat?.kind !== 'task' && !!chat?.turns.some(t => t.state.status === 'running') && !((space || typesAnswer) && typed) && space?.role !== 'viewer';
  $('#message').placeholder = parent ? 'Message this thread' : space ? (phone.matches ? 'Message everyone' : 'Message everyone, or type @agent to ask the agent') : 'Type a message';
  const send = setIcon($('#send'), stops ? 'stop' : 'up');
  send.title = stops ? 'Stop' : 'Send'; send.setAttribute('aria-label', send.title);
  send.disabled = stops ? false : blocked || !typed || !!draft.pending || draft.images.length > IMAGE_LIMIT;
  // With text, or a reply to stop, Send takes the mic's place on the right; Send stays in the form, hidden, so it is never lost.
  const micShows = !!(window.SpeechRecognition || window.webkitSpeechRecognition) && !stops && !typed && !response;
  send.hidden = micShows;
  $('#mic').hidden = !micShows || !!listing || !!missing;
  $('#format').hidden = !typed || blocked || !!listing || !!missing;
  if (offer) $('#message').placeholder = addressed() ? 'Type your own answer, with @Agent' : 'Type your own answer';
  if (typesAnswer && !blocked) $('#message').placeholder = 'Type your answer';
  const correct = $('#correct-reply'), correcting = canCorrectDraft(chat, last);
  const answer = $('#answer-thread'), hadAction = !answer.hidden;
  if (following) $('#message').placeholder = correcting ? 'Correct or queue a reply…' : models ? 'Queue a follow-up…' : 'Save a draft…';
  else if (correcting) $('#message').placeholder = 'Correct this reply…';
  correct.hidden = correct.disabled = !correcting || !typed;
  correct.dataset.request = correcting ? last.request : '';
  const save = $('#save-draft'), next = $('#send-next');
  save.hidden = !following || !typed || !!draft.pending || draft.images.length > IMAGE_LIMIT || !models && !!draft.images.length;
  next.hidden = save.hidden || !models;
  $('#follow-actions').hidden = save.hidden && correct.hidden;
  save.onclick = save.hidden ? null : () => queueDraft('enqueue', chat.session, last.request, chat.queue.revision);
  next.onclick = next.hidden ? null : () => queueDraft('send_next', chat.session, last.request, chat.queue.revision);
  const pending = chat?.kind === 'task' && window.threads.pending(chat);
  answer.hidden = !pending || blocked;
  answer.disabled = answer.hidden || !$('#message').value.trim() || !!draft.pending;
  if (pending) {
    $('#message').placeholder = 'Add context or type an answer';
    send.title = 'Add context'; send.setAttribute('aria-label', send.title);
  }
  if (hadAction !== !answer.hidden) grow();
  renderMentions(); drawInk();
  if (follow) scroll.scrollTop = scroll.scrollHeight;
}

const message = $('#message');
const grow = () => { message.style.height = 'auto'; message.style.height = `${message.scrollHeight}px`; };
message.addEventListener('input', () => { grow(); render(); });
// A textarea cannot colour its own text, so it draws none and the same text, mentions coloured, shows through from
// behind it. The trailing space keeps a final empty line, and the padding matches the box's scrollbar.
const ink = $('#ink');
function drawInk() {
  ink.replaceChildren(); inked(ink, `${message.value} `);
  ink.style.paddingRight = `${14 + message.offsetWidth - message.clientWidth}px`; ink.scrollTop = message.scrollTop;
}
message.addEventListener('scroll', () => { ink.scrollTop = message.scrollTop; });
// Typing @ offers whom the message can mention: the agent, and in a space's parent thread its other members.
// Members come from the snapshot, which lists only spaces this member belongs to, so no one else is offered.
const mentions = $('#mentions');
let mentionKey = '', mentionActive = 0, mentionClosed = null, mentionPress = null;
function mentionQuery() {
  const at = message.selectionStart, m = at === message.selectionEnd && message.value.slice(0, at).match(/(?:^|\s)@([\w-]*)$/);
  return m ? {start: at - m[1].length - 1, end: at, text: m[1].toLowerCase()} : null;
}
function mentionOptions() {
  const chat = chatOf(current), space = currentSpace();
  if ((space && (space.role === 'viewer' || space.state !== 'open'))) return [];
  const people = isSpaceChat(chat) ? space.members.map(m => m.principal).filter(p => p !== member && p.toLowerCase() !== 'agent') : [];
  return [{id: 'agent', label: 'Agent'}, ...people.map(p => ({id: p, label: nameOf(p)}))];
}
function markMention(k) {
  mentionActive = k;
  [...mentions.children].forEach((item, i) => { item.classList.toggle('on', i === k); item.setAttribute('aria-selected', String(i === k)); });
  const item = mentions.children[k];
  if (item) { message.setAttribute('aria-activedescendant', item.id); item.scrollIntoView({block: 'nearest'}); }
}
function insertMention(id) {
  const q = mentionQuery(); if (!q) return;
  message.focus(); message.setSelectionRange(q.start, q.end);
  // insertText keeps the edit undoable and fires input, which redraws and closes the list.
  if (!document.execCommand('insertText', false, `@${id} `)) { message.setRangeText(`@${id} `, q.start, q.end, 'end'); grow(); render(); }
}
function renderMentions() {
  const q = document.activeElement === message && mentionQuery(), where = q && `${current}:${q.start}`;
  if (where !== mentionClosed) mentionClosed = null;
  const options = q && !mentionClosed ? mentionOptions().filter(o => o.id.toLowerCase().startsWith(q.text) || o.label.toLowerCase().startsWith(q.text)) : [];
  mentions.hidden = !options.length; message.setAttribute('aria-expanded', String(!!options.length));
  const key = options.map(o => o.id).join('\n');
  if (key === mentionKey) return;
  mentionKey = key; mentions.replaceChildren(); message.removeAttribute('aria-activedescendant');
  if (!options.length) return;
  mentions.append(...options.map((o, k) => {
    const item = node('div', 'mention'), face = avatar(o.id); item.id = `mention-${k}`; item.setAttribute('role', 'option');
    item.append(face, node('span', 'name', o.label));
    // A press picks on release, so it never waits for a click. Phones build the click from mouse events after the
    // touch, and the box's blur on that mousedown would close the list first; iOS then drops the click altogether.
    // Preventing those defaults keeps focus and the caret in the box. Scrolling the list cancels the press.
    item.addEventListener('pointerdown', e => { e.preventDefault(); mentionPress = k; });
    item.addEventListener('mousedown', e => e.preventDefault());
    item.addEventListener('touchend', e => { if (e.cancelable) e.preventDefault(); });
    item.addEventListener('pointerup', () => { if (mentionPress === k) insertMention(o.id); mentionPress = null; });
    item.addEventListener('pointercancel', () => { mentionPress = null; });
    item.addEventListener('pointermove', () => { if (mentionActive !== k) markMention(k); });
    // Enter, Tab and assistive technology click without a pointer.
    item.addEventListener('click', e => { if (!e.detail) insertMention(o.id); });
    return item;
  }));
  markMention(0);
}
for (const type of ['click', 'keyup', 'focus', 'blur']) message.addEventListener(type, renderMentions);
// Registered before the box's own keys, so Enter picks instead of sending and Escape closes only the list.
message.addEventListener('keydown', e => {
  if (mentions.hidden || e.isComposing || e.altKey || e.ctrlKey || e.metaKey) return;
  const n = mentions.children.length;
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') markMention((mentionActive + (e.key === 'ArrowDown' ? 1 : n - 1)) % n);
  else if ((e.key === 'Enter' || e.key === 'Tab') && !e.shiftKey) mentions.children[mentionActive].click();
  else if (e.key === 'Escape') { mentionClosed = `${current}:${mentionQuery().start}`; renderMentions(); }
  else return;
  e.preventDefault(); e.stopImmediatePropagation();
});
message.addEventListener('keydown', e => {
  if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return;
  e.preventDefault();
  if (!$('#correct-reply').disabled) $('#composer').requestSubmit($('#correct-reply'));
  else if (message.value.trim() || draft.images.length) $('#composer').requestSubmit();
});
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
  const live = chatOf(current)?.turns.find(t => t.state.status === 'running'), asking = questionOf(chatOf(current));
  if (e.submitter === $('#correct-reply')) {
    const prompt = message.value.trim();
    if (!prompt || !canCorrectDraft(chatOf(current), last) || last.request !== e.submitter.dataset.request) return;
    message.value = ''; grow();
    post({session: current, request: crypto.randomUUID(), after: last.request, correction: true, prompt, at: Date.now()});
    return;
  }
  if (asking && !asking.ticket.prompt.choices.length && answersQuestion(chatOf(current), asking) && message.value.trim()) {
    answerQuestion(current, asking, message.value.trim()); return;
  }
  if (live && chatOf(current)?.kind !== 'task' && !(currentSpace() && (message.value.trim() || draft.images.length))) {
    if (e.submitter === $('#send')) stop(live);
    return;
  }
  const answerTo = e.submitter?.id === 'answer-thread' && window.threads.pending(chatOf(current));
  if (e.submitter?.id === 'answer-thread' && !answerTo) return;
  const job = {session: current, blank, space: currentSpace()?.id, answerTo, request: crypto.randomUUID(), prompt: message.value.trim(), images: draft.images, after: last?.request || null, acknowledge: last?.state.status === 'interrupted' ? last.request : null, at: Date.now()};
  message.value = ''; draft.images = []; draft.error = null; grow(); post(job);
});
$('#new-chat').addEventListener('click', () => openChat(null));
// The format buttons write Markdown into the box, which messages render. Each one toggles: applied again, it removes itself.
// Replacing through insertText keeps the box's own undo; a browser without it gets the text set directly.
function replaceText(start, end, text, from, to) {
  message.focus(); message.setSelectionRange(start, end);
  if (!document.execCommand('insertText', false, text)) { message.setRangeText(text, start, end); message.dispatchEvent(new Event('input')); }
  message.setSelectionRange(start + from, start + to);
}
function wrap(mark) {
  const {value, selectionStart: a, selectionEnd: b} = message;
  if (value.slice(a - mark.length, a) === mark && value.slice(b, b + mark.length) === mark) return replaceText(a - mark.length, b + mark.length, value.slice(a, b), 0, b - a);
  const inner = value.slice(a, b);
  if (inner.length > 2 * mark.length && inner.startsWith(mark) && inner.endsWith(mark)) return replaceText(a, b, inner.slice(mark.length, -mark.length), 0, inner.length - 2 * mark.length);
  replaceText(a, b, mark + inner + mark, mark.length, mark.length + inner.length);
}
function formatCode() {
  const {value, selectionStart: a, selectionEnd: b} = message, inner = value.slice(a, b);
  if (!inner.includes('\n')) return wrap('`');
  const fenced = inner.match(/^```[^\n]*\n([\s\S]*)\n```$/);
  if (fenced) return replaceText(a, b, fenced[1], 0, fenced[1].length);
  const before = a && value[a - 1] !== '\n' ? '\n' : '', after = b < value.length && value[b] !== '\n' ? '\n' : '';
  const text = `${before}\`\`\`\n${inner}\n\`\`\`${after}`;
  replaceText(a, b, text, 0, text.length);
}
// A list marks every line the selection touches, numbering from 1; when they all carry the mark, it comes off.
function formatList(numbered) {
  const {value, selectionStart: a, selectionEnd: b} = message;
  const start = value.lastIndexOf('\n', a - 1) + 1, endAt = value.indexOf('\n', b), end = endAt < 0 ? value.length : endAt;
  const lines = value.slice(start, end).split('\n'), mark = numbered ? /^\d+[.)] / : /^[-*+] /;
  const text = lines.every(l => mark.test(l)) ? lines.map(l => l.replace(mark, '')).join('\n')
    : lines.map((l, k) => `${numbered ? `${k + 1}.` : '-'} ${l.replace(/^(?:[-*+]|\d+[.)]) /, '')}`).join('\n');
  replaceText(start, end, text, a === b ? text.length : 0, text.length);
}
// A selected address becomes the link and the caret waits for its text; other text becomes the link's text, with url selected.
function formatLink() {
  const {value, selectionStart: a, selectionEnd: b} = message, inner = value.slice(a, b);
  if (/^https?:\/\/\S+$/i.test(inner)) return replaceText(a, b, `[](${inner})`, 1, 1);
  replaceText(a, b, `[${inner}](url)`, inner.length + 3, inner.length + 6);
}
for (const [icon, label, act] of [['bold', 'Bold', () => wrap('**')], ['italic', 'Italic', () => wrap('_')], ['code', 'Code', formatCode],
  ['bullets', 'Bulleted list', () => formatList(false)], ['numbers', 'Numbered list', () => formatList(true)], ['link', 'Link', formatLink]]) {
  const control = iconButton(icon, label, act);
  control.addEventListener('pointerdown', e => e.preventDefault()); // keeps the box's selection and the phone keyboard
  $('#format').append(control);
}
// Images come from the picker, a paste into the box, or a drop anywhere on the chat.
$('#attach').addEventListener('click', () => $('#picker').click());
$('#picker').addEventListener('change', e => { attachFiles(e.target.files); e.target.value = ''; message.focus(); });
message.addEventListener('paste', e => { if (!$('#attach').disabled && attachFiles(e.clipboardData?.files || [])) e.preventDefault(); });
const dragsFiles = e => [...(e.dataTransfer?.types || [])].includes('Files');
for (const type of ['dragenter', 'dragover']) $('.chat').addEventListener(type, e => {
  if (!dragsFiles(e) || $('#attach').disabled || $('.foot').hidden) return;
  e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; $('.card').classList.add('dropping');
});
$('.chat').addEventListener('dragleave', e => { if (!e.relatedTarget || !$('.chat').contains(e.relatedTarget)) $('.card').classList.remove('dropping'); });
$('.chat').addEventListener('drop', e => {
  $('.card').classList.remove('dropping');
  if (!dragsFiles(e) || $('#attach').disabled || $('.foot').hidden) return;
  e.preventDefault(); attachFiles(e.dataTransfer.files); message.focus();
});
// Opens what the address names, the way a pasted link does: after back and forward, and for links inside the app.
function route() {
  if ($('#dialog').dataset.kind === 'continuation') $('#dialog').close();
  if (document.body.dataset.page) $('#view-all').click(); // leave Workflows or Memories for the chat
  const target = linked(), list = listed();
  if (list) { current = null; missing = null; listing = list; query = $('#search').value = ''; $('#search').hidden = true; if (list !== 'heartbeat') showSidebar(true); else if (phone.matches) showSidebar(false); render(true); return; }
  if (target && !chatOf(target)) window.threads?.ensure(target);
  if (target && !chatOf(target)) { current = null; listing = null; missing = target; render(true); return; }
  openChat(target);
}
function navigate(href) { history.pushState(null, '', href); route(); }
addEventListener('popstate', route);
appLink($('#crumb'), listLink('threads'));
$('#view-all').addEventListener('click', () => { if (listing === 'heartbeat' && !document.body.dataset.page) openChat(null); query = $('#search').value = ''; $('#search').hidden = true; if (!phone.matches) showSidebar(true); renderSidebar(); });
$('#model').addEventListener('click', showPlan);
$('#share').addEventListener('click', () => { const space = currentSpace(); if (space) showSpace(space); });
$('#more').addEventListener('click', () => showMenu(chatMenu.hidden));
// The menu closes on a press elsewhere, on Escape, and when focus leaves it; arrow keys move between its items.
addEventListener('pointerdown', e => { if (!e.target.closest('#chat-menu, #more')) showMenu(false); });
chatMenu.addEventListener('focusout', e => { if (e.relatedTarget && !chatMenu.contains(e.relatedTarget) && e.relatedTarget !== $('#more')) showMenu(false); });
chatMenu.addEventListener('keydown', e => {
  const items = [...chatMenu.children], at = items.indexOf(document.activeElement);
  if (e.key === 'Escape') { showMenu(false); $('#more').focus(); }
  else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') items[(at + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length].focus();
  else return;
  e.preventDefault();
});
$('#pin').addEventListener('click', () => { pins = pins.includes(current) ? pins.filter(id => id !== current) : [...pins, current]; store('chat-pins', pins); render(); });
const search = $('#search');
search.addEventListener('input', () => { query = search.value; renderSidebar(); });
$('#search-toggle').addEventListener('click', () => { search.hidden = !search.hidden; search.value = query = ''; renderSidebar(); if (!search.hidden) search.focus(); });
// On wider screens the sidebar slides out and back as Amp's does, and the page widens with it. Phones keep the drawer.
let slide = 0;
const showSidebar = show => {
  const side = $('#sidebar'), run = ++slide;
  $('#show-side').hidden = show;
  $('#hide-side').setAttribute('aria-expanded', String(show)); $('#show-side').setAttribute('aria-expanded', String(show));
  const still = phone.matches || matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (still || side.hidden === !show && !side.classList.contains('slid')) { side.classList.remove('slid'); side.style.removeProperty('--side-width'); side.hidden = !show; return; }
  if (show) {
    side.classList.add('slid'); side.hidden = false; side.style.setProperty('--side-width', `${side.offsetWidth}px`);
    requestAnimationFrame(() => requestAnimationFrame(() => { if (run === slide) side.classList.remove('slid'); }));
  } else {
    side.style.setProperty('--side-width', `${side.offsetWidth}px`); side.classList.add('slid');
    const done = () => { if (run === slide) { side.hidden = true; side.classList.remove('slid'); } };
    side.addEventListener('transitionend', e => { if (e.target === side) done(); }, {once: true});
    setTimeout(done, 320);
  }
};
// Shortcuts: Ctrl+B (⌘B on a Mac) shows or hides the sidebar, Ctrl+Shift+K searches threads and Alt+Enter starts a new thread.
addEventListener('keydown', e => {
  if (e.isComposing || e.repeat || $('#dialog').open) return;
  const mod = (e.ctrlKey || e.metaKey) && !e.altKey, key = e.key.toLowerCase();
  if (mod && !e.shiftKey && key === 'b') { e.preventDefault(); showSidebar($('#sidebar').hidden); }
  else if (mod && e.shiftKey && key === 'k') {
    e.preventDefault(); showSidebar(true);
    if (search.hidden) $('#search-toggle').click(); else search.focus();
  } else if (e.altKey && !e.ctrlKey && !e.metaKey && e.key === 'Enter' && !$('#new-chat').disabled) { e.preventDefault(); $('#new-chat').click(); }
});
// A click or tap on the backdrop closes the dialog as Escape does. The page under a modal is inert, so only the
// topmost dialog sees it and nothing beneath activates. The press must start there too, so a drag out of the dialog stays.
{
  const dialog = $('#dialog');
  const outside = e => { const r = dialog.getBoundingClientRect(); return e.target === dialog && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom); };
  let pressedOutside = false;
  dialog.addEventListener('pointerdown', e => { pressedOutside = e.isPrimary && e.button === 0 && outside(e); });
  dialog.addEventListener('click', e => {
    if (!pressedOutside || !outside(e)) return;
    pressedOutside = false;
    if (dialog.requestClose) dialog.requestClose();
    else if (dialog.dispatchEvent(new Event('cancel', {cancelable: true}))) dialog.close();
  });
}
$('#hide-side').addEventListener('click', () => showSidebar(false));
$('#show-side').addEventListener('click', () => showSidebar(true));
for (const menu of document.querySelectorAll('.menu')) menu.addEventListener('click', () => showSidebar(true));
// The drawer holds the rail's views at its foot. A page chosen there closes it first, so the page opens without it.
const placeRail = () => { if (phone.matches) $('#sidebar').append($('.rail')); else document.body.prepend($('.rail')); render(); };
phone.addEventListener('change', placeRail);
$('.rail').addEventListener('click', e => { if (phone.matches && e.target.closest('#view-workflows, #view-memories, #view-activity')) showSidebar(false); }, true);
// The dimmed strip beside the open drawer closes it.
$('#sidebar').addEventListener('click', e => { if (phone.matches && e.clientX > $('#sidebar').getBoundingClientRect().right) showSidebar(false); });
// On a phone a swipe right on the page opens the drawer, and a swipe left on it or its strip closes it. The drawer
// follows the finger and settles by speed, else by distance. The outermost 32px belong to Safari's back swipe, which
// slides in its own picture of the last page, so a swipe from there is left to it rather than drawing a second drawer.
// Text fields and anything that scrolls sideways keep their touches too.
{
  const side = $('#sidebar'), EDGE = 32;
  let drag = null;
  const sideways = node => { for (let e = node; e && e !== document.body; e = e.parentElement) { const x = getComputedStyle(e).overflowX; if ((x === 'auto' || x === 'scroll') && e.scrollWidth > e.clientWidth) return true; } return false; };
  const place = shift => { side.style.setProperty('--shift', `${shift}px`); side.style.setProperty('--shade', String(1 + shift / drag.width)); };
  addEventListener('touchstart', e => {
    drag = null;
    if (!phone.matches || e.touches.length !== 1 || $('#dialog').open || side.classList.contains('settling')) return;
    const t = e.touches[0], open = !side.hidden;
    if (open ? !side.contains(e.target) : t.clientX < EDGE || e.target.closest('input, textarea, select, [contenteditable]') || sideways(e.target)) return;
    drag = {open, x: t.clientX, y: t.clientY, axis: null, samples: [[t.clientX, e.timeStamp]]};
  }, {passive: true});
  addEventListener('touchmove', e => {
    if (!drag || e.touches.length !== 1) return;
    const t = e.touches[0], dx = t.clientX - drag.x, dy = t.clientY - drag.y;
    if (!drag.axis) {
      if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return;
      drag.axis = Math.abs(dx) > Math.abs(dy) && (drag.open ? dx < 0 : dx > 0) ? 'x' : 'y';
      if (drag.axis === 'y') { drag = null; return; }
      side.hidden = false; side.classList.add('dragging'); drag.width = side.getBoundingClientRect().width;
    }
    e.preventDefault();
    place(Math.min(0, Math.max(-drag.width, drag.open ? dx : dx - drag.width)));
    drag.samples.push([t.clientX, e.timeStamp]); while (drag.samples.length > 2 && e.timeStamp - drag.samples[0][1] > 100) drag.samples.shift();
  }, {passive: false});
  const end = e => {
    if (!drag?.axis) { drag = null; return; }
    // Speed over the last 100ms before release, so a finger that stops before lifting settles by distance.
    const recent = drag.samples.filter(([, t]) => e.timeStamp - t <= 100), speed = recent.length < 2 ? 0 : (recent.at(-1)[0] - recent[0][0]) / Math.max(1, e.timeStamp - recent[0][1]);
    const shift = parseFloat(side.style.getPropertyValue('--shift'));
    // A cancel means the browser took the touch, so the drawer goes back to where it was.
    const open = e.type === 'touchcancel' ? drag.open : speed > 0.3 ? true : speed < -0.3 ? false : shift > -drag.width / 2;
    side.classList.replace('dragging', 'settling'); place(open ? 0 : -drag.width); drag = null;
    const done = () => { side.classList.remove('settling'); side.style.removeProperty('--shift'); side.style.removeProperty('--shade'); showSidebar(open); };
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) done(); else setTimeout(done, 220);
  };
  addEventListener('touchend', end); addEventListener('touchcancel', end);
}

// Follow replies while they are written, including in chats that are not open.
let polling = false, ticks = 0;
setInterval(async () => {
  const live = chats.find(isRunning);
  ticks++;
  // Other people write in spaces at any time: follow the open space every second and look for news elsewhere every few seconds.
  const shared = spacesEnabled && ready && !document.hidden && ticks % 3 === 0;
  const open = isSpaceChat(chatOf(current)) && !document.hidden;
  if (polling || outbox.some(j => j.sending) || !token || !(live || host.active || shared || open)) return;
  polling = true;
  // Redraw only on change, so reading, selecting text and scrolling are not disturbed.
  const shape = () => JSON.stringify([chats, spaces, host, member, owner, problem]), before = shape();
  try {
    if (shared || !(live || open)) await loadChats(true);
    else { if (live) await loadChat(live.session); if (open) await loadChat(current); }
    if (live && !isRunning(chatOf(live.session))) window.activity?.load(true);
    if (problem === UNREACHABLE) problem = null;
  } catch (error) { problem = error.message; }
  polling = false; if (shape() !== before) render();
}, 1000);

// New version: both hosts serve the page and its files uncached, so the page reads them once as it opens and again every
// few minutes while visible. Any difference offers a reload. A failed or signed-out read (Access redirects) changes nothing.
{
  const read = async path => {
    const response = await fetch(path, {cache: 'no-store', redirect: 'manual', credentials: 'same-origin'});
    if (!response.ok) throw new Error(`${path}: ${response.status}`);
    return response.text();
  };
  const files = async () => {
    const page = await read(location.pathname), doc = new DOMParser().parseFromString(page, 'text/html');
    const paths = [...doc.querySelectorAll('script[src], link[rel="stylesheet"][href]')].map(e => e.getAttribute('src') || e.getAttribute('href'));
    return [page, ...await Promise.all(paths.map(read))].join('\0');
  };
  let opened = null, checking = false, checked = 0;
  const check = async () => {
    if (checking || !$('#update').hidden || (opened !== null && document.hidden)) return;
    checking = true; checked = Date.now();
    try { const now = await files(); if (opened === null) opened = now; else if (now !== opened) $('#update').hidden = false; } catch (_) { /* try again next time */ }
    checking = false;
  };
  $('#update-now').addEventListener('click', () => location.reload());
  const commit = document.querySelector('meta[name="commit"]')?.content || '';
  if (/^[0-9a-f]{40}$/.test(commit)) Object.assign($('#commit'), { href: `https://github.com/odyslam/remorse/commit/${commit}`, textContent: commit.slice(0, 7), title: commit, hidden: false });
  setInterval(check, 5 * 60 * 1000);
  document.addEventListener('visibilitychange', () => { if (Date.now() - checked > 60 * 1000) check(); });
  check();
}

for (const e of document.querySelectorAll('[data-icon]')) setIcon(e, e.dataset.icon);
$('#view-team').addEventListener('click', showTeam);
$('#me').addEventListener('click', showSettings);
// The activity view (activity.js) is separate; it reads through this API and opens chats here.
window.chatApp = {api, markdown, titleOf, isRunning, chats: () => chats, signedIn: () => !!token, open: openChat, spaces: () => spaces, showSpace, renderSidebar, showSidebar,
  navigate, linkOf, render, sentImages, member: () => member, current: () => current, missing: () => missing, ready: () => ready, addChat: chat => { if (!chatOf(chat.session)) chats.push(chat); return chatOf(chat.session); },
  retainTasks(sessions) {
    chats = chats.filter(c => c.kind !== 'task' || sessions.has(c.session));
    if (current && !chatOf(current)) { missing = current; current = null; }
  },
  where: () => ({session: rootOf(chatOf(current))?.session || current, space: rootOf(chatOf(current))?.space || null})};
if (!token) problem = 'Open a private sign-in link to sign in.';
if (phone.matches && (linked() || listed())) showSidebar(false);
placeRail(); document.addEventListener('DOMContentLoaded', () => { if (token) loadChats(); }, {once: true});

// Dictation: the mic button transcribes speech into the message box with the browser's own speech recognition.
// Browsers without it hide the button. Recognition may run on the browser vendor's servers.
(() => {
  const Recognition = window.SpeechRecognition || window.webkitSpeechRecognition, mic = document.getElementById('mic'), box = document.getElementById('message');
  if (!mic || !box) return;
  if (!Recognition) return;
  setIcon(mic, 'mic');
  let listening = null;
  function finish(rec) {
    if (listening !== rec) return;
    listening = null; mic.classList.remove('on'); mic.setAttribute('aria-pressed', 'false'); mic.title = mic.ariaLabel = 'Dictate';
  }
  stopDictation = () => {
    if (!listening) return;
    const rec = listening;
    finish(rec); rec.abort();
  };
  mic.addEventListener('click', () => {
    if (listening) return listening.stop();
    const rec = new Recognition(), base = box.value && !/\s$/.test(box.value) ? `${box.value} ` : box.value;
    rec.continuous = true; rec.interimResults = true; rec.lang = navigator.language || 'en-US';
    rec.onresult = event => {
      if (listening !== rec) return;
      let text = '';
      for (const result of event.results) text += result[0].transcript;
      box.value = base + text; box.dispatchEvent(new Event('input', {bubbles: true}));
    };
    rec.onend = rec.onerror = () => finish(rec);
    try { rec.start(); } catch { return; }
    listening = rec; mic.classList.add('on'); mic.setAttribute('aria-pressed', 'true'); mic.title = 'Stop dictation';
  });
  document.getElementById('composer')?.addEventListener('submit', stopDictation);
})();
