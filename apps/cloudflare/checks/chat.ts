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
  loader: { '.html': 'text', '.css': 'text' },
  plugins: [{ name:'desk-script', setup(build) { build.onResolve({filter:/app\.js\.txt$/}, () => ({path:Path.join(root,'apps/cloudflare/ui/app.js'),namespace:'desk-text'})); build.onLoad({filter:/.*/,namespace:'desk-text'}, async args => ({contents:await Fs.readFile(args.path,'utf8'),loader:'text'})); } }],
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
 Assert.equal((await fetch(running.base+'/desk/'+id+'/')).status,200)
 Assert.match(await (await fetch(running.base+'/desk/'+id+'/app.js')).text(),/crypto.randomUUID/)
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
 console.log('PASS hosted desk '+provider+': authenticated Rust inference, memory, private progress, stop, dedup, revocation, SIGKILL restart/no replay; '+dir)
} finally { await running.stop() }
