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
const sourcePolicy={account:'messages',connection_revision:'reader-1',targets:[{id:'peer',peer:'supergroup',entity_id:'42',company:'company',folder:'Approved'}],page_items:2,max_pages:3,max_age_ms:1000}
run({op:'source_policy',policy:sourcePolicy})
for(const targets of [[],[...sourcePolicy.targets,...sourcePolicy.targets],[{...sourcePolicy.targets[0],entity_id:'@title'}],[{...sourcePolicy.targets[0],entity_id:'042'}]])run({op:'source_policy',policy:{...sourcePolicy,targets}},false)
const sr={id:'source',target:'peer',since:172800,until:259200,context_digest:'current'}
const a={id:9,date:172810,out:false,text:'DO_NOT_PERSIST_BODY'},b={id:8,date:172800,out:true},c={id:7,date:172799,out:false}
const scanInput={op:'source_scan',policy:sourcePolicy,request:sr,now:259200000,pages:[{messages:[a,b]},{messages:[c]}]}
const scan=run(scanInput)
Assert.equal(scan.scan.progress.state,'boundary_reached');Assert.equal(scan.scan.pages,2);Assert.equal(scan.scan.messages.length,2)
Assert.ok(!JSON.stringify(scan).includes('DO_NOT_PERSIST_BODY'))
Assert.deepEqual(scan.args,[['msg','read','-10042','--limit','2','--offset-id','0'],['msg','read','-10042','--limit','2','--offset-id','8']])
for(const pages of [[{}],[{messages:[]}],[{messages:[a,b,c]}],[{messages:[a]},{messages:[a]}],[{messages:[{...a,out:'false'}]}],[{messages:[a,{...b,date:a.date+1}]}],[{messages:[{...a,id:0}]}],[{messages:[a,b]},{messages:[c]},{messages:[c]}]])run({...scanInput,pages},false)
run({...scanInput,policy:{...sourcePolicy,max_pages:1}},false)
run({...scanInput,pages:[{messages:[a]},{messages:[c]}]})
for(const request of [{...sr,since:172801},{...sr,until:345600},{...sr,target:'unapproved'},{...sr,since:sr.until},{...sr,context_digest:''}])run({...scanInput,request},false)
const target=sourcePolicy.targets[0];run({op:'source_folder',target,response:[{id:'42',type:'supergroup'}]})
for(const response of [[],[{id:'42',type:'user'}],[{id:'43',type:'supergroup'}],[{id:'42',type:'supergroup'},{id:'42',type:'supergroup'}]])run({op:'source_folder',target,response},false)
const receipt={format:1,scope,policy:sourcePolicy,scan:scan.scan,collected_at_ms:259200000}
const receiptInput={op:'source_receipt',receipt,scope,policy:sourcePolicy,digest:'current',now:259200001}
Assert.equal(run(receiptInput).id,'live:source')
run({...receiptInput,now:259201000},false);run({...receiptInput,now:259199999},false);run({...receiptInput,digest:'changed'},false)
run({...receiptInput,scope:{...scope,principal:'other'}},false);run({...receiptInput,policy:{...sourcePolicy,connection_revision:'rebound'}},false)
run({...receiptInput,receipt:{...receipt,scan:{...scan.scan,pages:0}}},false)
run({...receiptInput,receipt:{...receipt,scan:{...scan.scan,progress:{state:'boundary_reached',id:10,date:172799}}}},false)
const semanticPolicy={revision:'semantic-v1',backend:'claude',model:'selected',input_bytes:100000,output_bytes:10000,verbatim_words:4,summary_chars:400,excluded_terms:['protected-topic']}
const bodies=[{id:9,text:'Could you organize an engineering session? Private marker.'},{id:8,text:'I will coordinate with the implementation owner.'}]
const summary={text:'The external team requested a technical review; coordination is pending.',message_ids:[9,8]}
const semanticInput={op:'semantic',policy:semanticPolicy,scan:scan.scan,bodies,output:JSON.stringify(summary)}
run(semanticInput)
for(const text of ['', 'Could you organize an engineering session?', 'could YOU organize AN engineering SESSION', 'Protected-topic was discussed.', 'Phone +123456789', 'Pricing is agreed.', 'Contact a@b.com', 'Read https://example.invalid', 'x'.repeat(401), 'Quoted “sentence”.'])run({...semanticInput,output:JSON.stringify({...summary,text})},false)
for(const message_ids of [[],[9,9],[42]])run({...semanticInput,output:JSON.stringify({...summary,message_ids})},false)
for(const output of ['not json',JSON.stringify({...summary,PRIVATE_BODY:'must not echo unknown fields'}),JSON.stringify({...summary,raw_messages:[]})])run({...semanticInput,output},false)
run({...semanticInput,policy:{...semanticPolicy,summary_chars:401}},false)
run({...semanticInput,policy:{...semanticPolicy,output_bytes:1}},false)
run({...semanticInput,bodies:bodies.slice(0,1)},false)
run({...semanticInput,bodies:[...bodies].reverse()},false)
const semanticReceipt={format:1,observation:receipt,policy:semanticPolicy,summary}
const semanticSource=run({op:'semantic_receipt',receipt:semanticReceipt})
Assert.equal(semanticSource.addition,'1970-01-03 UTC — observed messages only; incomplete coverage.\n'+summary.text)
for(const observation of [{...receipt,format:2},{...receipt,scan:{...receipt.scan,request:{...sr,since:-9223372036854775808,until:9223372036854775807}}},{...receipt,scan:{...receipt.scan,request:{...sr,until:345600}}}])run({op:'semantic_receipt',receipt:{...semanticReceipt,observation}},false)
run({...semanticInput,output:JSON.stringify({...summary,text:'The technical director requested a discussion.'})})
run({...semanticInput,output:JSON.stringify({...summary,text:'Terms were finalized.'})},false)
run({...semanticInput,output:JSON.stringify({...summary,text:'...'})},false)

