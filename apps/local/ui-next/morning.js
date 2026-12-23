'use strict';
// Morning card: the first visit of each local day starts with what happened, the One Thing and today's 3.
// Uses $, node, icon, api and toast from app.js.

const localDate = (d = new Date()) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
let morning = null, mStep = 1, mChoice = null, mTyped = '', mPicks = [], mBusy = false;

function clearMorning() {
  morning = null; mStep = 1; mChoice = null; mTyped = ''; mPicks = []; mBusy = false;
  $('#today-date').textContent = ''; $('#today-date').classList.remove('focus');
  $('#hero-eyebrow').textContent = 'Today'; $('#hero-eyebrow').classList.remove('focus');
  $('#three').replaceChildren(); $('#replan').hidden = true;
  $('#lock').classList.remove('leaving'); $('#lock').hidden = false;
  $('#lock').replaceChildren(node('p', 'lock-card', 'Open a fresh private desk URL to continue.'));
}
async function loadMorning() {
  if (!token) { clearMorning(); return; }
  try {
    const current = await api({op: 'morning', command: {command: 'today', date: localDate()}});
    if (current.date !== localDate()) return loadMorning();
    morning = current;
  } catch (error) {
    clearMorning();
    if (token) {
      const card = node('div', 'lock-card', 'The morning plan could not be loaded. Nothing was submitted.');
      const retry = node('button', 'ink-pill', 'Check saved plan'); retry.addEventListener('click', loadMorning); card.append(retry); $('#lock').replaceChildren(card);
    }
    return;
  }
  paintFocus();
  if (!morning.plan) openMorning(); else $('#lock').hidden = true;
}

const isFresh = () => morning.case === 'fresh';
const candidates = () => isFresh() ? [] : morning.suggestions.slice(0, 3);
const chosenId = () => mChoice === 'typed' || mChoice === null ? null : candidates()[mChoice].id;
// Fresh: the goal is the focus and all 3 priorities are starters. Otherwise: One Thing plus up to 2.
const maxPicks = () => isFresh() ? 3 : 2;
const others = () => morning.suggestions.filter(s => s.id !== chosenId()).slice(0, 5);
const focusText = () => mChoice === 'typed' || isFresh() ? mTyped.trim() : candidates()[mChoice].text;

function openMorning() {
  if (!token || !morning || mBusy) return;
  mStep = 1; mChoice = null; mTyped = ''; mPicks = []; mBusy = false;
  $('#lock').hidden = false; $('#lock').classList.remove('leaving');
  drawMorning();
}

function drawMorning() {
  if (!token || !morning) return;
  const lock = $('#lock'), card = node('form', 'lock-card');
  card.addEventListener('submit', e => e.preventDefault());
  const labels = ['What happened', isFresh() ? 'Your goal' : 'One Thing', "Today's 3"];
  const steps = node('div', 'steps');
  labels.forEach((l, i) => steps.append(node('span', i + 1 === mStep ? 'on' : i + 1 < mStep ? 'done' : '', `${i + 1 < mStep ? '✓' : i + 1} ${l}`)));
  card.append(steps);
  const foot = node('div', 'lock-foot'), verdict = node('div', 'verdict'); verdict.setAttribute('role', 'status');
  const next = (label, action, enabled = true) => {
    const b = node('button', 'ink-pill', label); b.type = 'submit'; b.disabled = !enabled || mBusy;
    b.insertAdjacentHTML('beforeend', icon('chevron')); b.addEventListener('click', action); return b;
  };
  const skip = () => { const b = node('button', 'skip', 'Take a light day'); b.type = 'button'; b.addEventListener('click', () => commit({kind: 'light'}, [])); return b; };

  if (mStep === 1) {
    card.append(node('h2', undefined, morning.overnight.head));
    const ul = node('ul', 'night'); for (const line of morning.overnight.lines) ul.append(node('li', undefined, line)); if (ul.children.length) card.append(ul);
    foot.append(node('span'), next('Continue', () => { mStep = 2; drawMorning(); }));
  } else if (mStep === 2) {
    const typed = isFresh() || mChoice === 'typed';
    card.append(node('h2', undefined, isFresh() ? 'What are you working toward this month?' : morning.case === 'goals' ? "Nothing is open, so let's pick from your goals." : "What's the one thing that makes everything else easier today?"));
    card.append(node('p', 'meta', isFresh() ? 'One sentence. It becomes your first goal, and tomorrow the suggestions start from it.' : 'Ranked from your chats, drafts and notes. This plan does not approve a send, publish memory or start a task.'));
    const list = node('div', 'cands');
    candidates().forEach((c, i) => list.append(choice(c.text, c.why, mChoice === i, 'radio', () => { mChoice = i; drawMorning(); })));
    if (!isFresh()) list.append(choice('Something else…', "Write it yourself; only length and required text are checked", mChoice === 'typed', 'radio', () => { mChoice = 'typed'; drawMorning(); }));
    if (list.children.length) card.append(list);
    if (typed) {
      const ta = node('textarea'); ta.rows = 2; ta.value = mTyped;
      ta.placeholder = isFresh() ? 'e.g. Close a $2M bridge round by Jan 15' : 'One outcome, finished or decided by tonight';
      ta.addEventListener('input', () => { mTyped = ta.value; });
      ta.addEventListener('keydown', e => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); card.querySelector('button[type=submit]')?.click(); } });
      card.append(ta, verdict); setTimeout(() => ta.focus());
    }
    foot.append(skip(), next('Continue', async event => {
      if (mBusy || !token) return;
      if (typed) {
        if (!mTyped.trim()) return;
        mBusy = true; event.currentTarget.disabled = true; verdict.className = 'verdict wait'; verdict.textContent = 'Checking your answer…';
        try {
          const r = await api({op: 'morning', command: {command: 'check', kind: isFresh() ? 'goal' : 'one_thing', text: mTyped}});
          mBusy = false; verdict.className = `verdict ${r.ok ? 'ok' : 'no'}`; verdict.textContent = r.reason;
          if (!r.ok) { event.target.closest('button').disabled = false; return; }
        } catch (error) { mBusy = false; verdict.className = 'verdict no'; verdict.textContent = error.message; if (token) event.target.closest('button').disabled = false; return; }
      }
      mPicks = others().slice(0, maxPicks()).map(s => s.id);
      mStep = 3; drawMorning();
    }, mChoice !== null || isFresh()));
  } else {
    card.append(node('h2', undefined, "Today's 3"));
    const rest = others();
    card.append(node('p', 'meta', isFresh() ? "Three small ways to get started. Swap any you don't want." : rest.length ? "Your One Thing plus the next suggestions. Swap any you don't want." : "Nothing else is open, so today is just your One Thing."));
    const list = node('div', 'cands');
    if (!isFresh()) { const f = node('div', 'cand on fixed'); f.append(node('span', 'n', '1')); const t = node('span'); t.append(node('b', undefined, focusText()), node('small', undefined, 'Your One Thing')); f.append(t); list.append(f); }
    for (const s of rest) list.append(choice(s.text, s.why, mPicks.includes(s.id), 'box', () => {
      if (mPicks.includes(s.id)) mPicks = mPicks.filter(id => id !== s.id); else if (mPicks.length < maxPicks()) mPicks.push(s.id);
      drawMorning();
    }));
    card.append(list, verdict);
    const total = mPicks.length + (isFresh() ? 0 : 1);
    foot.append(node('span', 'meta', `${total} of ${isFresh() ? 3 : Math.min(3, rest.length + 1)} chosen`), next('Start my day', () => {
      const focus = mChoice === 'typed' || isFresh() ? {kind: 'typed', text: mTyped.trim(), goal: isFresh()} : {kind: 'suggestion', id: chosenId()};
      commit(focus, mPicks, verdict);
    }));
  }
  card.append(foot);
  lock.replaceChildren(card);
}

