'use strict';
const $ = id => document.getElementById(id);
let credential = '', snapshot, pending, busy = false, polling = false, refreshed = false, rendered = '';
const last = () => snapshot?.conversation.turns.at(-1);
function fail(error) { $('error').textContent = error.message || String(error); }
async function api(command) {
  const key = credential;
  const response = await fetch('./api', {method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+credential},body:JSON.stringify(command),credentials:'omit',redirect:'error',cache:'no-store'});
  const value = await response.json();
  if (key !== credential) throw new Error('Desk access changed. Reconnect.');
  if (!response.ok) { if(response.status === 401 || response.status === 403) lock(); throw new Error(value.error || 'Request failed'); }
  return value;
}
function draw(value) {
  if (snapshot && snapshot.conversation.binding.session === value.conversation.binding.session && snapshot.conversation.revision > value.conversation.revision) return;
  snapshot = value;
  if (pending && value.conversation.turns.some(t => t.request === pending.request && t.prompt === pending.prompt)) { pending = undefined; $('prompt').value = ''; }
  const binding = value.conversation.binding;
  $('identity').textContent = binding.context.scope.organization+' / '+binding.context.scope.principal+' / '+binding.context.scope.project;
  const host = value.host;
  $('policy').textContent = host.selection.provider+' · '+host.selection.model+' · '+value.conversation.turns.length+'/'+host.max_turns+' session turns · '+host.requests_per_turn+' provider requests per turn · '+host.timeout_ms+' ms deadline';
  const key = JSON.stringify([value.conversation.revision, host]);
  if (key !== rendered) {
    rendered = key;
    $('messages').replaceChildren();
    for (const turn of value.conversation.turns) {
      const item = document.createElement('article'), label = document.createElement('strong'), prompt = document.createElement('pre'), state = document.createElement('p'), answer = document.createElement('pre');
      label.textContent = 'You'; prompt.textContent = turn.prompt;
      state.textContent = turn.state.status === 'interrupted' ? 'Interrupted · '+turn.state.reason+' · partial output, not a completed result' : turn.state.status === 'running' ? 'Assistant · in progress' : 'Assistant · completed';
      answer.className = 'answer'; answer.textContent = turn.state.answer ?? turn.state.partial ?? '';
      item.append(label, prompt, state, answer); $('messages').append(item);
    }
  }
  const turn = last(), running = turn?.state.status === 'running', interrupted = turn?.state.status === 'interrupted';
  $('status').textContent = running ? host.stopping ? 'Stopping · dispatched work may have completed' : 'Working · '+turn.state.stage : interrupted ? 'Interrupted · '+turn.state.reason : turn ? 'Completed' : 'Ready';
  $('stop').hidden = !running; $('stop').disabled = host.stopping || busy;
  $('interrupted').hidden = !interrupted; if (!interrupted) $('ack').checked = false;
  $('uncertain').hidden = !pending; $('discard').disabled = !refreshed || busy;
  $('retry').disabled = busy || running;
  $('send').disabled = busy || running || !!pending || (interrupted && !$('ack').checked) || value.conversation.turns.length >= host.max_turns;
  $('prompt').disabled = busy || running || !!pending;
}
async function refresh() { const value = await api({op:'read'}); refreshed = true; draw(value); }
async function action(work) {
  if (busy) return;
  busy = true; $('error').textContent = ''; if(snapshot) draw(snapshot);
  try { await work(); } catch(error) { fail(error); }
  finally { busy = false; if(snapshot) draw(snapshot); }
}
$('connect').onclick = () => action(async () => {
  credential = $('credential').value; $('credential').value = '';
  try { await refresh(); $('signin').hidden = true; $('desk').hidden = false; }
  catch(error) { credential = ''; throw error; }
});
function lock() {
  credential = ''; snapshot = undefined; pending = undefined; rendered = '';
  $('messages').replaceChildren(); $('prompt').value = ''; $('error').textContent = '';
  $('desk').hidden = true; $('signin').hidden = false;
}
$('disconnect').onclick = lock;
$('refresh').onclick = () => action(refresh);
$('ack').onchange = () => { if(snapshot) draw(snapshot); };
$('send').onclick = () => action(async () => {
  if (!$('prompt').value.trim()) throw new Error('Write a message first.');
  const previous = last();
  pending = {op:'send',request:crypto.randomUUID(),prompt:$('prompt').value,after:previous?.request ?? null,acknowledge:previous?.state.status==='interrupted' && $('ack').checked ? previous.request : null};
  refreshed = false; draw(await api(pending));
});
$('retry').onclick = () => action(async () => { if(pending) { refreshed=false; draw(await api(pending)); } });
$('discard').onclick = () => action(async () => { await refresh(); if(pending) { pending=undefined; $('prompt').value=''; draw(snapshot); } });
$('stop').onclick = () => action(async () => { const turn=last(); if(turn?.state.status==='running') draw(await api({op:'stop',request:turn.request})); });
setInterval(async () => { if(!credential || busy || polling || document.hidden) return; polling=true; try { await refresh(); } catch(error) { fail(error); } finally { polling=false; } }, 1000);
