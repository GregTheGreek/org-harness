// Builds the host Worker and deploys it with `cf deploy --prebuilt`. Usage: node host/deploy.mjs [--dry-run]
// Build first: the SDK bootstrap and the release WASM bridge (scripts/build-cloudflare with a release profile).
import { createRequire } from 'node:module'
import * as ChildProcess from 'node:child_process'
import * as Crypto from 'node:crypto'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Url from 'node:url'
import * as PlanTransport from './PlanTransport.ts'

const root = Path.dirname(Url.fileURLToPath(import.meta.url))
const harness = Path.resolve(root, '../../..')

const required = ['name', 'hostname', 'accessIssuer', 'accessAudience', 'ownerEmail', 'organization', 'ownerProject', 'readAccount', 'contextRevision', 'operatingPolicy', 'modelProvider', 'model']

async function settings(file = Path.join(root, 'deploy.local.json')) {
  const value = JSON.parse(await Fs.readFile(file, 'utf8'))
  for (const key of required) if (typeof value[key] !== 'string' || !value[key]) throw new Error(`${Path.basename(file)}: "${key}" required`)
  if ('relaySecret' in value || 'RELAY_SECRET' in value) throw new Error('Put RELAY_SECRET in host/.secrets.json only')
  return value
}

/** The Worker's plain settings. None of them is a secret. */
const variables = value => ({
  ...(value.modelProvider === 'codex' ? { RELAY_URL: value.relayUrl } : {}),
  ACCESS_ISSUER: value.accessIssuer, ACCESS_AUDIENCE: value.accessAudience, OWNER_EMAIL: value.ownerEmail, MEMBERS: JSON.stringify(value.members ?? {}),
  ORGANIZATION: value.organization, OWNER_PROJECT: value.ownerProject, READ_ACCOUNT: value.readAccount,
  CONTEXT_REVISION: value.contextRevision, OPERATING_POLICY: value.operatingPolicy, MODEL_PROVIDER: value.modelProvider, MODEL: value.model,
})
const objects = { ORGANIZATIONS: 'OrganizationObject', SESSIONS: 'SessionObject', DIRECTORY: 'DirectoryObject', PLANS: 'PlanVault' }

/** Bundles `Worker.ts` and copies both WASM modules into `dir`. */
async function bundle(dir, { profile = 'release' } = {}) {
  const esbuild = createRequire(Path.join(harness, 'apps/cloudflare/package.json'))('esbuild')
  await Fs.mkdir(dir, { recursive: true })
  await esbuild.build({
    absWorkingDir: root,
    bundle: true,
    entryPoints: [Path.join(root, 'Worker.ts')],
    plugins: [{ name: 'harness-wasm', setup(build) {
      build.onResolve({ filter: /(organization|agent)\.wasm$/ }, args => ({ path: './' + Path.basename(args.path), external: true }))
    } }],
    external: ['cloudflare:workers'],
    format: 'esm',
    outfile: Path.join(dir, 'worker.js'),
    platform: 'neutral',
    logLevel: 'warning',
  })
  await Fs.copyFile(Path.join(harness, `target/wasm32-unknown-unknown/${profile}/org_harness_cloudflare.wasm`), Path.join(dir, 'organization.wasm'))
  await Fs.copyFile(Path.join(harness, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
}

/** Writes the deployable tree under `.cloudflare/output/v0`. */
async function pack(value, options = {}) {
  const out = Path.join(root, '.cloudflare/output/v0')
  await Fs.rm(out, { recursive: true, force: true })
  const dir = Path.join(out, 'workers/default')
  await bundle(Path.join(dir, 'bundle'), options)
  const env = {}
  for (const [name, text] of Object.entries(variables(value))) env[name] = { type: 'text', value: text }
  for (const [name, exportName] of Object.entries(objects)) env[name] = { type: 'durable-object', worker: value.name, exportName }
  await Fs.writeFile(Path.join(out, 'config.json'), JSON.stringify({ buildContext: { isPreview: false } }, null, 1))
  await Fs.writeFile(Path.join(dir, 'worker.config.json'), JSON.stringify({
    // The Worker is reachable only on the hostname that Access protects: no workers.dev URL, no preview URLs.
    name: value.name, compatibilityDate: '2026-10-16', workersDev: false, previewUrls: false, domains: [value.hostname],
    observability: { enabled: true }, env,
    exports: Object.fromEntries(Object.values(objects).map(name => [name, { type: 'durable-object', storage: 'sqlite' }])),
    manifest: { type: 'complete', mainModule: 'worker.js', modules: { 'worker.js': { type: 'esm' }, 'agent.wasm': { type: 'wasm' }, 'organization.wasm': { type: 'wasm' } } },
  }, null, 1))
  return out
}

const value = await settings()
const secrets = Path.join(root, '.secrets.json')
try {
  await Fs.writeFile(secrets, JSON.stringify({ PLAN_SECRET: Crypto.randomBytes(32).toString('base64url') }), { flag: 'wx', mode: 0o600 })
} catch (error) {
  if (error.code !== 'EEXIST') throw error
}
const { PLAN_SECRET, RELAY_SECRET } = JSON.parse(await Fs.readFile(secrets, 'utf8'))
PlanTransport.route({ ...variables(value), PLAN_SECRET, RELAY_SECRET })
ChildProcess.execFileSync(Path.join(harness, 'scripts/verify-cloudflare-sdk'), {
  cwd: harness,
  env: { ...process.env, NANOCODE_AGENT_WASM: Path.join(harness, 'output/cloudflare-sdk/agent.wasm') },
  stdio: 'inherit',
})
const out = await pack(value)
console.log(`built ${out}`)
const result = ChildProcess.spawnSync('cf', ['deploy', '--prebuilt', '--secrets-file', secrets, ...process.argv.slice(2)], { cwd: root, stdio: 'inherit' })
process.exit(result.status ?? 1)
