import { DatabaseSync } from 'node:sqlite'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'
import * as Path from 'node:path'
import * as Fs from 'node:fs/promises'
const root = Path.resolve('../..')
globalThis.organizationModule = await WebAssembly.compile(await Fs.readFile(Path.join(root,'target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm')))
let now = Date.parse('2026-12-01T00:00:00.001Z')
Date.now = () => now
const dir = await Fs.mkdtemp(Path.join(root, 'output/host-task-contract-'))
const out = Path.join(dir, 'worker.mjs')
const esbuild = createRequire(Path.join(root, 'apps/cloudflare/package.json'))('esbuild')
await esbuild.build({ absWorkingDir: root, stdin: {
  contents: "export { SessionObject, DirectoryObject } from './host/Worker.ts'; export * as Organization from './src/Organization.ts'; export * as Host from './host/Host.ts'",
  resolveDir: Path.join(root, 'apps/cloudflare'), loader: 'ts',
}, outfile: out, bundle: true, platform: 'node', format: 'esm', logLevel: 'silent', plugins: [{name:'host-contract-mocks',setup(build){
  build.onResolve({filter:/^cloudflare:workers$/},()=>({path:'cloudflare',namespace:'mock'}))
  build.onResolve({filter:/\/(agent|organization)\.wasm$/},()=>({path:'wasm',namespace:'mock'}))
  build.onResolve({filter:/\/src\/Chat\.ts$/},()=>({path:'chat',namespace:'mock'}))
  build.onResolve({filter:/\/Model\.ts$/},()=>({path:'model',namespace:'mock'}))
  build.onResolve({filter:/^harness:ui$/},()=>({path:'ui',namespace:'mock'}))
  build.onLoad({filter:/.*/,namespace:'mock'},args=>({contents: {
    cloudflare: 'export class DurableObject {constructor(ctx,env){this.ctx=ctx;this.env=env}} export class RpcTarget {} export class WorkerEntrypoint {}',
    wasm: 'export default globalThis.organizationModule',
    ui: 'export default {}',
    chat: 'export async function create(options){globalThis.chatCount++; return globalThis.createChat(options)}',
    model: 'export class PlanVault {}; export const routing=()=>undefined; export const configuration=(_,{provider,model})=>({provider,model,max_tokens:4096}); export const account=()=>({}); export const dispatch=()=>async(request,signal,timing,before)=>{await before();signal.throwIfAborted();globalThis.physicalCount++;return new Response(\"ok\")}',
  }[args.path], loader:'js'}))
}}]})
const {SessionObject,DirectoryObject,Organization,Host}=await import(pathToFileURL(out))
const clone = value => value === undefined ? undefined : structuredClone(value)
class Storage {
  rows=new Map(); alarm=null; db=new DatabaseSync(':memory:')
  sql={exec:(query,...params)=>{
    const stmt=this.db.prepare(query.replace(/\$([0-9]+)/g,'?$1'))
    stmt.setReturnArrays(true)
    const rows=stmt.all(...params)
    return {raw:()=>rows.values(),toArray:()=>rows}
  }}
  transactionSync(fn){
    this.db.exec('SAVEPOINT tx')
    try {const result=fn();this.db.exec('RELEASE tx');return result}
    catch(error){this.db.exec('ROLLBACK TO tx;RELEASE tx');throw error}
  }
  async get(key){return clone(this.rows.get(key))}
  async put(key,value){this.rows.set(key,clone(value))}
  async delete(key){return this.rows.delete(key)}
  async getAlarm(){return this.alarm}
  async setAlarm(value){this.alarm=value}
  async deleteAlarm(){this.alarm=null}
  async transaction(fn){return fn(this)}
  async list(options={}){return new Map([...this.rows].filter(([key])=>(!options.prefix||key.startsWith(options.prefix))&&(!options.startAfter||key>options.startAfter)).sort(([a],[b])=>a.localeCompare(b)).slice(0,options.limit??1000).map(([k,v])=>[k,clone(v)]))}
}
const run = {binding:{session:'private-session',context:{scope:{organization:'org',principal:'owner'},task:'task'}},event:{revision:1},attempt:{task:'task',session:'private-session',revision:1,state:{status:'reserved',started_at_ms:100}},request:'task-1',prompt:'Execute approved task'}
const envBase={ORGANIZATION:'org',MODEL_PROVIDER:'claude',MODEL:'model',OWNER_EMAIL:'owner@example.test',READ_ACCOUNT:'imports',CONTEXT_REVISION:'v1',OPERATING_POLICY:'Review required'}
function context(){return {storage:new Storage(),blockConcurrencyWhile(fn){return this.ready=fn()}, waitUntil(promise){promise.catch(()=>{})}}}
{
  let limits={...Host.limits}
  const OrganizationObject=Organization.create({
    module:globalThis.organizationModule, limits:()=>limits, sqlValueBytes:()=>Host.sqlValueBytes,
  })
  const org=new OrganizationObject(context(),envBase)
  const snapshot={policy:Host.teamPolicy(envBase),principal:'owner',request:{kind:'operation',operation:{op:'snapshot'}}}
  assert.equal(org.team(snapshot).ok.member.principal,'owner')
  limits={...limits,request_bytes:1}
  assert.throws(()=>org.team(snapshot),/request exceeds host policy/)
  limits=Host.limits
  assert.equal(org.team(snapshot).ok.member.principal,'owner')
  const team=operation=>org.team({...snapshot,request:{kind:'operation',operation}})
  const before=team({op:'team'}).ok
  const add={op:'team_set',revision:before.revision,principal:'peer',
    membership:{status:'active',organization_access:'read'}}
  limits={...Host.limits,result_bytes:1}
  assert.throws(()=>team(add),/response exceeds host policy/)
  limits=Host.limits
  assert.deepEqual(team({op:'team'}).ok,before)
  assert.ok('ok' in team(add))
  assert.equal(team({op:'team'}).ok.members.peer.status,'active')
  console.log('pass cached team honors changed limits and rolls back mutation when the reply exceeds policy')
}
function fixture(team=async()=>({ok:{finished:true}})){
  const ctx=context(),done=[]
  const env={...envBase,ORGANIZATIONS:{idFromName:x=>x,get:()=>({team,execute:async()=>({})})},DIRECTORY:{idFromName:x=>x,get:()=>({taskDone:async(...args)=>done.push(args)})}}
  return {ctx,env,done,session:new SessionObject(ctx,env)}
}
globalThis.chatCount=0;globalThis.physicalCount=0
globalThis.createChat=async options=>({control:async(_,command)=>{if(command.op==='read')return {conversation:{turns:[]}};if(command.op==='send'){const work=Promise.resolve().then(()=>options.finished(command.request,{status:'completed'}));options.waitUntil(work);return {}}},dispose:async()=>{}})
const setup = f=>f.session.provision({binding:run.binding,provider:'claude',model:'model'})
{
  const {ctx,env} = fixture()
  await ctx.ready
  const old = clone(run)
  old.binding.context.scope.project = 'former'
  await ctx.storage.put('hostSetup',{binding:old.binding,provider:'claude',model:'model'})
  await ctx.storage.put('taskRun',{...old,state:'sent'})
  await ctx.storage.put('taskIdentity:task-1',old)
  const session = new SessionObject(ctx,env)
  await ctx.ready
  assert.deepEqual((await setup({session})).binding,run.binding)
  assert.deepEqual(await ctx.storage.get('taskRun'),{...run,state:'sent'})
  assert.deepEqual(await ctx.storage.get('taskIdentity:task-1'),run)
}
{
  const prior = context(), current = context()
  const target = new DirectoryObject(current,envBase)
  const env = {...envBase,DIRECTORY:{idFromName:id=>id,get:id=>{
    assert.equal(id,'standing/org/owner/briefing')
    return target
  }}}
  const identity = {principal:'owner',assignment:'briefing'}
  const legacy = new DirectoryObject(prior,env)
  await prior.storage.put('standing',{...identity,project:'old'})
  await legacy.alarm()
  assert.equal(await prior.storage.get('standing'),undefined)
  assert.deepEqual(await current.storage.get('standing'),identity)
  assert.equal(current.storage.alarm,now)
  await current.storage.deleteAlarm()
  await target.adoptStandingAlarm(identity)
  assert.equal(current.storage.alarm,null)
}
let calls=0
const denied=fixture(async()=>++calls===1?{error:'temporarily denied',denied:true}:{ok:{finished:true}})
await setup(denied);await denied.session.startTask(run);assert.equal(denied.ctx.storage.alarm,now);await denied.session.alarm()
assert.equal((await denied.ctx.storage.get('taskRun')).state,'settling');assert.equal(denied.done.length,0)
const before=globalThis.chatCount;await denied.session.alarm();assert.equal(calls,1)
now=denied.ctx.storage.alarm;await denied.session.alarm();assert.equal(globalThis.chatCount,before);assert.equal(await denied.ctx.storage.get('taskRun'),undefined);assert.deepEqual(denied.done,[[run.binding.session,run.request]])
await denied.session.startTask(run);await denied.session.alarm();assert.equal(globalThis.chatCount,before)
await assert.rejects(denied.session.startTask({...run,prompt:'changed'}),/identity is immutable/)
console.log('pass denied settlement retries only finalization; exact handoff cannot replay')
const restarted=fixture();await setup(restarted);await restarted.session.startTask(run);await restarted.ctx.storage.put('taskRun',{...run,state:'sent'})
const count=globalThis.chatCount;await restarted.session.alarm();assert.equal(globalThis.chatCount,count);assert.equal(await restarted.ctx.storage.get('taskRun'),undefined)
console.log('pass sent restart records uncertainty without native/model replay')
const preempted=fixture();await preempted.session.settleTask(run,'Uncertain handoff');await setup(preempted);await preempted.session.startTask(run);await preempted.session.alarm();assert.equal(globalThis.chatCount,count)
console.log('pass settlement before delayed start permanently prevents that execution')
const occupied=fixture();await setup(occupied);await occupied.session.startTask(run);await occupied.session.startTask({...run,request:'task-2'});await assert.rejects(occupied.session.startTask({...run,request:'task-3'}),/still pending/)
assert.equal((await occupied.ctx.storage.get('taskRun')).request,run.request);assert.equal((await occupied.ctx.storage.get('taskNext')).request,'task-2')
console.log('pass a pending turn is never overwritten: one follow-up turn waits behind it and a third is refused')
const lostAck=fixture();let acknowledgments=0;lostAck.env.DIRECTORY.get=()=>({taskDone:async()=>{if(++acknowledgments===1)throw new Error('lost ack response')}})
await setup(lostAck);await lostAck.session.startTask(run);await lostAck.session.alarm();assert.equal(await lostAck.ctx.storage.get('taskRun'),undefined);assert.equal((await lostAck.ctx.storage.list({prefix:'taskAck:'})).size,1)
const afterExecution=globalThis.chatCount;now=lostAck.ctx.storage.alarm;await new SessionObject(lostAck.ctx,lostAck.env).alarm();assert.equal(globalThis.chatCount,afterExecution);assert.equal((await lostAck.ctx.storage.list({prefix:'taskAck:'})).size,0)
console.log('pass lost directory acknowledgment survives restart without executing again')
const overlap=fixture()
overlap.env.ORGANIZATIONS.get=()=>({execute:async()=>({authorized:true})})
let deliveries=0
overlap.env.DIRECTORY.get=()=>({taskDone:async()=>{if(++deliveries===1)throw new Error('retry acknowledgment')}})
const binding={session:'review-session',context:{scope:run.binding.context.scope,task:'review-session',read_account:'business',revision:'fixture-v1',preferences:[],operating_policy:'Review required'}}
await overlap.session.provision({binding,provider:'claude',model:'model'})
await overlap.ctx.storage.put('taskAck:prior',{binding,request:'prior'})
await overlap.ctx.storage.setAlarm(now)
const review=command=>overlap.session.review({scope:binding.context.scope,session:binding.session},command)
const paused=await review({op:'read'})
assert.equal(overlap.ctx.storage.alarm,now)
await overlap.session.alarm()
const retry=overlap.ctx.storage.alarm
assert.ok(retry>now)
const enabled=await review({op:'enable',revision:paused.revision,policy:{interval_ms:60000,timeout_ms:10000,attempts:2,requests:8,requests_per_attempt:8,request_bytes:500000,page_gates:1000,page_bytes:1000000,proposals:2}})
assert.equal(overlap.ctx.storage.alarm,now)
await review({op:'pause',revision:enabled.revision})
assert.equal(overlap.ctx.storage.alarm,retry)
now=retry
await new SessionObject(overlap.ctx,overlap.env).alarm()
assert.equal(overlap.ctx.storage.alarm,null)
assert.equal(deliveries,2)
assert.equal(globalThis.chatCount,afterExecution)
console.log('pass review controls recover an unindexed acknowledgment and preserve its exact retry across pause and restart')
const dirCtx=context();const directory=new DirectoryObject(dirCtx,envBase);await dirCtx.storage.put('taskRun',{session:run.binding.session,task:{...run,request:'new-task'},state:'waiting',started_ms:Date.now()});await directory.taskDone(run.binding.session,run.request);assert.equal((await dirCtx.storage.get('taskRun')).task.request,'new-task')
console.log('pass stale same-session acknowledgment cannot release a different request')
const ambiguousCtx=context(),ambiguousSessionCtx=context();let firstAdmission=true;let settlementAttempts=0
const ambiguousEnv={...envBase,ORGANIZATIONS:{idFromName:x=>x,get:()=>({execute:async()=>({}),team:async command=>command.request.kind==='task_pass'?{ok:{state:firstAdmission?'start':'idle',task:firstAdmission?(firstAdmission=false,run):null,next_due_ms:Date.now()+2000}}:(++settlementAttempts,{ok:{finished:true}})})},SESSIONS:{idFromName:x=>x,get:()=>({provision:(...args)=>ambiguousSession.provision(...args),startTask:async(...args)=>{await ambiguousSession.startTask(...args);throw new Error('response lost after accepted handoff')},settleTask:(...args)=>ambiguousSession.settleTask(...args)})},DIRECTORY:{idFromName:x=>x,get:()=>ambiguousDirectory}}
const ambiguousDirectory=new DirectoryObject(ambiguousCtx,ambiguousEnv),ambiguousSession=new SessionObject(ambiguousSessionCtx,ambiguousEnv)
const beforeAmbiguous=globalThis.chatCount;await ambiguousDirectory.alarm();assert.equal(await ambiguousCtx.storage.get('taskRun'),undefined);assert.equal((await ambiguousSessionCtx.storage.get('taskRun')).state,'settling');await ambiguousSession.alarm();assert.equal(globalThis.chatCount,beforeAmbiguous);assert.equal(settlementAttempts,1);assert.equal(await ambiguousCtx.storage.get('taskRun'),undefined)
console.log('pass ambiguous startup settles through Session only and never resubmits')
const lost=context(), recovered=[]
let passes=0
const expiry=Date.now()+600000
const recoveryEnv={...envBase,
  ORGANIZATIONS:{idFromName:x=>x,get:()=>({team:async({request})=>{
    assert.equal(request.kind,'task_pass')
    if (++passes===1) throw new Error('lost admission response')
    if (passes===2) return {ok:{state:'waiting',next_due_ms:expiry}}
    if (passes===3) return {ok:{state:'settle',task:run}}
    if (passes===4) await recovery.wake()
    return {ok:{state:'idle',next_due_ms:null}}
  }})},
  SESSIONS:{idFromName:x=>x,get:()=>({settleTask:async task=>recovered.push(task),startTask:async()=>assert.fail('reservation replayed')})}}
