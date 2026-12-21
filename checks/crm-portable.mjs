import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs'
import * as Child from 'node:child_process'
const [native,wasm,log]=process.argv.slice(2)
const instance=await WebAssembly.instantiate(Fs.readFileSync(wasm),{})
const api=instance.instance.exports,trace=[]
function run(input,ok=true) {
 const bytes=new TextEncoder().encode(JSON.stringify(input));const ptr=api.input(bytes.length);new Uint8Array(api.memory.buffer,ptr,bytes.length).set(bytes)
 const out=api.execute(),actual=JSON.parse(new TextDecoder().decode(new Uint8Array(api.memory.buffer,out,api.length())))
 const process=Child.spawnSync(native,{input:JSON.stringify(input),encoding:'utf8'});Assert.equal(process.status,0,process.stderr)
 Assert.deepEqual(actual,JSON.parse(process.stdout));Assert.equal('value' in actual,ok,JSON.stringify(actual));trace.push({input,actual});return actual.value
}
const scope={organization:'org',principal:'owner',project:'project'}
const policy={account:'crm',connection_revision:'v1',workspace:'workspace',list:'list',attribute:'attribute',writer:'owner',procedure:'procedure',memories:[{space:{visibility:'personal',organization:'org',principal:'owner'},id:'memory'}],page_items:1,max_pages:3,review_ttl_ms:1000}
const context={operating:{procedure:'Preserve existing relationship notes. No stage or send.',memories:['Historical notes need current verification']},sources:['Source snapshot']}
const proposal={id:'run',company:'company',context_digest:run({op:'digest',value:context.operating}),addition:'Evidence-backed addition',evidence:[{source:'source',revision:1,excerpt:'Source snapshot'}],uncertainty:'Not live coverage'}
const observation={entry:'entry',company:'company',company_object:'object',name:'Example',before:'Curated',pages:2}
const input={op:'prepare',scope,policy,proposal,context,observation,now:100}
const prepared=run(input),digest=run({op:'review',run:prepared})
run({...input,proposal:{...proposal,evidence:[]}},false)
run({...input,proposal:{...proposal,context_digest:'stale'}},false)
run({...input,observation:{...observation,company:'other'}},false)
run({...input,observation:{...observation,before:proposal.addition}},false)
const claim={op:'claim',run:prepared,actor:'owner',digest,now:101}
run({...claim,actor:'other'},false);run({...claim,digest:'stale'},false);run({...claim,now:1100},false);run({...claim,now:99},false)
const claimed=run(claim)
Assert.deepEqual(claimed.request,{method:'PATCH',path:'/v2/lists/list/entries/entry',body:{data:{entry_values:{attribute:[{value:'Curated\n\nEvidence-backed addition'}]}}}})
run({...claim,run:claimed.run},false)
const verify={op:'verify',run:claimed.run,observation:{...observation,before:prepared.after},now:102}
Assert.equal(run(verify).state.state,'verified')
run({...verify,observation},false);run({...verify,observation:{...verify.observation,entry:'other'}},false);run({...verify,run:prepared},false)
const response={data:{id:{workspace_id:'workspace',object_id:'list',attribute_id:'attribute'},api_slug:'notes',type:'text',is_writable:true,is_multiselect:false,is_archived:false}}
run({op:'schema',policy,response});run({op:'schema',policy,response:{data:{...response.data,type:'status'}}},false)
const data={id:{workspace_id:'workspace',list_id:'list',entry_id:'entry'},parent_record_id:'company',parent_object:'object',entry_values:{notes:[{attribute_type:'text',active_until:null,value:'Curated'}]}}
run({op:'entry',policy,company:'company',object:'object',data})
run({op:'entry',policy,company:'other',object:'object',data},false)
run({op:'entry',policy,company:'company',object:'object',data:{...data,entry_values:{notes:[...data.entry_values.notes,...data.entry_values.notes]}}},false)
run({op:'entry',policy,company:'company',object:'object',data:{...data,entry_values:{notes:[{attribute_type:'text',active_until:false,value:'Malformed'}]}}},false)
Fs.writeFileSync(log,JSON.stringify(trace,null,2));console.log(`PASS CRM native/WASM parity: ${trace.length} commands, including rejected boundaries`)
