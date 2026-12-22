import * as Fs from 'node:fs'
import * as Assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { DatabaseSync } from 'node:sqlite'
const [binary, wasm, output] = process.argv.slice(2)
const native = spawnSync(binary, [output + '.native.sqlite'], { encoding: 'utf8' })
Assert.equal(native.status, 0, native.stderr)
const db = new DatabaseSync(output + '.wasm.sqlite')
const encoder = new TextEncoder(), decoder = new TextDecoder()
let exports, reply
const { instance } = await WebAssembly.instantiate(Fs.readFileSync(wasm), { catalog: {
  clock: () => Date.now(),
  random: (p,n) => crypto.getRandomValues(new Uint8Array(exports.memory.buffer,p,n)),
  sql_call(p,n) {
    const statements = JSON.parse(decoder.decode(new Uint8Array(exports.memory.buffer,p,n)))
    db.exec('BEGIN')
    try {
      const rows = statements.map(([query,...params]) => {
        const statement = db.prepare(query.replace(/\$([0-9]+)/g,'?$1'))
        statement.setReturnArrays(true)
        return statement.all(...params).map(row => row.map(v => v === null ? null : String(v)))
      })
      db.exec('COMMIT'); reply=encoder.encode(JSON.stringify({ok:rows})); return reply.length
    } catch(error) { db.exec('ROLLBACK'); reply=encoder.encode(JSON.stringify({error:String(error)})); return reply.length }
  },
  sql_read(p,n) { Assert.equal(n,reply.length);new Uint8Array(exports.memory.buffer,p,n).set(reply);reply=undefined },
} })
exports=instance.exports
const pointer=exports.execute()
const result=JSON.parse(decoder.decode(new Uint8Array(exports.memory.buffer,pointer,exports.length())))
Assert.deepEqual(result,JSON.parse(native.stdout))
Fs.writeFileSync(output+'.json',JSON.stringify(result,null,2))
db.close()
console.log('PASS native/WASM catalog/roles contract: '+Object.keys(result).length+' invariants; '+output+'.json')
