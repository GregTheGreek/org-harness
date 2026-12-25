import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { spawnSync } from 'node:child_process'
import * as Engine from '../src/Engine.ts'
import * as Desk from '../src/Desk.ts'

let authenticated = 0
const http = Desk.create({requestBytes:()=>1024,authenticate:()=>{authenticated++;return 'fixture'},target:()=>({control:async()=>({read:true})})})
const request = (url:string,headers={})=>new Request(url,{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer fixture',...headers},body:'{"op":"read"}'})
Assert.equal((await http.fetch(request('http://hosted.example.test/desk/session/api'),{})).status,403)
Assert.equal(authenticated,0)
Assert.equal((await http.fetch(request('https://hosted.example.test/desk/session/api',{origin:'https://foreign.example.test'}),{})).status,403)
Assert.equal(authenticated,0)
Assert.equal((await http.fetch(request('https://hosted.example.test/desk/session/api',{origin:'https://hosted.example.test'}),{})).status,200)
Assert.equal(authenticated,1)
for(const path of ['', 'app.js', 'style.css']) {
 const response = await http.fetch(new Request('https://hosted.example.test/desk/session/'+path),{})
 Assert.equal(response.status,405)
 Assert.equal(response.headers.get('content-type'),'application/json')
}
Assert.equal(authenticated,1,'asset requests never reach authentication or execution')
const privateUrl = 'https://hosted.example.test/desk/session/api'
const headers = { 'content-type': 'application/json', authorization: 'Bearer fixture' }
const post = (body: BodyInit) => http.fetch(new Request(privateUrl, { method: 'POST', headers, body }), {})
Assert.equal((await post(new Uint8Array([0xc3]))).status, 400)
Assert.equal((await post(JSON.stringify('é'.repeat(511)))).status, 200)
Assert.equal((await post(JSON.stringify('é'.repeat(512)))).status, 413)
const root=Path.resolve('../..'), dir=await Fs.mkdtemp(Path.join(root,'output/chat-policy-'))
const Module=WebAssembly.Module as unknown as new(bytes:Uint8Array)=>WebAssembly.Module
const module=new Module(await Fs.readFile(Path.join(root,'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm')))
const db=new DatabaseSync(':memory:')
const limits={page_items:10,request_bytes:2097152,result_bytes:2097152,state_bytes:2097152,tool_output_tokens:4096}
Assert.throws(() => Engine.create({ module, limits, chat: true, alarm: true,
  sql: { transaction() { throw new Error('Unexpected SQL call') } },
}), /Select one organization WASM endpoint/)
const engine=Engine.create({module,chat:true,limits,sql:{transaction(_kind,_op,statements){return statements.map(([query,...params])=>{const stmt=db.prepare(query.replace(/\$([0-9]+)/g,'?$1'));stmt.setReturnArrays(true);return stmt.all(...params as (string|number|null)[]) as unknown as (string|number|null)[][]})}}})
const scope={organization:'org',principal:'owner',project:'executive'},identity={scope,session:'session'}
const binding={session:'session',context:{scope,task:'session',read_account:'business',revision:'fixture-v1',preferences:[],operating_policy:'Memory never grants permission'}}
const policy={max_turns:2,requests_per_turn:1,timeout_ms:60000,request_bytes:1024}
const trace:unknown[]=[]
function run(command:unknown,allowed=true):any {
 const tables=(db.prepare("SELECT name,sql FROM sqlite_master WHERE type='table' AND name LIKE 'org_%'").all() as {name:string;sql:string}[]).map(t=>({...t,rows:db.prepare('SELECT * FROM '+t.name).all()}))
 db.exec('BEGIN')
 let result:any
 try{result={value:engine.execute(command)};db.exec('COMMIT')}catch(error){db.exec('ROLLBACK');result={error:(error as Error).message}}
 trace.push({wire:JSON.stringify(command),tables,result});Assert.equal('value' in result,allowed,JSON.stringify(result));return result.value
}
let active:string|null=null
const control=(command:unknown,allowed=true,extra={})=>run({op:'control',identity,process:'host-one',policy,active,command,...extra},allowed)
run({op:'bind',binding,selection:{provider:'unknown',model:'model'}},false)
run({op:'bind',binding,selection:{provider:'codex',model:'model'}},false)
run({op:'bind',binding,selection:{provider:'claude',model:'model'}})
run({op:'bind',binding,selection:{provider:'claude',model:'model'}})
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
Assert.ok(control({op:'send',request:'first',prompt:'PRIVATE_INPUT'}).dispatch)
active='first'
Assert.equal(control({op:'send',request:'first',prompt:'PRIVATE_INPUT'}).dispatch,null)
control({op:'send',request:'first',prompt:'changed'},false)
control({op:'send',request:'overlap',prompt:'No overlap',after:'first'},false)
run({op:'check',process:'host-two',request:'first'},false)
run({op:'check',process:'host-one',request:'first'})
run({op:'dispatch',process:'host-one',request:'first',bytes:1025},false)
run({op:'dispatch',process:'host-one',request:'first',bytes:1024})
run({op:'dispatch',process:'host-one',request:'first',bytes:1},false)
const event=(type:string,payload:unknown,request_id:string|null='first',root='session')=>({request_id,event:{source:'agent',event:{type,request_id:root,payload}}})
const events=(rows:unknown[],allowed=true)=>run({op:'events',process:'host-one',request:'first',events:rows},allowed)
events([event('assistant.delta',{text:'BEFORE_ADMISSION'},null)])
Assert.equal(control({op:'read'}).conversation.turns[0].state.partial,'')
events([event('input.accepted',{request_id:'first'}),event('assistant.delta',{text:'PUBLIC_DELTA'},null),event('reasoning.summary.delta',{text:'PRIVATE_REASONING'}),event('tool.result',{result:'PRIVATE_TOOL'}),event('assistant.delta',{text:'FOREIGN'},'other'),event('assistant.delta',{text:'FOREIGN_ROOT'},null,'foreign')])
Assert.equal(control({op:'read'}).conversation.turns[0].state.partial,'PUBLIC_DELTA')
control({op:'stop',request:'other'},false)
control({op:'stop',request:'first'})
run({op:'check',process:'host-one',request:'first'},false)
events([event('assistant.delta',{text:'LATE'})],false)
Assert.equal(run({op:'finish',process:'host-one',request:'first',report:{request_id:'first',status:'completed',ok:{message:'Late answer'}}}).completed,false)
Assert.equal(control({op:'read'}).conversation.turns[0].state.reason,'cancelled')
active=null
run({op:'finish',process:'host-one',request:'first',report:null},false)
control({op:'send',request:'next',prompt:'Missing native state must not fresh-start',after:'first',acknowledge:'first'},false)
Assert.equal(control({op:'send',request:'first',prompt:'PRIVATE_INPUT'}).dispatch,null)
const rows=(db.prepare('SELECT body FROM org_conversations').get() as {body:string}).body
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
