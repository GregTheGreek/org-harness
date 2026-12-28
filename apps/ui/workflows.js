'use strict';
// Workflows: the server's `workflows` operation. Rust decides what exists and its status; this page only shows them.
// Learning and follow-ups from sources run by default, so the page offers no switch. Loaded after app.js and reuses its api, node, button and setIcon.
(() => {
  ICONS.flow = '<circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M8.5 6H14a3 3 0 0 1 3 3v6.5M15.5 18H10a3 3 0 0 1-3-3V8.5"/>';
  ICONS.arrow = '<path d="M5 12h14M13 6l6 6-6 6"/>';
  ICONS.chevron = '<path d="m9 6 6 6-6 6"/>';
  const STATUS = {on: 'On', paused: 'Off', off: 'Off', failing: 'Failing', template: 'Template'};
  const OUTCOME = {succeeded: 'Done', failed: 'Failed', running: 'Running', skipped: 'Skipped'};
  const HISTORY = {latest_only: 'Only the latest pass is kept.', not_recorded: 'This server keeps no run history for it.'};
  let list = null, problem = null, timer = null, open = false;
  // Rows start collapsed; the ones a person opened stay open across the periodic reload.
  const expanded = new Set();
  const page = document.getElementById('workflows'), tab = document.getElementById('view-workflows');

  const when = at => { const text = ago(at); const t = node('time', undefined, text); t.dateTime = new Date(at).toISOString(); t.title = new Date(at).toLocaleString(); return t; };

  async function load() {
    try { const reply = await api({op: 'workflows'}); list = reply.workflows; problem = null; }
    catch (error) { problem = error.message; }
    if (open) draw();
  }
  function runs(workflow) {
    const wrap = node('div', 'wf-runs');
    wrap.append(node('div', 'wf-label', 'Recent runs'));
    if (!workflow.runs.length) wrap.append(node('div', 'wf-empty', 'No runs yet.'));
    for (const run of workflow.runs) {
      const line = node('div', `wf-run ${run.outcome}`);
      const summary = node('span', 'wf-run-summary', run.summary); summary.title = run.summary;
      line.append(run.outcome === 'running' ? node('span', 'spin') : node('span', 'wf-dot'), node('span', 'wf-run-outcome', OUTCOME[run.outcome]), summary, when(run.at_ms));
      wrap.append(line);
    }
    if (HISTORY[workflow.history]) wrap.append(node('div', 'wf-empty', HISTORY[workflow.history]));
    return wrap;
  }
  function card(workflow) {
    const item = node('article', `wf-card ${workflow.status}`); item.dataset.workflow = workflow.id;
    const open = expanded.has(workflow.id), details = node('div', 'wf-details'); details.id = `wf-details-${workflow.id}`; details.hidden = !open;
    // The row is a disclosure button.
    const head = node('div', 'wf-head'), disclose = button('', () => {
      const now = !expanded.has(workflow.id);
      if (now) expanded.add(workflow.id); else expanded.delete(workflow.id);
      details.hidden = !now; disclose.setAttribute('aria-expanded', String(now)); item.classList.toggle('open', now);
    });
    disclose.className = 'wf-disclose'; disclose.dataset.focus = `disclose-${workflow.id}`;
    disclose.setAttribute('aria-expanded', String(open)); disclose.setAttribute('aria-controls', details.id);
    disclose.append(setIcon(node('span', 'wf-chevron'), 'chevron'), node('span', 'wf-name', workflow.name), node('span', `wf-status ${workflow.status}`, STATUS[workflow.status] || workflow.status));
    head.append(disclose);
    item.classList.toggle('open', open);
    const flow = node('div', 'wf-flow'), step = (label, text) => { const s = node('div', 'wf-step'); s.append(node('div', 'wf-label', label), node('div', undefined, text)); return s; };
    flow.append(step('When', workflow.source), setIcon(node('span', 'wf-arrow'), 'arrow'), step('Then', workflow.action));
    const detail = node('p', `wf-detail${workflow.status === 'failing' ? ' error' : ''}`, workflow.detail);
    if (workflow.next_at_ms) detail.append(document.createTextNode(` Next: ${new Date(workflow.next_at_ms).toLocaleString([], {weekday: 'short', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit'})}.`));
    details.append(flow, detail);
    if (workflow.control.kind === 'launch') details.append(node('p', 'wf-hint', `Set at launch. ${workflow.control.hint}`));
    if (workflow.control.kind === 'none') details.append(node('p', 'wf-hint', `Not connected. ${workflow.control.reason}`));
    if (workflow.status !== 'template') details.append(runs(workflow));
    item.append(head, details);
    return item;
  }
  function draw() {
    // Redrawing replaces the rows, so keep keyboard focus on the same control.
    const focused = document.activeElement?.dataset?.focus;
    const body = page.querySelector('.wf-body'); body.replaceChildren();
    if (problem) { const p = node('div', 'status error', problem); p.setAttribute('role', 'alert'); body.append(p); }
    if (!list) { if (!problem) body.append(working('Loading workflows…')); return; }
    const live = list.filter(w => w.status !== 'template'), templates = list.filter(w => w.status === 'template');
    const running = live.filter(w => w.status === 'on').length;
    page.querySelector('.wf-count').textContent = `${running} of ${live.length} running`;
    body.append(section('On this server'), ...live.map(card));
    if (templates.length) body.append(section('Templates'), node('p', 'wf-hint wf-intro', 'Ideas with no integration yet. They cannot be switched on and have never run.'), ...templates.map(card));
    if (focused) body.querySelector(`[data-focus="${focused}"]`)?.focus();
  }

  function show(on) {
    open = on; page.hidden = !on; document.body.dataset.page = on ? 'workflows' : '';
    if (on) document.getElementById('sidebar').hidden = true; // Leaving goes through All threads, which shows the sidebar again.
    document.querySelector('.chat').hidden = on;
    tab.classList.toggle('on', on); tab.setAttribute('aria-pressed', String(on));
    clearInterval(timer);
    if (on) { draw(); load(); timer = setInterval(() => { if (!document.hidden) load(); }, 10000); }
  }
  setIcon(tab.querySelector('[data-icon]'), 'flow');
  window.workflowsView = {reset() {
    if (open) show(false);
    list = problem = null; expanded.clear();
    page.querySelector('.wf-body').replaceChildren();
    page.querySelector('.wf-count').textContent = '';
  }};
  tab.addEventListener('click', () => {
    if (!token) return;
    show(true); sessionStorage.setItem('remorse-page', 'workflows');
  });
  document.getElementById('view-all').addEventListener('click', () => { if (open) show(false); });
  page.querySelector('.wf-refresh').addEventListener('click', load);
  // Reloading the tab keeps this page open.
  document.getElementById('view-all').addEventListener('click', () => sessionStorage.removeItem('remorse-page'));
  if (token && sessionStorage.getItem('remorse-page') === 'workflows') show(true);
})();