const recovery=new DirectoryObject(lost,recoveryEnv)
await assert.rejects(recovery.alarm(),/lost admission/)
assert.ok(lost.storage.alarm>0 && lost.storage.alarm<expiry)
await new DirectoryObject(lost,recoveryEnv).alarm()
assert.equal(lost.storage.alarm,expiry)
await recovery.alarm()
assert.deepEqual(recovered,[run])
await recovery.alarm()
assert.ok(lost.storage.alarm>0 && lost.storage.alarm<expiry)
await recovery.alarm()
assert.equal(lost.storage.alarm,null)
assert.equal(lost.storage.rows.size,0)
console.log('pass lost admission preserves retry alarm, settles only, keeps racing wake, and stores no task copy')
let entered,release;const started=new Promise(resolve=>entered=resolve),blocked=new Promise(resolve=>release=resolve)
globalThis.createChat=async options=>({control:async(_,command)=>{if(command.op==='read')return{conversation:{turns:[]}};entered();await blocked;await options.dispatch({},new AbortController().signal,undefined,async()=>{});return{}},dispose:async()=>{}})
const race=fixture();await setup(race);await race.session.startTask(run);const running=race.session.alarm();await started;await race.session.settleTask(run,'Startup response uncertain');release();await running;assert.equal(globalThis.physicalCount,0)
console.log('pass withdrawal while send awaits cannot dispatch a physical request')

