import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs/promises'
import * as Vm from 'node:vm'

const html = await Fs.readFile('ui/review/index.html','utf8')
const script = await Fs.readFile('ui/review/review.js','utf8')
const elements = new Map<string, Element>()
const created: Element[] = []
class Element {
  tag: string
  key = ''
  value = ''
  hidden = false
  checked = false
  disabled = false
  text = ''
  children: Element[] = []
  parentElement = { hidden: false }
  onclick: (() => Promise<void> | void) | undefined
  onchange: (() => void) | undefined
  oninput: (() => void) | undefined
  constructor(tag: string) { this.tag = tag; created.push(this) }
  set id(id: string) { Assert.ok(!elements.has(id), 'Duplicate DOM ID: '+id); this.key = id; elements.set(id,this) }
  get id() { return this.key }
  set textContent(value: string) { this.text=value; this.children=[] }
  get textContent():string { return this.text+this.children.map(c=>c.textContent).join('') }
  append(...nodes: Element[]) { Assert.notEqual(this.tag,'input','Input elements cannot contain rendered controls'); this.children.push(...nodes) }
  replaceChildren() { this.text=''; this.children=[] }
  setAttribute() {}
}
for (const match of html.matchAll(/<([a-z][a-z0-9]*)\b[^>]*\bid="([^"]+)"[^>]*>/g)) {
  const element = new Element(match[1]!); element.id=match[2]!; element.hidden=match[0].includes(' hidden');
}
const el=(id:string)=> { const value=elements.get(id); Assert.ok(value,'Missing DOM ID: '+id); return value }
const policy={interval_ms:60000,timeout_ms:60000,attempts:2,requests:8,requests_per_attempt:4,request_bytes:4096,page_gates:100,page_bytes:65536,proposals:5}
const state:any={scope:{organization:'fixture',principal:'owner',project:'project'},revision:1,cursor:1,attempts:1,requests:4,phase:{status:'scheduled',policy},pending:[{id:'proposal',source_session:'source',request:'human',at_ms:null,draft:{title:'<img src=x onerror=alert(1)>',excerpt:'PRIVATE_EXCERPT',summary:'A proposal',document:'Proposed text',uncertainty:'Private uncertainty'},publication:{status:'editing',copy:null,conflict:false}}]}
const calls:any[]=[]
let defer: (() => void) | undefined
const document={getElementById:el,createElement:(tag:string)=>new Element(tag),querySelectorAll:(selector:string)=>{Assert.equal(selector,'button');return created.filter(e=>e.tag==='button')}}
const context=Vm.createContext({document,console,confirm:()=>true,fetch:async (_url:string,options:any)=>{
  Assert.equal(options.credentials,'omit');Assert.equal(options.redirect,'error');Assert.equal(options.cache,'no-store');Assert.equal(options.headers.authorization,'Bearer fixture-owner')
  const command=JSON.parse(options.body);calls.push(command)
  if(defer) await new Promise<void>(resolve=>{defer=resolve})
  if(command.op==='edit') {state.revision++;state.pending[0].publication={status:'editing',copy:command.copy,conflict:false}}
  if(command.op==='approve') {state.revision++;state.pending[0].publication={status:'writing',mutation:{request:'stable-request',replacement:{state:'active',note:state.pending[0].publication.copy}}}}
  return {ok:true,status:200,json:async()=>structuredClone(state)}
}})
Vm.runInContext(script,context)
Assert.equal(el('proposals').tag,'div');Assert.equal(el('policy-proposals').tag,'input')
el('credential').value='fixture-owner';await el('connect').onclick!()
Assert.equal(el('credential').value,'');Assert.equal(el('desk').hidden,false,el('error').textContent)
Assert.equal(el('proposals').children.length,1);Assert.match(el('proposals').textContent,/<img/)
Assert.match(el('evidence').textContent,/PRIVATE_EXCERPT/);Assert.equal(el('policy-proposals').value,5)
el('audience').value='personal';el('audience').onchange!();el('document').value='PRIVATE_DRAFT';el('document').oninput!()
el('audience').value='organization';el('audience').onchange!();Assert.equal(el('document').value,'')
for (const [id,value] of Object.entries({'copy-title':'Safe title','copy-summary':'Safe summary',document:'Safe note','copy-evidence':'Safe evidence',uncertainty:'Unverified'})) {el(id).value=value;el(id).oninput!()}
await el('save').onclick!()
Assert.equal(calls.filter(c=>c.op==='approve').length,0)
Assert.doesNotMatch(JSON.stringify(calls.at(-1)),/PRIVATE_EXCERPT|PRIVATE_DRAFT/)
Assert.equal(el('approve').disabled,true)
el('approve-ack').checked=true;el('approve-ack').onchange!();Assert.equal(el('approve').disabled,false)
el('document').value='Unsaved revision';el('document').oninput!();Assert.equal(el('approve').disabled,true)
await el('refresh').onclick!();Assert.equal(el('document').value,'Safe note');Assert.equal(el('approve-ack').checked,false)
el('approve-ack').checked=true;el('approve-ack').onchange!();await el('approve').onclick!()
Assert.equal(el('writing').hidden,false);Assert.equal(el('editor').hidden,true);Assert.equal(el('dismiss').disabled,true)
await el('refresh').onclick!();Assert.equal(calls.filter(c=>c.op==='approve').length,1);Assert.equal(calls.filter(c=>c.op==='retry_publication').length,0)
await el('disconnect').onclick!()
for(const id of ['evidence','preview','writing-preview','proposals']) Assert.equal(el(id).textContent,'')
Assert.equal(el('desk').hidden,true)
el('credential').value='fixture-owner';defer=()=>{}
const pending=el('connect').onclick!();await Promise.resolve();await el('disconnect').onclick!();defer!();await pending
Assert.equal(el('desk').hidden,true);Assert.equal(el('evidence').textContent,'');Assert.equal(el('credential').value,'')
console.log('PASS hosted review UI contract: unique dynamic controls, escaped text, audience reset, separate save/approval, dirty-copy gate, no automatic retry, lock and in-flight response fencing')
