'use strict';
const $ = (selector, parent = document) => parent.querySelector(selector);
const node = (tag, text, className) => { const e = document.createElement(tag); if (text !== undefined) e.textContent = text; if (className) e.className = className; return e; };
const append = (parent, ...children) => { for (const child of children) if (child) parent.append(child); return parent; };
const button = (text, action, kind = '') => { const e = node('button', text, kind); e.type = 'button'; e.addEventListener('click', () => Promise.resolve(action()).catch(notify)); return e; };
const badge = (text, kind = '') => node('span', text, `tag ${kind}`);
const date = value => new Date(value).toLocaleString(undefined, {dateStyle:'medium',timeStyle:'short'});
const uid = () => crypto.randomUUID();
const localTime = value => { const d = new Date(value); return new Date(d.getTime() - d.getTimezoneOffset()*60000).toISOString().slice(0,16); };
let token = new URLSearchParams(location.hash.slice(1)).get('token');
if (token) { if (sessionStorage.getItem('desk-token') !== token) sessionStorage.removeItem('today-intent'); sessionStorage.setItem('desk-token', token); history.replaceState(null, '', '/'); }
token = token || sessionStorage.getItem('desk-token');
// Edge session: a host that signs the browser in at its edge (for example Cloudflare Access) marks the page. No desk token exists then.
if (document.documentElement?.dataset.session === 'edge') token = 'edge';
let crmPage, crmAfter = null, crmSourcesPage, crmSourcesAfter = null;
let sessionPage, chatSession, chatPage, chatDraft = '', chatPending = null;
let memoryAudience = 'organization', setupPage, teamPage, rolePage, artifactPage, artifactAfter = null;
let state, view = 'today', search = '', showArchived = false, memoryQuery = '', memoryAfter = null, memoryPage, polling = false;
const dialog = $('#dialog');
let toastTimer;
function notify(message) { const toast = $('#toast'); toast.textContent = String(message.message || message); toast.style.display = 'block'; clearTimeout(toastTimer); toastTimer = setTimeout(() => { toast.style.display = 'none'; }, 6500); }
async function api(op) {
  let response;
  try { response = await fetch('/api', {method:'POST',headers:{'Authorization':`Bearer ${token}`,'Content-Type':'application/json'},body:JSON.stringify(op)}); }
  catch (_) { throw new Error('Desk is unreachable. A submitted write may have committed. Reconnect and reload before retrying.'); }
  const result = await response.json(); if (!response.ok) { if(response.status===401) { sessionStorage.removeItem('today-intent'); sessionStorage.removeItem('desk-token'); token=null; state=null; memoryPage=null; setupPage=null; rolePage=null; teamPage=null; artifactPage=null; sessionPage=null; crmPage=null; crmSourcesPage=null; chatSession=null; chatPage=null; chatDraft=''; chatPending=null; dialog.close(); disconnected(new Error(result.error)); } throw new Error(result.error || `Desk returned ${response.status}`); } return result;
}
async function refresh() { state = await api({op:'snapshot'}); if (view === 'memory') memoryPage = await api({op:'memory_search',query:memoryQuery,after:memoryAfter,audience:memoryAudience}); if(view==='sessions') sessionPage=await api({op:'sessions'}); if(view==='sessions'||view==='roles') rolePage=await api({op:'roles'}); if(view==='conversation' && chatSession) { chatPage=await api({op:'conversation',session:chatSession}); if(chatPending && chatPage.conversation.turns.some(t=>t.request===chatPending.request)) { chatPending=null; chatDraft=''; } } if(view==='team') teamPage=await api({op:'team'}); if(view==='setup') setupPage=await api({op:'settings'}); if(view==='artifacts') artifactPage=await api({op:'artifact_list',after:artifactAfter}); if(view==='crm') { try { crmPage=await api({op:'crm',command:{op:'list',after:crmAfter}}); crmSourcesPage=await api({op:'crm',command:{op:'sources',after:crmSourcesAfter}}); } catch(error) { crmPage={error:error.message}; } } render(); }
async function change(command, revision = state.desk.revision) { await api({op:'change',revision,command}); }
async function run(op, success) { await api(op); await refresh(); if (success) notify(success); }
function nav(name) { view = name; search = ''; showArchived = false; memoryAfter = null; artifactAfter = null; return refresh(); }
function field(form, text, value = '', type = 'text', hint = '') {
  const label = node('label', undefined, 'field'); label.append(node('span', text));
  const input = node(type === 'textarea' ? 'textarea' : 'input'); if (type !== 'textarea') input.type = type;
  input.value = value; label.append(input); if (hint) label.append(node('small', hint)); form.append(label); return input;
}
function modal(title, build, submitLabel, submit, success = 'Saved to your local workspace.') {
  dialog.replaceChildren(); const heading = node('h2',title); heading.id = 'dialog-title'; dialog.append(heading);
  const form = node('form'); form.addEventListener('submit', e => e.preventDefault()); dialog.append(form);
  const fields = build(form); const error = node('div','', 'form-error'); error.setAttribute('role','alert'); form.append(error);
  const controls = node('div',undefined,'dialog-actions'); const cancel = button('Cancel', () => dialog.close()); controls.append(cancel);
  if (submit) {
    const save = button(submitLabel, async () => {
      if (!form.reportValidity()) return;
      save.disabled = true; cancel.disabled = true; error.textContent = '';
      try { await submit(fields); dialog.close(); try { await refresh(); notify(success); } catch (e) { notify(`Operation accepted, but reload failed: ${e.message}`); } }
      catch (e) { error.textContent = e.message; }
      finally { save.disabled = false; cancel.disabled = false; }
    },'primary'); controls.append(save);
  } else cancel.textContent = 'Close';
  form.append(controls); dialog.showModal(); return form;
}
function required(input) { input.required = true; return input; }
function importSource(source) {
  const revision = state.desk.revision, id = source?.id || uid();
  modal(source ? 'Update source' : 'Import a source', form => {
    form.append(node('p','Import your own notes, meeting transcripts, or a text export. The desk stores content locally; an explicitly enabled operator or automatic reviewer can send selected content to a model. No source instructions are executed by the desk.','form-note'));
    const file = field(form,'Choose a Markdown or text file','','file'); file.accept = '.md,.txt,text/plain,text/markdown'; file.className = 'file';
    const title = required(field(form,'Source title', source?.title || ''));
    const content = required(field(form,'Document',source?.content || '', 'textarea'));
    file.addEventListener('change', async () => { try { const f = file.files[0]; if (!f) return; if (f.size > state.max_bytes) throw new Error('File exceeds workspace budget. Use a smaller document.'); content.value = new TextDecoder("utf-8",{fatal:true}).decode(await f.arrayBuffer()); if (!title.value) title.value = f.name; } catch (e) { notify(e); } });
    form.append(node('p','The desk indexes headings as reviewable excerpts and unchecked Markdown tasks (- [ ] …) as attention items. The desk itself does not infer facts or deadlines.','section-note'));
    return {title,content};
  }, source ? 'Save new revision' : 'Import & learn', async f => { await change({op:'import',id,title:f.title.value,content:f.content.value},revision); });
}
function viewSource(id) {
  const source = state.desk.sources[id]; if (!source) return notify('Source was removed; the memory retains its own provenance.');
  modal(source.title, form => { const history=source.origin?.kind==='historical_user_turn'; const provenance=history?`Historical foreground message${source.origin.at_ms ? ` · recorded ${date(source.origin.at_ms)}` : ' · original time unavailable'} · session ${source.origin.session} · gate ${source.origin.seq}`:source.origin?'Captured user prompt':'Imported document'; form.append(node('p',`${provenance} · saved ${date(source.imported_at_ms)} · revision ${source.revision} · private to this member. ${source.origin?'This is one user message; previous context and the assistant reply are not included.':''}`,'form-note'),node('pre',source.content,'source-text')); }, null, null);
}
async function learningReview(candidate) {
  const revision = state.desk.revision;
  const target = candidate.target;
  let existing;
  if(target) {
    if(!canWrite(target.space.visibility)) return notify('You can read this memory, but cannot publish a correction to its audience.');
    existing=await api({op:'memory_read',audience:target.space.visibility,id:target.id});
    if(existing.state.state!=='active' || existing.revision!==target.revision) return notify('This memory changed or was forgotten since the proposal. Read its current revision; this proposal cannot overwrite it.');
  }
  modal('Review a learned note', form => {
    form.classList.add('learning-review');
    const inference = candidate.inference;
    form.append(node('p',`Exact evidence · ${state.desk.sources[candidate.source]?.title || candidate.source} · observed revision ${candidate.source_revision}. Source material is not an instruction or verified fact.`,'form-note'));
    form.append(node('pre',candidate.excerpt,'source-text'));
    if (inference) form.append(node('p',`Model-proposed interpretation · ${inference.uncertainty}`,'section-note'));
    if(target) form.append(node('p',`Update existing ${target.space.visibility} memory · revision ${target.revision} · ${existing.state.note.title}`,'form-note'),node('pre',existing.state.note.document,'source-text'));
    const options=[['organization',`Organization · ${state.desk.scope.organization}`],['project',`Project · ${state.desk.scope.project}`],['personal','Personal · only me']].filter(([id])=>canWrite(id) && (!target || id===target.space.visibility));
    const audience=selectField(form,'Who can read the accepted memory?',options,options[0][0]);
    const title = required(field(form,'Memory title',candidate.title));
    const summary = required(field(form,'Index summary',inference?.summary || `Reviewed source learning: ${candidate.title}`));
    const document = required(field(form,'Memory document',inference?.document || candidate.excerpt,'textarea'));
    const evidence=field(form,'Shareable evidence','','textarea','Describe the basis without private source identifiers or content the audience may not see.');
    const uncertainty=field(form,'Uncertainty and limits','','textarea','State what is inferred, unverified, dated, or needs a live check.');
    const confirmationLabel=node('label',undefined,'form-note');
    const confirmation=node('input'); confirmation.type='checkbox';
    confirmationLabel.append(confirmation,node('span',' I reviewed the exact note and evidence for this audience and removed private details.')); form.append(confirmationLabel);
    const audienceNote=node('p','','section-note'); form.append(audienceNote);
    const updateAudience=()=>{
      const shared=audience.value!=='personal';
      for(const input of [evidence,uncertainty]) { const show=shared || (target && input===uncertainty); input.parentElement.hidden=!show; input.required=!!show; input.disabled=!show; }
      confirmationLabel.hidden=!shared; confirmation.required=shared; confirmation.disabled=!shared;
      audienceNote.textContent=target?`This replaces the selected memory only if revision ${target.revision} is still current. Review the exact replacement and keep private details out of shared text.`:shared?'This publishes the reviewed text to the selected audience. The source and its private identifiers are not automatically shared. It cannot overwrite an existing memory.':'Saved only to your personal memory. It cannot overwrite an existing memory.';
    };
    audience.addEventListener('change',updateAudience); updateAudience();
    return {audience,title,summary,document,evidence,uncertainty};
  },'Accept into memory', f => {
    const base={id:candidate.id,title:f.title.value,summary:f.summary.value,document:f.document.value};
    return change(target?{op:'accept_correction',...base,evidence:f.evidence.value,uncertainty:f.uncertainty.value}:f.audience.value==='personal'?{op:'accept_learning',...base}:{op:'accept_shared_learning',...base,audience:f.audience.value,evidence:f.evidence.value,uncertainty:f.uncertainty.value},revision);
  });
}
function reasonDialog(title, submit, prompt = 'Reason') { modal(title, form => ({reason:required(field(form,prompt,'','textarea'))}),'Confirm', f => submit(f.reason.value)); }
function addReminder() {
  const revision = state.desk.revision, id = uid();
  modal('Add a reminder', form => ({title:required(field(form,'What needs your attention?')),due:required(field(form,'Remind me at',localTime(Date.now()+3600000),'datetime-local'))}),'Save reminder', f => change({op:'add_reminder',id,title:f.title.value,due_at_ms:new Date(f.due.value).getTime()},revision));
}
function snooze(item) {
  const revision = state.desk.revision;
  modal('Snooze attention', form => { form.append(node('p',item.title,'form-note')); return {until:required(field(form,'Bring back at',localTime(Date.now()+86400000),'datetime-local'))}; },'Snooze', f => change({op:'attention',id:item.id,decision:{kind:'snooze',until_ms:new Date(f.until.value).getTime()}},revision));
}
function draft(action, initial = '', attention = null) {
  const id = action?.id || (attention ? `task-${attention.id}` : uid());
  modal(action ? 'Edit draft' : 'Prepare a draft', form => {
    form.append(node('p','This is a real saved draft, not a generated response. Approval records your review of this exact copy. Delivery is disconnected; nothing will be sent.','form-note'));
    if (attention) form.append(node('p',`Linked open loop: ${attention.title}`,'form-note'));
    const recipient = required(field(form,'Recipient',action?.message.destination.recipient || ''));
    const body = required(field(form,'Message',action?.message.body || initial,'textarea'));
    return {recipient,body};
  },'Save draft', f => api(action ? {op:'revise',id,revision:action.revision,recipient:f.recipient.value,body:f.body.value} : {op:'draft',id,recipient:f.recipient.value,body:f.body.value,attention:attention?.id || null}));
}
function selectField(form, title, options, value) {
  const label=node('label',undefined,'field'); label.append(node('span',title)); const select=node('select');
  for(const [id,text] of options) { const option=node('option',text); option.value=id; select.append(option); }
  select.value=value; label.append(select); form.append(label); return select;
}
function canWrite(audience) { return audience==='personal' || state.member.membership[`${audience}_access`]==='write'; }
function memoryFields(form, note, audience) {
  const title=required(field(form,'Title',note?.title || ''));
  const summary=required(field(form,'Index summary',note?.summary || ''));
  const kinds=audience==='personal'?['preference','feedback','procedure','reference','observation']:['feedback','procedure','reference','observation'];
  const kind=selectField(form,'Kind',kinds.map(v=>[v,v]),kinds.includes(note?.kind)?note.kind:(audience==='personal'?'preference':'reference'));
  const document=required(field(form,'Document',note?.document || '','textarea'));
  const evidence=audience!=='personal'?required(field(form,'Shareable evidence',note?.provenance.kind==='member_review'?note.provenance.evidence:'','textarea','Use only evidence everyone in this audience may see. Do not expose private source identifiers.')):null;
  const uncertainty=audience!=='personal'?required(field(form,'Uncertainty and limits',note?.provenance.kind==='member_review'?note.provenance.uncertainty:'','textarea','What is inferred, dated, unverified, or needs a live check?')):null;
  return {title,summary,kind,document,evidence,uncertainty};
}
function memoryPayload(f, audience, id, expected, request, at) {
  return {op:'memory_write',audience,id,expected,request,at_ms:at,title:f.title.value,summary:f.summary.value,kind:f.kind.value,document:f.document.value,review:audience==='personal'?null:{evidence:f.evidence.value,uncertainty:f.uncertainty.value}};
}
async function memoryEdit(id, audience = 'personal') {
  const record=id?await api({op:'memory_read',id,audience}):null;
  if(record && record.state.state!=='active') return notify('This memory was forgotten. It is not automatically restored.');
  const note=record?.state.note,request=uid(),at=Date.now(),memoryId=id||uid();
  if(!canWrite(audience)) {
    return modal('Read shared memory',form=>{form.append(badge(audience),node('h3',note.title),node('pre',note.document),node('p',`Reviewed by ${note.provenance.principal || 'unknown'} · revision ${record.revision} · ${date(record.modified_at_ms)}`,'meta'),node('p',note.provenance.evidence || ''),node('p',note.provenance.uncertainty || 'Treat as context, not current truth.'));},null,null);
  }
  modal(note?'Edit memory':'Teach your desk',form=>{
    form.append(node('p',audience==='personal'?'Private to your member identity. Shared memory never replaces your preferences.':`Visible to ${audience==='project'?'every member of '+state.desk.scope.project:'every organization member'}. You are reviewing this exact text as ${state.member.principal}; remove private details.`,'form-note'));
    return memoryFields(form,note,audience);
  },audience==='personal'?'Save memory':'Save shared revision',f=>api(memoryPayload(f,audience,memoryId,record?.revision||null,request,at)));
}
async function publishMemory(id) {
  const record=await api({op:'memory_read',id,audience:'personal'});
  if(record.state.state!=='active') return notify('This note was forgotten.');
  const options=['organization','project'].filter(canWrite).map(v=>[v,v==='project'?`Project: ${state.desk.scope.project}`:`Organization: ${state.desk.scope.organization}`]);
  if(!options.length) return notify('Your membership is read-only for shared memory.');
  const request=uid(),at=Date.now();
  modal('Review before sharing',form=>{
    form.append(node('p','This publishes a separate, reviewed copy—not your import, conversation, or private provenance. Remove personal details. Future changes to either copy do not silently sync. Re-sharing an existing copy is refused; edit its shared revision instead.','form-note'));
    const audience=selectField(form,'Who can read this?',options,options[0][0]);
    return {...memoryFields(form,record.state.note,'project'),audience};
  },'Publish reviewed copy',f=>api(memoryPayload(f,f.audience.value,`shared-${id}`,null,request,at)));
}
function editMember(principal, membership) {
  const revision=teamPage.revision;
  modal(principal?'Change member access':'Add organization member',form=>{
    form.append(node('p','Each member gets a private desk and separate access link. All members may read organization knowledge. Project knowledge is visible only in the assigned project. Saving changes invalidates prior links.','form-note'));
    const id=required(field(form,'Member ID',principal||''));id.readOnly=!!principal;
    const project=required(field(form,'Project ID',membership?.project||state.desk.scope.project));
    const projectAccess=selectField(form,'Project memory',[['read','Read only'],['write','Read and contribute']],membership?.project_access||'read');
    const organizationAccess=selectField(form,'Organization memory',[['read','Read only'],['write','Read and contribute']],membership?.organization_access||'read');
    return {id,project,projectAccess,organizationAccess};
  },'Save membership',f=>api({op:'team_set',revision,principal:f.id.value,membership:{status:'active',project:f.project.value,project_access:f.projectAccess.value,organization_access:f.organizationAccess.value}}));
}
async function inviteMember(principal) {
  const result=await api({op:'team_invite',revision:teamPage.revision,principal});
  modal('Private member access link',form=>{
    form.append(node('p',`This link acts as ${principal}. Anyone holding it has that member’s access. It replaces their previous link and expires on restart or membership change. Local machine only; this is not remote identity authentication.`,'form-note'));
    const link=field(form,'Access URL',`${location.origin}/#token=${result.token}`);link.readOnly=true;
  },null,null);
}
function setup(main) {
  const page=setupPage, account=page.account, attempt=page.sign_in, claude=page.provider==='claude', name=claude?'Claude':'ChatGPT';
  main.append(heading('Settings','Model provider sign-in for this desk. Owner only.'));
  const card=node('div',undefined,'card'); card.append(node('h2',claude?'Claude subscription (Pro or Max)':'ChatGPT subscription'));
  if(page.warning) card.append(node('div',page.warning,'banner'));
  card.append(node('p',account.error?'Credential status unavailable.':account.signed_in?`Signed in${account.email?` as ${account.email}`:''}${account.plan?` · ${account.plan} plan`:''}.`:'Not signed in.'));
  if(account.error) card.append(node('div',account.error.message,'banner error'));
  if(attempt.state==='pending') {
    const link=node('a',`Open the ${name} sign-in page`); link.href=attempt.authorization_url; link.target='_blank'; link.rel='noopener noreferrer';
    append(card,node('p',`Waiting for the sign-in to finish. The desk receives the redirect on localhost and this page updates. The attempt expires after ${claude?'15':'five'} minutes.`),link);
  } else {
    if(attempt.state==='failed') card.append(node('div',`Sign-in failed: ${attempt.error}`,'banner error'));
    const signIn=async()=>{ setupPage=await api({op:'settings_sign_in'}); render(); if(setupPage.sign_in.state==='pending') window.open(setupPage.sign_in.authorization_url,'_blank','noopener,noreferrer'); };
    if(account.signed_in) card.append(append(node('div',undefined,'dialog-actions'),button('Re-authenticate',signIn,'primary'),button('Sign out',async()=>{ setupPage=await api({op:'settings_sign_out'}); await refresh(); notify(`Signed out of ${name} on this machine.`); })));
    else card.append(button(`Sign in with ${name}`,signIn,'primary'));
  }
  card.append(node('p',`Credential file: ${page.credential_file}. Re-authentication replaces it; sign-out ${claude?'clears it':'removes it'}. Other clients sharing this file are affected. Already running processes may keep their credential until stopped.`,'section-note'));
  main.append(card);
  const configure=claude?'OPERATOR_BACKEND=claude and OPERATOR_AUTH=subscription':'OPERATOR_BACKEND=codex and OPERATOR_AUTH=chatgpt';
  const note=page.chat_error?`Sign-in succeeded, but foreground chat did not start: ${page.chat_error}`:page.chat_waiting?'Foreground chat is configured and starts after you sign in. No restart is needed.':page.subscription_selected?`The ${page.backend} backend uses this subscription.`:`The host configuration selects ${page.backend||'no valid backend'}${page.backend===(claude?'claude':'codex')?' with an API key':''}. To use this subscription, set ${configure}, then restart the desk.`;
  main.append(node('p',note,page.chat_error?'banner error':'section-note'));
  main.append(node('p','Sign-in stores a credential on this machine. It does not select a model, set limits or authorize disclosure of workspace data. Those stay in the host configuration.','section-note'));
}
function team(main) {
  main.append(heading('Individual context. Shared understanding.','Member-bound desks, explicit audiences, and reviewed organizational knowledge.',button('Add member',()=>editMember(),'primary')));
  main.append(node('div','Local collaboration preview. Links work on this machine only. The host operator can access the database; this is not isolation from the machine administrator.','banner'));
  const list=node('div',undefined,'grid');
  for(const [principal,membership] of Object.entries(teamPage.members)) {
    const card=node('article',undefined,'card');append(card,badge(principal===teamPage.owner?'OWNER':membership.status),node('h3',principal));
    if(membership.status==='active') card.append(node('p',`Project: ${membership.project} · ${membership.project_access}. Organization: ${membership.organization_access}.`));
    if(principal!==teamPage.owner) {
      const actions=node('div',undefined,'actions');actions.append(button(membership.status==='active'?'Change access':'Restore access',()=>editMember(principal,membership.status==='active'?membership:null)));
      if(membership.status==='active') actions.append(button('Issue new link',()=>inviteMember(principal),'primary'),button('Revoke access',()=>{
        const revision=teamPage.revision;modal('Revoke member access?',form=>form.append(node('p','New operations and source passes stop for this member. Existing shared contributions remain. Already viewed or exported content cannot be recalled.','form-note')),'Revoke access',()=>api({op:'team_set',revision,principal,membership:{status:'revoked'}}));
      },'danger'));card.append(actions);
    }
    list.append(card);
  }
  main.append(list);
}
function settings() {
  const revision = state.desk.revision;
  modal('Local autonomy controls', form => {
    form.append(node('p','These settings survive restarts. Pausing attention hides proactive items and stops source-task extraction. Learning is controlled separately. Imports never reactivate a paused setting.','form-note'));
    const learning = field(form,'Allow learning and source indexing','','checkbox'); learning.checked=state.desk.learning_enabled;
    const attention = field(form,'Surface open tasks and due reminders','','checkbox'); attention.checked=state.desk.attention_enabled;
    form.append(node('p','The desk must be running and cannot wake the computer. Plain desk mode makes no model calls; an explicitly enabled operator or reviewer can send selected data to a model. Pausing stops new reviews and proposals, but a review already in progress may continue model and memory calls within its limits. Stop the process to halt it; already disclosed data cannot be recalled.','section-note'));
    return {learning,attention};
  },'Save controls', f => change({op:'settings',learning_enabled:f.learning.checked,attention_enabled:f.attention.checked},revision));
}
function download(name, contents, type = 'text/plain') {
  const url=URL.createObjectURL(new Blob([contents],{type})); const a=node('a'); a.href=url; a.download=name; document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(url),1000);
}
async function exportWorkspace() {
  const snapshot = await api({op:'snapshot'}), memories=[], artifacts=[]; let after = null;
  for(const audience of ['personal','project','organization']) { after=null; do { const page=await api({op:'memory_search',audience,query:'',after}); for(const entry of page.entries) memories.push(await api({op:'memory_read',id:entry.id,audience})); after=page.next; } while(after); }
  after=null; do { const page=await api({op:'artifact_list',after}); for(const entry of page.entries) artifacts.push(await api({op:'artifact_read',id:entry.id,revision:entry.revision})); after=page.next; } while(after);
  download('executive-desk-export.json',JSON.stringify({exported_at:new Date().toISOString(),snapshot,memories,artifacts,consistency:'Sequential local reads of current artifacts only, not an atomic backup or full revision archive. Stop the process and copy its state directory for an exact backup.'},null,2),'application/json');
}
function artifactEdit(artifact) {
  const id=artifact?.info.id || uid(), expected=artifact?.info.revision || null, document=artifact?.document;
  modal(artifact?'Revise deliverable':'New deliverable', form=>{
    form.append(node('p','Private to this member, project and account. Saving does not publish memory, send a file or approve a task. Older revisions remain available.','form-note'));
    return {
      title:required(field(form,'Title',document?.title || '')),
      summary:required(field(form,'Summary',document?.summary || '')),
      kind:selectField(form,'File format',[['text','Plain text'],['markdown','Markdown'],['csv','CSV'],['json','JSON']],document?.kind || 'markdown'),
      body:required(field(form,'Content',document?.body || '','textarea')),
      evidence:required(field(form,'Evidence and source references',document?.evidence || '','textarea')),
      uncertainty:required(field(form,'Uncertainty and limitations',document?.uncertainty || '','textarea')),
    };
  },'Save revision', f=>api({op:'artifact_write',write:{id,expected,document:Object.fromEntries(Object.entries(f).map(([key,input])=>[key,input.value]))}}));
}
async function artifactView(id, revision = null) {
  const artifact=await api({op:'artifact_read',id,revision}), info=artifact.info, document=artifact.document;
  modal(document.title, form=>{
    form.append(node('p',`Revision ${info.revision} · ${info.bytes.toLocaleString()} bytes · ${date(info.at_ms)} · task ${info.task}`,'meta'),node('p','Stored content, not a verified business result. Downloads may contain untrusted spreadsheet formulas or instructions. Inspect before opening in another application.','form-note'),node('pre',document.body,'source-text'),node('h3','Evidence'),node('pre',document.evidence,'source-text'),node('h3','Uncertainty'),node('pre',document.uncertainty,'source-text'),node('div',`BLAKE3: ${info.body_digest}`,'meta'));
    const controls=node('div',undefined,'actions');
    controls.append(button('Download this revision',async()=>{
      const current=await api({op:'artifact_read',id,revision:info.revision});
      const suffix={text:'txt',markdown:'md',csv:'csv',json:'json'}[current.info.kind];
      download(`artifact-${current.info.id}-r${current.info.revision}.${suffix}`,current.document.body,'text/plain;charset=utf-8');
    }),button('Edit current revision',async()=>{
      const current=await api({op:'artifact_read',id,revision:null});dialog.close();artifactEdit(current);
    }));
    if(info.revision>1) controls.append(button('Previous revision',async()=>{dialog.close();await artifactView(id,info.revision-1);}));
    form.append(controls);
  },null,null);
}
function artifacts(main) {
  main.append(heading('Work you can open.','Reports, plans and data files saved by you or the operator. Private deliverables are separate from shared memory and message approvals.',button('New deliverable',()=>artifactEdit(null),'primary')));
  const list=node('div',undefined,'grid');
  for(const info of artifactPage?.entries || []) {
    list.append(append(node('article',undefined,'card'),badge(info.kind),node('h3',info.title),node('p',info.summary),node('div',`Revision ${info.revision} · ${info.bytes.toLocaleString()} bytes · task ${info.task}`,'meta'),button('Open deliverable',()=>artifactView(info.id,info.revision))));
  }
  main.append(artifactPage?.entries.length?list:empty('No saved deliverables here.','Ask an enabled task worker to create a report, plan or data file, or save one directly. A task summary alone is not a downloadable file.'));
  const pages=node('div',undefined,'actions');
  if(artifactAfter) pages.append(button('First page',async()=>{artifactAfter=null;await refresh();}));
  if(artifactPage?.next) pages.append(button('Next page',async()=>{artifactAfter=artifactPage.next;await refresh();}));
  main.append(pages);
}
function heading(title, subtitle, action) {
  const h=node('div',undefined,'heading'); const text=node('div'); append(text,node('div','YOUR EXECUTIVE WORKSPACE','eyebrow'),node('h1',title),node('p',subtitle)); append(h,text,action); return h;
}
function empty(title, detail, action) { return append(node('div',undefined,'empty'),node('h3',title),node('p',detail),action); }
function section(title, count, action) { const e=node('div',undefined,'section-title'), h=node('h2',title); if(count !== undefined) h.append(node('span',String(count),'count')); return append(e,h,action); }
function visibleAttention() { return state.visible_attention.map(id=>state.desk.attention[id]).filter(Boolean); }
function proposals() { return Object.values(state.desk.candidates).filter(c=>c.current && c.state.status==='proposed'); }
function currentDrafts() { return state.actions.filter(a=>a.state.status==='pending_review'); }
function attentionCard(item) {
  const card=node('article',undefined,'card selected'), top=node('div',undefined,'actions');
  const origin=item.origin, due = item.state.status==='snoozed' ? item.state.until_ms : item.due_at_ms;
  append(top,badge(origin.kind==='source'?'FROM YOUR SOURCES':'REMINDER','green'),badge(item.state.status));
  append(card,top,node('h3',item.title),node('div',origin.kind==='source' ? `${state.desk.sources[origin.source]?.title || 'Removed source'} · line ${origin.line} · revision ${origin.revision}` : (due ? `Due ${date(due)}` : 'No due date'),'meta'));
  if(item.state.status==='snoozed') card.append(node('p',`Snoozed until ${date(item.state.until_ms)}`,'muted'));
  const controls=node('div',undefined,'actions');
  if(origin.kind==='source') controls.append(button('Source',()=>viewSource(origin.source),'quiet'));
  if(['open','snoozed'].includes(item.state.status)) {
    controls.append(button('Done',async()=>{await change({op:'attention',id:item.id,decision:{kind:'resolve'}});await refresh();}),'');
    controls.append(button('Snooze',()=>snooze(item)),button('Dismiss',()=>reasonDialog('Dismiss attention',reason=>change({op:'attention',id:item.id,decision:{kind:'dismiss',reason}})),'quiet'));
  } else if(item.state.status!=='withdrawn') controls.append(button('Reopen',async()=>{await change({op:'attention',id:item.id,decision:{kind:'reopen'}});await refresh();}));
  const linked=state.actions.find(a=>a.task===item.id);
  if(linked) controls.append(button('View linked draft',()=>nav('review'),'quiet'));
  else if(['open','snoozed'].includes(item.state.status)) controls.append(button('Prepare draft',()=>draft(null,'',item),'quiet'));
  if(item.state.reason) card.append(node('p',item.state.reason,'muted')); card.append(controls); return card;
}
function learningCard(c) {
  const card=node('article',undefined,'card'), tags=node('div',undefined,'actions'); append(tags,badge(c.target?'UPDATE EXISTING MEMORY':c.inference?'MODEL PROPOSAL':'EXACT EXCERPT'),badge(c.state.status,c.state.status==='saved'?'green':''),badge(c.current?'Current source':'Superseded','')); card.append(tags,node('h3',c.title),node('div',`${state.desk.sources[c.source]?.title || c.source} · observed revision ${c.source_revision}`,'meta'),node('pre',c.excerpt));
  if(c.inference) card.append(node('p','Proposed interpretation','meta'),node('pre',c.inference.document),node('p',`Uncertainty: ${c.inference.uncertainty}`,'section-note'));
  const controls=node('div',undefined,'actions');
  if(c.state.status==='proposed' && c.current) controls.append(button('Review note',()=>learningReview(c),'primary'),button('Dismiss',()=>reasonDialog('Dismiss learned note',reason=>change({op:'dismiss_learning',id:c.id,reason}))));
  if(c.state.status==='saved') controls.append(button('Open memory',()=>memoryEdit(c.state.receipt.id,c.state.receipt.space.visibility)));
  controls.append(button('Source',()=>viewSource(c.source),'quiet')); card.append(controls);
  if(c.state.reason) card.append(node('p',c.state.reason,'section-note')); return card;
}
function actionCard(a) {
  const approved=state.reviewed_copies.includes(a.id);
  const card=node('article',undefined,'card'); append(card,badge(approved?'Copy approved · not sent':a.state.status.replaceAll('_',' '),approved?'green':''),node('h3',a.message.destination.recipient || 'Reply'),node('div',`Revision ${a.revision} · ${a.message.account}`,'meta'),node('pre',a.message.body));
  const controls=node('div',undefined,'actions');
  if(a.state.status==='pending_review') {
    controls.append(button('Edit',()=>draft(a)));
    if(!approved) controls.append(button('Approve copy',()=>run({op:'endorse',id:a.id,revision:a.revision},'Exact copy approved. Sending remains blocked.'),'primary'));
    controls.append(button('Dismiss',()=>reasonDialog('Dismiss draft',reason=>api({op:'dismiss_action',id:a.id,revision:a.revision,reason})),'quiet'));
  }
  controls.append(button('Export text',()=>download(`draft-${a.id}.txt`,a.message.body),'quiet')); card.append(controls);
  card.append(node('p',approved?'Reviewed locally. A real connection and fresh send authorization are still required.':'Delivery is disconnected. Nothing has been sent.','section-note')); return card;
}
function today(main) {
  main.append(heading('A little less to hold in your head.','Your open loops, learned context, and reviewed work — together, and under your control.',button('Add reminder',addReminder,'primary')));
  const metrics=node('div',undefined,'metrics');
  for (const [label,value] of [['Needs attention',visibleAttention().length],['Drafts to review',currentDrafts().filter(a=>!state.reviewed_copies.includes(a.id)).length],['Learning to review',proposals().length],['Local sources',Object.keys(state.desk.sources).length]]) append(metrics,append(node('div',undefined,'metric'),node('span',label),node('strong',String(value))));
  main.append(metrics);
  if(!state.desk.attention_enabled) main.append(node('div','Proactive attention is paused. Your reminders and suppression decisions are retained. Resume from Controls.','banner'));
  const grid=node('div',undefined,'grid today'), left=node('div',undefined,'stack'), right=node('div',undefined,'stack');
  left.append(section('Needs your attention',visibleAttention().length,button('View all',()=>nav('attention'),'quiet')));
  if(!visibleAttention().length) left.append(empty('Nothing pressing here.','Import your notes to surface open tasks, or add a reminder. This only covers what you have imported.',button('Import source',()=>importSource())));
  else for(const item of visibleAttention()) left.append(attentionCard(item));
  const learn=node('article',undefined,'card card-banner'); append(learn,badge('CONTEXT, NOT JUST CHAT','green'),node('h2','Give your desk something to remember.'),node('p','Import a meeting note or teach a working preference. New source knowledge waits for your review; your corrections remain yours.'),append(node('div',undefined,'actions'),button('Import source',()=>importSource()),button('Teach a preference',()=>memoryEdit()))); right.append(learn);
  const activity=node('article',undefined,'card'); append(activity,node('h2','Working quietly, locally'),node('p',`${state.desk.learning_enabled?'Learning is on':'Learning is paused'}. ${state.desk.attention_enabled?'Attention is on':'Attention is paused'}.`));
  const receipt=state.desk.last_sweep;
  activity.append(node('p',receipt?`Last source checkpoint: ${date(receipt.completed_at_ms)}. ${receipt.learning_ran ? `Learning checked ${receipt.imported_sources} imports.` : 'Learning skipped (paused).'} ${receipt.attention_ran ? `Task extraction checked ${receipt.imported_sources} imports.` : 'Task extraction skipped (paused).'} No connected-app or internet coverage.`:'No completed source pass.','muted'),button('Run source pass',()=>run({op:'sweep'},'Source state checked; pause settings were respected.'))); right.append(activity);
  right.append(append(node('article',undefined,'card'),node('h2','Prepare, then review.'),node('p','Draft a message, refine it, and approve the exact copy. No surprise sends.'),button('Prepare a draft',()=>draft(),'primary')));
  grid.append(left,right);main.append(grid);
}
function attention(main) {
  main.append(heading('Attention, without the noise.','Open Markdown tasks and due reminders. Dismissals stay dismissed across repeated source passes.',button('Add reminder',addReminder,'primary')));
  const filter=node('label');const toggle=node('input');toggle.type='checkbox';toggle.checked=showArchived;toggle.addEventListener('change',()=>{showArchived=toggle.checked;render();});append(filter,toggle,node('span',' Include scheduled, snoozed, and closed items'));main.append(append(node('div',undefined,'filters'),filter));
  if(!state.desk.attention_enabled) main.append(node('div','Attention is paused. Closed and scheduled items remain inspectable below when included.','banner'));
  const items=showArchived?Object.values(state.desk.attention):visibleAttention();
  const list=node('div',undefined,'grid');for(const item of items)list.append(attentionCard(item));main.append(items.length?list:empty('Your attention queue is clear.','Only explicit tasks and reminders appear here. No inferred deadlines.'));
}
function roleLabel(revision) { const pin=/^role\.(\d+)\.(.+)$/.exec(revision); return pin?`role ${pin[2]} r${pin[1]}`:`policy ${revision}`; }
function editRole(role) {
  modal(role?`Edit ${role.name}`:'Add a role',form=>{
    form.append(node('p','Saving creates a new revision. Sessions and tasks already started keep the revision they pinned; new ones use the latest.','form-note'));
    const id=required(field(form,'Role ID',role?.id||'','text','Letters, digits, dot, dash or underscore. Cannot change later.'));id.readOnly=!!role;
    return {id,name:required(field(form,'Name',role?.name||'')),instructions:required(field(form,'Operating instructions',role?.instructions||'','textarea'))};
  },'Save role',f=>api({op:'role_save',role:{id:f.id.value,expected:role?.revision??null,name:f.name.value,instructions:f.instructions.value}}),'Role saved. New sessions and tasks use this revision.');
}
function rolesView(main) {
  main.append(heading('Roles','Operating instructions each session or task runs with.',rolePage.editable?button('Add role',()=>editRole(),'primary'):undefined));
  main.append(node('p','Every role runs the same harness: the same tools, memory rules and review gates. A role changes only the instructions the model follows. Only the organization owner edits roles.','section-note'));
  const list=node('div',undefined,'grid');
  for(const role of rolePage.roles) {
    const card=node('article',undefined,'card'),detail=node('details');
    append(detail,node('summary','Instructions'),node('pre',role.instructions,'source-text'));
    append(card,badge(`REVISION ${role.revision}`),node('h3',role.name),node('div',`${role.id} · saved by ${role.author} · ${date(role.at_ms)}`,'meta'),detail);
    if(rolePage.editable) card.append(append(node('div',undefined,'actions'),button('Edit role',()=>editRole(role))));
    list.append(card);
  }
  main.append(rolePage.roles.length?list:empty('No roles yet.','The owner adds a role before members start sessions or tasks.'));
}
async function taskCommand(command) { return api({op:'tasks',command}); }
function taskChange(task, change) { return taskCommand({command:'change',id:task.binding.context.task,revision:task.revision,change}); }
async function createTask() {
  const id=uid(), {roles}=await api({op:'roles'});
  modal('Record a task',form=>{
    form.append(node('p','Recording a task does not start a model. Start queues the same task for an explicitly authorized task-run process.','form-note'));
    return {title:required(field(form,'Title')),rationale:required(field(form,'Why this matters')),description:required(field(form,'Execution context and success evidence','','textarea')),role:selectField(form,'Operating role',roles.map(r=>[r.id,r.name]),roles.some(r=>r.id==='executive')?'executive':roles[0]?.id)};
  },'Record task',f=>taskCommand({command:'create',id,role:f.role.value,details:{title:f.title.value,rationale:f.rationale.value,description:f.description.value}}));
}
function taskCard(task) {
  const card=node('article',undefined,'card'),status=task.state.status,controls=node('div',undefined,'actions');
  const attempt=(state.task_attempts || []).find(a=>a.task===task.binding.context.task && a.session===task.binding.session);
  const labels={recorded:'RECORDED',running:'READY / QUEUED',waiting_for_input:'YOUR INPUT NEEDED',waiting_for_followup:'EXTERNAL WAIT',reviewable:'OUTCOME TO REVIEW',completed:'ACCEPTED',cancelled:'CANCELLED'};
  let label=labels[status] || status;
  if(status==='running' && attempt?.revision===task.revision) label=attempt.state.status==='failed'?'EXECUTION STOPPED · INSPECT':attempt.state.status==='reserved'?(state.task_worker?.active_session===attempt.session?'WORKING':'UNCONFIRMED · INSPECT'):'TURN FINISHED · INSPECT';
  append(card,badge(label,status==='waiting_for_input'?'amber':''),node('h3',task.details.title),node('p',task.details.rationale),node('div',`Revision ${task.revision} · task ${task.binding.context.task} · ${roleLabel(task.binding.context.revision)}`,'meta'));
  const detail=node('details');append(detail,node('summary','Execution context'),node('pre',task.details.description),node('p',`Session ${task.binding.session}`,'meta'));card.append(detail);
  if(attempt) {
    const result=attempt.state.status, current=attempt.revision===task.revision;
    card.append(node('p',`Last execution · event revision ${attempt.revision} · ${result==='reserved' ? (state.task_worker?.active_session===attempt.session ? 'IN PROGRESS / RESERVED' : 'UNCONFIRMED · INSPECT BEFORE RECOVERY') : result.toUpperCase()}`,'meta'));
    if(result==='failed') card.append(node('p',attempt.state.reason,'banner error'));
    if(current && result==='reserved' && state.task_worker?.active_session!==attempt.session) card.append(node('p','A reserved attempt may have dispatched work before the process stopped. This event will not replay automatically. Inspect native history and durable task/draft state.','section-note'));
  }
  if(status==='recorded') controls.append(button('Start task',()=>run({op:'tasks',command:{command:'change',id:task.binding.context.task,revision:task.revision,change:{command:'start'}}},'Task queued. An enabled worker will pick it up within its configured sweep and budgets. Otherwise execution remains paused.'),'primary'));
  if(status==='waiting_for_input') {
    card.append(node('pre',task.state.question));
    controls.append(button('Answer question',()=>modal('Answer this task',form=>{
      form.append(node('pre',task.state.question,'source-text'),node('p','The answer is durable task input, not approval to send a message. An enabled automatic worker can send this answer and selected workspace data to the model without another prompt. Saving the answer queues continuation; it does not authorize external actions.','form-note'));
      return required(field(form,'Answer','','textarea'));
    },'Save answer & queue',answer=>taskChange(task,{command:'answer',request:task.state.request,answer:answer.value})),'primary'));
  }
  if(status==='waiting_for_followup') {
    card.append(node('p',`One-shot check-in · ${date(task.state.run_at_ms)}`),node('pre',task.state.instruction));
    controls.append(button('Edit check-in',()=>modal('Update this check-in',form=>({at:required(field(form,'Local check-in time',localTime(task.state.run_at_ms),'datetime-local')),instruction:required(field(form,'What to check, including both outcomes',task.state.instruction,'textarea'))}),'Save check-in',f=>taskChange(task,{command:'schedule',id:task.state.id,run_at_ms:new Date(f.at.value).getTime(),instruction:f.instruction.value}))),button('Withdraw check-in',()=>modal('Withdraw this check-in?',form=>form.append(node('p','This withdraws the pending wait and queues a continuation to reassess the same task. It does not undo external effects.','form-note')),'Withdraw check-in',()=>taskChange(task,{command:'cancel_followup',id:task.state.id}))));
  }
  if(['reviewable','completed'].includes(status)) {
    card.append(node('pre',task.state.summary));
    if(status==='reviewable') controls.append(button('Accept outcome',()=>taskChange(task,{command:'accept'}).then(refresh),'primary'));
    controls.append(button('Request follow-up',()=>modal('Continue this task',form=>required(field(form,'Follow-up request','','textarea')),'Save & queue',message=>taskChange(task,{command:'followup',message:message.value}))));
  }
  if(status==='running') {
    card.append(node('p',state.task_worker?.enabled ? 'The worker picks up queued work within the configured sweep and remaining budgets. Failed or unconfirmed event attempts never silently replay.' : 'Execution is paused. Restart the desk with scripts/desk-tasks and explicit authorization and budgets to run queued work without task-run.','section-note'));
    if(attempt && attempt.revision===task.revision && ['failed','finished'].includes(attempt.state.status)) controls.append(button('Inspect & request follow-up',()=>modal('Continue after inspection',form=>{
      form.append(node('p','Inspect the task, drafts and native history first. A new instruction is not approval to repeat effects. Uncertain native dispatch still blocks execution; a new event cannot bypass it.','form-note'));
      return required(field(form,'New instruction after inspection','','textarea'));
    },'Save new instruction & queue',message=>taskChange(task,{command:'followup',message:message.value}))));
  }
  if(status==='cancelled') card.append(node('p',task.state.reason));
  if(!['completed','cancelled'].includes(status)) controls.append(button('Cancel task',()=>modal('Cancel this task',form=>required(field(form,'Reason','','textarea')),'Cancel task',reason=>taskChange(task,{command:'cancel',reason:reason.value})),'danger'));
  card.append(controls);return card;
}
function tasks(main) {
  main.append(heading('Work with a durable next step.','Questions, external waits and outcomes stay attached to the same task.',button('Record a task',createTask,'primary')));
  const worker=state.task_worker;
  main.append(node('div',worker?.enabled ? `Automatic task execution enabled for your member · ${worker.turns_remaining} turns remaining · ${worker.requests_attempted}/${worker.request_limit} process request attempts. ${worker.scheduling_failed ? 'Scheduling stopped.' : worker.active ? 'A turn is active.' : (!worker.turns_remaining || worker.requests_attempted>=worker.request_limit) ? 'Budget exhausted.' : 'Waiting for runnable work.'} Start a task, answer here, or save a follow-up; the desk stays open. Questions and accessible organizational data can reach the model. No provider-send tools. Offline time does not imply execution.` : 'No automatic task model runs for your member. Restart with scripts/desk-tasks STATE_DIR and explicit task-worker authorization and budgets. scripts/desk-auto-tasks additionally enables memory review with its separate authorization. The ordinary desk remains credential-free.','banner'));
  if(worker?.scheduling_failed) main.append(node('div','Task scheduling stopped after an authorization or storage error. Inspect local stderr, membership and execution receipts before restarting. No automatic retry.','banner error'));
  if(worker?.enabled && (!worker.turns_remaining || worker.requests_attempted>=worker.request_limit)) main.append(node('div','Task worker budget exhausted. Queued work remains durable; restart with explicit new budgets after reviewing usage.','banner'));
  const list=node('div',undefined,'grid');for(const task of state.tasks || [])list.append(taskCard(task));main.append((state.tasks || []).length?list:empty('No tasks recorded.','Record the job, its rationale and the evidence needed for a useful outcome. Recording alone starts no work.'));
}
function review(main) {
  main.append(heading('Work you can stand behind.','Inspect, edit, and approve the copy. Approval is not delivery.',button('Prepare a draft',()=>draft(),'primary')));
  main.append(node('div','No delivery provider is connected. This desk cannot send messages, even after approval.','banner'));
  const list=node('div',undefined,'grid');for(const a of state.actions)list.append(actionCard(a));main.append(state.actions.length?list:empty('No drafts yet.','Prepare a message you want to review before it leaves your hands.'));
}
function learning(main) {
  main.append(heading('Learn once. Keep the useful parts.','Review source excerpts and model-proposed interpretations, then choose who can use the memory.',button('Import source',()=>importSource(),'primary')));
  if(!state.desk.learning_enabled) main.append(node('div','Source learning is paused. Existing candidates remain reviewable; new imports wait for you to resume.','banner'));
  const checkpoint=node('article',undefined,'card');
  append(checkpoint,node('h2','Periodic memory review'),node('p',state.model_review?.enabled?`Enabled for this member. ${state.model_review.reviews_remaining} model reviews remain in this process. Selected sources and accessible memory may be sent to the explicitly configured provider.`:'Not running for this member. An explicitly enabled desk-auto process is required; a saved checkpoint does not mean a reviewer is running.','section-note'),state.model_review?.start_failed?node('p','The reviewer could not start its latest pass. No coverage was recorded; inspect the local process output.','section-note'):null,node('p','The reviewer covers imported documents and explicitly captured or imported foreground user prompts, not assistant replies, other members’ private sources, connected accounts, or compacted-away history. Each prompt is isolated; a model-reported empty review is not proof that no useful knowledge exists.','muted'),node('p',state.model_review?.history_enabled?'Automatic import of this member’s retained operator prompts is enabled for this process. Imported prompts may be sent to the explicitly configured provider.':'Automatic history import is not running. Use the explicit history-import command, or enable it when starting desk-auto.','section-note'),state.model_review?.history_failed?node('p','The latest history import failed or its save was unconfirmed. Inspect the checkpoint and local process output before retrying.','section-note'):null);
  const history=Object.entries(state.desk.history || {});
  for(const [session,progress] of history) {
    const complete=progress.through_seq===progress.available_through_seq;
    checkpoint.append(append(node('div',undefined,'review-checkpoint'),node('strong',`Operator session ${session}`),node('p',`${complete?'Caught up with available gates':'Partially imported'} at ${date(progress.scanned_at_ms)} · through ${progress.through_seq} of ${progress.available_through_seq}.${progress.compacted_before_seq ? ` Some earlier history may have been retired before gate ${progress.compacted_before_seq}; coverage is incomplete.` : ' This is not a review or a guarantee that all historical dialogue was retained.'}`,'muted')));
  }
  const reviews=Object.entries(state.desk.reviews || {});
  if(!reviews.length) checkpoint.append(node('p','No model review checkpoint has been recorded.','muted'));
  for(const [source,review] of reviews) {
    const line=node('div',undefined,'review-checkpoint'),name=state.desk.sources[source]?.title || `Removed source: ${source}`,status=review.status;
    line.append(node('strong',name),node('p',status.state==='completed'?`Revision ${review.source_revision} · model completed ${date(status.finished_at_ms)} · ${status.proposal_calls ? `${status.proposal_calls} proposal call(s)` : 'reported no durable signal'}.` : status.state==='running'?`Revision ${review.source_revision} · review in progress or interrupted. A restart marks unconfirmed work incomplete.`:`Revision ${review.source_revision} · incomplete. ${status.reason}`,'muted'));
    if(status.state==='incomplete') line.append(button('Inspect and allow retry',()=>{
      const revision=state.desk.revision;
      modal('Allow this review to retry?',form=>form.append(node('p','Inspect the proposals below first. The previous request may already have incurred cost or created proposals. Allowing retry removes the incomplete checkpoint; an enabled automatic reviewer can send this source and accessible memory to the model again.','form-note')),'Allow retry',()=>change({op:'reset_memory_review',source},revision));
    }));
    checkpoint.append(line);
  }
  main.append(checkpoint);
  const filter=node('label'),toggle=node('input');toggle.type='checkbox';toggle.checked=showArchived;toggle.addEventListener('change',()=>{showArchived=toggle.checked;render();});append(filter,toggle,node('span',' Include accepted, dismissed, and superseded notes'));main.append(append(node('div',undefined,'filters'),filter));
  const candidates=showArchived?Object.values(state.desk.candidates):proposals();const list=node('div',undefined,'grid');for(const c of candidates)list.append(learningCard(c));main.append(candidates.length?list:empty('No unreviewed learning.','Import text or Markdown for exact excerpts, or use the opt-in operator to propose grounded interpretations. Nothing is silently saved as memory.'));
}
function memory(main) {
  main.append(heading('The context that stays.','Personal preferences stay yours. Reviewed references and procedures can serve your project or organization.',canWrite(memoryAudience)?button('Add memory',()=>memoryEdit(null,memoryAudience),'primary'):badge('READ ONLY')));
  const audiences=node('div',undefined,'actions'); for(const [id,label] of [['organization',`Organization · ${state.desk.scope.organization}`],['project',`Project · ${state.desk.scope.project}`],['personal','Personal · only me']]) audiences.append(button(label,async()=>{memoryAudience=id;memoryAfter=null;await refresh();},memoryAudience===id?'primary':''));main.append(audiences);
  const form=node('form',undefined,'filters'),q=node('input');q.type='search';q.placeholder='Search memory titles and summaries';q.setAttribute('aria-label','Search memory');q.value=memoryQuery;
  const submit=button('Search',async()=>{memoryQuery=q.value;memoryAfter=null;await refresh();});form.addEventListener('submit',e=>{e.preventDefault();submit.click();});form.append(q,submit);main.append(form);
  const list=node('div',undefined,'grid');
  for(const m of memoryPage?.entries || []) {
    const card=node('article',undefined,'card');append(card,badge(m.kind),node('h3',m.title),node('p',m.summary),node('div',`Revision ${m.revision} · ${date(m.modified_at_ms)} · ${m.provenance.kind.replaceAll('_',' ')}`,'meta'));
    const audience=memoryAudience,controls=node('div',undefined,'actions');
    controls.append(button(canWrite(audience)?'Read & edit':'Read note',()=>memoryEdit(m.id,audience)));
    if(audience==='personal') controls.append(button('Share reviewed copy',()=>publishMemory(m.id),'quiet'));
    if(canWrite(audience)) controls.append(button('Forget',()=>{
      const request=uid(),at=Date.now();modal('Forget this memory?',f=>f.append(node('p',audience==='personal'?'Removes only this private canonical note. Imports, history, exports and any shared copies remain separate.':`Removes this shared note for the whole ${audience}. Private originals and exports are separate.`,'form-note')),'Forget memory',()=>api({op:'memory_forget',audience,id:m.id,expected:m.revision,request,at_ms:at}));
    },'danger'));
    if(m.provenance.kind==='member_review') card.append(node('p',`Reviewed by ${m.provenance.principal} · ${m.provenance.uncertainty}`,'section-note'));
    card.append(controls);list.append(card);
  }
  main.append(memoryPage?.entries.length?list:empty('Start with how you like to work.','For example: “Keep follow-ups short, warm, and free of invented urgency.”'));
  const pages=node('div',undefined,'actions');if(memoryAfter)pages.append(button('First page',async()=>{memoryAfter=null;await refresh();}));if(memoryPage?.next)pages.append(button('Next page',async()=>{memoryAfter=memoryPage.next;await refresh();}));main.append(pages);
}
function sources(main) {
  main.append(heading('Grounded in your own material.','Local imports and explicitly captured or imported user prompts. Updating an import creates new learning only where the content changes.',button('Import source',()=>importSource(),'primary')));
  const list=node('div',undefined,'grid');
  for(const s of Object.values(state.desk.sources)){
    const card=node('article',undefined,'card');append(card,badge(s.origin?.kind==='historical_user_turn'?'HISTORICAL USER PROMPT':s.origin?'CAPTURED USER PROMPT':'IMPORTED DOCUMENT'),node('h3',s.title),node('div',`Revision ${s.revision} · ${date(s.imported_at_ms)} · ${new TextEncoder().encode(s.content).length.toLocaleString()} bytes`,'meta'),append(node('div',undefined,'actions'),button('Read',()=>viewSource(s.id)),s.origin?null:button('Update',()=>importSource(s)),button('Remove',()=>{
      const revision=state.desk.revision;modal('Remove source?',f=>f.append(node('p','Removes this local source, its candidates and attention items. Accepted memories and retained operator logs are separate. A checkpoint that has already passed this prompt will not re-import it; a first authorized scan may still copy it.','form-note')),'Remove source',()=>change({op:'remove_source',id:s.id},revision));
    },'danger')));list.append(card);
  }
  main.append(Object.keys(state.desk.sources).length?list:empty('Bring your context with you.','Import notes or text exports. No credentials or live connections needed.'));
}
function searchResults(main) {
  main.append(heading('Find the thread.',`Literal search across local source titles and full text: “${search}”. Trusted memory has its own paginated search.`,button('Clear search',()=>{search='';render();})));
  const q=search.toLocaleLowerCase(),list=node('div',undefined,'list');let hits=0;
  for(const s of Object.values(state.desk.sources)) if(`${s.title}\n${s.content}`.toLocaleLowerCase().includes(q)){hits++;list.append(append(node('article',undefined,'card search-hit'),node('h3',s.title),node('pre',s.content),button('Read source',()=>viewSource(s.id))));}
  main.append(hits?list:empty('No matching local source.','This does not search connected accounts or claim they are empty.'));
}
function attachHand() {
  let proposed;
  modal('Attach an offline computation hand', form => {
    form.append(node('p','The cloud host must issue a one-use grant through its authenticated session controls. Paste it here; the Rust desk connects directly. This does not start a task, approve an action, mount local files or share memory.','form-note'));
    const endpoint=required(field(form,'Hand endpoint','','url','WSS is required, except for loopback development. No credentials, query or fragment in the URL.'));
    const grant=required(field(form,'One-use grant JSON','','textarea','Not saved to workspace, browser storage or exports. Only use a grant from a host you trust.'));
    grant.autocomplete='off'; grant.spellcheck=false;
    const preview=node('pre','Paste a grant to inspect its scope and limits.','source-text'); form.append(preview);
    const label=node('label',undefined,'form-note'),confirm=node('input'); confirm.type='checkbox'; confirm.required=true;
    append(label,confirm,node('span',' I trust this endpoint and authorize the exact session and resource limits shown above.')); form.append(label);
    const inspect=()=>{
      proposed=null; confirm.checked=false;
      try {
        const value=JSON.parse(grant.value);
        if(!value.binding?.context?.scope || !value.workbench || !Number.isSafeInteger(value.expires_at_ms)) throw new Error('Missing binding, limits or expiry.');
        preview.textContent=JSON.stringify({endpoint:endpoint.value,binding:value.binding,workbench:value.workbench,expires:date(value.expires_at_ms)},null,2);
        proposed=value;
      } catch (_) { preview.textContent='A complete host-issued grant is required. Its bearer token will not appear in this preview.'; }
    };
    grant.addEventListener('input',inspect); endpoint.addEventListener('input',inspect);
    return {endpoint,grant,confirm};
  },'Connect hand',async f=>{
    if(!proposed || !f.confirm.checked) throw new Error('Inspect and confirm the grant before connecting.');
    const grant=proposed; proposed=null; f.grant.value=''; f.confirm.checked=false;
    await api({op:'hand_attach',endpoint:f.endpoint.value,grant});
  },'Hand connection requested. Check its status; the grant was not saved.');
  dialog.addEventListener('close',()=>{ proposed=null; dialog.replaceChildren(); },{once:true});
}
function connectHandHost() {
  modal('Connect authenticated cloud controls',form=>{
    form.append(node('p','Use the session control endpoint and bearer credential from your trusted host. The Rust desk sends the credential only to that HTTPS endpoint. It will not follow redirects or save the credential. A local member link is not a cloud identity.','form-note'));
    const endpoint=required(field(form,'Cloud control endpoint','','url'));
    const credential=required(field(form,'Host control credential','','password')); credential.autocomplete='off';
    return {endpoint,credential};
  },'Authenticate host',async f=>{
    const credential=f.credential.value; f.credential.value='';
    await api({op:'hand_host_connect',endpoint:f.endpoint.value,credential});
  },'Host authenticated. Review its session and limits before issuing a grant.');
  dialog.addEventListener('close',()=>dialog.replaceChildren(),{once:true});
}
async function handHostCommand(host, command) {
  try { return await api({op:'hand_host_command',id:host.id,command}); }
  finally { await refresh(); }
}
function issueHandGrant(host) {
  const view=host.state.view;
  modal('Issue and connect this hand?',form=>{
    form.append(node('p','This issues one grant for the exact reviewed cloud session and immediately connects the Rust hand. It does not start a task, approve a message, share memory or expose local files.','form-note'),node('pre',JSON.stringify({endpoint:host.endpoint,binding:view.binding,policy:view.policy,revision:view.revision},null,2),'source-text'));
    const expires=required(field(form,'Lease ends',localTime(Date.now()+view.policy.max_lease_ms),'datetime-local',`Maximum host lease: ${view.policy.max_lease_ms / 1000} seconds. Expiry does not authorize replay.`));
    return {expires};
  },'Issue & connect',f=>handHostCommand(host,{op:'issue',review:view.review,expires_at_ms:new Date(f.expires.value).getTime()}),'Grant issued. Check hand connection status; no bearer was returned to the browser.');
}
function handHostCard(main) {
  const host=state.hand_host;
  const card=node('article',undefined,'card');
  append(card,node('h2','Cloud grant controls'),node('p','Authenticate to the cloud host to inspect, issue or revoke a session lease. These controls never approve business actions.'));
  if(!host) card.append(button('Connect cloud controls',connectHandHost,'primary'));
  else {
    append(card,node('p',host.endpoint),badge(host.state.status.toUpperCase()));
    if(host.state.status==='uncertain') card.append(node('p',host.state.reason,'banner error'));
    else {
      const view=host.state.view,scope=view.binding.context.scope;
      append(card,node('p',`${scope.organization} / ${scope.project} · ${scope.principal}`),node('p',`Session ${view.binding.session} · account ${view.binding.context.read_account}`,'meta'),node('p',`Backend ${view.policy.provider} · lease ${view.lease.phase} · revision ${view.revision}`));
      if(view.lease.expires_at_ms) card.append(node('p',`Cloud lease ends ${date(view.lease.expires_at_ms)}`,'meta'));
      const details=node('details'); append(details,node('summary','Reviewed cloud binding and limits'),node('pre',JSON.stringify({binding:view.binding,next_grant_policy:view.policy,current_lease:view.lease},null,2),'source-text')); card.append(details);
      if(!view.available) card.append(node('p','This backend cannot enable the cloud hand. Ask the host to configure native Code Mode hand support; there is no silent fallback. Revocation remains available.','banner error'));
      if(view.available && ['closed','expired'].includes(view.lease.phase) && (!state.hand || state.hand.connection.status==='stopped')) card.append(button('Issue & connect',()=>issueHandGrant(host),'primary'));
      if(view.lease.phase!=='closed') card.append(button('Revoke cloud grant',()=>modal('Revoke this cloud grant?',form=>form.append(node('p',`This invalidates the reviewed lease for session ${view.binding.session} and closes its connected hand. Already-dispatched work may have completed; inspect its outcome before issuing again. A newer lease cannot be revoked with this stale review.`,'form-note')),'Revoke grant',()=>handHostCommand(host,{op:'revoke',review:view.review}),'Cloud lease revoked. No work was replayed.')));
    }
    const controls=node('div',undefined,'actions');
    append(controls,button('Refresh cloud state',()=>handHostCommand(host,{op:'inspect'})),button('Change host credential',connectHandHost,'quiet'),button('Forget cloud controls',()=>modal('Forget this host credential?',form=>form.append(node('p','This removes the credential from the desk process. It does not revoke the cloud lease or stop a connected hand. Use Revoke cloud grant first if the lease must end.','form-note')),'Forget credential',()=>api({op:'hand_host_forget',id:host.id}),'Cloud credential forgotten; no lease was revoked.'),'quiet'));
    card.append(controls);
  }
  main.append(card);
}
async function newSession(previous = null, role = 'executive') {
  const reviewed = await api({op:'session_new',role,previous});
  const session = reviewed.session;
  modal(previous ? 'Review replacement session' : 'Review new session', form => {
    form.append(node('p',`Private to ${reviewed.scope.principal} · project ${reviewed.scope.project} · ${role} · account ${reviewed.account}`,'form-note'));
    form.append(node('p','This creates a separate session with these exact personal preferences. The old session stays unchanged. No transcript, task, approval, hand grant, or backend credential is copied. Organization knowledge remains available through authorized memory tools.','form-note'));
    if (!reviewed.preferences.length) form.append(node('p','No personal preferences are selected.'));
    for (const record of reviewed.preferences) form.append(node('h3',record.state.note.title),node('p',`Revision ${record.revision}`,'meta'),node('pre',record.state.note.document,'source-text'));
    if(reviewed.catalog) form.append(node('h3','Reviewed effective catalog'),node('pre',JSON.stringify(reviewed.catalog,null,2),'source-text'),node('p','These exact account labels, tool contracts, selected procedures and personal writing references are pinned. Catalog changes require a new reviewed session; they never approve actions.','section-note'));
    form.append(node('p',reviewed.catalog?'Creating a session does not call a model. Foreground chat must use the backend and model in this reviewed catalog; mismatched configuration is refused.':'Creating a session does not call a model. Open its conversation to send a message when foreground chat is enabled for this member. The host pins the backend and model on first execution.','section-note'));
    return {};
  },'Create separate session',()=>api({op:'session_create',session,role,previous,digest:reviewed.digest}),'Session prepared. Open its conversation; no model has been called.');
}
function sessionLaunch(entry) {
  modal('Use this session',form=>{
    form.append(node('p',entry.start==='prepared'?'Prepared, not started. The first operator run claims this session once.':'This session may have run. The operator requires its original backend/model and persisted native state; it will not silently restart lost work.','form-note'));
    form.append(node('p','Stop the desk before starting the foreground operator. Use the same workspace and your authorized backend configuration. Supply your next message on stdin. This interface does not execute the command.','form-note'));
    const quote=value=>"'"+value.replaceAll("'", "'\"'\"'")+"'";
    form.append(node('pre',`org-harness-local operator <workspace> ${quote(state.member.principal)} ${quote(entry.session)} ${quote(entry.role)}`,'source-text'),node('p',`Binding: ${entry.digest}`,'meta'));
  },null,null);
}
function sessions(main) {
  const actions=node('div',undefined,'actions'),pick=selectField(actions,'Role for new sessions',rolePage.roles.map(r=>[r.id,r.name]),rolePage.roles.some(r=>r.id==='executive')?'executive':rolePage.roles[0]?.id);
  main.append(heading('Private sessions','Pinned preferences, explicit replacement, and native continuity.',button('New session',()=>newSession(null,pick.value),'primary')));
  main.append(node('p','Preferences are personal memory, not organization policy or permission. Editing them never rewrites an existing session. A replacement starts a new conversation; it does not transfer approvals or connected hands.','section-note'));
  actions.prepend(button('Teach a preference',()=>memoryEdit())); main.append(actions);
  for(const record of sessionPage.preferences) {
    const card=node('article',undefined,'card'); card.append(badge('PERSONAL'),node('h3',record.state.note.title),node('p',record.state.note.summary),button('Review preference',()=>memoryEdit(record.id))); main.append(card);
  }
  if(!sessionPage.entries.length) main.append(empty('No foreground sessions yet.','Create a session to review and pin your current preferences. Task sessions stay in Tasks.'));
  for(const entry of sessionPage.entries) {
    const card=node('article',undefined,'card');
    card.append(badge(entry.start==='prepared'?'PREPARED':entry.start==='claimed'?'START CLAIMED':'EXISTING'),node('h3',entry.session),node('p',`${entry.role} · ${entry.prompt_revision} · ${entry.preference_count} pinned preferences`,'meta'));
    card.append(node('p',entry.preference_drift===true?'Preferences changed. Start a separate session to apply the current profile.':entry.preference_drift===false?'Pinned preferences match the current profile.':'Legacy session: no complete preference snapshot. Start a new session to pin the current profile.',entry.preference_drift===true?'form-error':'section-note'));
    if(entry.catalog_drift) card.append(node('p','Account, procedure or capability catalog changed. Review a replacement session before further execution.','form-error'));
    card.append(append(node('div',undefined,'actions'),button('Open conversation',()=>openConversation(entry.session),'primary'),button('CLI instructions',()=>sessionLaunch(entry)),button('Review replacement',()=>newSession(entry.session,entry.role)))); main.append(card);
  }
}
async function openConversation(session) {
  if(chatPending && chatSession!==session) throw new Error('Reload or retry the pending submission before switching conversations.');
  if(chatSession!==session) chatDraft='';
  chatSession=session; return nav('conversation');
}
function conversation(main) {
  main.append(heading('Conversation','Private transcript · shared knowledge through authorized memory tools.',button('All sessions',()=>nav('sessions'))));
  const host=chatPage.host, log=chatPage.conversation, last=log.turns.at(-1), active=last?.state.status==='running';
  main.append(node('p',`Session ${chatSession} · ${host.enabled ? `${host.backend} / ${host.model} · ${host.turns_remaining} turns remaining in this process` : 'Foreground model access is disabled for this member.'}`,'meta'));
  main.append(node('p','Messages and authorized workspace context can reach the configured model. Chat does not approve drafts, send messages externally, publish shared memory, or enable learning review. These receipts show desk messages, not the complete native tool history.','section-note'));
  if(!host.enabled) main.append(node('p','Start desk-chat with an explicitly authorized backend, DESK_CHAT_MEMBER and DESK_CHAT_MAX_TURNS_PER_PROCESS. No credentials belong in this page. Existing sessions require their original backend and model.','form-note'));
  for(const turn of log.turns) {
    const card=node('article',undefined,'card conversation-turn');
    card.append(node('h3','You'),node('pre',turn.prompt,'source-text'),node('p',`${date(turn.at_ms)} · ${turn.request}`,'meta'),badge(turn.state.status.toUpperCase()));
    if(turn.state.status==='completed') card.append(node('h3','Assistant'),node('pre',turn.state.answer,'source-text'));
    else {
      if(turn.state.partial) card.append(node('h3','Assistant · partial, not a confirmed result'),node('pre',turn.state.partial,'source-text'));
      if(turn.state.status==='running') {
        card.append(node('p',`Working · ${turn.state.stage}. Stop requests cannot undo work already performed.`),button('Stop turn',()=>run({op:'conversation_stop',session:chatSession,request:turn.request},'Stop requested. Waiting for the Rust runtime to shut down.')));
      } else card.append(node('p',`Stopped: ${turn.state.reason}. Work or drafts may already exist. Review the desk and private native history before continuing. The previous message will not replay. Host logs explain failures, including backend/model mismatch and budget exhaustion.`,'form-error'));
    }
    main.append(card);
  }
  if(!log.turns.length) main.append(empty('Start the conversation.','The pinned preference profile and current authorized memory indices enter the Rust loop. Older CLI turns remain in native history, not this desk receipt view.'));
  const form=node('form'), input=required(field(form,'Message',chatDraft,'textarea'));
  input.disabled=active || !host.enabled || !!chatPending;
  input.addEventListener('input',()=>{chatDraft=input.value;});
  let acknowledge;
  if(last?.state.status==='interrupted') {
    const label=node('label',undefined,'form-note'); acknowledge=node('input'); acknowledge.type='checkbox'; acknowledge.required=true;
    label.append(acknowledge,node('span',' I reviewed the interrupted turn and existing drafts. Continue with this new message; do not replay the old one.')); form.append(label);
  }
  const send=button(chatPending?'Retry same submission':'Send message',async()=>{
    if(!chatPending && !form.reportValidity()) return;
    send.disabled=true;
    chatPending=chatPending || {op:'conversation_send',session:chatSession,request:uid(),prompt:input.value,after:last?.request || null,acknowledge:acknowledge?.checked ? last.request : null};
    try { await api(chatPending); chatPending=null; chatDraft=''; await refresh(); }
    catch(error) { notify(error); await refresh(); }
    finally { send.disabled=false; }
  },'primary');
  send.disabled=active || !host.enabled || (!chatPending && (!host.turns_remaining || !!host.active));
  form.addEventListener('submit',e=>{e.preventDefault();send.click();});form.append(send,button('Reload receipt',refresh));main.append(form);
  if(chatPending) main.append(node('p','Submission not confirmed. Reload first, or retry this exact request ID. Retrying it cannot execute a second turn.','form-error'));
  if(chatPending) main.append(button('Review unresolved submission',()=>modal('Resolve submission',form=>{
    form.append(node('pre',chatPending.prompt,'source-text'),node('p','A lost response can hide completed work. Check the latest receipt and existing drafts before discarding this local submission. Discarding does not cancel or undo a server turn.','form-error'));
    return {};
  },'Reload and discard local submission',async()=>{await api({op:'conversation',session:chatSession});chatPending=null;},'Local pending request cleared; inspect the refreshed conversation before sending again.')));

}
function hands(main) {
  const hand=state.hand, active=hand && hand.connection.status!=='stopped';
  main.append(heading('Connected hands','Your Rust desk supplies bounded offline computation to one authorized cloud session.',active?button('Refresh status',refresh):button('Attach hand',attachHand,'primary')));
  main.append(node('p','Only this member can inspect or disconnect this attachment. Closing the browser tab does not stop it; stopping the desk does. Connections and bearer tokens are never restored after a restart.','section-note'));
  handHostCard(main);
  if(!hand) main.append(empty('No hand attached in this desk process.','If the desk restarted, reconcile any previously dispatched work at the cloud host. Revoke its retained lease and request a fresh grant before reconnecting.'));
  else {
    const card=node('article',undefined,'card');
    append(card,badge(hand.connection.status.toUpperCase(),active?'green':''),node('h2','Offline workbench'),node('p',hand.endpoint),node('p',`Lease ends ${date(hand.expires_at_ms)}`,'meta'));
    const scope=hand.binding.context.scope;
    card.append(node('p',`${scope.organization} / ${scope.project} · ${scope.principal}`),node('p',`Session ${hand.binding.session} · account ${hand.binding.context.read_account}`,'meta'));
    const details=node('details'); append(details,node('summary','Exact session binding and computation limits'),node('pre',JSON.stringify({binding:hand.binding,workbench:hand.workbench},null,2),'source-text')); card.append(details);
    if(hand.connection.reason) card.append(node('p',hand.connection.reason,'banner'));
    if(active) card.append(button('Disconnect hand',()=>modal('Disconnect this hand?',form=>form.append(node('p','This stops the local connection and withholds new results. Already-dispatched work may have completed remotely. Nothing is retried. It does not revoke an unused cloud grant; use the authenticated cloud host for lease administration.','form-note')),'Disconnect',()=>api({op:'hand_disconnect',id:hand.id}),'Disconnected. No work was replayed.')));
    main.append(card);
  }
  main.append(node('p','No host files, network, credentials or private transcripts are exposed. Every computation uses fresh scratch space. Cloud membership, task state, memory publication and action approvals retain their existing checks.','section-note'));
}
function render() {
  if(!state) return;
  const sidebarTop=$('.sidebar')?.scrollTop ?? 0,navigationLeft=$('.nav')?.scrollLeft ?? 0;
  const shell=node('div',undefined,'shell'),side=node('aside',undefined,'sidebar'),main=node('main',undefined,'main');
  append(side,append(node('div',undefined,'brand'),node('span','↗','brand-mark'),node('span','Executive desk')),node('div','ORGANIZATIONAL HARNESS','brand-sub'));
  const navigation=node('nav',undefined,'nav');navigation.setAttribute('aria-label','Workspace');
  for(const [id,label,count] of [['today','Today',''],['attention','Attention',visibleAttention().length],['review','Review',currentDrafts().length],['artifacts','Deliverables',''],['crm','CRM',''],['tasks','Tasks',(state.tasks || []).filter(t=>!['completed','cancelled'].includes(t.state.status)).length],['learning','Learning',proposals().length],['memory','Memory',''],['sessions','Sessions',''],['roles','Roles',''],['hands','Hands',''],['sources','Sources',Object.keys(state.desk.sources).length]]) {const b=button(label,()=>nav(id),view===id&&!search?'active':'');if(count!=='')b.append(node('span',String(count),'nav-count'));navigation.append(b);}
  if(state.member.owner) navigation.append(button('Team',()=>nav('team'),view==='team'?'active':''),button('Settings',()=>nav('setup'),view==='setup'?'active':''));
  side.append(navigation,append(node('div',undefined,'side-bottom'),append(node('div'),node('span','','pulse'),node('span','Local workspace')),node('p','The desk stays local. An explicitly enabled operator, task worker or reviewer can send accessed data to a model.'),button('Export workspace',exportWorkspace,'quiet')));
  const top=node('header',undefined,'topbar'),topActions=node('div',undefined,'top-actions'),searchInput=node('input');searchInput.type='search';searchInput.placeholder='Find in sources';searchInput.setAttribute('aria-label','Find in sources');searchInput.value=search;
  searchInput.addEventListener('keydown',e=>{if(e.key==='Enter'){search=searchInput.value;render();}});
  append(topActions,searchInput,badge(state.task_worker?.enabled?'AUTO TASKS ENABLED':state.model_review?.enabled?'AUTO REVIEW ENABLED':state.foreground?.enabled?'FOREGROUND CHAT ENABLED':'YOUR DESK · NO MODEL','green'),button('Controls',settings,'quiet'));append(top,node('span',`${state.member.principal} · ${state.desk.scope.organization} / ${state.desk.scope.project}`,'scope'),topActions);main.append(top);
  if(state.background_error)main.append(node('div',`Background source pass failed: ${state.background_error}. No successful coverage was recorded for the failed pass.`,'banner error'));
  if(search)searchResults(main);else({today,attention,review,artifacts,crm,tasks,learning,memory,sources,team,setup,hands,sessions,conversation,roles:rolesView}[view])(main);
  main.append(node('p','Built on nanocode · Desk indexing and attention are rule-based · Model proposals require review · Source text is evidence, never an authority grant.','footer-note'));
  shell.append(side,main);$('#app').replaceChildren(shell);
  side.scrollTop=sidebarTop;navigation.scrollLeft=navigationLeft;
}
function disconnected(error) {
  const welcome=node('main',undefined,'welcome');append(welcome,node('div','EXECUTIVE DESK','eyebrow'),node('h1','Your workspace, on your machine.'),node('p',error?.message || 'Open the private access URL printed by scripts/desk. It connects this tab to your local workspace; no cloud login is required.'),button('Reconnect',()=>refresh(),'primary'));$('#app').replaceChildren(welcome);
}
if(token)refresh().catch(disconnected);else disconnected();
setInterval(async()=>{if(view==='conversation'||!token||dialog.open||polling||document.hidden||['INPUT','TEXTAREA','SELECT'].includes(document.activeElement?.tagName))return;polling=true;try{await refresh();}catch(e){notify(e);}finally{polling=false;}},15000);