for (const phase of ['denied', 'during-charge', 'during-check', 'admitted']) {
  let charges = 0, settled = false
  const sample = fixture(async ({request}) => {
    if (request.kind === 'task_finish') {
      settled = true
      assert.equal(request.error === null, phase === 'admitted')
      return {ok:{finished:true}}
    }
    assert.equal(request.kind, 'task_dispatch')
    assert.deepEqual(request.attempt, run.attempt)
    assert.equal(request.request, run.request)
    charges++
    if (phase === 'during-charge') await sample.session.settleTask(run, 'Withdrawn during admission')
    return phase === 'denied' ? {denied:true} : {ok:{charged:true}}
  })
  globalThis.createChat = async options => ({
    control: async (_, command) => {
      if (command.op === 'read') return {conversation:{turns:[]}}
      await options.dispatch({}, new AbortController().signal, undefined, async () => {
        if (phase === 'during-check') await sample.session.settleTask(run, 'Withdrawn before dispatch')
      })
      options.finished(command.request, {status:'completed'})
      return {}
    },
    dispose: async () => {},
  })
  await setup(sample)
  await sample.session.startTask(run)
  const sent = globalThis.physicalCount
  await sample.session.alarm()
  assert.equal(charges, 1)
  assert.ok(settled)
  assert.equal(globalThis.physicalCount - sent, Number(phase === 'admitted'))
  await new SessionObject(sample.ctx, sample.env).alarm()
  assert.equal(charges, 1)
}
console.log('pass denied charge and withdrawal at both dispatch awaits prevent egress and restart replay')

