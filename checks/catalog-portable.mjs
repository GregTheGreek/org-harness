import * as Fs from 'node:fs'
import * as Assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { DatabaseSync } from 'node:sqlite'
const [binary, wasm, output] = process.argv.slice(2)
function seed(path) {
  const db = new DatabaseSync(path)
  db.exec(`CREATE TABLE org_directory(scope TEXT PRIMARY KEY,revision TEXT NOT NULL,record TEXT NOT NULL);
    CREATE TABLE org_memory(space TEXT NOT NULL,id TEXT NOT NULL,revision TEXT NOT NULL,state TEXT NOT NULL,search_text TEXT NOT NULL,record TEXT NOT NULL,PRIMARY KEY(space,id));
    CREATE TABLE org_attention(scope TEXT PRIMARY KEY, revision TEXT NOT NULL, record TEXT NOT NULL);
    CREATE TABLE planning(person TEXT PRIMARY KEY, revision TEXT NOT NULL, record TEXT NOT NULL);`)
  const organization = 'upgrade'
  const member = (project, project_access) => ({status:'active', project, project_access, organization_access:'read'})
  db.prepare("INSERT INTO org_directory VALUES ('upgrade','7',?)").run(JSON.stringify({
    format:1, organization, revision:7, owner:'owner', members:{
      owner:{...member('staff','write'),organization_access:'write'}, viewer:member('staff','read'),
      outsider:member('other','write'), former:{status:'revoked'}
    }
  }))
  for (const project of ['staff','space:planning']) {
    const space = {visibility:'project',organization,project}
    const record = {format:1,space,id:'guide',revision:5,modified_at_ms:2,state:{state:'forgotten'}}
    db.prepare("INSERT INTO org_memory VALUES (?,'guide','5','forgotten','',?)").run(JSON.stringify(space),JSON.stringify(record))
  }
  db.prepare("INSERT INTO planning VALUES ('upgrade/owner','3',?)").run(JSON.stringify({
    format:1,revision:3,goals:[],days:{},suppressed:{staff:{'draft:one:1':{status:'dismissed',reason:'Already handled'}}}
  }))
  for (const [principal,phase] of [['owner','Running'],['viewer','Waiting'],['outsider','Waiting']]) {
    const scope = {organization, principal, project: principal === 'outsider' ? 'other' : 'staff'}
    const pin = {id:'guide', revision:5}
    const priorities = {project:principal === 'outsider' ? null : pin, organization:pin}
    const record = {revision:4, phase:{[phase]:{grant:{policy:{priorities}}}}}
    db.prepare("INSERT INTO org_attention VALUES (?,'4',?)").run(JSON.stringify(scope),JSON.stringify(record))
  }
  db.close()
}
function verifyUpgrade(db) {
  const org = JSON.parse(db.prepare("SELECT record FROM org_directory WHERE scope='upgrade'").get().record)
  Assert.deepEqual(org.spaces['notes-staff'].members, {owner:'contributor', viewer:'viewer'})
  Assert.equal(org.revision, 8)
  Assert.deepEqual(org.members.viewer, {status:'active', organization_access:'read'})
  Assert.equal(org.members.former.status, 'revoked')
  for (const space of ['notes-staff','planning']) {
    const key = {visibility:'space',organization:'upgrade',space}
    const record = JSON.parse(db.prepare("SELECT record FROM org_memory WHERE space=? AND id='guide'").get(JSON.stringify(key)).record)
    Assert.deepEqual(record.space,key)
    Assert.equal(record.revision,5)
    Assert.equal(record.state.state,'forgotten')
  }
  for (const principal of ['owner','viewer','outsider']) {
    const key = JSON.stringify({organization:'upgrade',principal})
    const row = db.prepare("SELECT revision,record FROM org_attention WHERE scope=?").get(key)
    const record = JSON.parse(row.record)
    Assert.equal(row.revision, String(record.revision))
    if (principal === 'outsider') {
      Assert.equal(record.revision, 4)
      Assert.deepEqual(record.phase.Waiting.grant.policy.priorities, {organization:{id:'guide',revision:5}})
    } else {
      Assert.equal(record.revision, 5)
      Assert.equal(record.phase, 'Paused')
    }
  }
  const plan = JSON.parse(db.prepare("SELECT record FROM planning WHERE person='upgrade/owner'").get().record)
  Assert.deepEqual(plan.suppressed, {'draft:one:1':{status:'dismissed',reason:'Already handled'}})
}
for (const target of ['native','wasm']) seed(output + '.' + target + '.sqlite')
const native = spawnSync(binary, [output + '.native.sqlite'], { encoding: 'utf8' })
Assert.equal(native.status, 0, native.stderr)
const baseline = new DatabaseSync(output + '.native.sqlite',{readOnly:true})
verifyUpgrade(baseline)
baseline.close()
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
verifyUpgrade(db)
db.close()
console.log('PASS native/WASM catalog/roles contract: '+Object.keys(result).length+' invariants; '+output+'.json')
