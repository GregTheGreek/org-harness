import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { open } from './chat-fixture.ts'
import { checkSteering } from './steering.ts'
import { response } from './Provider.ts'

const provider = process.env.CHECK_PROVIDER ?? 'claude'
const running = await open(provider)
const { admin, api, binding, dir, engineer, fixture, id, owner, peer, send, until } = running
try {
 await running.initialize({ managed: true })
 await admin({op:'memory_correction',scope:owner,mutation:{space:{visibility:'organization',organization:'org'},id:'shared-rule',expected:null,request:'memory-one',at_ms:1,replacement:{state:'active',note:{title:'Shared current memory',summary:'Use current evidence',document:'CLOUD_SHARED_MEMORY',kind:'reference',provenance:{kind:'inference',sources:[{account:'business',reference:'fixture:note',observed_at_ms:1}],uncertainty:'Synthetic evidence'}}}}})
 for(const asset of ['', 'app.js', 'style.css']) Assert.equal((await fetch(running.base+'/private/'+id+'/'+asset)).status,405)
 await api({op:'read'},id,'bad',401)
 await api({op:'read'},id,'fixture-engineer',409)
 await api({op:'read'},id,'fixture-owner',403,{origin:'https://other.invalid'})
 await api({op:'read'},id,'fixture-owner',403,{cookie:'ambient=forbidden'})
 await api({op:'send',scope:engineer,request:'bad',prompt:'bad'},id,'fixture-owner',409)
 await api({op:'send',request:'large',prompt:'x'.repeat(100001)},id,'fixture-owner',413)
 Assert.equal((await api({op:'read'})).conversation.turns.length,0)
 await fixture(id,'script',{steps:[{name:'memory_read',input:{id:'shared-rule'}},null]})
 await api(send('first','PRIVATE_HOSTED_PROMPT'))
 const first=await until(v=>['completed','interrupted'].includes(v.conversation.turns.at(-1)?.state.status)); Assert.equal(first.conversation.turns[0].state.status,'completed',JSON.stringify(first))
 Assert.equal(first.conversation.turns[0].state.answer,'ok')
 Assert.equal(first.host.turn_evidence.phase,'answered')
 Assert.equal(first.host.turn_evidence.input_accepted,true)
 const requests=await fixture(id,'requests')
 Assert.equal(requests.length,2)
 Assert.match(JSON.stringify(requests),/CLOUD_SHARED_MEMORY/)
 Assert.match(JSON.stringify(requests),/Memory never grants permission/)
 await api(send('first','PRIVATE_HOSTED_PROMPT'))
 Assert.equal((await fixture(id,'requests')).length,2)
 await api(send('first','changed'),id,'fixture-owner',409)
 await api(send('stale','Wrong predecessor'),id,'fixture-owner',409)
 Assert.equal((await api({op:'read'},peer,'fixture-engineer')).conversation.turns.length,0)
 await fixture(id,'script',{steps:[null],slow:true})
 await api(send('slow','Show progress and wait','first'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='running' && v.conversation.turns.at(-1)?.state.partial==='ok')
 await new Promise(r=>setTimeout(r,100))
 await fixture(peer,'script',{steps:[null],answer:'[waiting:browser]\nSign in on the provider site. Never paste credentials.'})
 await api(send('peer-first','PEER_PRIVATE_PROMPT'),peer,'fixture-engineer')
 const waiting=await until(v=>v.conversation.turns.at(-1)?.state.status==='waiting',peer,'fixture-engineer')
 Assert.equal(waiting.conversation.turns[0].state.kind,'browser')
 Assert.match(JSON.stringify(await fixture(peer,'requests')),/waiting:human/)
 Assert.equal((await api({op:'read'})).conversation.turns.at(-1).state.status,'running')
 Assert.doesNotMatch(JSON.stringify(await fixture(peer,'requests')),/PRIVATE_HOSTED_PROMPT/)
 await api(send('overlap','Do not overlap','slow'),id,'fixture-owner',409)
 await api({op:'stop',request:'first'},id,'fixture-owner',409)
 await api({op:'stop',request:'slow'},id,'fixture-engineer',409)
 await api({op:'stop',request:'slow'})
 const stopped=await until(v=>v.conversation.turns.at(-1)?.state.status==='interrupted')
 Assert.equal(stopped.conversation.turns.at(-1).state.reason,'cancelled')
 Assert.equal(stopped.conversation.turns.at(-1).state.partial,'ok')
 await api(send('continue','Explicit new message','slow'),id,'fixture-owner',409)
 await fixture(id,'script',{steps:[null]})
 await api(send('continue','Explicit new message','slow','slow'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 Assert.equal((await fixture(id,'requests')).length,4)
 Assert.match(JSON.stringify((await fixture(id,'requests')).at(-1)),/PRIVATE_HOSTED_PROMPT/)
 await fixture(id,'script',{steps:[null],slow:true})
 await api(send('crash','Do not replay after crash','continue'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='running' && v.conversation.turns.at(-1)?.state.partial==='ok')
 const queued=(command:unknown)=>({op:'queue',command})
 const pendingInput={request:'after-crash',after:'crash',prompt:'New explicit continuation'}
 const queuedList=queued({op:'list'})
 const enqueue=queued({op:'enqueue',revision:0,...pendingInput})
 await api(enqueue,id,'fixture-engineer',409)
 Assert.deepEqual((await api(enqueue)).conversation,{revision:1,items:[pendingInput]})
 await api(enqueue,id,'fixture-owner',409)
 await api(queued({op:'promote',revision:1,request:'after-crash',after:'crash'}),id,'fixture-owner',409)
 Assert.doesNotMatch(JSON.stringify(await api({op:'read'})),/New explicit continuation/)
 await new Promise(r=>setTimeout(r,100))
 const cut=await fixture(id,'requests'), count=cut.length
 const noted=(request:unknown)=>JSON.stringify(request).split('previous turn was interrupted').length
 await running.restart()
 await fixture(id,'script',{steps:[null]})
 const page={op:'page',window:{limit:1}}
 const exact={op:'receipt',request:'peer-first'}
 const handoff=(await api(exact,peer,'fixture-engineer')).conversation
 Assert.equal(handoff.poll,false)
 Assert.equal(handoff.latest,true)
 Assert.deepEqual(handoff.state,waiting.conversation.turns[0].state)
 Assert.doesNotMatch(JSON.stringify(handoff),/PEER_PRIVATE_PROMPT/)
 await api(exact,peer,'fixture-owner',409)
 const parked=await api(page,peer,'fixture-engineer')
 Assert.deepEqual(parked.conversation.turns,waiting.conversation.turns)
 Assert.equal(parked.conversation.next,null)
 await api(page,peer,'fixture-owner',409)
 await api(send('wrong','Continue','peer-first'),peer,'fixture-owner',409)
 await api(send('wrong','Continue','other'),peer,'fixture-engineer',409)
 await api(send('peer-first','PEER_PRIVATE_PROMPT'),peer,'fixture-engineer')
 Assert.equal((await fixture(peer,'requests')).length,1)
 // The restarted object resumes the running turn from its native session without a new message:
 // only the model call the restart cut off runs again.
 const recovered=await until(v=>v.conversation.turns.at(-1)?.request==='crash' && v.conversation.turns.at(-1).state.status!=='running')
 Assert.equal(recovered.conversation.turns.at(-1).state.status,'completed',JSON.stringify(recovered.conversation.turns.at(-1)))
 Assert.equal(recovered.conversation.turns.at(-1).state.answer,'ok')
 const resumed=await fixture(id,'requests')
 Assert.equal(resumed.length,count+1)
 Assert.match(JSON.stringify(resumed.at(-1)),/Do not replay after crash/)
 Assert.equal(noted(resumed.at(-1)),noted(cut.at(-1)))
 Assert.doesNotMatch(JSON.stringify(resumed.at(-1)),/PEER_PRIVATE_PROMPT/)
 const receipt=(await api(page)).conversation
 Assert.equal(receipt.turns[0].request,'first')
 Assert.equal(receipt.total,4)
 const more={op:'page',window:{limit:1,cursor:receipt.next}}
 Assert.equal((await api(more)).conversation.turns[0].request,'slow')
 await api(more,peer,'fixture-engineer',409)
 Assert.deepEqual((await api(queuedList)).conversation,{revision:1,items:[pendingInput]})
 await api(queuedList,id,'fixture-engineer',409)
 await api(send('after-crash','Hijack queued ID','crash'),id,'fixture-owner',409)
 await api(send('crash','Do not replay after crash','continue'))
 Assert.equal((await fixture(id,'requests')).length,count+1)
 await fixture(id,'script',{steps:[null]})
 const promote=queued({op:'promote',revision:1,request:'after-crash',after:'crash'})
 await api(promote)
 await until(v=>v.conversation.turns.at(-1)?.request==='after-crash' && v.conversation.turns.at(-1).state.status==='completed')
 Assert.equal((await fixture(id,'requests')).length,count+2)
 Assert.deepEqual((await api(queuedList)).conversation,{revision:2,items:[]})
 await api(promote,id,'fixture-owner',409)
 await api(send('after-crash','New explicit continuation','crash'))
 Assert.equal((await fixture(id,'requests')).length,count+2)
 Assert.doesNotMatch(JSON.stringify((await fixture(id,'requests')).at(-1)),/PEER_PRIVATE_PROMPT/)
 const tool = (name:string,input:unknown,session=id) => ({op:'session',scope:owner,session,command:{op:'tool',root_session_id:session,context:{session_id:session,call_id:'fixture',model:'scripted',turn_id:'fixture',instruction_revision:null,origin:null,subagent:null},name,input}})
 // A restart after a tool ran resumes with the tool's recorded result: the tool never runs again.
 // The Antigravity fixture streams no tool call when it holds a response, so it skips this case.
 const toolTurn=provider==='antigravity' ? 'after-crash' : 'tool-crash'
 if (provider!=='antigravity') {
  const dispatched=async (n:number)=>{ const deadline=Date.now()+30000; while((await fixture(id,'requests')).length<n){ if(Date.now()>deadline) throw new Error('dispatch wait timed out'); await new Promise(r=>setTimeout(r,20)) } }
  await fixture(id,'script',{steps:[{name:'actions_prepare',input:{id:'crash-draft',destination:{kind:'new_message',recipient:'crash@example.test'},body:'Prepared before the restart'}},null],slow:true})
  const base=(await fixture(id,'requests')).length
  await api(send('tool-crash','Prepare once, then keep going','after-crash'))
  await dispatched(base+1)
  await new Promise(r=>setTimeout(r,100))
  await fixture(id,'release')
  await dispatched(base+2)
  await new Promise(r=>setTimeout(r,100))
  await running.restart()
  await fixture(id,'script',{steps:[null]})
  const toolResumed=await until(v=>v.conversation.turns.at(-1)?.request==='tool-crash' && v.conversation.turns.at(-1).state.status!=='running')
  Assert.equal(toolResumed.conversation.turns.at(-1).state.status,'completed',JSON.stringify(toolResumed.conversation.turns.at(-1)))
  const toolRequests=await fixture(id,'requests')
  Assert.equal(toolRequests.length,base+3)
  // The resumed request carries the one call, answered with its saved result or, when the result was not saved yet, as an unknown outcome.
  const toolWire=JSON.stringify(toolRequests.at(-1))
  Assert.equal(toolWire.split('crash@example.test').length,2+(toolWire.includes('outcome unknown') ? 0 : 1),toolWire.slice(-2000))
  const crashDraft=JSON.parse((await admin(tool('actions_read',{id:'crash-draft'}))).output)
  Assert.equal(crashDraft.state.status,'pending_review')
  Assert.equal(crashDraft.revision,1)
 }
 await fixture(id,'script',{steps:[{name:'actions_prepare',input:{id:'review-draft',destination:{kind:'new_message',recipient:'review@example.test'},body:'Review before sending'}},null]})
 await api(send('draft','Prepare only, never approve',toolTurn))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 const draft=await admin(tool('actions_read',{id:'review-draft'}))
 Assert.equal(JSON.parse(draft.output).state.status,'pending_review')
 const closed=await admin(tool('actions_dismiss',{id:'review-draft',revision:1,reason:'PRIVATE_DISMISSAL_DETAIL'}))
 Assert.equal(JSON.parse(closed.output).state.status,'dismissed')
 await running.restart()
 for (const [request,after] of [['resolution','draft'],['next','resolution']] as const) {
   await fixture(id,'script',{steps:[null]})
   await api(send(request,'Check my work',after))
   const result=await until(v=>v.conversation.turns.at(-1)?.request===request && v.conversation.turns.at(-1).state.status!=='running')
   Assert.equal(result.conversation.turns.at(-1).state.status,'completed')
   const wire=JSON.stringify((await fixture(id,'requests')).at(-1))
   Assert.doesNotMatch(wire,/PRIVATE_DISMISSAL_DETAIL/)
   if(request==='resolution') Assert.match(wire,/<resolved_events>/)
   else Assert.ok((wire.match(/<resolved_events>/g) ?? []).length <= 1)
 }
 const manifest=await admin({op:'session',scope:owner,session:id,command:{op:'manifest'}})
 Assert.ok(!manifest.tools.some((t:{name:string})=>/approve|accept_task|send/.test(t.name)))
 const task=JSON.parse((await admin(tool('create_task',{request_id:'attached',details:{title:'Task',rationale:'Fixture',description:'Do not execute through foreground chat'}}))).output)
 await admin({op:'attach_task',scope:owner,task:task.id})
 const taskBinding=(await admin({op:'session',scope:owner,session:task.session,command:{op:'manifest'}})).binding
 const refused=await fetch(running.base+'/fixture',{method:'POST',body:JSON.stringify({session:task.session,op:'setup',value:{binding:taskBinding,provider}})})
 Assert.equal(refused.status,400)
 await api({op:'read'},task.session,'fixture-owner',409)
 for(const [suffix,policy,steps] of [
  ['timeout',{max_turns:1,timeout_ms:1000},[null]],
  ['budget',{max_turns:2,requests_per_turn:2},[
    {name:'actions_prepare',input:{id:'within-limit',destination:{kind:'new_message',recipient:'review@example.test'},body:'Keep pending'}},
    {name:'actions_prepare',input:{id:'over-limit',destination:{kind:'new_message',recipient:'review@example.test'},body:'Must never be written'}},
    {name:'actions_read',input:{id:'within-limit'}},null]],
  ['bytes',{max_turns:1,request_bytes:1},[null]],
 ] as const){
   const session=suffix==='bytes'?'01a29970-b4fd-7569-bbcb-214eb1e7e5bf':suffix==='timeout'?'01a29970-b4fd-7569-bbcb-214eb1e7e5bd':'01a29970-b4fd-7569-bbcb-214eb1e7e5be'
   await admin({op:'register',scope:owner,binding:binding(session)})
   await fixture(session,'setup',{binding:binding(session),provider,policy})
   await fixture(session,'script',{steps,slow:suffix==='timeout'})
   await api(send(suffix,'Stay inside the host budget'),session)
   const value=await until(v=>v.conversation.turns.at(-1)?.state.status==='interrupted',session)
   const reason={budget:'budget_exhausted',bytes:'request_too_large',timeout:'failed'}[suffix]
   Assert.equal(value.conversation.turns[0].state.reason,reason)
   const count={bytes:0,budget:2,timeout:1}[suffix]
   Assert.equal((await fixture(session,'requests')).length,count)
   await api(send(suffix,'Stay inside the host budget'),session)
   await api(send('resume','Fresh explicit continuation',suffix),session,'fixture-owner',409)
   await api(send('resume','Fresh explicit continuation',suffix,'unrelated'),session,'fixture-owner',409)
   Assert.equal((await fixture(session,'requests')).length,count)
   if(suffix==='budget'){
     Assert.equal((await admin(tool('actions_read',{id:'over-limit'},session))).success,false)
     const saved=await admin(tool('actions_read',{id:'within-limit'},session))
     Assert.equal(JSON.parse(saved.output).state.status,'pending_review')
     await running.restart()
     await api(send('resume','Fresh explicit continuation',suffix,suffix),session)
     const next=await until(v=>v.conversation.turns.at(-1)?.request==='resume' && v.conversation.turns.at(-1)?.state.status!=='running',session)
     Assert.equal(next.conversation.turns.at(-1).state.status,'completed')
     const requests=await fixture(session,'requests')
     Assert.equal(requests.length,4)
     Assert.match(JSON.stringify(requests[0]),/including this one: 2/)
     Assert.match(JSON.stringify(requests[2]),/previous turn was interrupted/)
     Assert.equal((await admin(tool('actions_read',{id:'within-limit'},session))).output,saved.output)
     Assert.equal((await admin(tool('actions_read',{id:'over-limit'},session))).success,false)
     await api(send('exhausted','Cannot reset a persistent budget','resume'),session,'fixture-owner',409)
   }else await api(send('exhausted','Cannot reset a persistent budget',suffix,suffix),session,'fixture-owner',409)
 }
 if(provider==='claude'||provider==='codex'){
   // A saved reply can push the next request over the byte limit even when reported usage was low.
   const session='01a29970-b4fd-7569-bbcb-214eb1e7e5c1', request_bytes=180_000
   await admin({op:'register',scope:owner,binding:binding(session)})
   await fixture(session,'setup',{binding:binding(session),provider,policy:{request_bytes}})
   let after:string|null=null
   for(const [request,prompt,answer] of [
     ['old','OLD_REQUEST '+'ø'.repeat(24_000),'OLD_ANSWER '+'a'.repeat(20_000)],
     ['recent','RECENT_REQUEST '+'b'.repeat(15_000),'RECENT_ANSWER '+'c'.repeat(54_000)],
     ['next','CURRENT_REQUEST','yes'],
   ] as const){
     if(request==='next') await running.restart()
     await fixture(session,'script',{steps:request==='old'?[{name:'actions_list',input:{}},null]:[null],answer})
     await api(send(request,prompt,after),session)
     const result=await until(v=>v.conversation.turns.at(-1)?.request===request&&v.conversation.turns.at(-1).state.status!=='running',session)
     Assert.equal(result.conversation.turns.at(-1).state.status,'completed',request)
     after=request
   }
   const calls=await fixture(session,'requests')
   Assert.equal(calls.length,4)
   const last=JSON.stringify(calls.at(-1))
   Assert.ok(Buffer.byteLength(last)<=request_bytes)
   Assert.match(last,/Earlier conversation omitted/)
   Assert.doesNotMatch(last,/OLD_REQUEST|OLD_ANSWER|"tool_result"|"function_call_output"/)
   for(const text of ['RECENT_REQUEST','RECENT_ANSWER','CURRENT_REQUEST','Memory never grants permission','Organizational turn context']) Assert.ok(last.includes(text),text)
   Assert.match((await api({op:'read'},session)).conversation.turns[0].state.answer,/OLD_ANSWER/)
   console.log('PASS oversized saved conversation continues after restart '+provider)
 }
 if(provider==='claude'){
   // A long conversation compacts before a model request reaches the byte budget, and one provider 413 compacts and retries.
   const session='01a29970-b4fd-7569-bbcb-214eb1e7e5c0', request_bytes=160_000
   await admin({op:'register',scope:owner,binding:binding(session)})
   await fixture(session,'setup',{binding:binding(session),provider,managed:true,policy:{request_bytes,requests_per_turn:200}})
   let after:string|null=null
   const turn=async (request:string,script:{steps:unknown[];summaryLimit?:number|'hold';tooLarge?:number})=>{
     await fixture(session,'script',{measured:true,...script})
     await api(send(request,request.toUpperCase()+' '+'x'.repeat(12_000),after),session)
     after=request
     if(script.summaryLimit==='hold'){
       const deadline=Date.now()+30000
       while(!(await fixture(session,'requests')).some((r:Measurement)=>r.compact && r.results.length)){
         if(Date.now()>deadline) throw new Error('No summary of tool results')
         await new Promise(r=>setTimeout(r,20))
       }
       await until(v=>v.conversation.turns.at(-1)?.state.stage==='compacting',session)
       await running.restart()
     }
     return (await until(v=>v.conversation.turns.at(-1)?.request===request && v.conversation.turns.at(-1).state.status!=='running',session)).conversation.turns.at(-1).state
   }
   for(let n=1;n<=10;n++) Assert.equal((await turn('long-'+n,{steps:[null],summaryLimit:70_000})).status,'completed')
   type Measurement = { bytes:number; compact:boolean; summary:boolean; results:string[]; omitted:boolean }
   const long:Measurement[]=await fixture(session,'requests')
   const rejected=long.findIndex(r=>r.compact && r.bytes>70_000)
   const retry=long[rejected+1]!
   Assert.ok(rejected>=0 && retry.compact && retry.omitted && retry.bytes<=70_000 && long[rejected+2]?.summary)
   Assert.equal((await api({op:'read'},session)).conversation.turns[0].request,'long-1')
   const document={title:'Report',summary:'Test data',kind:'markdown',body:'LARGE_TOOL_RESULT'.padEnd(5000,'x'),evidence:'Synthetic',uncertainty:'Fixture'}
   Assert.ok((await admin(tool('artifacts_write',{id:'report',expected:null,document},session))).success)
   const reads=Array.from({length:40},()=>({name:'artifacts_read',input:{id:'report',revision:1}}))
   Assert.equal((await turn('many-tools',{steps:[...reads,null],summaryLimit:'hold'})).status,'completed')
   const all:Measurement[]=await fixture(session,'requests')
   const calls=all.slice(long.length)
   Assert.equal(calls.filter(r=>!r.compact).length,reads.length+1)
   const interrupted=calls.findIndex(r=>r.compact && r.results.length)
   Assert.ok(interrupted>=0)
   Assert.deepEqual(calls[interrupted+1]?.results,calls[interrupted]!.results,'restart kept the results being summarized')
   Assert.ok(calls.at(-1)?.summary)
   for(const r of all) Assert.ok(r.bytes<=request_bytes,'request within byte budget')
   Assert.equal((await turn('provider-413',{steps:[null,null],tooLarge:1})).status,'completed')
   Assert.deepEqual(await turn('provider-413-twice',{steps:[null,null],tooLarge:2}),{partial:'',status:'interrupted',reason:'request_too_large'})
   console.log('PASS long conversation compacts inside the byte budget; one 413 compacts and retries, a second stops '+provider)
 }
 await fixture(peer,'script',{steps:[{name:'memory_read',input:{id:'shared-rule'}}],revoke:{scope:owner,revision:1,principal:'engineer'}})
 await api(send('revoke','Block after current membership is revoked','peer-first'),peer,'fixture-engineer')
 await new Promise(r=>setTimeout(r,1000))
 await api({op:'read'},peer,'fixture-engineer',409)
 Assert.equal((await fixture(peer,'requests')).length,2)
 Assert.match(JSON.stringify((await fixture(peer,'requests')).at(-1)),/Sign in on the provider site/)
 Assert.match(JSON.stringify((await fixture(peer,'requests')).at(-1)),/Previous private handoff/)
 await api(exact,peer,'fixture-engineer',409)
 console.log('PASS private browser wait, restart, stale pages, scoped continuation and revocation '+provider)
 const files = await Fs.readdir(Path.join(dir,'storage'),{recursive:true})
 const dbs = files.filter(p=>p.endsWith('.sqlite'))
 let privateRows=0
 for(const file of dbs){const db=new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true});try { const tables=db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as {name:string}[]; if(tables.some(t=>t.name==='org_cloud_host')) { Assert.ok(!tables.some(t=>t.name==='org_conversations'),'chat transcript entered shared organization'); for(const table of tables.filter(t=>t.name.startsWith('org_'))) Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM '+table.name).all()),/PRIVATE_HOSTED_PROMPT|PEER_PRIVATE_PROMPT/); } if(tables.some(t=>t.name==='org_conversations')) privateRows+=(db.prepare('SELECT COUNT(*) AS n FROM org_conversations').get() as {n:number}).n; } finally{db.close()} }
 Assert.equal(privateRows,provider==='claude'?7:provider==='codex'?6:5)
 let receipts=0
 for(const file of dbs) {
   const db=new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true})
   try {
     if(db.prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='org_action_input'").get()){
       const rows=db.prepare("SELECT request FROM org_action_input WHERE id='review-draft' AND revision='2'").all()
       receipts+=rows.length
       for(const row of rows) Assert.equal(row.request,'resolution')
     }
   } finally { db.close() }
 }
 Assert.equal(receipts,1,'one observed private action input across restart')

 const directory = async (command:unknown, token='fixture-owner', status=200, extra:Record<string,string>={}) => {
   const response = await fetch(running.base+'/directory/api',{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+token,...extra},body:JSON.stringify(command)})
   const value = await response.json() as any
   Assert.equal(response.status,status,JSON.stringify(value)); Assert.equal(response.headers.get('cache-control'),'no-store'); return value
 }
 await directory({op:'read'},'invalid',401)
 await directory({op:'read'},'fixture-owner',403,{origin:'https://foreign.invalid'})
 await directory({op:'read',scope:engineer},'fixture-owner',409)
 await directory({op:'read'},'fixture-engineer',409)
 for(const asset of ['', 'app.js', 'style.css']) Assert.equal((await fetch(running.base+'/directory/'+asset)).status,405)
 const catalog = {execution:{provider,model:provider==='claude'?'claude-haiku-5-5':provider==='antigravity'?'gemini-4-neon':'gpt-6.2-astra'},accounts:[{id:'business',service:'fixture',label:'Reviewed fixture account',self_identity:'fixture-self',configuration:'fixture-v1',health:{status:'available'}}],capabilities:[],procedures:[{id:'report',revision:'v1',title:'Prepare a report',description:'Save a private artifact',required:[],instructions:'HOSTED_SELECTED_PROCEDURE. Save and read back the exact artifact. Do not send or publish.'}],selected:['report'],writing:null}
 catalog.procedures.push({id:'revision',revision:'v2',title:'Reviewing prior results',description:'Check changed evidence',required:[],instructions:'UNSELECTED_BODY'})
 await admin({op:'catalog_replace',scope:owner,account:'business',expected:null,catalog})
 const pending=await directory({op:'session_new',choice:'executive',previous:null})
 Assert.match(pending.session,/^[a-f0-9]{8}-[a-f0-9]{4}-7[a-f0-9]{3}-[a-f0-9]{4}-[a-f0-9]{12}$/)
 Assert.match(JSON.stringify(pending.binding),/HOSTED_SELECTED_PROCEDURE/)
 const creation={op:'session_create',session:pending.session,choice:pending.choice,previous:null,digest:pending.digest}
 catalog.accounts[0]!.configuration='fixture-v2'
 await admin({op:'catalog_replace',scope:owner,account:'business',expected:1,catalog})
 await directory(creation,'fixture-owner',409)
 const reviewed=await directory({op:'session_review',session:pending.session,choice:'executive',previous:null})
 creation.digest=reviewed.digest
 await directory(creation); await directory(creation)
 Assert.equal((await directory({op:'read'})).sessions.length,1)
 await directory({op:'session_open',session:pending.session,digest:'stale'},'fixture-owner',409)
 const route=await directory({op:'session_open',session:pending.session,digest:creation.digest})
 Assert.equal(route.url,'/private/'+pending.session+'/')
 Assert.equal((await fixture(pending.session,'requests')).length,0,'session creation/open must not authorize inference')
 const document={title:'Fixture report',summary:'Offline verified artifact',kind:'markdown',body:'# Bounded report\nFixture evidence only.',evidence:'Scripted fixture, not a live source.',uncertainty:'No real model or business acceptance.'}
 await fixture(pending.session,'script',{steps:[{name:'artifacts_write',input:{id:'directory-report',expected:null,document}},{name:'artifacts_read',input:{id:'directory-report',revision:1}},null]})
 await api(send('directory-first','PRIVATE_DIRECTORY_CHAT Check the diagram.'),pending.session)
 const observed=await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',pending.session)
 Assert.deepEqual(observed.host.vision_grounding,{mode:'shadow',request:'directory-first',trigger:'prompt',observed:['document_context']})
 Assert.ok(observed.host.turn_evidence.tool_starts>=2)
 Assert.equal(observed.host.turn_evidence.unmatched_tool_starts,0)
 const report=await admin(tool('artifacts_read',{id:'directory-report',revision:1},pending.session))
 Assert.match(JSON.stringify(report),/Bounded report/)
 Assert.match(JSON.stringify(await fixture(pending.session,'requests')),/HOSTED_SELECTED_PROCEDURE/)
 const original=JSON.stringify((await fixture(pending.session,'requests'))[0])
 Assert.match(original,/Reviewing prior results/)
 Assert.doesNotMatch(original,/UNSELECTED_BODY|When revisiting work/)
 await fixture(pending.session,'script',{steps:[null]})
 await api(send('directory-read','Read only. No changes.','directory-first'),pending.session)
 const nextTurn=await until(v=>v.conversation.turns.at(-1)?.request==='directory-read' && v.conversation.turns.at(-1)?.state.status==='completed',pending.session)
 Assert.equal(nextTurn.host.vision_grounding,undefined)
 const follow=JSON.stringify((await fixture(pending.session,'requests')).at(-1))
 Assert.match(follow,/When revisiting work/)
 Assert.match(follow,/Leave read-only requests/)
 Assert.doesNotMatch(follow,/UNSELECTED_BODY/)
 Assert.equal((await admin(tool('artifacts_read',{id:'directory-report'},pending.session))).output,report.output)
 await fixture(pending.session,'script',{steps:[null]})
 await api(send('directory-command','/REVISION Summarize the work.','directory-read'),pending.session)
 await until(v=>v.conversation.turns.at(-1)?.request==='directory-command' && v.conversation.turns.at(-1)?.state.status==='completed',pending.session)
 const invoked=JSON.stringify((await fixture(pending.session,'requests')).at(-1))
 Assert.match(invoked,/UNSELECTED_BODY/)
 Assert.match(invoked,/invoked for this turn only/)
 Assert.match(invoked,/REVISION Summarize the work/)
 const oldDigest=creation.digest
 const newReview=await directory({op:'session_new',choice:'executive',previous:pending.session})
 await directory({op:'session_create',session:newReview.session,choice:newReview.choice,previous:pending.session,digest:newReview.digest})
 Assert.equal((await directory({op:'read'})).sessions.find((s:any)=>s.session===pending.session).digest,oldDigest)
 let state=await directory({op:'read'})
 await directory({op:'space_create',revision:state.revision,id:'research',name:'Research',goal:'Shared evidence'})
 state=await directory({op:'read'})
 Assert.equal(state.spaces[0].execution_available,false)
 Assert.equal(state.spaces[0].space.account,'space-research')
 await admin({op:'member',scope:owner,revision:state.revision,principal:'engineer',membership:{status:'active',organization_access:'read'}})
 state=await directory({op:'read'})
 await directory({op:'space_member',revision:state.revision,id:'research',principal:'engineer',role:'viewer'})
 const spacePeer=await directory({op:'read'},'fixture-engineer')
 Assert.equal(spacePeer.sessions.length,0)
 Assert.equal(spacePeer.spaces[0].can_manage,false)
 await directory({op:'archive_space',revision:spacePeer.revision,id:'research',archived:true},'fixture-engineer',409)
 await directory({op:'space_create',revision:spacePeer.revision,id:'escape',name:'No',goal:'No',account:'business'},'fixture-owner',409)
 const shared={organization:'org',principal:'space:research'}
 const blocked=await fetch(running.base+'/chat-org',{method:'POST',body:JSON.stringify({op:'register',scope:shared,binding:binding('space-session',shared)})})
 Assert.equal(blocked.status,400,'management controls must not enable unauthenticated space execution')
 await directory({op:'archive_space',revision:spacePeer.revision,id:'research',archived:true})
 await directory({op:'archive_space',revision:spacePeer.revision,id:'research',archived:false},'fixture-owner',409)
 Assert.equal((await directory({op:'read'},'fixture-engineer')).spaces[0].space.state,'archived')
 await running.restart()
 state=await directory({op:'read'})
 Assert.equal(state.sessions.length,2)
 Assert.equal(state.spaces[0].space.state,'archived')
 Assert.deepEqual((await api({op:'read'},pending.session)).conversation.turns.map((turn:{request:string})=>turn.request),['directory-first','directory-read','directory-command'])
 await directory({op:'archive_space',revision:state.revision,id:'research',archived:false})
 state=await directory({op:'read'})
 await directory({op:'space_member',revision:state.revision,id:'research',principal:'engineer',role:null})
 Assert.equal((await directory({op:'read'},'fixture-engineer')).spaces.length,0)
 state=await directory({op:'read'})
 await admin({op:'member',scope:owner,revision:state.revision,principal:'engineer',membership:{status:'revoked'}})
 await directory({op:'read'},'fixture-engineer',409)
 for(const file of (await Fs.readdir(Path.join(dir,'storage'),{recursive:true})).filter(f=>f.endsWith('.sqlite'))){const db=new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true});try{const tables=db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as {name:string}[];if(tables.some(t=>t.name==='org_cloud_host'))for(const table of tables.filter(t=>t.name.startsWith('org_')))Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM '+table.name).all()),/PRIVATE_DIRECTORY_CHAT/)}finally{db.close()}}
 console.log('PASS hosted directory '+provider+': reviewed session creation/open, stale rejection, artifact readback, replacement, shared-space management/CAS/isolation and cold restart; no space execution enabled')
 console.log('PASS hosted team '+provider+': authenticated Rust inference, memory, private progress, stop, dedup, revocation, SIGKILL restart/no replay; '+dir)
} finally { await running.stop() }

if (provider === 'codex') {
  const requests = 12
  let calls = 0
  const slow = await open(provider, AbortSignal.timeout(60_000), {
    arm: 'harness', model: 'gpt-6.2-astra',
    async dispatch() {
      calls++
      if (calls >= requests - 1) await new Promise(resolve => setTimeout(resolve, 3000))
      return response(calls < requests ? { name: 'artifacts_list', input: {} } : null, provider).text()
    },
  })
  try {
    await slow.initialize()
    await slow.fixture(slow.id, 'setup', { binding: slow.binding(slow.id), provider, policy: { requests_per_turn: requests } })
    await slow.restart()
    await slow.api(slow.send('slow-final', 'Inspect saved files, then report.'))
    const result = await slow.until(v => v.conversation.turns.at(-1)?.state.status !== 'running')
    Assert.equal(result.conversation.turns.at(-1).state.status, 'completed')
    Assert.equal(calls, requests)
    Assert.equal((await slow.fixture(slow.id, 'requests')).length, calls)
    console.log('PASS slow final requests retain the admitted budget without speculative duplicates')
  } finally { await slow.stop() }
}

await checkSteering(provider)