function choice(title, why, on, mark, onClick) {
  const b = node('button', `cand ${on ? 'on' : ''}`); b.type = 'button';
  b.append(node('span', mark)); const t = node('span'); t.append(node('b', undefined, title)); if (why) t.append(node('small', undefined, why)); b.append(t);
  b.addEventListener('click', onClick); return b;
}

async function commit(focus, priorities, verdict) {
  if (mBusy || !token || !morning) return; mBusy = true;
  const generation = authGeneration;
  try {
    morning = await api({op: 'morning', command: {command: 'commit', date: localDate(), revision: morning.revision, focus, priorities}});
    $('#lock').classList.add('leaving');
    setTimeout(() => { if (generation === authGeneration && token) { $('#lock').hidden = true; mBusy = false; } }, 350);
    paintFocus();
  } catch (error) {
    mBusy = false;
    if (!token) return;
    const reconcile = node('button', 'ink-pill', 'Check saved plan'); reconcile.type = 'button'; reconcile.addEventListener('click', loadMorning); $('#lock').append(reconcile);
    if (verdict) { verdict.className = 'verdict no'; verdict.textContent = error.message; } else toast(error.message);
  }
}

function paintFocus() {
  const plan = morning?.plan, h1 = $('#today-date'), eyebrow = $('#hero-eyebrow'), three = $('#three');
  three.replaceChildren(); $('#replan').hidden = !plan;
  const date = new Date().toLocaleDateString([], {weekday: 'short', month: 'short', day: 'numeric'});
  if (!plan) { h1.textContent = date; h1.classList.remove('focus'); eyebrow.classList.remove('focus'); eyebrow.textContent = 'Today'; return; }
  const light = plan.focus.kind === 'light';
  eyebrow.classList.add('focus'); h1.classList.add('focus');
  eyebrow.textContent = `${light ? 'Light day' : plan.focus.source === 'goal' ? "This month's goal" : "Today's one thing"} · ${date}`;
  h1.textContent = light ? 'Taking a light day. Existing tasks are unchanged.' : plan.focus.text;
  plan.priorities.forEach((p, i) => { const chip = node('span', 'p'); chip.append(node('span', 'n', String(i + (light || plan.focus.source === 'goal' ? 1 : 2))), document.createTextNode(p)); three.append(chip); });
}

$('#replan').addEventListener('click', openMorning);
loadMorning();
// A new local day starts a new morning.
let mDay = localDate();
setInterval(() => { if (localDate() !== mDay) { mDay = localDate(); loadMorning(); } }, 60000);
