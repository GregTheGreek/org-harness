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
const dir = await Fs.mkdtemp(Path.join(root, 'output/hosted-review-check-'))
await Fs.mkdir(Path.join(dir, 'storage'))
await Esbuild.build({
  absWorkingDir: process.cwd(),
  bundle: true,
  entryPoints: ['checks/review-worker.ts'],
  loader: { '.html': 'text', '.css': 'text' },
  plugins: [{ name:'desk-script', setup(build) { build.onResolve({filter:/review\.js\.txt$/}, () => ({path:Path.join(root,'apps/cloudflare/ui/review/review.js'),namespace:'desk-text'})); build.onResolve({filter:/app\.js\.txt$/}, () => ({path:Path.join(root,'apps/cloudflare/ui/app.js'),namespace:'desk-text'})); build.onLoad({filter:/.*/,namespace:'desk-text'}, async args => ({contents:await Fs.readFile(args.path,'utf8'),loader:'text'})); } }],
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
  bindings = [(name = "CHATS", durableObjectNamespace = (className = "ReviewObject")), (name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject")), (name = "SMALL", durableObjectNamespace = (className = "SmallObject"))],
  durableObjectNamespaces = [(className = "ReviewObject", uniqueKey = "agent-check", enableSql = true), (className = "OrganizationObject", uniqueKey = "org-check", enableSql = true), (className = "SmallObject", uniqueKey = "org-small-check", enableSql = true)],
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

const reviewFixture = (session:string,op:string,value?:unknown)=>admin({session,op,value},'/review-fixture')
async function review(command:unknown,session=id,token='fixture-owner',status=200) {
 const response=await fetch(running.base+'/review/'+session+'/api',{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+token},body:JSON.stringify(command)})
 const result=await response.json() as any
 Assert.equal(response.status,status,JSON.stringify(result));return result
}
async function reviewed(check:(v:any)=>boolean,session=id,token='fixture-owner') {
 const deadline=Date.now()+30000
 for(;;) { const value=await review({op:'read'},session,token);if(check(value)) return value;if(Date.now()>deadline) throw new Error('review timeout '+JSON.stringify(value));await new Promise(r=>setTimeout(r,20)) }
}
const policy={interval_ms:60000,timeout_ms:10000,attempts:10,requests:50,requests_per_attempt:8,request_bytes:500000,page_gates:1000,page_bytes:1000000,proposals:10}
const noSignal=[{name:'org_review_source',input:{}},{name:'memory_search',input:{query:''}},{name:'org_review_finish',input:{result:'no_durable_signal'}},null]
try {
 await admin({op:'initialize',owner})
 await admin({op:'member',scope:owner,revision:0,principal:'engineer',membership:{status:'active',project:'engineering',project_access:'read',organization_access:'read'}})
 for(const [session,scope] of [[id,owner],[peer,engineer]] as const){ await admin({op:'register',scope,binding:binding(session,scope)});await fixture(session,'setup',{binding:binding(session,scope),provider}) }
 await fixture(id,'script',{steps:[null]})
 await api(send('first','PRIVATE_REVIEW_PREFERENCE: prefer short evidence-backed answers'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 await fixture(peer,'script',{steps:[null]})
 await api(send('peer-first','PEER_REVIEW_PRIVATE'),peer,'fixture-engineer')
 await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',peer,'fixture-engineer')
 await review({op:'read'},id,'bad',401)
 await review({op:'export',after:0,gates:1000},id,'fixture-engineer',409)
 const page=await review({op:'export',after:0,gates:1000})
 Assert.equal(page.session,id); Assert.equal(page.through,page.available); Assert.equal(page.compacted_before,null)
 const human=page.entries.find((e:any)=>e.content.role==='human')
 Assert.equal(human.content.request,'first');Assert.match(human.content.text,/PRIVATE_REVIEW_PREFERENCE/);Assert.ok(human.at_ms===null || human.at_ms>0)
 Assert.ok(page.entries.some((e:any)=>e.content.role==='assistant'&&e.content.text==='ok'))
 Assert.doesNotMatch(JSON.stringify(page),/PEER_REVIEW_PRIVATE/)
 Assert.equal((await review({op:'export',after:page.through,gates:1000})).entries.length,0)
 await review({op:'export',after:page.through+1,gates:1000},id,'fixture-owner',409)
 const initial=await review({op:'read'});Assert.equal(initial.phase.status,'paused')
 await reviewFixture(id,'fail-alarm')
 await review({op:'enable',revision:initial.revision,policy},id,'fixture-owner',409)
 Assert.deepEqual(await review({op:'read'}),initial)
 const proposal={name:'org_learning_propose',input:{seq:human.seq,entry:human.entry,excerpt:'prefer short evidence-backed answers',title:'Answer style',summary:'Use short evidence-backed answers',document:'Prefer short evidence-backed answers.',uncertainty:'One explicit preference; private review required'}}
 await reviewFixture(id,'script',{steps:[noSignal[0],noSignal[1],proposal,{name:'org_review_finish',input:{result:'proposals'}},null]})
 await review({op:'enable',revision:initial.revision,policy})
 const first=await reviewed(v=>v.cursor===page.through && v.pending.length===1)
 Assert.equal(first.phase.status,'scheduled');Assert.equal(first.attempts,1);Assert.equal(first.requests,5)
 Assert.equal(first.pending[0].source_session,id);Assert.equal(first.pending[0].request,'first')
 const requests=await reviewFixture(id,'requests');Assert.equal(requests.length,5)
 Assert.match(JSON.stringify(requests),/PRIVATE_REVIEW_PREFERENCE/)
 Assert.doesNotMatch(JSON.stringify(requests),/PEER_REVIEW_PRIVATE/)
 await reviewFixture(id,'alarm');await new Promise(r=>setTimeout(r,100));Assert.equal((await reviewFixture(id,'requests')).length,5)
 await review({op:'pause',revision:initial.revision},id,'fixture-owner',409)
 await review({op:'pause',revision:first.revision})
 await reviewFixture(id,'alarm');Assert.equal((await reviewFixture(id,'requests')).length,5)
  if (process.env.REVIEW_UI_HOLD === '1') { console.log('REVIEW_UI_URL='+running.base+'/review/'+id+'/'); await new Promise(() => {}) }
 const ui = await fetch(running.base+'/review/'+id+'/')
 Assert.equal(ui.status,200);Assert.equal(ui.headers.get('cache-control'),'no-store');Assert.match(ui.headers.get('content-security-policy')!,/default-src 'none'/)
 Assert.match(await ui.text(),/Approve and publish/)
 const script = await (await fetch(running.base+'/review/'+id+'/app.js')).text()
 Assert.match(script,/retry_publication/);Assert.doesNotMatch(script,/localStorage|sessionStorage|innerHTML|indexedDB/)
 let rs = await review({op:'read'})
 const proposalId = rs.pending[0].id
 const decide = async (op:string,extra:Record<string,unknown>={},status=200) => review({op,revision:rs.revision,id:proposalId,...extra},id,'fixture-owner',status)
 await decide('approve',{},409)
 const space = {visibility:'organization',organization:'org'}
 const seed = {space,id:'review-target',expected:null,request:'review-seed',at_ms:1,replacement:{state:'active',note:{title:'Existing concept',summary:'Existing summary',kind:'preference',document:'Earlier guidance',provenance:{kind:'unknown'}}}}
 await admin({op:'memory_correction',scope:owner,mutation:seed})
 const matches = await review({op:'search',audience:'organization',query:'Existing',after:null})
 Assert.equal(matches.entries[0].id,'review-target')
 const target = await review({op:'inspect',audience:'organization',id:'review-target'})
 Assert.equal(target.revision,1)
 const copy = {audience:'organization',target:{id:target.id,revision:target.revision},kind:'preference',title:'Reviewed guidance',summary:'Concise evidence',document:'Use concise evidence in answers.',evidence:'Explicit reviewed preference, without private quotation.',uncertainty:'Historical instruction; confirm when context changes.'}
 await decide('edit',{copy:{...copy,evidence:''}},409)
 await review({op:'edit',revision:rs.revision,id:proposalId,copy},id,'fixture-engineer',409)
 rs = await decide('edit',{copy})
 Assert.equal(rs.pending[0].publication.status,'editing')
 await admin({op:'memory_correction',scope:owner,mutation:{...seed,expected:1,request:'concurrent-edit'}})
 rs = await decide('approve')
 Assert.equal(rs.pending[0].publication.status,'editing');Assert.equal(rs.pending[0].publication.conflict,true)
 Assert.equal((await review({op:'inspect',audience:'organization',id:target.id})).revision,2)
 copy.target.revision = 2
 rs = await decide('edit',{copy})
 await reviewFixture(id,'fail-before');await decide('approve',{},409)
 rs = await review({op:'read'});Assert.equal(rs.pending[0].publication.status,'writing')
 const intent = rs.pending[0].publication.mutation
 await decide('edit',{copy},409);await decide('dismiss',{},409)
 await running.stop();running=await launch()
 rs = await review({op:'read'});Assert.deepEqual(rs.pending[0].publication.mutation,intent)
 rs = await decide('reconcile');Assert.equal(rs.pending[0].publication.status,'writing')
 await reviewFixture(id,'fail-after');await decide('retry_publication',{},409)
 rs = await review({op:'read'});Assert.deepEqual(rs.pending[0].publication.mutation,intent)
 Assert.equal((await review({op:'inspect',audience:'organization',id:target.id})).revision,3)
 rs = await decide('reconcile');Assert.equal(rs.pending[0].publication.status,'saved')
 Assert.equal(rs.pending[0].publication.current.state.note.document,copy.document)
 Assert.equal(rs.pending[0].publication.receipt.request,intent.request)
 const shared = await review({op:'inspect',audience:'organization',id:target.id},peer,'fixture-engineer')
 Assert.equal(shared.state.note.document,copy.document);Assert.doesNotMatch(JSON.stringify(shared),/PRIVATE_REVIEW_PREFERENCE|original-request|private review required|Answer style/)
 Assert.equal((await review({op:'search',audience:'organization',query:'Concise evidence',after:null})).entries[0].revision,3)
 console.log('PASS hosted publication '+provider+': editable copies, correction CAS, durable intent, explicit idempotent retry, lost receipt recovery, scoped readback')
 await fixture(id,'script',{steps:[null],slow:true});await api(send('second','A second private preference','first'))
 await until(v=>v.conversation.turns.at(-1)?.state.status==='running'&&v.conversation.turns.at(-1)?.state.partial==='ok')
 const beforeWait=await review({op:'read'})
 await review({op:'enable',revision:beforeWait.revision,policy})
 const deferred=await reviewed(v=>v.phase.status==='scheduled'&&v.phase.waiting!==null)
 Assert.equal(deferred.cursor,page.through);Assert.equal(deferred.requests,5)
 await review({op:'pause',revision:deferred.revision})
 await fixture(id,'release');await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 const paused=await review({op:'read'})
 await reviewFixture(id,'script',{steps:[null],slow:true})
 await review({op:'enable',revision:paused.revision,policy})
 const working=await reviewed(v=>v.phase.status==='running'&&v.requests===6)
 await reviewFixture(id,'alarm');Assert.equal((await reviewFixture(id,'requests')).length,6)
 await running.stop();running=await launch()
 await reviewFixture(id,'alarm')
 const interrupted=await reviewed(v=>v.phase.status==='incomplete')
 Assert.equal(interrupted.cursor,page.through);Assert.equal(interrupted.requests,6)
 await reviewFixture(id,'alarm');Assert.equal((await reviewFixture(id,'requests')).length,6)
 await review({op:'enable',revision:interrupted.revision,policy},id,'fixture-owner',409)
 await review({op:'retry',revision:interrupted.revision,acknowledge:'wrong',policy},id,'fixture-owner',409)
 await reviewFixture(id,'script',{steps:noSignal})
 await review({op:'retry',revision:interrupted.revision,acknowledge:working.phase.attempt,policy})
 const retried=await reviewed(v=>v.phase.status==='scheduled'&&v.cursor>page.through)
 Assert.equal(retried.pending.length,1);Assert.equal(retried.requests,10)
 await review({op:'pause',revision:retried.revision})
 await fixture(id,'script',{steps:[null]});await api(send('third','Never dispatch past the approved budget','second'));await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 const budget=await review({op:'read'});await reviewFixture(id,'script',{steps:noSignal})
 await review({op:'enable',revision:budget.revision,policy:{...policy,requests:11}})
 const exhausted=await reviewed(v=>v.phase.status==='incomplete')
 Assert.equal(exhausted.requests,11);Assert.equal(exhausted.cursor,retried.cursor)
 await reviewFixture(id,'alarm');Assert.equal((await reviewFixture(id,'requests')).length,11)
 const timed='01a29970-b4fd-7569-bbcb-214eb1e7e5bf'
 await admin({op:'register',scope:owner,binding:binding(timed)});await fixture(timed,'setup',{binding:binding(timed),provider})
 await fixture(timed,'script',{steps:[null]});await api(send('timed','Timeout and cancellation preserve review boundaries'),timed);await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',timed)
 const ready=await review({op:'read'},timed)
 await reviewFixture(timed,'script',{steps:[null],slow:true})
 await review({op:'enable',revision:ready.revision,policy:{...policy,timeout_ms:1000}},timed)
 const timeout=await reviewed(v=>v.phase.status==='incomplete',timed)
 Assert.equal(timeout.cursor,0);Assert.equal(timeout.requests,1)
 await reviewFixture(timed,'alarm');Assert.equal((await reviewFixture(timed,'requests')).length,1)
 await reviewFixture(timed,'script',{steps:[null],slow:true})
 await review({op:'retry',revision:timeout.revision,acknowledge:timeout.phase.attempt,policy},timed)
 const toPause=await reviewed(v=>v.phase.status==='running'&&v.requests===2,timed)
 await review({op:'pause',revision:toPause.revision},timed)
 const cancelled=await reviewed(v=>v.phase.status==='incomplete',timed)
 Assert.equal(cancelled.cursor,0);Assert.equal(cancelled.pending.length,0)
 await reviewFixture(timed,'alarm');Assert.equal((await reviewFixture(timed,'requests')).length,2)
 const p=await review({op:'read'},peer,'fixture-engineer')
 await reviewFixture(peer,'script',{steps:noSignal,revoke:{scope:owner,revision:1,principal:'engineer'}})
 await review({op:'enable',revision:p.revision,policy},peer,'fixture-engineer')
 await new Promise(r=>setTimeout(r,1000))
 await review({op:'export',after:0,gates:1000},peer,'fixture-engineer',409)
 Assert.equal((await reviewFixture(peer,'requests')).length,1)
 const files=await Fs.readdir(Path.join(dir,'storage'),{recursive:true})
 for(const file of files.filter(p=>p.endsWith('.sqlite'))){ const db=new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true});try{const tables=db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as {name:string}[];if(tables.some(t=>t.name==='org_cloud_host')){Assert.ok(!tables.some(t=>t.name==='org_review_host'));for(const table of tables.filter(t=>t.name.startsWith('org_'))) Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM '+table.name).all()),/PRIVATE_REVIEW_PREFERENCE|PEER_REVIEW_PRIVATE|Answer style/);}}finally{db.close()} }
 console.log('PASS hosted review '+provider+': real alarms, role-aware export, private proposals, duplicate/no replay, SIGKILL recovery, paid budget, revocation; '+dir)
} finally { await running.stop() }
