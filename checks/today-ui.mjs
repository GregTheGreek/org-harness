import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs'
import * as Vm from 'node:vm'
const source = Fs.readFileSync('apps/local/ui-next/delegation.js','utf8')
const context = Vm.createContext({})
const Delegation = Vm.runInContext(source+'\nDelegation',context)
const storage = () => {const data=new Map();return {getItem:k=>data.get(k)??null,setItem:(k,v)=>data.set(k,v),removeItem:k=>data.delete(k)}}
const intent={id:'stable-ui-request',role:'executive',details:{title:'Private task',rationale:'Quick chat',description:'PRIVATE_TASK_BODY'}}
const task={binding:{context:{task:intent.id}},state:{status:'running'}}
for (const loss of ['before_commit','after_commit']) {
  const disk=storage(), calls=[];let saved=false, first=true, effects=0
  const send=async op=>{calls.push(op);if(op.command.command==='read') {if(!saved)throw Error('not found');return task}
    if(loss==='before_commit'&&first){first=false;throw Error('lost before commit')}
    if(!saved){saved=true;effects++}
    if(first){first=false;throw Error('lost response')}
    return task}
  const d=new Delegation(disk,send)
  await Assert.rejects(d.submit(intent));Assert.equal(d.intent.id,intent.id)
  const reloaded=new Delegation(disk,send)
  Assert.equal(calls.length,1,'reload must not submit automatically')
  if(saved){await reloaded.reconcile();Assert.equal(calls.length,2);Assert.equal(calls[1].command.command,'read')}
  else {await Assert.rejects(reloaded.reconcile());Assert.equal(effects,0);await reloaded.retry()}
  Assert.equal(effects,1);Assert.equal(disk.getItem('today-intent'),null)
  Assert.ok(calls.every(c=>c.command.id===intent.id))
}
{
  const disk=storage();let release,calls=0
  const d=new Delegation(disk,async()=>{calls++;return new Promise(r=>release=r)})
  const pending=d.submit(intent);await Assert.rejects(d.submit({...intent,id:'duplicate'}));await d.retry();Assert.equal(calls,1)
  d.clear();release(task);await pending;Assert.equal(d.intent,null);Assert.equal(disk.getItem('today-intent'),null)
}
{
  const disk=storage();disk.setItem('today-intent','broken')
  const d=new Delegation(disk,()=>{throw Error('must not dispatch')});await Assert.rejects(d.submit(intent));Assert.ok(d.problem)
}
// Execute the real dashboard and morning scripts, including late-response fencing.
const nodes=new Map(), created=[]
class Element {
  constructor(tag='div'){this.tag=tag;this.children=[];this.listeners={};this.value='';this.open=false;this.hidden=false;this.disabled=false;this.text='';this.style={setProperty(){}};this.classes=new Set();this.classList={add:(...xs)=>xs.forEach(x=>this.classes.add(x)),remove:(...xs)=>xs.forEach(x=>this.classes.delete(x)),contains:x=>this.classes.has(x)};created.push(this)}
  set textContent(v){this.text=String(v);this.children=[]} get textContent(){return this.text+this.children.map(c=>c.textContent??c).join('')}
  append(...xs){this.children.push(...xs)} replaceChildren(...xs){this.text='';this.children=[...xs]}
  addEventListener(name,fn){this.listeners[name]=fn} setAttribute(){} insertAdjacentHTML(){} focus(){} close(){this.open=false} showModal(){this.open=true} remove(){}
  querySelector(s){if(s==='.badge'||s==='svg')return null;if(s==='form')return el('quick-form');if(s.includes('submit'))return el('submit');return null}
  querySelectorAll(){return []}
}
const el=id=>{if(!nodes.has(id))nodes.set(id,new Element());return nodes.get(id)}
const document={querySelector:s=>el(s.slice(1)),querySelectorAll:()=>[],createElement:tag=>new Element(tag),createTextNode:t=>{const n=new Element();n.textContent=t;return n},addEventListener(){},hidden:false}
const disk=storage();disk.setItem('desk-token','fixture')
const calls=[];let pendingReply=[]
const globals={document,sessionStorage:disk,location:{hash:'',pathname:'/next'},history:{replaceState(){}},URLSearchParams,Date,crypto:globalThis.crypto,setInterval(){},setTimeout(){},clearTimeout(){},console,fetch:async(_,options)=>{calls.push(JSON.parse(options.body));return new Promise(resolve=>pendingReply.push(resolve))}}
const vm=Vm.createContext(globals)
Vm.runInContext(source,vm)
Vm.runInContext(Fs.readFileSync('apps/local/ui-next/app.js','utf8'),vm)
Vm.runInContext(Fs.readFileSync('apps/local/ui-next/morning.js','utf8'),vm)
const reply=(value,status=200)=>({ok:status===200,status,json:async()=>value})
pendingReply.shift()(reply({tasks:[{binding:{context:{task:'private-task'}},details:{title:'PRIVATE_TASK',rationale:'private'},state:{status:'reviewable',summary:'PRIVATE_OUTCOME'}}]}))
pendingReply.shift()(reply({date:Vm.runInContext('localDate()',vm),revision:1,case:'goals',suggestions:[],plan:{focus:{kind:'one_thing',text:'PRIVATE_FOCUS',source:'typed'},priorities:['PRIVATE_PRIORITY']}}))
await new Promise(r=>setImmediate(r))
Assert.match(el('chats').textContent,/PRIVATE_TASK/);Assert.match(el('today-date').textContent,/PRIVATE_FOCUS/)
Vm.runInContext("openQuick(); question.value='PRIVATE_QUICK_TASK';",vm)
el('quick-form').listeners.submit({preventDefault(){}})
const submitted=calls.at(-1)
Assert.equal(submitted.command.command,'delegate')
pendingReply.shift()(reply({binding:{context:{task:submitted.command.id}},state:{status:'running'}}))
await new Promise(r=>setImmediate(r))
pendingReply.shift()(reply({tasks:[]}))
await new Promise(r=>setImmediate(r))
Assert.equal(Vm.runInContext('delegation.intent',vm),null,'response has completed before close animation')
Assert.equal(Vm.runInContext('quickClosing',vm),true)
el('quick-form').listeners.submit({preventDefault(){}})
Assert.equal(calls.filter(c=>c.command?.command==='delegate').length,1,'closing form cannot start a second task')
Vm.runInContext("mTyped='PRIVATE_DRAFT'; question.value='PRIVATE_QUESTION'; toast('PRIVATE_TOAST');",vm)
const late=Vm.runInContext('loadMorning()',vm)
const failed=Vm.runInContext("api({op:'snapshot'}).catch(()=>{})",vm)
const oldReply=pendingReply.shift();pendingReply.shift()(reply({},401));await failed
oldReply(reply({date:Vm.runInContext('localDate()',vm),plan:{focus:{kind:'one_thing',text:'PRIVATE_LATE',source:'typed'},priorities:[]}}));await late
for (const id of ['chats','today-date','three','lock','toast']) Assert.doesNotMatch(el(id).textContent,/PRIVATE_/)
Assert.equal(el('question').value,'');Assert.equal(el('ask').disabled,true);Assert.equal(el('submit').disabled,true)
Assert.equal(disk.getItem('desk-token'),null);Assert.equal(disk.getItem('today-intent'),null)
Assert.equal(Vm.runInContext('morning',vm),null);Assert.equal(Vm.runInContext('mTyped',vm),'')
Assert.equal(calls.filter(c=>c.command?.command==='delegate').length,1,'UI loading or auth loss must not delegate')
console.log('PASS Today UI: stable intent, lost-response/reload reconciliation, no automatic retry, double-submit guard, malformed recovery refusal, 401 cleanup and stale-response fencing')
