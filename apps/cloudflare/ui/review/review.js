'use strict';
const $ = id => document.getElementById(id);
const fields = ['copy-title','copy-summary','document','copy-evidence','uncertainty'];
const limits = {interval_ms:'Review interval (ms)',timeout_ms:'Attempt deadline (ms)',attempts:'Lifetime attempts',requests:'Lifetime provider requests',requests_per_attempt:'Requests per attempt',request_bytes:'Provider request bytes',page_gates:'Conversation gates per window',page_bytes:'Conversation bytes per window',proposals:'Pending proposal limit'};
let credential = '', generation = 0, snapshot, selected, target, inspected, next = null, searchQuery = '', busy = false, dirty = false;
const proposal = () => snapshot?.pending.find(p => p.id === selected);
for (const [key, text] of Object.entries(limits)) {
  const label = document.createElement('label'), input = document.createElement('input');
  label.textContent = text; input.type = 'number'; input.min = '1'; input.step = '1'; input.id = 'policy-'+key; label.append(input); $('policy').append(label);
}
async function api(command) {
  const epoch = generation;
  const response = await fetch('./api',{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+credential},body:JSON.stringify(command),credentials:'omit',redirect:'error',cache:'no-store'});
  const value = await response.json();
  if (epoch !== generation) throw new Error('Desk access changed. Reconnect.');
  if (!response.ok) { if ([401,403].includes(response.status)) lock(); throw new Error(value.error || 'Request refused or outcome uncertain. Refresh before continuing.'); }
  return value;
}
function clearEditor() {
  target = inspected = undefined; next = null; $('audience').value = ''; $('kind').value = 'observation';
  for (const id of fields) $(id).value = '';
  $('query').value = ''; $('matches').replaceChildren(); $('target-preview').textContent = '';
  $('use-target').hidden = true; $('more').hidden = true; $('target-label').textContent = 'New note · search for the concept before adding it';
  $('approve-ack').checked = false; $('retry-ack').checked = false; dirty = false;
}
function markDirty() { dirty = true; $('approve-ack').checked = false; buttons(); }
function buttons() {
  for (const button of document.querySelectorAll('button')) button.disabled = busy;
  $('disconnect').disabled = false;
  $('approve').disabled = busy || dirty || !$('approve-ack').checked || !proposal()?.publication.copy || proposal()?.publication.conflict;
  $('retry-publication').disabled = busy || !$('retry-ack').checked;
  $('enable').disabled = busy || !$('schedule-ack').checked || snapshot?.phase.status === 'running';
  $('dismiss').disabled = busy || proposal()?.publication.status === 'writing';
}
function setCopy(copy) {
  $('audience').value = copy.audience; target = copy.target;
  $('kind').value = copy.kind;
  for (const [id, key] of [['copy-title','title'],['copy-summary','summary'],['document','document'],['copy-evidence','evidence'],['uncertainty','uncertainty']]) $(id).value = copy[key];
  targetLabel();
}
function targetLabel() { $('target-label').textContent = target ? 'Full replacement: '+target.id+' · expected revision '+target.revision : 'New note · search for the concept before adding it'; }
function renderDetail() {
  clearEditor(); const p = proposal(); $('detail').hidden = !p; if (!p) return;
  $('title').textContent = p.draft.title;
  $('source').textContent = 'Private session '+p.source_session+' · request '+p.request+' · '+(p.at_ms === null ? 'time unknown' : new Date(p.at_ms).toISOString());
  $('evidence').textContent = 'Human excerpt:\n'+p.draft.excerpt+'\n\nProposed summary:\n'+p.draft.summary+'\n\nProposed note:\n'+p.draft.document+'\n\nUncertainty:\n'+p.draft.uncertainty;
  const publication = p.publication;
  $('editor').hidden = publication.status !== 'editing'; $('approval').hidden = publication.status !== 'editing' || !publication.copy;
  $('writing').hidden = publication.status !== 'writing'; $('outcome').textContent = '';
  $('preview').textContent = ''; $('writing-preview').textContent = '';
  if (publication.status === 'editing') {
    if (publication.copy) { setCopy(publication.copy); $('preview').textContent = JSON.stringify(publication.copy,null,2); }
    $('outcome').textContent = publication.conflict ? 'Target changed. Nothing was overwritten. Reread it, prepare a fresh complete copy and approve again.' : 'Not published · private review';
  } else if (publication.status === 'writing') {
    $('outcome').textContent = 'Publication pending or uncertain · request '+publication.mutation.request;
    $('writing-preview').textContent = JSON.stringify(publication.mutation,null,2);
  } else {
    $('outcome').textContent = 'Saved · '+publication.receipt.space.visibility+' · '+publication.receipt.id+' · revision '+publication.receipt.revision+' · receipt '+publication.receipt.request+(publication.current.revision !== publication.receipt.revision ? ' · Note has changed since this approval' : ' · Content read back and verified');
    $('preview').textContent = JSON.stringify(publication.current,null,2);
    $('approval').hidden = false; $('approve').hidden = true; $('approve-ack').parentElement.hidden = true;
  }
  if (publication.status !== 'saved') { $('approve').hidden = false; $('approve-ack').parentElement.hidden = false; }
}
function draw(value) {
  snapshot = value;
  $('identity').textContent = value.scope.organization+' / '+value.scope.principal+' / '+value.scope.project;
  $('status').textContent = 'Review '+value.phase.status+' · '+value.attempts+' attempts · '+value.requests+' provider requests · cursor '+value.cursor+(value.phase.reason ? ' · '+value.phase.reason : '')+(value.phase.waiting ? ' · '+value.phase.waiting : '')+(value.phase.attempt ? ' · attempt '+value.phase.attempt : '');
  if (value.phase.policy) for (const key of Object.keys(limits)) $('policy-'+key).value = value.phase.policy[key];
  $('schedule-ack').checked = false;
  $('proposals').replaceChildren();
  if (!value.pending.length) $('proposals').textContent = 'No proposals yet. Scheduled review only runs after completed human conversation turns.';
  if (!value.pending.some(p => p.id === selected)) selected = value.pending[0]?.id;
  for (const p of value.pending) {
    const button = document.createElement('button'); button.textContent = p.draft.title+' · '+p.publication.status; button.setAttribute('aria-current',String(selected === p.id));
    button.onclick = () => { if (dirty && !confirm('Discard unsaved edits?')) return; selected = p.id; draw(snapshot); }; $('proposals').append(button);
  }
  renderDetail(); buttons();
}
async function refresh() { draw(await api({op:'read'})); }
async function action(work) {
  if (busy) return; busy = true; const epoch = generation; $('error').textContent = ''; buttons();
  try { await work(); } catch (error) { if (epoch === generation) $('error').textContent = error.message || String(error); }
  finally { busy = false; buttons(); }
}
function lock() {
  generation++; credential = ''; snapshot = selected = undefined; clearEditor();
  for (const id of ['identity','status','title','source','evidence','outcome','preview','writing-preview','error']) $(id).textContent = '';
  for (const key of Object.keys(limits)) $('policy-'+key).value = '';
  $('proposals').replaceChildren(); $('desk').hidden = true; $('signin').hidden = false; $('credential').value = '';
}
$('connect').onclick = () => action(async () => { credential = $('credential').value; $('credential').value = ''; await refresh(); $('signin').hidden = true; $('desk').hidden = false; });
$('disconnect').onclick = lock;
$('refresh').onclick = () => action(async () => { if (!dirty || confirm('Discard unsaved edits and refresh?')) await refresh(); });
$('audience').onchange = () => { const audience = $('audience').value; clearEditor(); $('audience').value = audience; markDirty(); };
for (const id of [...fields,'kind']) $(id).oninput = markDirty;
for (const id of ['approve-ack','retry-ack','schedule-ack']) $(id).onchange = buttons;
$('new-note').onclick = () => { target = undefined; targetLabel(); markDirty(); };
async function search(after) {
  if (!$('audience').value) throw new Error('Choose the audience first.');
  const value = await api({op:'search',audience:$('audience').value,query:searchQuery,after});
  next = value.next; $('more').hidden = !next; $('matches').replaceChildren();
  if (!value.entries.length) $('matches').textContent = 'No matching notes in this audience.';
  for (const entry of value.entries) {
    const button = document.createElement('button'); button.textContent = entry.title+' · revision '+entry.revision;
    button.onclick = () => action(async () => { inspected = await api({op:'inspect',audience:$('audience').value,id:entry.id}); $('target-preview').textContent = JSON.stringify(inspected,null,2); $('use-target').hidden = false; }); $('matches').append(button);
  }
}
$('search').onclick = () => action(async () => { searchQuery = $('query').value; await search(null); });
$('more').onclick = () => action(() => search(next));
$('use-target').onclick = () => {
  if (inspected && target?.id === inspected.id) { target = {id:inspected.id,revision:inspected.revision}; targetLabel(); markDirty(); return; }
  if (!inspected || (dirty && !confirm('Start the correction from this current note? Unsaved fields will be replaced.'))) return;
  target = {id:inspected.id,revision:inspected.revision}; const note = inspected.state.note;
  setCopy({audience:$('audience').value,target,kind:note.kind,title:note.title,summary:note.summary,document:note.document,evidence:'',uncertainty:''}); markDirty();
};
$('save').onclick = () => action(async () => {
  const copy = {audience:$('audience').value,target:target || null,kind:$('kind').value,title:$('copy-title').value,summary:$('copy-summary').value,document:$('document').value,evidence:$('copy-evidence').value,uncertainty:$('uncertainty').value};
  if (!copy.audience || fields.some(id => !$(id).value.trim())) throw new Error('Choose an audience and complete every reviewed-copy field.');
  if (target) { const current = await api({op:'inspect',audience:copy.audience,id:target.id}); if (current.revision !== target.revision) throw new Error('Target changed. Search and reread it before saving a fresh correction.'); }
  draw(await api({op:'edit',revision:snapshot.revision,id:selected,copy}));
});
for (const [id, op] of [['approve','approve'],['reconcile','reconcile'],['retry-publication','retry_publication'],['dismiss','dismiss']]) $(id).onclick = () => action(async () => {
  if (op === 'approve' && (dirty || !$('approve-ack').checked)) return;
  if (op === 'retry_publication' && !$('retry-ack').checked) return;
  if (op === 'dismiss' && !confirm('Remove this proposal from review? Saved canonical memory is not deleted.')) return;
  draw(await api({op,revision:snapshot.revision,id:selected}));
});
$('pause').onclick = () => action(async () => { draw(await api({op:'pause',revision:snapshot.revision})); });
$('enable').onclick = () => action(async () => {
  if (!$('schedule-ack').checked) return;
  const policy = Object.fromEntries(Object.keys(limits).map(key => [key,Number($('policy-'+key).value)]));
  if (Object.values(policy).some(v => !Number.isSafeInteger(v) || v <= 0)) throw new Error('Enter a positive integer for every policy limit.');
  const incomplete = snapshot.phase.status === 'incomplete';
  draw(await api({op:incomplete?'retry':'enable',revision:snapshot.revision,policy,...(incomplete?{acknowledge:snapshot.phase.attempt}:{})}));
});