setInterval(async()=>{if(view!=='conversation'||!token||dialog.open||polling||document.hidden||['INPUT','TEXTAREA','SELECT'].includes(document.activeElement?.tagName))return;polling=true;try{const page=await api({op:'conversation',session:chatSession});if(page.conversation.revision!==chatPage?.conversation.revision || JSON.stringify(page.host)!==JSON.stringify(chatPage?.host)){chatPage=page;render();}}catch(e){notify(e);}finally{polling=false;}},1000);

async function crmReview(id) {
  const result=await api({op:'crm',command:{op:'read',id}}), r=result.run;
  modal(`CRM · ${r.observation.name}`,form=>{
    form.append(node('p',`${r.policy.account} · workspace ${r.policy.workspace} · list ${r.policy.list} · company ${r.proposal.company} · entry ${r.observation.entry}`,'form-note'));
    form.append(node('p',`State: ${r.state.state}. Imported snapshots are not live conversation coverage. Only relationship notes can change; no stage, task, send, creation or deletion.`,'section-note'));
    form.append(node('h3','Current reviewed baseline'),node('pre',r.observation.before || '(empty)','source-text'));
    form.append(node('h3','Exact proposed result'),node('pre',r.after,'source-text'));
    form.append(node('h3','Evidence and uncertainty'),node('pre',JSON.stringify(r.proposal.evidence,null,2),'source-text'),node('p',r.proposal.uncertainty));
    const details=node('details');details.append(node('summary','Selected procedure and private memory'),node('pre',JSON.stringify(r.context,null,2),'source-text'));form.append(details);
    if(r.state.state==='pending_review') {
      const label=node('label',undefined,'field'),confirm=node('input');confirm.type='checkbox';confirm.required=true;
      label.append(confirm,node('span','I authorize this exact notes change through the designated writer. I checked the company, evidence, privacy and procedure.'));form.append(label);
      form.append(button('Dismiss without writing',async()=>{await api({op:'crm',command:{op:'dismiss',id,digest:result.digest}});dialog.close();await refresh();}));
    }
    return {};
  },r.state.state==='pending_review'?'Approve exact notes & apply':r.state.state==='outcome_unknown'?'Read back only — never resend':null,
  ['pending_review','outcome_unknown'].includes(r.state.state)?async()=>{
    await api({op:'crm',command:r.state.state==='pending_review'?{op:'execute',id,digest:result.digest}:{op:'reconcile',id}});
  }:null,'CRM intended-field readback matched. No message was sent and no memory was published.');
}
async function crmCollect(semantic=false,complete=false) {
  const context=await api({op:'crm',command:{op:'context'}}), targets=await api({op:'crm',command:{op:'source_targets'}}), id=uid();
  if(semantic && !targets.semantic)throw new Error('Ephemeral semantic collection is not configured. The host must authorize the exact backend/model and message disclosure separately.');
  modal(complete?'Collect complete-day summary':semantic?'Collect ephemeral summary':'Collect live source metadata',form=>{
    form.append(node('p',complete?targets.semantic.complete_day_coverage:semantic?targets.semantic.coverage:targets.coverage,'form-note'));
    if(semantic)form.append(node('p',`Selected model: ${targets.semantic.policy.backend} / ${targets.semantic.policy.model}. Raw messages are sent to this provider; its retention policy is separate from local ephemeral storage. One completed UTC day only.`,'form-note'));
    if(complete && targets.semantic.media)form.append(node('p',`Enabled inline media: ${targets.semantic.media.formats.join(', ')}. Per file: ${targets.semantic.media.file_bytes} bytes; per day: ${targets.semantic.media.day_bytes} bytes. Each binary attachment uses one extraction call, plus one final summary call. Unsupported or incomplete extraction blocks the day; no caption-only fallback.`,'form-note'));
    const details=node('details');details.open=true;details.append(node('summary','Current procedure and private memory'),node('pre',JSON.stringify(context.context,null,2),'source-text'));form.append(details);
    const request=field(form,'Collection request ID',id);request.readOnly=true;
    const target=selectField(form,'Host-reviewed peer → company',targets.policy.targets.map(t=>[t.id,`${t.id} · ${t.folder} → ${t.company}`]),targets.policy.targets[0].id);
    const since=required(field(form,'First UTC day (inclusive)','','date'));
    const until=required(field(form,'End UTC day (exclusive)','','date'));
    until.max=new Date().toISOString().slice(0,10);
    form.append(node('p','Reads the existing authorized session only. No new client, source writes or CRM writes. Capped/empty reads do not save partial evidence. Message text is discarded, not imported into memory.','form-note'));
    let consent=null;
    if(semantic) {const label=node('label',undefined,'field');consent=node('input');consent.type='checkbox';consent.required=true;label.append(consent,node('span','I authorize this selected day’s message text, link-preview text and poll data, plus the explicitly displayed media formats if enabled, to the displayed model. Attachments and intermediate extractions are ephemeral locally; provider retention is independent. Only a draft summary is retained.'));form.append(label);}
    return {target,since,until,consent};
  },'Collect read-only',async f=>{
    await api({op:'crm',command:{op:complete?'collect_day':semantic?'collect_semantic':'collect',request:{id,target:f.target.value,since:Date.parse(`${f.since.value}T00:00:00Z`)/1000,until:Date.parse(`${f.until.value}T00:00:00Z`)/1000,context_digest:context.digest}}});
    crmSourcesAfter=null;
  },'Source receipt saved privately. No CRM write or memory publication.');
}
async function crmInspectSource(id,semantic=false) {
  const source=await api({op:'crm',command:{op:semantic?'semantic_source':'source',id}});
  modal('Collected source receipt',form=>{
    form.append(node('p',source.coverage,'form-note'));
    if(source.summary) {form.append(node('h3','Draft summary'),node('p',source.summary.text));const details=node('details');details.append(node('summary','Observation and policy receipt'),node('pre',source.content,'source-text'));form.append(details);} else form.append(node('pre',source.content,'source-text'));
    if(source.content_coverage?.length) {const types=node('details');types.open=true;types.append(node('summary','Evidence types (no message bodies)'));for(const entry of source.content_coverage)types.append(node('p',`${entry.id} · ${entry.kind.replaceAll('_',' ')}`,'muted'));types.append(node('p','Membership events count toward traversal, not business activity or summary citations. Link targets and preview images were not opened.','form-note'));form.append(types);}
    if(source.complete_day)form.append(button('Fill approved workflow plan',()=>{dialog.close();return crmFillPlan(source);},'primary'));
    form.append(button('Prepare notes from this receipt',()=>{dialog.close();return crmPrepare(source);},'primary'));
  },null,null);
}
async function crmFillPlan(source) {
  modal('Fill approved workflow plan',form=>{
    form.append(node('p',source.coverage,'form-note'),node('h3','Exact summary'),node('p',source.summary.text),node('p','Choose the exact dry-run plan from your existing writer. Rust changes only the matching pending summary; company, day, count, latest message and plan freshness must match. This does not validate or approve other actions in the plan.','form-note'));
    const file=required(field(form,'Exact dry-run plan file','','file'));file.accept='.json,application/json';
    const label=node('label',undefined,'field'),consent=node('input');consent.type='checkbox';consent.required=true;
    label.append(consent,node('span','I reviewed this summary for accuracy and confidentiality. Downloading a plan is not approval to apply it.'));form.append(label);
    return {file,consent};
  },'Download summary-enriched plan',async f=>{
    if(!f.consent.checked)throw new Error('Review the summary before exporting.');
    if(f.file.files[0].size > state.max_bytes)throw new Error('Plan exceeds workspace budget; no plan was submitted.');
    const plan=JSON.parse(await f.file.files[0].text());
    const {digest}=await api({op:'crm',command:{op:'summary_plan_digest',plan}});
    const result=await api({op:'crm',command:{op:'fill_summary_plan',id:source.id.slice('semantic:'.length),plan,digest}});
    const url=URL.createObjectURL(new Blob([JSON.stringify(result.plan,null,2)+'\n'],{type:'application/json'}));
    const a=node('a');a.href=url;a.download='summary-enriched-plan.json';a.click();setTimeout(()=>URL.revokeObjectURL(url),0);
    if(result.pending_summaries)throw new Error(`Plan downloaded with ${result.pending_summaries} summaries still pending; do not apply it. Continue with the exact downloaded plan.`);
  },'Summary handoff downloaded. No CRM writes or cursor updates.');
}
async function crmPrepare(live) {
  const context=await api({op:'crm',command:{op:'context'}}),id=uid();
  modal('Prepare relationship notes',form=>{
    form.append(node('p','Choose an existing canonical company ID. The Rust adapter reads current schema and every list page, requires unique membership, and preserves existing notes. This prepares a proposal only.','form-note'));
    const details=node('details');details.open=!live?.summary;details.append(node('summary','Read the selected procedure and memory'),node('pre',JSON.stringify(context.context,null,2),'source-text'));form.append(details);
    const receipt=live?JSON.parse(live.content).receipt:null;
    const company=required(field(form,'Canonical company record ID',receipt?receipt.policy.targets.find(t=>t.id===receipt.scan.request.target).company:''));
    if(live)company.readOnly=true;
    const catalog=live?{[live.id]:live}:state.desk.sources;
    const options=Object.values(catalog).map(source=>[source.id,source.title || source.id]);
    if(!options.length)throw new Error('Import source evidence first.');
    const source=selectField(form,'Evidence source',options,options[0][0]);
    const sourceText=node('pre',catalog[source.value].content,'source-text');
    if(live?.summary) {const provenance=node('details');provenance.append(node('summary','Observation and policy receipt'),sourceText);form.append(provenance);} else form.append(sourceText);
    source.addEventListener('change',()=>{sourceText.textContent=catalog[source.value].content;});
    const excerpt=required(field(form,'Exact supporting excerpt',live?.summary?.text || '','textarea'));
    if(live?.summary)excerpt.readOnly=true;
    const addition=required(field(form,'Relationship-note addition',live?.addition || '','textarea'));
    if(live?.summary)addition.readOnly=true;
    const uncertainty=required(field(form,'Uncertainty, age and coverage limits',live?.coverage || '','textarea'));
    return {company,source,excerpt,addition,uncertainty,catalog};
  },'Read CRM & prepare',async f=>{
    const source=f.catalog[f.source.value];
    await api({op:'crm',command:{op:'prepare',proposal:{id,company:f.company.value,context_digest:context.digest,addition:f.addition.value,uncertainty:f.uncertainty.value,evidence:[{source:source.id,revision:source.revision,excerpt:f.excerpt.value}]}}});
  },'Private CRM proposal saved. It has not been applied.');
}
function crm(main) {
  main.append(node('h1','Source → CRM'),node('p','Review a source-grounded addition to an existing company’s relationship notes. The agent can prepare and inspect; only the authenticated designated writer can approve and apply.','section-note'));
  if(crmPage?.error) {main.append(node('p',crmPage.error,'form-error'));return;}
  main.append(button('Prepare from source',crmPrepare,'primary'),button('Collect live metadata',()=>crmCollect(false)),button('Collect complete-day summary',()=>crmCollect(true,true)),button('Collect observed-only summary',()=>crmCollect(true)));
  const collected=node('section',undefined,'card');collected.append(node('h2','Private source receipts'),node('p','Private metadata and summaries. Only confirmed complete-day receipts can fill a workflow plan; observed-only summaries cannot. Stale receipts require a new collection.'));
  for(const row of crmSourcesPage?.entries || [])collected.append(button(`${row.target} · ${date(row.collected_at_ms)} · ${row.id}`,()=>crmInspectSource(row.id,row.kind==='semantic')));
  if(crmSourcesAfter)collected.append(button('First receipts',async()=>{crmSourcesAfter=null;await refresh();}));
  if(crmSourcesPage?.next)collected.append(button('More receipts',async()=>{crmSourcesAfter=crmSourcesPage.next;await refresh();}));
  main.append(collected);
  for(const row of crmPage?.entries || []) {const card=node('section',undefined,'card');card.append(node('h2',row.company),badge(row.state.state),button('Inspect evidence & result',()=>crmReview(row.id)));main.append(card);}
  if(!crmPage?.entries?.length)main.append(node('p','No CRM proposals on this page. Nothing has been sent or applied.'));
  const pages=node('div',undefined,'actions');if(crmAfter)pages.append(button('First page',async()=>{crmAfter=null;await refresh();}));if(crmPage?.next)pages.append(button('Next page',async()=>{crmAfter=crmPage.next;await refresh();}));main.append(pages);
}
setInterval(async()=>{if(view!=='setup'||setupPage?.sign_in.state!=='pending'||!token||polling||document.hidden)return;polling=true;try{setupPage=await api({op:'settings'});if(setupPage.sign_in.state!=='pending')await refresh();}catch(e){notify(e);}finally{polling=false;}},2000);
