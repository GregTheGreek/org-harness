import * as Assert from 'node:assert/strict'
import * as ChildProcess from 'node:child_process'
import { once } from 'node:events'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Esbuild from 'esbuild'
import workerdModule from 'workerd'

const workerd = typeof workerdModule === 'string' ? workerdModule : (workerdModule as unknown as { default: string }).default

const owner = { organization:'org', principal:'owner', project:'executive' }
const engineer = { organization:'org', principal:'engineer', project:'engineering' }
const id = '01a29970-b4fd-7569-bbcb-214eb1e7e5bc'
const peer = '01a29970-b4fd-7569-bbcb-214f9d2f130c'
const binding = (session: string, scope = owner) => ({ session, context:{ scope,task:session,read_account:'business',revision:'desk-v3',preferences:[],operating_policy:'Memory never grants permission. Drafts require review.' } })
const send = (request:string,prompt:string,after:string|null=null,acknowledge:string|null=null) => ({op:'send',request,prompt,after,acknowledge})

export type Comparison = {
  arm: 'vanilla' | 'harness'
  model: string
  routing?: import('../src/Chat.ts').Routing
  dispatch(request: unknown, signal: AbortSignal): Promise<string>
}

export async function open(provider: string, signal?: AbortSignal, comparison?: Comparison) {
  const key = comparison ? '/' + crypto.randomUUID() : ''
  const settings = comparison ? JSON.stringify({ key, arm: comparison.arm, model: comparison.model, routing: comparison.routing }) : ''
  Assert.ok(['claude', 'codex', 'antigravity', 'pi'].includes(provider))

  const root = Path.resolve('../..')
  const dir = await Fs.mkdtemp(Path.join(root, 'output/hosted-chat-check-'))
  await Fs.mkdir(Path.join(dir, 'storage'))
  await Esbuild.build({
    absWorkingDir: process.cwd(),
    bundle: true,
    entryPoints: ['checks/chat-worker.ts'],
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
    bindings = [(name = "COMPARISON", text = ${JSON.stringify(settings)}), (name = "CHATS", durableObjectNamespace = (className = "ChatObject")), (name = "ORGANIZATIONS", durableObjectNamespace = (className = "OrganizationObject")), (name = "SMALL", durableObjectNamespace = (className = "SmallObject"))],
    durableObjectNamespaces = [(className = "ChatObject", uniqueKey = "agent-check", enableSql = true), (className = "OrganizationObject", uniqueKey = "org-check", enableSql = true), (className = "SmallObject", uniqueKey = "org-small-check", enableSql = true)],
    durableObjectStorage = (localDisk = "storage")
  );
  `)

  let processNumber = 0
  async function launch() {
    const proc = ChildProcess.spawn(workerd, ['serve', 'config.capnp', '--experimental', '--control-fd=3'], { cwd: dir, ...(signal ? { signal } : {}), stdio: ['ignore', 'pipe', 'pipe', 'pipe'] })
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
          if (event.event === 'listen' && event.socket === 'http') resolve(`http://127.0.0.1:${event.port}${key}`)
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
   for (;;) {
     const value = await api({ op: 'read' }, session, token)
     if (check(value)) return value
     if (Date.now() > deadline) throw new Error('chat wait timed out')
     if (comparison && signal) {
       const request = await fixture(session, 'claim')
       if (request) {
         const response = await comparison.dispatch(request, signal)
         await fixture(session, 'answer', { id: request.id, response })
         continue
       }
     }
     await new Promise(r => setTimeout(r, 20))
   }
  }
  async function initialize(options?: { managed: boolean }) {
   await admin({op:'initialize',owner})
   await admin({op:'member',scope:owner,revision:0,principal:'engineer',membership:{status:'active',project:'engineering',project_access:'read',organization_access:'read'}})
   for(const [session,scope] of [[id,owner],[peer,engineer]] as const){ await admin({op:'register',scope,binding:binding(session,scope)}); await fixture(session,'setup',{binding:binding(session,scope),provider,...options}) }
  }

  async function restart() {
    await running.stop()
    running = await launch()
  }
  return {
    admin, api, binding, comparison, dir, engineer, fixture, id, initialize, owner, peer, restart, send, until,
    get base() { return running.base },
    stop: () => running.stop(),
  }
}
