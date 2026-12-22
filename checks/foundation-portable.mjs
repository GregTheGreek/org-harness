import * as Assert from 'node:assert/strict'
import * as Fs from 'node:fs'
import * as Child from 'node:child_process'
const [native,wasm,log]=process.argv.slice(2)
const instance=await WebAssembly.instantiate(Fs.readFileSync(wasm),{})
const api=instance.instance.exports,trace=[]
function run(input,ok=true) {
 const bytes=new TextEncoder().encode(JSON.stringify(input)), ptr=api.input(bytes.length)
 new Uint8Array(api.memory.buffer,ptr,bytes.length).set(bytes)
 const out=api.execute(), actual=JSON.parse(new TextDecoder().decode(new Uint8Array(api.memory.buffer,out,api.length())))
 const child=Child.spawnSync(native,{input:JSON.stringify(input),encoding:'utf8'})
 Assert.equal(child.status,0,child.stderr); Assert.deepEqual(actual,JSON.parse(child.stdout))
 Assert.equal('value' in actual,ok,JSON.stringify(actual)); trace.push({input,actual}); return actual.value
}
const policy={revision:'host-policy-v1',formats:['image/jpeg','text/plain'],file_bytes:128,total_bytes:256,text_bytes:512}
const bytes=Buffer.from([255,216,255,0,255,217])
const attachment={mime:'image/jpeg',bytes:bytes.length,data:bytes.toString('base64')}
const input={policy,attachment,output:JSON.stringify({status:'complete',text:'An example image.'})}
Assert.deepEqual(run(input),{text:'An example image.',calls:1,checks:2})
for (const deny of [1,2]) { const result=run({...input,deny}); Assert.ok(result.withheld); Assert.equal(result.calls,deny-1); Assert.equal(result.checks,deny) }
const failure=run({...input,fail:true}); Assert.equal(failure.calls,1); Assert.ok(!JSON.stringify(failure).includes('PRIVATE_ERROR_CONTENT'))
for(const output of ['{}','not json',JSON.stringify({status:'partial',text:'partial'}),JSON.stringify({status:'complete',text:''}),JSON.stringify({status:'complete',text:'ok',extra:'secret'})]) Assert.ok(run({...input,output}).withheld)
for(const patch of [{formats:[]},{formats:['text/plain','text/plain']},{total_bytes:1},{file_bytes:0},{text_bytes:0},{day_bytes:42}])run({...input,policy:{...policy,...patch}},false)
for(const patch of [{mime:'video/mp4'},{bytes:1},{data:'AAAA'},{bytes:129},{id:'local-source'}])run({...input,attachment:{...attachment,...patch}},false)
const text=Buffer.from('Portable untrusted evidence')
const textInput={...input,attachment:{mime:'text/plain',bytes:text.length,data:text.toString('base64')}}
Assert.deepEqual(run(textInput),{text:text.toString(),calls:0,checks:2})
Assert.ok(run({...textInput,deny:2}).withheld)
Assert.ok(run({...textInput,policy:{...policy,text_bytes:2}}).withheld)
run({...textInput,attachment:{...textInput.attachment,data:Buffer.from([0]).toString('base64'),bytes:1}},false)
const read={op:'read'}, empty={op:'finish',result:'no_durable_signal'}, proposals={op:'finish',result:'proposals',calls:1}, outcome={op:'outcome'}
for(const [steps,ok] of [
 [[empty,outcome],[false,false]], [[read,empty,outcome],[true,true,true]],
 [[read,proposals,{...outcome,calls:1}],[true,true,true]],
 [[read,{...proposals,failures:1},outcome],[true,false,false]],
 [[read,{...empty,calls:1}],[true,false]], [[read,{...proposals,calls:0}],[true,false]],
 [[read,empty,read,empty],[true,true,false,false]],
 [[read,empty,{...outcome,calls:1}],[true,true,false]],
 [[read,proposals,{...outcome,calls:1,failures:1}],[true,true,false]],
]) { const result=run({op:'review',steps}); Assert.deepEqual(result.map(r=>'value' in r),ok) }
Fs.writeFileSync(log,JSON.stringify(trace,null,2)); console.log(`PASS foundation native/WASM parity: ${trace.length} commands`)
