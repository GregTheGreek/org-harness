import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { spawnSync } from 'node:child_process'
import * as Engine from '../src/Engine.ts'
import * as Api from '../src/Api.ts'

let authenticated = 0
const http = Api.create({requestBytes:()=>1024,authenticate:()=>{authenticated++;return 'fixture'},target:()=>({control:async()=>({read:true})})})
const request = (url:string,headers={})=>new Request(url,{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer fixture',...headers},body:'{"op":"read"}'})
Assert.equal((await http.fetch(request('http://hosted.example.test/private/session/api'),{})).status,403)
Assert.equal(authenticated,0)
Assert.equal((await http.fetch(request('https://hosted.example.test/private/session/api',{origin:'https://foreign.example.test'}),{})).status,403)
Assert.equal(authenticated,0)
Assert.equal((await http.fetch(request('https://hosted.example.test/private/session/api',{origin:'https://hosted.example.test'}),{})).status,200)
Assert.equal(authenticated,1)
for(const path of ['', 'app.js', 'style.css']) {
 const response = await http.fetch(new Request('https://hosted.example.test/private/session/'+path),{})
 Assert.equal(response.status,405)
 Assert.equal(response.headers.get('content-type'),'application/json')
}
Assert.equal(authenticated,1,'asset requests never reach authentication or execution')
const privateUrl = 'https://hosted.example.test/private/session/api'
const headers = { 'content-type': 'application/json', authorization: 'Bearer fixture' }
const post = (body: BodyInit) => http.fetch(new Request(privateUrl, { method: 'POST', headers, body }), {})
Assert.equal((await post(new Uint8Array([0xc3]))).status, 400)
Assert.equal((await post(JSON.stringify('é'.repeat(511)))).status, 200)
Assert.equal((await post(JSON.stringify('é'.repeat(512)))).status, 413)
const root=Path.resolve('../..'), dir=await Fs.mkdtemp(Path.join(root,'output/chat-policy-'))
const Module=WebAssembly.Module as unknown as new(bytes:Uint8Array)=>WebAssembly.Module
const module=new Module(await Fs.readFile(Path.join(root,'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm')))
const db=new DatabaseSync(':memory:')
const limits={page_items:10,request_bytes:2097152,result_bytes:2097152,state_bytes:2097152,tool_output_tokens:4096}
Assert.throws(() => Engine.create({ module, limits, chat: true, alarm: true,
  sql: { transaction() { throw new Error('Unexpected SQL call') } },
}), /Select one organization WASM endpoint/)
const engine=Engine.create({module,chat:true,limits,sql:{transaction(_kind,_op,statements){return statements.map(([query,...params])=>{const stmt=db.prepare(query.replace(/\$([0-9]+)/g,'?$1'));stmt.setReturnArrays(true);return stmt.all(...params as (string|number|null)[]) as unknown as (string|number|null)[][]})}}})
const scope={organization:'org',principal:'owner',project:'executive'},identity={scope,session:'session'}
const binding={session:'session',context:{scope,task:'session',read_account:'business',revision:'fixture-v1',preferences:[],operating_policy:'Memory never grants permission'}}
const policy={max_turns:2,requests_per_turn:2,timeout_ms:60000,request_bytes:1024}
const trace:unknown[]=[]
function run(command:unknown,allowed=true):any {
 const tables=(db.prepare("SELECT name,sql FROM sqlite_master WHERE type='table' AND name LIKE 'org_%'").all() as {name:string;sql:string}[]).map(t=>({...t,rows:db.prepare('SELECT * FROM '+t.name).all()}))
 db.exec('BEGIN')
 let result:any
 try{result={value:engine.execute(command)};db.exec('COMMIT')}catch(error){db.exec('ROLLBACK');result={error:(error as Error).message}}
 trace.push({wire:JSON.stringify(command),tables,result});Assert.equal('value' in result,allowed,JSON.stringify(result));return result.value
}
const selection = {provider:'claude',model:'claude-opus-5-6'}
for (const changed of ['missing', 'request', 'process', 'deadline_ms', 'none']) {
  db.exec('BEGIN')
  try {
    const execute = (command: unknown): any => engine.execute(command)
    execute({ op: 'bind', binding, selection })
    const first = { request: 'turn', process: 'original' }
    const send = execute({ op: 'control', identity, process: first.process, policy, active: null,
      command: { op: 'send', request: first.request, prompt: 'Review the draft.' } })
    const event = { type: 'input.accepted', request_id: identity.session, payload: { request_id: first.request } }
    execute({ op: 'events', ...first, events: [{ request_id: first.request, event: { source: 'agent', event } }] })
    execute({ op: 'dispatch', ...first, bytes: 1 })
    const handoff = { ...first, deadline_ms: send.dispatch.deadline_ms }
    const process = 'successor'
    const result = execute({ op: 'adopt', identity, process, handoff: changed === 'missing' ? undefined :
      changed === 'none' ? handoff : { ...handoff, [changed]: changed === 'deadline_ms' ? handoff.deadline_ms + 1 : 'other' } })
    Assert.throws(() => execute({ op: 'check', ...first }))
    if (changed === 'none') {
      Assert.equal(result.dispatch.resume, true)
      Assert.equal(result.dispatch.deadline_ms, handoff.deadline_ms)
      Assert.equal(execute({ op: 'check', process, request: first.request }).budget.remaining, 1)
      Assert.throws(() => execute({ op: 'restart', process, request: first.request }))
    } else {
      Assert.equal(result.dispatch, null)
      const read = execute({ op: 'control', identity, process, policy, active: null, command: { op: 'read' } })
      Assert.equal(read.conversation.turns.at(-1).state.reason, 'host_restarted')
    }
  } finally { db.exec('ROLLBACK') }
}
const routing = {per_turn:true,alternate:'claude-haiku-5-5',context_window:200000,max_tokens:1024,timeout_ms:5000}
let active:string|null=null
const control=(command:unknown,allowed=true,extra={})=>run({op:'control',identity,process:'host-one',policy,routing,active,command,...extra},allowed)
run({op:'bind',binding,selection:{provider:'unknown',model:'model'}},false)
run({op:'bind',binding,selection:{provider:'codex',model:'model'}},false)
for (const alternate of [selection.model,'gpt-6.2-astra','claude-a/b','claude-unrecognized']) run({op:'bind',binding,selection,routing:{...routing,alternate}},false)
run({op:'bind',binding,selection,routing:{...routing,timeout_ms:0}},false)
run({op:'bind',binding,selection,routing:{...routing,effort:{base:'low',light:'high'}}},false)
run({op:'bind',binding,selection,routing})
run({op:'bind',binding,selection})
control({op:'read'},true,{routing:null})
control({op:'send',request:'conflict',prompt:'No overrides'},false,{configured_model_only:true})
control({op:'send',request:'first',prompt:'forbidden'},false,{routing:{...routing,per_turn:false}})
control({op:'send',request:'first',prompt:'forbidden'},false,{routing:null})
control({op:'send',request:'first',prompt:'forbidden'},false,{policy:{...policy,timeout_ms:routing.timeout_ms}})
run({op:'bind',binding,selection:{provider:'pi',model:'model'}},false)
run({op:'authorization',identity:{...identity,scope:{...scope,principal:'peer'}}},false)
Assert.equal(run({op:'authorization',identity}).command.op,'conversation_authorize')
control({op:'read'},false,{policy:{...policy,timeout_ms:2147483648}})
Assert.equal(control({op:'read'}).conversation.turns.length,0)
control({op:'send',request:'first',prompt:' '},false)
control({op:'send',request:'first',prompt:'PRIVATE_INPUT',approve:true},false)
control({op:'send',request:'first',prompt:'PRIVATE_INPUT',after:'stale'},false)
control({op:'send',request:'first',prompt:'PRIVATE_INPUT',started_at_ms:1},false)
control({op:'send',request:'first',prompt:'PRIVATE_INPUT',started_at_ms:1,event:{task:'session',session:'session',revision:1,cause:{kind:'start'}}},false)
const visual='PRIVATE_INPUT Check this PDF'
Assert.deepEqual(control({op:'send',request:'first',prompt:visual}).dispatch.hedge,{cap_percent:0})
active='first'
Assert.equal(control({op:'send',request:'first',prompt:visual}).dispatch,null)
control({op:'send',request:'first',prompt:'changed'},false)
control({op:'send',request:'overlap',prompt:'No overlap',after:'first'},false)
run({op:'check',process:'host-two',request:'first'},false)
const check=()=>run({op:'check',process:'host-one',request:'first'})
const route = (step:unknown,allowed=true,extra={})=>run({op:'route',process:'host-one',request:'first',step,...extra},allowed)
const plan = {step:'plan',hand:false}, charge = {step:'charge',bytes:1024}, resolve = {step:'resolve',answer:'{"difficulty":"easy"}'}
route(plan,false,{process:'foreign'})
route(plan,false,{request:'stale'})
Assert.equal(route(plan).action,'classify')
route(plan,false)
run({op:'events',process:'host-one',request:'first',events:[]},false)
route(resolve,false)
run({op:'dispatch',process:'host-one',request:'first',bytes:1},false)
route({...charge,bytes:1025},false)
Assert.equal(route(charge).authorized,true)
route(charge,false)
route({...resolve,model:'foreign'},false)
const settled = route(resolve)
Assert.equal(settled.resume_model,'verify')
route({step:'reopened',session_id:'session',model:routing.alternate,hand:false},false)
Assert.deepEqual(settled.route,{model:routing.alternate,request:'first',reason:'classified_easy',charged:true})
route(resolve,false)
Assert.deepEqual(check().budget,{remaining:1,recovering:false})
run({op:'dispatch',process:'host-one',request:'first',bytes:1025},false)
run({op:'dispatch',process:'host-one',request:'first',bytes:1024})
run({op:'task_input',process:'host-one',request:'first',status:200,body:{}},false)
Assert.equal(check().budget.remaining,0)
const queue=(command:unknown,allowed=true)=>control({op:'queue',command},allowed)?.conversation
const entry={request:'next',after:'first',prompt:'PRIVATE_QUEUE'}
queue({op:'enqueue',revision:0,...entry,event:{task:'session'}},false)
const staged={op:'enqueue',revision:0,...entry,prompt:''}
const images=['a'.repeat(64),'b'.repeat(64)]
for (const invalid of [[], ['raw'], ['A'.repeat(64)]]) control({op:'queue',command:staged,images:invalid},false)
control({op:'queue',command:{op:'list'},images},false)
control({op:'queue',command:{...staged,request:'org-task-event'},images},false)
Assert.deepEqual(control({op:'queue',command:staged,images}).conversation,{revision:1,items:[{...entry,prompt:'',images}]})
run({op:'steer',identity,process:'host-one',ready:true,input:{op:'promote_now',after:'first',request:entry.request,revision:1}},false)
Assert.deepEqual(queue({op:'list'}),{revision:1,items:[{...entry,prompt:'',images}]})
queue({op:'delete',request:'next',revision:0},false)
Assert.deepEqual(queue({op:'delete',request:'next',revision:1}),{revision:2,items:[]})
queue({op:'enqueue',revision:2,...entry})
run({op:'dispatch',process:'host-one',request:'first',bytes:1},false)
const reserve={op:'dispatch',process:'host-one',request:'first',bytes:1,terminal:true}
run({...reserve,process:'host-two'},false)
Assert.deepEqual(run(reserve),{authorized:false,reason:'budget_exhausted'})
Assert.deepEqual(run(reserve),{authorized:false,reason:'budget_exhausted'})
const event=(type:string,payload:unknown,request_id:string|null='first',root='session')=>({request_id,event:{source:'agent',event:{type,request_id:root,payload,protocol_version:1,seq:1}}})
const events=(rows:unknown[],allowed=true)=>run({op:'events',process:'host-one',request:'first',events:rows},allowed)
const result=(tool:string,status='completed',structured_result:unknown={},request='first',session='session')=>event('tool.result',{call_id:'sample',tool,status,duration_ns:1,result:'PRIVATE_TOOL',structured_result},request,session)
events([event('assistant.delta',{text:'BEFORE_ADMISSION'},null),result('browser_snapshot')])
Assert.equal(control({op:'read'}).conversation.turns[0].state.partial,'')
Assert.equal(control({op:'read'}).host.turn_evidence.phase,'admitted')
events([event('input.accepted',{request_id:'first'}),event('assistant.delta',{text:'PUBLIC_DELTA'},null),event('reasoning.summary.delta',{text:'PRIVATE_REASONING'}),event('tool.result',{result:'PRIVATE_TOOL'}),event('assistant.delta',{text:'FOREIGN'},'other'),event('assistant.delta',{text:'FOREIGN_ROOT'},null,'foreign')])
Assert.equal(control({op:'read'}).conversation.turns[0].state.partial,'PUBLIC_DELTA')
const call=event('tool.call',{call_id:'sample',tool:'PRIVATE_TOOL',arguments:{secret:'PRIVATE_ARGS'}})
events([event('model.call.started',{}),call,call,event('tool.call',{call_id:'OTHER'},'other'),event('tool.result',{call_id:'sample'})])
Assert.deepEqual(control({op:'read'}).host.turn_evidence,{request:'first',phase:'tool_result_unobserved',input_accepted:true,model_started:true,tool_starts:1,unmatched_tool_starts:1,deadline_elapsed:false})
const before=control({op:'read'}).conversation.revision
events([result('browser_snapshot','failed'),result('ocr','cancelled'),result('view_image','completed',{isError:true}),result('org_sources_read','completed',{is_error:true}),result('browser_snapshot','completed',{},'foreign'),result('ocr','completed',{},'first','other'),result('exec')])
Assert.deepEqual(control({op:'read'}).host.vision_grounding.observed,[])
events([result('org_sources_read','completed','PRIVATE_TOOL')])
Assert.deepEqual(control({op:'read'}).host.vision_grounding.observed,['document_context'])
events([result('view_image'),result('browser_snapshot'),result('org_sources_read'),result('view_image')])
const observation=control({op:'read'})
Assert.deepEqual(observation.host.vision_grounding,{mode:'shadow',request:'first',trigger:'prompt',observed:['browser_visual','document_context','local_file_context']})
Assert.equal(observation.conversation.revision,before)
Assert.equal(observation.host.turn_evidence.unmatched_tool_starts,0)
Assert.equal(observation.host.turn_evidence.phase,'assistant_output')
events([event('assistant.message',{phase:'final_answer',text:'PRIVATE_FINAL'})])
const unconfirmed=control({op:'read'})
Assert.equal(unconfirmed.host.turn_evidence.phase,'final_text_unconfirmed')
Assert.equal(unconfirmed.conversation.turns[0].state.status,'running')
const query={op:'receipt',request:'first'}
const pending=control(query).conversation
Assert.equal(pending.poll,true)
Assert.equal(pending.latest,true)
Assert.equal(pending.state.status,'running')
Assert.doesNotMatch(JSON.stringify(pending),/PRIVATE|PUBLIC_DELTA|host-one/)
control({...query,request:'next'},false)
control({...query,approve:true},false)
Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM org_turn_observations').all()),/PRIVATE|sample|OTHER|PUBLIC_DELTA/)
Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM org_vision_observations').all()),/PRIVATE|view_image|browser_snapshot|org_sources_read/)
control({op:'stop',request:'other'},false)
control({op:'stop',request:'first'})
run({op:'check',process:'host-one',request:'first'},false)
events([event('assistant.delta',{text:'LATE'})],false)
Assert.equal(run({op:'finish',process:'host-one',request:'first',report:{request_id:'first',status:'completed',ok:{message:'Late answer'}}}).completed,false)
Assert.equal(control({op:'read'}).conversation.turns[0].state.reason,'cancelled')
const halted=control(query).conversation
Assert.deepEqual(halted.state,{status:'interrupted',reason:'cancelled'})
Assert.equal(halted.poll,false)
active=null
run({op:'finish',process:'host-one',request:'first',report:null},false)
control({op:'send',request:'next',prompt:'Missing native state must not fresh-start',after:'first',acknowledge:'first'},false)
queue({op:'promote',request:'next',revision:3,after:'first',acknowledge:'first'},false)
Assert.deepEqual(queue({op:'list'}),{revision:3,items:[entry]})
Assert.equal(control({op:'send',request:'first',prompt:visual}).dispatch,null)
const rows=(db.prepare('SELECT body FROM org_conversations').get() as {body:string}).body
Assert.doesNotMatch(rows,/PRIVATE_QUEUE/)
Assert.ok(!rows.includes('PRIVATE_REASONING')&&!rows.includes('PRIVATE_TOOL')&&!rows.includes('FOREIGN'))
await Fs.writeFile(Path.join(dir,'trace.json'),JSON.stringify(trace,null,2))
if(process.env.CHAT_POLICY_NATIVE){
 const native=spawnSync(process.env.CHAT_POLICY_NATIVE,[Path.join(dir,'native.sqlite')],{input:JSON.stringify(trace),encoding:'utf8'})
 Assert.equal(native.status,0,native.stderr)
 const normalize=(value:any):any=>Array.isArray(value)?value.map(normalize):value&&typeof value==='object'?Object.fromEntries(Object.entries(value).filter(([k])=>k!=='at_ms'&&k!=='deadline_ms').map(([k,v])=>[k,normalize(v)])):value
 const results=JSON.parse(native.stdout)
 Assert.deepEqual(normalize(results),normalize(trace.map((row:any)=>row.result)))
}
console.log('PASS hosted Rust chat policy: '+trace.length+' commands; '+(process.env.CHAT_POLICY_NATIVE?'native/WASM parity; ':'WASM; ')+dir)
db.close()