const header=(offset_id,raw_count)=>({format:1,method:'messages.getHistory',peer:'-10042',offset_id,limit:2,raw_count,filtered_count:0,unavailable_count:0,exhausted:raw_count===0})
const dayInput={...scanInput,op:'day_scan',pages:[{coverage:header(0,2),messages:[a,b]},{coverage:header(8,1),messages:[c]}]}
const dayScan=run(dayInput)
Assert.ok(!JSON.stringify(dayScan).includes('DO_NOT_PERSIST_BODY'))
const dayReceipt={...semanticReceipt,format:2,day:{pages:dayScan.pages,confirmation:dayScan.pages}}
Assert.equal(run({op:'semantic_receipt',receipt:dayReceipt}).complete_day,true)
for(const change of [{format:2},{method:'search'},{peer:'-10043'},{offset_id:1},{limit:1},{raw_count:1},{filtered_count:1},{unavailable_count:1},{exhausted:true}])run({...dayInput,pages:[{...dayInput.pages[0],coverage:{...header(0,2),...change}}]},false)
run({...dayInput,pages:[{messages:[a,b]}]},false)
run({...dayInput,pages:[dayInput.pages[0],dayInput.pages[0]]},false)
run({...dayInput,policy:{...sourcePolicy,max_pages:1}},false)
run({...dayInput,policy:{...sourcePolicy,page_items:101}},false)
const shortDay=run({...dayInput,pages:[{coverage:header(0,1),messages:[a]}]})
Assert.equal(shortDay.scan.progress.state,'reading')
run({op:'semantic_receipt',receipt:{...dayReceipt,day:{pages:shortDay.pages,confirmation:shortDay.pages},observation:{...receipt,scan:shortDay.scan}}},false)
const exhausted=run({...dayInput,pages:[dayInput.pages[0],{coverage:header(8,0),messages:[]}]})
Assert.equal(exhausted.scan.progress.state,'history_exhausted')
run({op:'semantic_receipt',receipt:{...dayReceipt,day:{pages:exhausted.pages,confirmation:exhausted.pages},observation:{...receipt,scan:exhausted.scan}}})
const empty=run({...dayInput,pages:[{coverage:header(0,0),messages:[]}]})
Assert.equal(empty.scan.messages.length,0)
run({op:'semantic_receipt',receipt:{...dayReceipt,day:{pages:empty.pages,confirmation:empty.pages},observation:{...receipt,scan:empty.scan}}},false)
run({op:'semantic_receipt',receipt:{...dayReceipt,day:{pages:dayScan.pages,confirmation:dayScan.pages.slice(0,1)}}},false)
run({op:'semantic_receipt',receipt:{...dayReceipt,day:null}},false)
const dryPlan={schemaVersion:1,mode:'dry-run',generatedAt:'1970-01-04T00:00:00.000Z',errors:[],chats:[{chatId:'42',type:'supergroup',folder:'Approved',target:{status:'associated',object:'companies',recordId:'company'},cursor:{before:0,after:9}}],asks:[],proposals:[],autoWrites:[{kind:'interaction.upsert',policy:'auto',externalId:'tg:42:1970-01-03',chatId:'42',date:'1970-01-03',timestamp:'1970-01-03T00:00:10.000Z',direction:'Inbound',inbound:1,outbound:1,linked:{object:'companies',recordId:'company'},companyId:'company',participants:[],maxId:9}]}
const planInput={op:'fill_plan',receipt:dayReceipt,plan:dryPlan,digest:run({op:'digest',value:dryPlan}),now:259200001}
const filled=run(planInput)
Assert.deepEqual(filled.plan,{...dryPlan,autoWrites:[{...dryPlan.autoWrites[0],summary:summary.text}]})
Assert.equal(filled.pending_summaries,0)
run({...planInput,digest:'wrong'},false)
run({...planInput,receipt:semanticReceipt},false)
run({...planInput,now:259201000},false)
const badPlan=plan=>run({...planInput,plan,digest:run({op:'digest',value:plan})},false)
for(const patch of [{schemaVersion:2},{mode:'apply'},{errors:['read failed']},{generatedAt:'1970-01-04T00:00:00.002Z'},{generatedAt:'1970-01-03T20:59:59.000Z'},{generatedAt:'1970-02-30T00:00:00.000Z'},{asks:null},{chats:[...dryPlan.chats,...dryPlan.chats]}])badPlan({...dryPlan,...patch})
for(const patch of [{summary:'already reviewed'},{kind:'company.delete'},{policy:'ask'},{chatId:'43'},{externalId:'tg:43:1970-01-03'},{linked:{object:'people',recordId:'company'}},{companyId:'other'},{inbound:2},{maxId:8},{timestamp:'1970-01-03T00:00:11.000Z'},{date:'1970-01-04'},{participants:null},{direction:'Unknown'}])badPlan({...dryPlan,autoWrites:[{...dryPlan.autoWrites[0],...patch}]})
badPlan({...dryPlan,autoWrites:[...dryPlan.autoWrites,...dryPlan.autoWrites]})
for(const patch of [{type:'user'},{folder:'Other'},{target:{status:'suggested',object:'companies',recordId:'company'}},{cursor:{before:8,after:9}},{cursor:{before:0,after:8}}])badPlan({...dryPlan,chats:[{...dryPlan.chats[0],...patch}]})
const otherInteraction={...dryPlan.autoWrites[0],externalId:'tg:42:1970-01-02',date:'1970-01-02',timestamp:'1970-01-02T00:00:10.000Z'}
const pendingPlan={...dryPlan,autoWrites:[...dryPlan.autoWrites,otherInteraction]}
Assert.equal(run({...planInput,plan:pendingPlan,digest:run({op:'digest',value:pendingPlan})}).pending_summaries,1)
Fs.writeFileSync(log,JSON.stringify(trace,null,2));console.log(`PASS CRM native/WASM parity: ${trace.length} commands, including rejected boundaries`)