{
  // Default chat review: armed at a private chat's first message with Host.reviewPolicy; an explicit pause sticks.
  const pending=[], ctx={storage:new Storage(),blockConcurrencyWhile(fn){return this.ready=fn()}, waitUntil(promise){pending.push(promise)}}
  const env={...envBase,ORGANIZATIONS:{idFromName:x=>x,get:()=>({execute:async()=>({authorized:true})})}}
  globalThis.createChat=()=>({control:async()=>({}),dispose:async()=>{}})
  const session=new SessionObject(ctx,env)
  const binding={session:'chat-session',context:{scope:run.binding.context.scope,task:'chat-session',read_account:'business',revision:'fixture-v1',preferences:[],operating_policy:'Review required'}}
  await session.provision({binding,provider:'claude',model:'model'})
  const identity={scope:binding.context.scope,session:binding.session}
  const send=async request=>{await session.converse(identity,{op:'send',request,prompt:'hi',after:null,acknowledge:null});await Promise.all(pending.splice(0))}
  assert.equal((await session.review(identity,{op:'read'})).phase.status,'paused')
  await send('first')
  const armed=await session.review(identity,{op:'read'})
  assert.equal(armed.phase.status,'scheduled')
  assert.deepEqual(armed.phase.policy,Host.reviewPolicy)
  await send('second')
  assert.equal((await session.review(identity,{op:'read'})).revision,armed.revision)
  await session.review(identity,{op:'pause',revision:armed.revision})
  await send('third')
  assert.equal((await session.review(identity,{op:'read'})).phase.status,'paused')
  const space=new SessionObject({storage:new Storage(),blockConcurrencyWhile(fn){return this.ready=fn()},waitUntil(promise){pending.push(promise)}},env)
  const room={...binding,session:'space-session',context:{...binding.context,task:'space-session',scope:{...binding.context.scope,principal:'space:'}}}
  await assert.rejects(space.provision({binding:room,provider:'claude',model:'model'}),/Invalid Space scope/)
  room.context.scope.principal='space:room'
  await space.provision({binding:room,provider:'claude',model:'model'})
  await space.converse({scope:room.context.scope,session:room.session},{op:'send',request:'s',prompt:'hi',after:null,acknowledge:null});await Promise.all(pending.splice(0))
  assert.equal((await space.review({scope:room.context.scope,session:room.session},{op:'read'})).phase.status,'paused')
}
console.log('pass every private chat is reviewed by default with the host policy; an explicit pause sticks and spaces are skipped')
{
  // Default attention and connection sample once a source is configured.
  const catalog={status:'recorded',pin:{revision:1,digest:'d'},accounts:[{id:'release',configuration:'v1',status:'available'}]}
  const sampled=[]
  let installed=null, attention={status:'paused',revision:3}, enabled=null, learning={status:'idle',revision:0}, started=null
  const calls=[]
  const env={...envBase,GITHUB_ISSUES:JSON.stringify({account:'release'}),GITHUB_ISSUES_TOKEN:'token',ORGANIZATIONS:{idFromName:x=>x,get:()=>({
    execute:async command=>{calls.push(command.op);return command.op==='github_catalog'?{accounts:[{id:'release'}]}:{}},
    team:async({principal,request})=>{
      if(request.kind==='operation'){
        const op=request.operation;calls.push(op.op)
        if(op.op==='host_health')return{ok:{catalog:installed?catalog:{status:'unconfigured'},hand:{status:'unsupported'}}}
        if(op.op==='catalog_replace'){assert.equal(op.expected,null);installed=op.catalog;return{ok:{}}}
      }
      const control=(request.command.command ?? request.command).control
      if(request.kind==='attention'){
        calls.push('attention:'+control.op)
        if(control.op==='enable'){enabled=control;attention={status:'scheduled',revision:control.revision+1}}
        if(control.op==='pause')attention={status:'paused',revision:control.revision+1}
        return{ok:{...attention,alarm_ms:null}}
      }
      if(request.kind==='connection_learning'){
        if(control.op==='start'){
          sampled.push(control.account)
          if(control.account==='denied')return{error:'account unavailable',denied:true}
          started={principal,...control};learning={status:'quiet',revision:1}
        }
        return{ok:learning}
      }
      return{error:'unexpected',denied:false}
    }})}}
  const directory=new DirectoryObject(context(),env)
  await directory.attentionByDefault()
  assert.deepEqual(installed,{accounts:[{id:'release'}]})
  assert.deepEqual(enabled,{op:'enable',revision:3,pin:catalog.pin,policy:Host.attentionPolicy})
  const options=async settings=>(await new DirectoryObject(context(),{...env,...settings}).attention({op:'read'})).setup
  assert.deepEqual((await options({GITHUB_ISSUES:JSON.stringify({account:'release',repository:'example/product',viewer_id:'private'})})).source,{kind:'github',account:'release',repository:'example/product'})
  assert.equal((await options({ATTENTION_READER:'https://unavailable.invalid',ATTENTION_READER_TOKEN:undefined})).source.kind,'invalid')
  calls.length=0;attention={status:'exhausted',revision:9}
  await directory.attentionByDefault()
  assert.deepEqual(calls,[],'checked again within the hour')
  now+=Host.attentionRecheckMs
  await directory.attentionByDefault()
  assert.equal(enabled.revision,9,'a used-up series gets a fresh grant')
  assert.ok(!calls.includes('catalog_replace'),'a recorded catalog is never replaced')
  await directory.attention({op:'pause',revision:10})
  now+=Host.attentionRecheckMs;enabled=null
  await directory.attentionByDefault()
  assert.equal(enabled,null,'an explicit pause sticks')
  const learner=new DirectoryObject(context(),env)
  catalog.accounts.unshift({id:'denied',configuration:'v1',status:'available'})
  await learner.learnConnected('owner')
  assert.deepEqual(sampled,['denied','release'])
  assert.deepEqual(started,{principal:'owner',op:'start',revision:0,pin:catalog.pin,account:'release',configuration:'v1',policy:Host.learningPolicy})
  learning={status:'idle',revision:0};started=null
  catalog.accounts.shift()
  await learner.learnConnected('owner',true)
  assert.equal(started,null)
  catalog.accounts.push({id:'planning',configuration:'v2',status:'available'})
  await learner.learnConnected('owner',true)
  assert.deepEqual(sampled,['denied','release','planning'])
  assert.equal(started.configuration,'v2')
  await learner.learn('owner',{op:'read'})
  assert.equal(sampled.length,3)
  started=null
  const unconfigured=new DirectoryObject(context(),{...env,GITHUB_ISSUES:undefined})
  calls.length=0
  await unconfigured.attentionByDefault()
  await unconfigured.learn('owner',{op:'read'})
  assert.deepEqual(calls,[],'nothing runs without a source')
}
console.log('pass attention and the connection sample start by default once a source is configured, renew within limits and respect explicit controls')

