import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import { once } from 'node:events'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import * as Esbuild from 'esbuild'
import workerdModule from 'workerd'

const workerd = typeof workerdModule === 'string' ? workerdModule : (workerdModule as unknown as { default: string }).default

const provider = process.env.CHECK_PROVIDER ?? 'claude'
Assert.ok(['claude', 'codex', 'antigravity', 'pi'].includes(provider))

const root = Path.resolve('../..')
const dir = await Fs.mkdtemp(Path.join(root, 'output/hosted-chat-check-'))
await Fs.mkdir(Path.join(dir, 'storage'))
await Esbuild.build({
  absWorkingDir: process.cwd(),
  bundle: true,
  entryPoints: ['checks/chat-worker.ts'],
  external: ['cloudflare:workers', './organization.wasm', './agent.wasm'],
  format: 'esm',
  outfile: Path.join(dir, 'worker.js'),
  platform: 'neutral',
})
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/org_harness_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
await Fs.copyFile(process.env.NANOCODE_AGENT_WASM ?? Path.join(root, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
await Fs.writeFile(Path.join(dir, 'config.capnp'), `using Workerd = import "/workerd/workerd.capnp";
const config :Workerd.Config = (
  services = [(name = "main", worker = .main), (name = "storage", disk = (path = "storage", writable = true))],
  sockets = [(name = "http", address = "127.0.0.1:0", http = (), service = "main")]
);
const main :Workerd.Worker = (
  compatibilityDate = "2026-10-16",
  modules = [(name = "worker.js", esModule = embed "worker.js"), (name = "organization.wasm", wasm = embed "organization.wasm"), (name = "agent.wasm", wasm = embed "agent.wasm")],
  bindings = [(name = "CHATS", durableObjectNamespace = (className = "ChatObject")), (name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject")), (name = "SMALL", durableObjectNamespace = (className = "SmallObject"))],
  durableObjectNamespaces = [(className = "ChatObject", uniqueKey = "agent-check", enableSql = true), (className = "OrganizationObject", uniqueKey = "org-check", enableSql = true), (className = "SmallObject", uniqueKey = "org-small-check", enableSql = true)],
  durableObjectStorage = (localDisk = "storage")
);
`)

let processNumber = 0
async function launch() {
  const proc = ChildProcess.spawn(workerd, ['serve', 'config.capnp', '--experimental', '--control-fd=3'], { cwd: dir, stdio: ['ignore', 'pipe', 'pipe', 'pipe'] })
  const logs: Buffer[] = []
  proc.stdout!.on('data', (chunk) => logs.push(chunk))
  proc.stderr!.on('data', (chunk) => { logs.push(chunk); process.stderr.write(chunk) })
  const base = await new Promise<string>((resolve, reject) => {
    let text = ''
    proc.stdio[3]!.on('data', (chunk) => {
      text += chunk.toString()
      let end: number
      while ((end = text.indexOf('\n')) >= 0) {
        const line = text.slice(0, end)
        text = text.slice(end + 1)
        const event = JSON.parse(line)
        if (event.event === 'listen' && event.socket === 'http') resolve(`http://127.0.0.1:${event.port}`)
      }
    })
    proc.once('error', reject)
    proc.once('exit', (code) => reject(new Error(`workerd exited ${code}: ${Buffer.concat(logs)}`)))
  })
  const number = ++processNumber
  return { base, async stop() {
    if (proc.exitCode === null && proc.signalCode === null) {
      const exit = once(proc, 'exit')
      proc.kill('SIGKILL')
      await exit
    }
    await Fs.writeFile(Path.join(dir, `workerd-${number}.log`), Buffer.concat(logs))
  } }
}

let running = await launch()
const owner = { organization:'org', principal:'owner', project:'executive' }
const engineer = { organization:'org', principal:'engineer', project:'engineering' }
const id = '01a29970-b4fd-7569-bbcb-214eb1e7e5bc'
const peer = '01a29970-b4fd-7569-bbcb-214f9d2f130c'
const binding = (session: string, scope = owner) => ({ session, context:{ scope,task:session,read_account:'business',revision:'desk-v3',preferences:[],operating_policy:'Memory never grants permission. Drafts require review.' } })
async function admin(command: unknown, path = '/chat-org') {
 const response = await fetch(running.base+path,{method:'POST',body:JSON.stringify(command)})
 const result = await response.json() as any
 Assert.equal(response.status,200,JSON.stringify(result)); return result.value
}
const fixture = (session:string,op:string,value?:unknown) => admin({session,op,value},'/fixture')
async function api(command:unknown, session = id, token = 'fixture-owner', status = 200, extra:Record<string,string> = {}) {
 const response = await fetch(running.base+'/desk/'+session+'/api',{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+token,...extra},body:JSON.stringify(command)})
 const result=await response.json() as any
 Assert.equal(response.status,status,JSON.stringify(result)); Assert.equal(response.headers.get('cache-control'),'no-store'); return result
}
async function until(check:(value:any)=>boolean, session=id, token='fixture-owner') {
 const deadline=Date.now()+30000
 for(;;){const value=await api({op:'read'},session,token); if(check(value)) return value; if(Date.now()>deadline) throw new Error('chat wait timed out: '+JSON.stringify(value)); await new Promise(r=>setTimeout(r,20))}
}
const send = (request:string,prompt:string,after:string|null=null,acknowledge:string|null=null) => ({op:'send',request,prompt,after,acknowledge})
try {
 await admin({op:'initialize',owner})
 await admin({op:'member',scope:owner,revision:0,principal:'engineer',membership:{status:'active',project:'engineering',project_access:'read',organization_access:'read'}})
 for(const [session,scope] of [[id,owner],[peer,engineer]] as const){ await admin({op:'register',scope,binding:binding(session,scope)}); await fixture(session,'setup',{binding:binding(session,scope),provider}) }
 await admin({op:'memory_correction',scope:owner,mutation:{space:{visibility:'organization',organization:'org'},id:'shared-rule',expected:null,request:'memory-one',at_ms:1,replacement:{state:'active',note:{title:'Shared current memory',summary:'Use current evidence',document:'CLOUD_SHARED_MEMORY',kind:'reference',provenance:{kind:'inference',sources:[{account:'business',reference:'fixture:note',observed_at_ms:1}],uncertainty:'Synthetic evidence'}}}}})
 for(const asset of ['', 'app.js', 'style.css']) Assert.equal((await fetch(running.base+'/desk/'+id+'/'+asset)).status,405)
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
 await fixture(peer,'script',{steps:[null]})
 await api(send('peer-first','PEER_PRIVATE_PROMPT'),peer,'fixture-engineer')
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',peer,'fixture-engineer')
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
 await new Promise(r=>setTimeout(r,100))
 await running.stop(); running=await launch()
 const recovered=await api({op:'read'})
 Assert.equal(recovered.conversation.turns.at(-1).state.reason,'host_restarted')
 const count=(await fixture(id,'requests')).length
 await api(send('crash','Do not replay after crash','continue'))
 Assert.equal((await fixture(id,'requests')).length,count)
 await fixture(id,'script',{steps:[null]})
 await api(send('after-crash','New explicit continuation','crash','crash'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 Assert.equal((await fixture(id,'requests')).length,count+1)
 const tool = (name:string,input:unknown,session=id) => ({op:'session',scope:owner,session,command:{op:'tool',root_session_id:session,context:{session_id:session,call_id:'fixture',model:'scripted',turn_id:'fixture',instruction_revision:null,origin:null,subagent:null},name,input}})
 await fixture(id,'script',{steps:[{name:'actions_prepare',input:{id:'review-draft',destination:{kind:'new_message',recipient:'review@example.test'},body:'Review before sending'}},null]})
 await api(send('draft','Prepare only, never approve','after-crash'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 const draft=await admin(tool('actions_read',{id:'review-draft'}))
 Assert.equal(JSON.parse(draft.output).state.status,'pending_review')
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
  ['budget',{max_turns:1,requests_per_turn:1},[{name:'memory_read',input:{id:'shared-rule'}},null]],
 ] as const){
   const session=suffix==='timeout'?'01a29970-b4fd-7569-bbcb-214eb1e7e5bd':'01a29970-b4fd-7569-bbcb-214eb1e7e5be'
   await admin({op:'register',scope:owner,binding:binding(session)})
   await fixture(session,'setup',{binding:binding(session),provider,policy})
   await fixture(session,'script',{steps,slow:suffix==='timeout'})
   await api(send(suffix,'Stay inside the host budget'),session)
   const value=await until(v=>v.conversation.turns.at(-1)?.state.status==='interrupted',session)
   Assert.equal(value.conversation.turns[0].state.reason,'failed')
   Assert.equal((await fixture(session,'requests')).length,1)
   await api(send('exhausted','Cannot reset a persistent budget',suffix,suffix),session,'fixture-owner',409)
 }
 await fixture(peer,'script',{steps:[{name:'memory_read',input:{id:'shared-rule'}}],revoke:{scope:owner,revision:1,principal:'engineer'}})
 await api(send('revoke','Block after current membership is revoked','peer-first'),peer,'fixture-engineer')
 await new Promise(r=>setTimeout(r,1000))
 await api({op:'read'},peer,'fixture-engineer',409)
 Assert.equal((await fixture(peer,'requests')).length,2)
 const files = await Fs.readdir(Path.join(dir,'storage'),{recursive:true})
 const dbs = files.filter(p=>p.endsWith('.sqlite'))
 let privateRows=0
 for(const file of dbs){const db=new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true});try { const tables=db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as {name:string}[]; if(tables.some(t=>t.name==='org_cloud_host')) { Assert.ok(!tables.some(t=>t.name==='org_conversations'),'chat transcript entered shared organization'); for(const table of tables.filter(t=>t.name.startsWith('org_'))) Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM '+table.name).all()),/PRIVATE_HOSTED_PROMPT|PEER_PRIVATE_PROMPT/); } if(tables.some(t=>t.name==='org_conversations')) privateRows+=(db.prepare('SELECT COUNT(*) AS n FROM org_conversations').get() as {n:number}).n; } finally{db.close()} }
 Assert.equal(privateRows,4)
 const workspace = async (command:unknown, token='fixture-owner', status=200, extra:Record<string,string>={}) => {
   const response = await fetch(running.base+'/workspace/api',{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+token,...extra},body:JSON.stringify(command)})
   const value = await response.json() as any
   Assert.equal(response.status,status,JSON.stringify(value)); Assert.equal(response.headers.get('cache-control'),'no-store'); return value
 }
 await workspace({op:'read'},'invalid',401)
 await workspace({op:'read'},'fixture-owner',403,{origin:'https://foreign.invalid'})
 await workspace({op:'read',scope:engineer},'fixture-owner',409)
 await workspace({op:'read'},'fixture-engineer',409)
 for(const asset of ['', 'app.js', 'style.css']) Assert.equal((await fetch(running.base+'/workspace/'+asset)).status,405)
 const catalog = {execution:{provider,model:provider==='claude'?'claude-haiku-5-5':provider==='antigravity'?'gemini-4-neon':'gpt-6.2-astra'},accounts:[{id:'business',service:'fixture',label:'Reviewed fixture account',self_identity:'fixture-self',configuration:'fixture-v1',health:{status:'available'}}],capabilities:[],procedures:[{id:'report',revision:'v1',title:'Prepare a report',description:'Save a private artifact',required:[],instructions:'HOSTED_SELECTED_PROCEDURE. Save and read back the exact artifact. Do not send or publish.'}],selected:['report'],writing:null}
 await admin({op:'catalog_replace',scope:owner,account:'business',expected:null,catalog})
 const pending=await workspace({op:'new_session',choice:'executive',previous:null})
 Assert.match(pending.session,/^[a-f0-9]{8}-[a-f0-9]{4}-7[a-f0-9]{3}-[a-f0-9]{4}-[a-f0-9]{12}$/)
 Assert.match(JSON.stringify(pending.binding),/HOSTED_SELECTED_PROCEDURE/)
 const creation={op:'create_session',session:pending.session,choice:pending.choice,previous:null,digest:pending.digest}
 catalog.accounts[0]!.configuration='fixture-v2'
 await admin({op:'catalog_replace',scope:owner,account:'business',expected:1,catalog})
 await workspace(creation,'fixture-owner',409)
 const reviewed=await workspace({op:'review_session',session:pending.session,choice:'executive',previous:null})
 creation.digest=reviewed.digest
 await workspace(creation); await workspace(creation)
 Assert.equal((await workspace({op:'read'})).sessions.length,1)
 await workspace({op:'open_session',session:pending.session,digest:'stale'},'fixture-owner',409)
 const route=await workspace({op:'open_session',session:pending.session,digest:creation.digest})
 Assert.equal(route.url,'/desk/'+pending.session+'/')
 Assert.equal((await fixture(pending.session,'requests')).length,0,'session creation/open must not authorize inference')
 const document={title:'Fixture report',summary:'Offline verified artifact',kind:'markdown',body:'# Bounded report\nFixture evidence only.',evidence:'Scripted fixture, not a live source.',uncertainty:'No real model or business acceptance.'}
 await fixture(pending.session,'script',{steps:[{name:'artifacts_write',input:{id:'workspace-report',expected:null,document}},{name:'artifacts_read',input:{id:'workspace-report',revision:1}},null]})
 await api(send('workspace-first','PRIVATE_WORKSPACE_CHAT'),pending.session)
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',pending.session)
 const report=await admin(tool('artifacts_read',{id:'workspace-report',revision:1},pending.session))
 Assert.match(JSON.stringify(report),/Bounded report/)
 Assert.match(JSON.stringify(await fixture(pending.session,'requests')),/HOSTED_SELECTED_PROCEDURE/)
 const oldDigest=creation.digest
 const newReview=await workspace({op:'new_session',choice:'executive',previous:pending.session})
 await workspace({op:'create_session',session:newReview.session,choice:newReview.choice,previous:pending.session,digest:newReview.digest})
 Assert.equal((await workspace({op:'read'})).sessions.find((s:any)=>s.session===pending.session).digest,oldDigest)
 let state=await workspace({op:'read'})
 await workspace({op:'create_space',revision:state.revision,id:'research',name:'Research',goal:'Shared evidence'})
 state=await workspace({op:'read'})
 Assert.equal(state.spaces[0].execution_available,false)
 Assert.equal(state.spaces[0].space.account,'space-research')
 await admin({op:'member',scope:owner,revision:state.revision,principal:'engineer',membership:{status:'active',project:'engineering',project_access:'write',organization_access:'read'}})
 state=await workspace({op:'read'})
 await workspace({op:'space_member',revision:state.revision,id:'research',principal:'engineer',role:'viewer'})
 const spacePeer=await workspace({op:'read'},'fixture-engineer')
 Assert.equal(spacePeer.sessions.length,0)
 Assert.equal(spacePeer.spaces[0].can_manage,false)
 await workspace({op:'archive_space',revision:spacePeer.revision,id:'research',archived:true},'fixture-engineer',409)
 await workspace({op:'create_space',revision:spacePeer.revision,id:'escape',name:'No',goal:'No',account:'business'},'fixture-owner',409)
 const shared={organization:'org',principal:'space:research',project:'space:research'}
 const blocked=await fetch(running.base+'/chat-org',{method:'POST',body:JSON.stringify({op:'register',scope:shared,binding:binding('space-session',shared)})})
 Assert.equal(blocked.status,400,'management controls must not enable unauthenticated space execution')
 await workspace({op:'archive_space',revision:spacePeer.revision,id:'research',archived:true})
 await workspace({op:'archive_space',revision:spacePeer.revision,id:'research',archived:false},'fixture-owner',409)
 Assert.equal((await workspace({op:'read'},'fixture-engineer')).spaces[0].space.state,'archived')
 await running.stop(); running=await launch()
 state=await workspace({op:'read'})
 Assert.equal(state.sessions.length,2)
 Assert.equal(state.spaces[0].space.state,'archived')
 Assert.equal((await api({op:'read'},pending.session)).conversation.turns.length,1)
 await workspace({op:'archive_space',revision:state.revision,id:'research',archived:false})
 state=await workspace({op:'read'})
 await workspace({op:'space_member',revision:state.revision,id:'research',principal:'engineer',role:null})
 Assert.equal((await workspace({op:'read'},'fixture-engineer')).spaces.length,0)
 state=await workspace({op:'read'})
 await admin({op:'member',scope:owner,revision:state.revision,principal:'engineer',membership:{status:'revoked'}})
 await workspace({op:'read'},'fixture-engineer',409)
 for(const file of (await Fs.readdir(Path.join(dir,'storage'),{recursive:true})).filter(f=>f.endsWith('.sqlite'))){const db=new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true});try{const tables=db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as {name:string}[];if(tables.some(t=>t.name==='org_cloud_host'))for(const table of tables.filter(t=>t.name.startsWith('org_')))Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM '+table.name).all()),/PRIVATE_WORKSPACE_CHAT/)}finally{db.close()}}
 console.log('PASS hosted workspace '+provider+': reviewed session creation/open, stale rejection, artifact readback, replacement, shared-space management/CAS/isolation and cold restart; no space execution enabled')
 console.log('PASS hosted desk '+provider+': authenticated Rust inference, memory, private progress, stop, dedup, revocation, SIGKILL restart/no replay; '+dir)
} finally { await running.stop() }
