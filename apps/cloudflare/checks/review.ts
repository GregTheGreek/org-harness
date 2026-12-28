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
  external: ['cloudflare:workers', './organization.wasm', './agent.wasm'],
  format: 'esm',
  outfile: Path.join(dir, 'worker.js'),
  platform: 'neutral',
})
await Fs.copyFile(Path.join(root, 'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm'), Path.join(dir, 'organization.wasm'))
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
 const response = await fetch(running.base+'/private/'+session+'/api',{method:'POST',headers:{'content-type':'application/json',authorization:'Bearer '+token,...extra},body:JSON.stringify(command)})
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
 for(const asset of ['', 'app.js', 'style.css']) {
  const response = await fetch(running.base+'/review/'+id+'/'+asset)
  Assert.equal(response.status,405); Assert.equal(response.headers.get('cache-control'),'no-store')
 }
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
 const other = '01a29970-b4fd-7569-bbcb-214eb1e7e5bd'
 await admin({op:'register',scope:owner,binding:binding(other)})
 await fixture(other,'setup',{binding:binding(other),provider})
 const append = async (request:string, prompt:string, after:string|null) => {
   await fixture(other,'script',{steps:after ? [{name:'memory_read',input:{space,id:'review-target'}},null] : [null]})
   await api(send(request,prompt,after),other)
   await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',other)
   return review({op:'export',after:0,gates:policy.page_gates},other)
 }
 const before = await append('original','PRIVATE_WINDOW_ORIGINAL',null)
 const after = await append('revision','PRIVATE_WINDOW_CORRECTION','original')
 const bounded = {...policy,page_gates:before.through+1}
 const overlap = await review({op:'export',after:0,gates:bounded.page_gates},other)
 Assert.equal(overlap.through,bounded.page_gates)
 Assert.equal(overlap.ends_at_turn_boundary,false)
 const correction = {target:{space,id:target.id,revision:3,kind:copy.kind},conflict:'PRIVATE_WINDOW_CONFLICT: update the existing answer style'}
 const propose = async (request:string) => {
   const entry = after.entries.find((e:any)=>e.content.request===request)
   const draft = {...proposal.input,seq:entry.seq,entry:entry.entry,excerpt:entry.content.text,correction:request==='revision' ? correction : null}
   const memory = draft.correction ? {name:'memory_read',input:{space,id:target.id}} : noSignal[1]
   const inspect = draft.correction ? [{name:'memory_search',input:{space,query:'evidence guidance',related:true}},memory,{...proposal,input:{...draft,document:copy.document}}] : [memory]
   await reviewFixture(other,'script',{steps:[noSignal[0],...inspect,{...proposal,input:draft},{name:'org_review_finish',input:{result:'proposals'}},null]})
 }
 await propose('original')
 await review({op:'enable',revision:0,policy:bounded},other)
 const prefix = await reviewed(v=>v.cursor===before.through,other)
 Assert.deepEqual(prefix.pending.map((p:any)=>p.request),['original'])
 const prefixRequests = await reviewFixture(other,'requests')
 Assert.match(JSON.stringify(prefixRequests),/PRIVATE_WINDOW_ORIGINAL/)
 Assert.match(JSON.stringify(prefixRequests[1]),/memory_index/)
 Assert.match(JSON.stringify(prefixRequests[1]),/Reviewed guidance/)
 Assert.doesNotMatch(JSON.stringify(prefixRequests[1]),/Use concise evidence in answers|Explicit reviewed preference/)
 Assert.doesNotMatch(JSON.stringify(prefixRequests),/PRIVATE_WINDOW_CORRECTION|PRIVATE_REVIEW_PREFERENCE/)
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
 Assert.deepEqual(await review({op:'read'},other),prefix)
 await review({op:'enable',revision:0,policy},other,'fixture-owner',409)
 await propose('revision')
 await review({op:'enable',revision:prefix.revision,policy},other)
 const resumed = await reviewed(v=>v.cursor===after.through,other)
 Assert.deepEqual(resumed.pending.map((p:any)=>[p.source_session,p.request]),[[other,'original'],[other,'revision']])
 Assert.deepEqual(resumed.pending[1].draft.correction,correction)
 Assert.equal(resumed.pending[1].publication.copy,null)
 await review({op:'approve',revision:resumed.revision,id:resumed.pending[1].id},other,'fixture-owner',409)
 Assert.deepEqual(await review({op:'inspect',audience:'organization',id:target.id},peer,'fixture-engineer'),shared)
 const tailRequests = (await reviewFixture(other,'requests')).slice(prefixRequests.length)
 Assert.match(JSON.stringify(tailRequests),/PRIVATE_WINDOW_CORRECTION/)
 Assert.match(JSON.stringify(tailRequests),/unchanged/)
 Assert.match(JSON.stringify(tailRequests),/matched/)
 Assert.match(JSON.stringify(tailRequests),/Use concise evidence in answers/)
 Assert.doesNotMatch(JSON.stringify(tailRequests),/PRIVATE_WINDOW_ORIGINAL|PRIVATE_REVIEW_PREFERENCE/)
 await review({op:'enable',revision:resumed.revision,policy},other)
 const idle = await reviewed(v=>v.phase.waiting==='no_new_human_messages',other)
 Assert.deepEqual(idle.pending,resumed.pending)
 Assert.equal(idle.requests,resumed.requests)
 Assert.equal(idle.cursor,resumed.cursor)
 Assert.deepEqual(await review({op:'read'}),interrupted)
 console.log('PASS independent private windows '+provider+': overlap, restart, stale revision, correction and idle replay')
 await reviewFixture(id,'alarm');Assert.equal((await reviewFixture(id,'requests')).length,6)
 await review({op:'enable',revision:interrupted.revision,policy},id,'fixture-owner',409)
 await review({op:'retry',revision:interrupted.revision,acknowledge:'wrong',policy},id,'fixture-owner',409)
 const secondPage=await review({op:'export',after:page.through,gates:policy.page_gates})
 const preference=secondPage.entries.find((e:any)=>e.content.request==='second')
 const alternative={...proposal.input,seq:preference.seq,entry:preference.entry,excerpt:'second private preference',
   document:'Include a detailed evidence appendix.',correction:{...correction,conflict:'The newer request calls for more detail.'}}
 await reviewFixture(id,'script',{steps:[noSignal[0],{name:'memory_read',input:{space,id:target.id}},{...proposal,input:alternative},{name:'org_review_finish',input:{result:'proposals'}},null]})
 await review({op:'retry',revision:interrupted.revision,acknowledge:working.phase.attempt,policy})
 const retried=await reviewed(v=>v.phase.status==='scheduled'&&v.cursor>page.through)
 Assert.equal(retried.pending.length,2);Assert.equal(retried.requests,11)
 const combine = (revision:number,sources=[other],status=200) => review({op:'consolidate',revision,sources},id,'fixture-owner',status)
 await combine(retried.revision,[other,other],409)
 await combine(retried.revision,[id],409)
 const denied=await combine(retried.revision)
 Assert.equal(denied.group.last.status,'incomplete')
 Assert.equal(denied.comparison,undefined)
 const linked=await review({op:'link',revision:idle.revision,coordinator:id},other)
 const joined=await combine(denied.revision)
 Assert.equal(joined.group.last.status,'compared')
 Assert.equal(joined.group.last.conflicts,1)
 Assert.equal(joined.comparison.groups.length,1)
 const group=joined.comparison.groups[0]
 Assert.deepEqual(group.current,shared)
 Assert.equal(group.competing,true)
 Assert.equal(group.stale,false)
 Assert.deepEqual(group.candidates.map((p:any)=>p.session).sort(),[id,other].sort())
 Assert.match(JSON.stringify(group),/PRIVATE_WINDOW_CORRECTION/)
 Assert.doesNotMatch(JSON.stringify(group),/PEER_REVIEW_PRIVATE|PRIVATE_WINDOW_ORIGINAL/)
 Assert.doesNotMatch(JSON.stringify(await review({op:'read'})),/PRIVATE_WINDOW_/)
 Assert.equal(joined.cursor,retried.cursor)
 Assert.equal((await review({op:'read'},other)).cursor,idle.cursor)
 await review({op:'approve',revision:joined.revision,id:retried.pending[1].id},id,'fixture-owner',409)
 await review({op:'enable',revision:joined.revision,policy:{...policy,timeout_ms:2000}})
 const automatic=await reviewed(v=>v.phase.status==='scheduled'&&v.group?.last?.at_ms>joined.group.last.at_ms)
 Assert.equal(automatic.group.last.conflicts,1)
 Assert.equal(automatic.requests,11)
 await reviewFixture(other,'hold')
 const lost = combine(automatic.revision).then(()=>false,()=>true)
 const inFlight = await reviewed(v=>v.phase.status==='comparing')
 await combine(inFlight.revision,[other],409)
 await running.stop()
 Assert.equal(await lost,true)
 running=await launch()
 const blocked=await reviewed(v=>v.phase.status==='incomplete')
 Assert.equal(blocked.phase.attempt,inFlight.phase.attempt)
 Assert.equal(blocked.cursor,retried.cursor)
 Assert.equal(blocked.requests,11)
 await combine(blocked.revision,[other],409)
 await review({op:'retry',revision:blocked.revision,acknowledge:blocked.phase.attempt,policy})
 const recovered=await reviewed(v=>v.phase.status==='scheduled'&&v.group?.last?.status==='compared')
 Assert.equal(recovered.group.last.conflicts,1)
 Assert.equal(recovered.requests,11)
 const selection={...copy,target:{id:target.id,revision:3},document:'Use a short summary and link the evidence appendix.',summary:'Reviewed appendix'}
 const edit=await review({op:'edit',revision:recovered.revision,id:retried.pending[1].id,copy:selection})
 const saved=await review({op:'approve',revision:edit.revision,id:retried.pending[1].id})
 Assert.equal(saved.pending[1].publication.status,'saved')
 const visible=await review({op:'inspect',audience:'organization',id:target.id},peer,'fixture-engineer')
 Assert.equal(visible.revision,4)
 Assert.equal(visible.state.note.document,selection.document)
 Assert.doesNotMatch(JSON.stringify(visible),/PRIVATE_|second private preference/)
 Assert.equal((await review({op:'search',audience:'organization',query:selection.summary,after:null},peer,'fixture-engineer')).entries[0].revision,4)
 const stale=await combine(saved.revision)
 Assert.equal(stale.comparison.groups[0].stale,true)
 Assert.equal(stale.comparison.groups[0].candidates.length,1)
 Assert.equal((await review({op:'read'},other)).revision,linked.revision)
 await reviewFixture(other,'pause-confirm')
 const gap=await combine(stale.revision)
 const unlinked=await review({op:'read'},other)
 Assert.equal(unlinked.group,null)
 Assert.equal(unlinked.phase.status,'paused')
 Assert.equal(gap.group.last.status,'incomplete')
 Assert.equal(gap.group.last.unavailable,other)
 Assert.equal(gap.comparison,undefined)
 Assert.equal(gap.cursor,retried.cursor)
 await review({op:'pause',revision:gap.revision})
 console.log('PASS joint review '+provider+': opt-in, competing corrections, automatic refresh, SIGKILL, exclusive ownership, explicit approval, stale peer and pause')

 await fixture(id,'script',{steps:[null]});await api(send('third','Never dispatch past the approved budget','second'));await until(v=>v.conversation.turns.at(-1)?.state.status==='completed')
 const budget=await review({op:'read'});await reviewFixture(id,'script',{steps:noSignal})
 await review({op:'enable',revision:budget.revision,policy:{...policy,requests:12}})
 const exhausted=await reviewed(v=>v.phase.status==='incomplete')
 Assert.equal(exhausted.requests,12);Assert.equal(exhausted.cursor,retried.cursor)
 await reviewFixture(id,'alarm');Assert.equal((await reviewFixture(id,'requests')).length,12)
 {
 const left='01a29970-b4fd-7569-bbcb-214eb1e7e571', right='01a29970-b4fd-7569-bbcb-214eb1e7e572'
 const teach = async (session:string, request:string, text:string) => {
   await admin({op:'register',scope:owner,binding:binding(session)})
   await fixture(session,'setup',{binding:binding(session),provider})
   await fixture(session,'script',{steps:[null]})
   await api(send(request,text),session)
   await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',session)
   await reviewFixture(session,'script',{steps:noSignal})
   await review({op:'enable',revision:0,policy},session)
   const done=await reviewed(v=>v.phase.status==='scheduled' && v.cursor>0,session)
   Assert.deepEqual(done.pending,[])
   return done
 }
 const a=await teach(left,'report-april','No, for monthly summaries use settled totals rather than pending entries.')
 const b=await teach(right,'report-may','Please correct these figures. Monthly reports must always use finalized transactions only.')
 const discover=(revision:number)=>review({op:'consolidate',revision,sources:[right],patterns:true},left)
 const summaryOnly=await review({op:'link',revision:b.revision,coordinator:left},right)
 const unavailable=await discover(a.revision)
 Assert.equal(unavailable.group.last.status,'incomplete')
 const enabled=await review({op:'link',revision:summaryOnly.revision,coordinator:left,patterns:true},right)
 const pattern={decision:'suggest',title:'Monthly reports',rule:'Report final totals only.',why:'Pending entries can change.',application:'Check settlement before including a transaction.',uncertainty:'Two reports',evidence:[
   {source:0,request:'report-april',excerpt:'settled totals'},{source:1,request:'report-may',excerpt:'finalized transactions'}]}
 await reviewFixture(left,'script',{steps:[null],answer:JSON.stringify(pattern)})
 const proposed=await discover(unavailable.revision)
 Assert.equal(proposed.group.last.status,'compared',JSON.stringify(proposed))
 Assert.equal(proposed.pending.length,1)
 Assert.equal(proposed.pending[0].draft.excerpt,'settled totals')
 Assert.equal(proposed.requests,a.requests+1)
 const again=await discover(proposed.revision)
 Assert.equal(again.requests,proposed.requests)
 Assert.equal(again.pending.length,1)
 const proposalId2=again.pending[0].id
 const editedPattern=await review({op:'edit',id:proposalId2,revision:again.revision,copy:{audience:'personal',kind:'feedback',target:null,title:pattern.title,document:pattern.rule,summary:pattern.rule,evidence:'two independent repairs',uncertainty:'reviewed'}},left)
 await review({op:'link',revision:enabled.revision,coordinator:null},right)
 await review({op:'approve',id:proposalId2,revision:editedPattern.revision},left,'fixture-owner',409)
 Assert.equal((await review({op:'read'},left)).pending[0].publication.status,'editing')
 await review({op:'pause',revision:editedPattern.revision},left)
 const alternate='01a29970-b4fd-7569-bbcb-214eb1e7e573'
 const recheck=await teach(alternate,'report-april','Correction: count settled totals only.')
 const unlinked=await review({op:'read'},right)
 const relink=await review({op:'link',revision:unlinked.revision,coordinator:alternate,patterns:true},right)
 await reviewFixture(alternate,'script',{steps:[null],answer:JSON.stringify(pattern)})
 const confirmed=await review({op:'consolidate',revision:recheck.revision,sources:[right],patterns:true},alternate)
 Assert.equal(confirmed.last_pattern,'suggested')
 const chosen=confirmed.pending[0].id
 await review({op:'approve',id:chosen,revision:confirmed.revision},alternate,'fixture-owner',409)
 const accepted=await review({op:'edit',id:chosen,revision:confirmed.revision,copy:{audience:'personal',kind:'feedback',target:null,title:pattern.title,document:pattern.rule,summary:pattern.rule,evidence:'independent corrections reviewed',uncertainty:'monthly reports'}},alternate)
 const published=await review({op:'approve',id:chosen,revision:accepted.revision},alternate)
 Assert.equal(published.pending[0].publication.status,'saved')
 const guidance=await review({op:'search',audience:'personal',query:'Monthly reports',after:null},alternate)
 Assert.ok(guidance.entries.some((row:any)=>row.title===pattern.title))
 const stale='01a29970-b4fd-7569-bbcb-214eb1e7e574'
 const origin=await teach(stale,'report-april','No, use settled totals only.')
 await review({op:'link',revision:relink.revision,coordinator:stale,patterns:true},right)
 const staleRun=(revision:number,sources:string[])=>review({op:'consolidate',revision,sources,patterns:true},stale)
 await reviewFixture(stale,'script',{steps:[null],answer:JSON.stringify(pattern)})
 const beforeSwitch=await staleRun(origin.revision,[right])
 const old=beforeSwitch.pending[0].id
 const oldCopy=await review({op:'edit',revision:beforeSwitch.revision,id:old,copy:{audience:'personal',kind:'feedback',target:null,title:'Test',summary:'Test',document:'Test',evidence:'Old group',uncertainty:'unconfirmed'}},stale)
 const switched=await staleRun(oldCopy.revision,[alternate])
 await review({op:'approve',id:old,revision:switched.revision},stale,'fixture-owner',409)
 const restored=await staleRun(switched.revision,[right])
 await review({op:'approve',id:old,revision:restored.revision},stale,'fixture-owner',409)
 const dismissed=await review({op:'dismiss',id:old,revision:restored.revision},stale)
 await reviewFixture(stale,'script',{steps:[null],answer:JSON.stringify({...pattern,evidence:[pattern.evidence[0],{source:1,request:'report-may',excerpt:'never in the source'}]})})
 const forged=await staleRun(dismissed.revision,[right])
 Assert.equal(forged.group.last.status,'incomplete')
 Assert.deepEqual(forged.pending,[])
 const silent=await staleRun(forged.revision,[right])
 Assert.equal(silent.requests,forged.requests)
 await review({op:'pause',revision:silent.revision},stale)
 console.log('PASS automatic pattern review '+provider+': zero individual proposals, independent evidence, opt-in, deduplication and withdrawn consent')
 }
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
 const decision={skipped:'PRIVATE_SKIP: unclear scope',question:'Which group does this apply to?'}
 await reviewFixture(timed,'script',{steps:[noSignal[0],{name:'org_review_finish',input:{result:'no_durable_signal',...decision}},null]})
 await review({op:'retry',revision:cancelled.revision,acknowledge:cancelled.phase.attempt,policy},timed)
 const skipped=await reviewed(v=>v.phase.status==='scheduled'&&v.cursor>0,timed)
 Assert.deepEqual(skipped.pending,[])
 Assert.deepEqual(skipped.last_review,decision)
 Assert.equal((await review({op:'read'},peer,'fixture-engineer')).last_review,null)
 const adjacent='01a29970-b4fd-7569-bbcb-214eb1e7e5be'
 await admin({op:'register',scope:owner,binding:binding(adjacent)})
 await fixture(adjacent,'setup',{binding:binding(adjacent),provider})
 const cuts:number[]=[0]
 let prior:string|null=null
 for(const request of ['EARLIER','SUBJECT','CHANGE','QUALIFIER','LATER']){
   await fixture(adjacent,'script',{steps:[null]})
   await api(send(request,'PRIVATE_NEAR_'+request,prior),adjacent)
   await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',adjacent)
   cuts.push((await review({op:'export',after:0,gates:policy.page_gates},adjacent)).through)
   prior=request
 }
 await reviewFixture(adjacent,'script',{steps:noSignal})
 await review({op:'enable',revision:0,policy:{...policy,page_gates:cuts[2]}},adjacent)
 const baseline=await reviewed(v=>v.cursor===cuts[2],adjacent)
 const count=(await reviewFixture(adjacent,'requests')).length
 await reviewFixture(adjacent,'script',{steps:[noSignal[0],{name:'org_review_source',input:{adjacent:'before'}},{name:'org_review_source',input:{adjacent:'after'}},noSignal[2],null]})
 await review({op:'enable',revision:baseline.revision,policy:{...policy,page_gates:cuts[3]!-cuts[2]!,adjacent_gates:policy.page_gates}},adjacent)
 const middle=await reviewed(v=>v.cursor===cuts[3],adjacent)
 Assert.deepEqual(middle.pending,[])
 const views=(await reviewFixture(adjacent,'requests')).slice(count).map((r:unknown)=>JSON.stringify(r))
 Assert.match(views[1],/PRIVATE_NEAR_CHANGE/)
 Assert.doesNotMatch(views[1],/PRIVATE_NEAR_SUBJECT|PRIVATE_NEAR_QUALIFIER/)
 Assert.match(views[2],/PRIVATE_NEAR_SUBJECT/)
 Assert.doesNotMatch(views[2],/PRIVATE_NEAR_QUALIFIER/)
 Assert.match(views[3],/PRIVATE_NEAR_QUALIFIER/)
 Assert.doesNotMatch(JSON.stringify(views),/PRIVATE_NEAR_EARLIER|PRIVATE_NEAR_LATER|PRIVATE_REVIEW_PREFERENCE|PEER_REVIEW_PRIVATE/)
 console.log('PASS opt-in adjacent private turns '+provider+': only immediate neighbors, no cursor overrun')
 {
   const automatic = '01a29970-b4fd-7569-bbcb-214eb1e7e5c0'
   await admin({op:'register',scope:owner,binding:binding(automatic)})
   await fixture(automatic,'setup',{binding:binding(automatic),provider})
   await reviewFixture(automatic,'automatic')
   let previous: string | null = null
   let saved: {id:string; revision:number; kind:string} | undefined
   const personal = {visibility:'personal',organization:'org',principal:'owner'}
   for (const [request, text] of [['new','Plan on Mondays'],['change','Plan on Tuesdays instead'],['remove','Cancel planning']] as const) {
     const state = await review({op:'read'},automatic)
     await fixture(automatic,'script',{steps:[null]})
     await api(send(request,text,previous),automatic)
     await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',automatic)
     const window = await review({op:'export',after:state.cursor,gates:policy.page_gates},automatic)
     const entry = window.entries.find((e:any)=>e.content.request===request)
     const memory = saved ? {name:'memory_read',input:{space:personal,id:saved.id}} : {name:'memory_search',input:{space:personal,query:'Weekly plan'}}
     const correction = saved ? {target:{space:personal,id:saved.id,revision:saved.revision,kind:saved.kind},conflict:text,forget:request==='remove'} : null
     const change = {name:'org_learning_propose',input:{seq:entry.seq,entry:entry.entry,excerpt:text,title:'Weekly plan',summary:text,document:text,uncertainty:'One statement',correction}}
     await reviewFixture(automatic,'script',{steps:[noSignal[0],memory,change,{name:'org_review_finish',input:{result:'proposals'}},null]})
     if (!previous) await review({op:'enable',revision:state.revision,policy:{...policy,attempts:1,requests:5,interval_ms:1500}},automatic)
     const settled = await reviewed(v=>v.cursor===window.through && !v.pending.length,automatic)
     Assert.equal(settled.attempts,state.attempts+1)
     Assert.equal(settled.requests,state.requests+5)
     const search = {op:'search',audience:'personal',query:'Weekly plan',after:null}
     const matches = await review(search,automatic)
     Assert.deepEqual((await review(search,peer,'fixture-engineer')).entries,[])
     if (request==='remove') Assert.deepEqual(matches.entries,[])
     else {
       Assert.equal(matches.entries.length,1)
       Assert.equal(matches.entries[0].summary,text)
       Assert.equal(matches.entries[0].provenance.kind,'inference')
       Assert.equal(matches.entries[0].revision,saved ? 2 : 1)
       if (saved) Assert.equal(matches.entries[0].id,saved.id)
       saved = matches.entries[0]
     }
     previous = request
   }
   console.log('PASS private scheduled memory '+provider+' saves, updates and forgets without a member decision')
 }
 {
   const source = '01a29970-b4fd-7569-bbcb-214eb1e7e5c1'
   await admin({op:'register',scope:owner,binding:binding(source)})
   await fixture(source,'setup',{binding:binding(source),provider})
   const check=(command:unknown)=>review(command,source)  
   await reviewFixture(source,'automatic')
   await reviewFixture(source,'related','01a29970-b4fd-7569-bbcb-214eb1e7e5c0')
   const space={visibility:'personal',organization:'org',principal:'owner'}
   const text='Use Thursday for launch reviews.', excerpt='Thursday for launch reviews'
   const summaries=async()=> (await check({op:'search',audience:'personal',query:'launch',after:null})).entries.map((e:any)=>({summary:e.summary,id:e.id,revision:e.revision}))
   const proposal={name:'org_learning_propose',input:{excerpt,title:'Release policy',summary:text,document:text,uncertainty:'Direct evidence'}}
   await fixture(source,'script',{steps:[proposal,null]})
   await api(send('decision',text),source)
   await until(v=>v.conversation.turns.at(-1)?.state.status==='completed',source)
   const first=await summaries()
   Assert.equal(first.length,1)
   await admin({op:'memory_correction',scope:owner,mutation:{space,id:first[0].id,expected:first[0].revision,request:'manual-forget',at_ms:Date.now(),replacement:{state:'forgotten'}}})
   const page=await check({op:'export',after:0,gates:policy.page_gates})
   const msg=page.entries.find((e:any)=>e.content.request==='decision' && e.content.role==='human')
   const update={name:'org_learning_propose',input:{...proposal.input,seq:msg.seq,entry:msg.entry,excerpt:text,summary:'Thursday launch reviews',correction:null}}
   const lookup={name:'memory_search',input:{space,query:'launch'}}
   await reviewFixture(source,'script',{steps:[noSignal[0],lookup,update,{name:'org_review_finish',input:{result:'proposals'}},null]})
   await check({op:'enable',revision:(await check({op:'read'})).revision,policy})
   const res=await reviewed(v=>v.cursor===page.through && v.pending.length===0||v.phase.status==='incomplete',source)
   Assert.equal(res.cursor,page.through)
   const calls=JSON.stringify(await reviewFixture(source,'requests'))
   Assert.match(calls,/Cancel planning/)
   Assert.doesNotMatch(calls,/PEER_REVIEW_PRIVATE|PRIVATE_REVIEW_PREFERENCE/)
   Assert.deepEqual(await summaries(),[])
   console.log('PASS private review cannot revive forgotten evidence with a longer excerpt')
 }
 const p=await review({op:'read'},peer,'fixture-engineer')
 await reviewFixture(peer,'script',{steps:noSignal,revoke:{scope:owner,revision:1,principal:'engineer'}})
 await review({op:'enable',revision:p.revision,policy},peer,'fixture-engineer')
 const settleDeadline = Date.now()+30000

 const files=await Fs.readdir(Path.join(dir,'storage'),{recursive:true})
 let checkedRevocation = false
 for (const file of files.filter(p=>p.endsWith('.sqlite'))) {
   const db = new DatabaseSync(Path.join(dir,'storage',file),{readOnly:true})
   try {
     const tables = db.prepare("SELECT name FROM sqlite_master WHERE type='table'").all() as {name:string}[]
     if (tables.some(t=>t.name==='org_cloud_host')) {
       Assert.ok(!tables.some(t=>t.name==='org_review_host'))
       for (const table of tables.filter(t=>t.name.startsWith('org_')))
         Assert.doesNotMatch(JSON.stringify(db.prepare('SELECT * FROM '+table.name).all()),/PRIVATE_WINDOW_|PRIVATE_REVIEW_PREFERENCE|PEER_REVIEW_PRIVATE|Answer style|PRIVATE_SKIP/)
     }
     if (tables.some(t=>t.name==='org_review_host')) {
       const query = db.prepare('SELECT state FROM org_review_host')
       const saved = () => JSON.parse((query.get() as {state:string}).state)
       let state = saved()
       if (state.binding.session===peer) {
         for (;;) {
           Assert.equal(state.cursor,0)
           Assert.deepEqual(state.pending,[])
           if (state.phase.status==='incomplete') break
           if (Date.now()>=settleDeadline) throw new Error('Revoked attempt failed to settle: '+state.phase.status)
           await new Promise(r=>setTimeout(r,20))
           state = saved()
         }
         checkedRevocation = true
       }
     }
   } finally { db.close() }
 }
 Assert.ok(checkedRevocation)
 await review({op:'export',after:0,gates:1000},peer,'fixture-engineer',409)
 Assert.equal((await reviewFixture(peer,'requests')).length,1)

 console.log('PASS hosted review '+provider+': real alarms, role-aware export, private proposals, duplicate/no replay, SIGKILL recovery, paid budget, revocation; '+dir)
} finally { await running.stop() }