{
  // The organization queued the continuation, but the session lost its reply before waking the directory.
  const queued = []
  const pending = fixture(async ({request}) => {
    if (request.kind === 'task_finish') return {ok:{finished:true}}
    queued.push(request)
    if (queued.length === 1) throw new Error('lost continuation response')
    return {ok:{continued:false}}
  })
  let wakes = 0
  pending.env.DIRECTORY.get = () => ({taskDone:async()=>{}, wake:async()=>{wakes++}})
  globalThis.createChat = async options => ({
    control:async (_, command) => options.finished(command.request, null, 'deadline'), dispose:async()=>{},
  })
  await setup(pending)
  await pending.session.startTask(run)
  await pending.session.alarm()
  const executions = globalThis.chatCount
  assert.equal(wakes, 0)
  assert.ok(pending.ctx.storage.alarm > now)
  now = pending.ctx.storage.alarm
  await new SessionObject(pending.ctx, pending.env).alarm()
  const retry = {kind:'task_continue', binding:run.binding, revision:run.event.revision, limit:'deadline'}
  assert.deepEqual(queued, [retry, retry])
  assert.equal(wakes, 1)
  assert.equal(globalThis.chatCount, executions)
  assert.equal(pending.ctx.storage.alarm, null)
}

console.log('PASS host task transport with mocked native adapter: settlement-only retry, exact handoff, sent restart, lost acknowledgment and withdrawn egress; not actual native task inference')
