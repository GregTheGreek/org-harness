// Builds the host Worker and deploys it with `cf deploy --prebuilt`. Usage: node host/deploy.mjs [--dry-run]
// Build first: the SDK bootstrap and the release WASM bridge (scripts/build-cloudflare with a release profile).
import { createRequire } from 'node:module'
import * as ChildProcess from 'node:child_process'
import * as Crypto from 'node:crypto'
import * as Fs from 'node:fs/promises'
import * as Path from 'node:path'
import * as Url from 'node:url'
import * as PlanTransport from './PlanTransport.ts'
import * as Ui from './ui.mjs'

const root = Path.dirname(Url.fileURLToPath(import.meta.url))
const harness = Path.resolve(root, '../../..')

const required = ['name', 'hostname', 'accessIssuer', 'accessAudience', 'ownerEmail', 'organization', 'ownerProject', 'readAccount', 'contextRevision', 'operatingPolicy', 'modelProvider', 'model']

async function settings(file = Path.join(root, 'deploy.local.json')) {
  const value = JSON.parse(await Fs.readFile(file, 'utf8'))
  for (const key of required) if (typeof value[key] !== 'string' || !value[key]) throw new Error(`${Path.basename(file)}: "${key}" required`)
  if ('modelRouting' in value || 'MODEL_ROUTING' in value)
    console.warn('Automatic model selection is paused. The Worker uses the conversation model. Remove modelRouting from the host settings.')
  if ('relaySecret' in value || 'RELAY_SECRET' in value) throw new Error('Put RELAY_SECRET in host/.secrets.json only')
  if ('chatgptRelay' in value && typeof value.chatgptRelay !== 'boolean') throw new Error('chatgptRelay must be a boolean')
  if (value.chatgptRelay && (value.modelProvider !== 'claude' || value.relayUrl))
    throw new Error('The private ChatGPT relay requires a Claude host without relayUrl')
  if ('attentionReaderToken' in value || 'ATTENTION_READER_TOKEN' in value) throw new Error('Put ATTENTION_READER_TOKEN in host/.secrets.json only')
  if ('attentionReader' in value) {
    const url = new URL(value.attentionReader)
    if (url.protocol !== 'https:' || url.origin !== value.attentionReader) throw new Error('Expected an HTTPS reader origin')
  }
  if ('githubIssuesToken' in value || 'GITHUB_ISSUES_TOKEN' in value) throw new Error('Put GITHUB_ISSUES_TOKEN in host/.secrets.json only')
  if (value.githubIssues?.task_reads !== undefined && typeof value.githubIssues.task_reads !== 'boolean') throw new Error('GitHub task_reads must be a boolean')
  if (value.githubIssues && Object.keys(value.githubIssues).some(key => !['scope','account','configuration','login','viewer_id','repository','repository_id','task_reads'].includes(key))) throw new Error('Unexpected GitHub Issues setting')
  if ('boxdApiKey' in value || 'BOXD_API_KEY' in value) throw new Error('Put BOXD_API_KEY in host/.secrets.json only')
  if ('githubAppSecret' in value || 'GITHUB_APP_SECRET' in value) throw new Error('Put GITHUB_APP_SECRET in host/.secrets.json only')
  if ('GITHUB_APP_PRIVATE_KEY' in value || 'githubAppPrivateKey' in value) throw new Error('Put GITHUB_APP_PRIVATE_KEY in host/.secrets.json only')
  if (value.githubApp && (typeof value.githubApp.client_id !== 'string' || !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(value.githubApp.repository ?? '') ||
      Object.keys(value.githubApp).some(key => !['client_id', 'repository'].includes(key)))) throw new Error('githubApp needs the GitHub App client_id and the owner/name repository it pushes to')
  if (value.machine) {
    // Every machine is a copy of the template, so an `id` left from the single machine is accepted and ignored.
    const machine = value.machine, positive = key => machine[key] === undefined || (Number.isSafeInteger(machine[key]) && machine[key] >= 1)
    if (!Number.isSafeInteger(machine.lease_minutes) || machine.lease_minutes < 1 || machine.lease_minutes > 1440 ||
        !['idle_seconds', 'max_machines', 'keep_hours'].every(positive) ||
        !['id', 'region', 'template'].every(key => machine[key] === undefined || (typeof machine[key] === 'string' && machine[key])) ||
        Object.keys(machine).some(key => !['id', 'region', 'lease_minutes', 'idle_seconds', 'template', 'max_machines', 'keep_hours'].includes(key)))
      throw new Error('machine needs lease_minutes from 1 to 1440, and may name a region, a template and positive whole idle_seconds, max_machines and keep_hours')
  }
  return value
}

/** The Worker's plain settings. None of them is a secret. */
const variables = value => ({
  ...(value.attentionReader ? { ATTENTION_READER: value.attentionReader } : {}),
  ...(value.githubIssues ? { GITHUB_ISSUES: JSON.stringify(value.githubIssues) } : {}),
  ...(value.githubApp ? { GITHUB_APP: JSON.stringify(value.githubApp) } : {}),
  // A Claude host connects OpenAI with an API key, or with a ChatGPT plan when it names a relay.
  ...(value.modelProvider === 'codex' || value.relayUrl ? { RELAY_URL: value.relayUrl } : {}),
  ...(value.machine ? { BOXD_MACHINE: JSON.stringify(value.machine) } : {}),
  ACCESS_ISSUER: value.accessIssuer, ACCESS_AUDIENCE: value.accessAudience, OWNER_EMAIL: value.ownerEmail, MEMBERS: JSON.stringify(value.members ?? {}),
  ORGANIZATION: value.organization, OWNER_PROJECT: value.ownerProject, READ_ACCOUNT: value.readAccount,
  CONTEXT_REVISION: value.contextRevision, OPERATING_POLICY: value.operatingPolicy, MODEL_PROVIDER: value.modelProvider, MODEL: value.model,
})
const objects = { ORGANIZATIONS: 'OrganizationObject', SESSIONS: 'SessionObject', DIRECTORY: 'DirectoryObject', PLANS: 'PlanVault' }

/** Bundles `Worker.ts` and copies both WASM modules into `dir`. */
async function bundle(dir, { profile = 'release', chatgptRelay } = {}) {
  const esbuild = createRequire(Path.join(harness, 'apps/cloudflare/package.json'))('esbuild')
  await Fs.mkdir(dir, { recursive: true })
  await esbuild.build({
    absWorkingDir: root,
    bundle: true,
    ...(chatgptRelay ? { stdin: { resolveDir: root, contents: `
      export { default } from './Worker.ts'
      export * from './Worker.ts'
      export { RelayContainer } from 'nanocode-ts/plans/cloudflare/container'
    ` } } : { entryPoints: [Path.join(root, 'Worker.ts')] }),
    plugins: [{ name: 'harness-wasm', setup(build) {
      build.onResolve({ filter: /(organization|agent)\.wasm$/ }, args => ({ path: './' + Path.basename(args.path), external: true }))
    } }, Ui.plugin],
    external: ['cloudflare:workers'],
    format: 'esm',
    outfile: Path.join(dir, 'worker.js'),
    platform: 'neutral',
    logLevel: 'warning',
  })
  await Fs.copyFile(Path.join(harness, `target/wasm32-unknown-unknown/${profile}/remorse_cloudflare.wasm`), Path.join(dir, 'organization.wasm'))
  await Fs.copyFile(Path.join(harness, 'output/cloudflare-sdk/agent.wasm'), Path.join(dir, 'agent.wasm'))
}

/** Writes the deployable tree under `.cloudflare/output/v1`. */
async function pack(value, options = {}) {
  const out = Path.join(root, '.cloudflare/output/v1')
  await Fs.rm(out, { recursive: true, force: true })
  const dir = Path.join(out, 'workers/default')
  await bundle(Path.join(dir, 'bundle'), { ...options, chatgptRelay: value.chatgptRelay })
  const env = {}
  for (const [name, text] of Object.entries(variables(value))) env[name] = { type: 'text', value: text }
  for (const [name, exportName] of Object.entries(objects)) env[name] = { type: 'durable-object', worker: value.name, exportName }
  const exports = Object.fromEntries(Object.values(objects).map(name => [name, { type: 'durable-object', storage: 'sqlite' }]))
  if (value.chatgptRelay) {
    // cf --prebuilt takes a local image tag. Only the SDK's relay files enter the Docker build context.
    const name = `${value.name}-chatgpt`, localReference = `${name}:relay`
    const context = await Fs.mkdtemp(Path.join(root, '.cloudflare/relay-'))
    try {
      await Fs.mkdir(Path.join(context, 'dist/plans/relay'), { recursive: true })
      for (const file of ['relay.Dockerfile', 'dist/plans/relay/Relay.js', 'dist/plans/relay/main.js'])
        await Fs.copyFile(Path.join(harness, 'vendor/nanocode-ts', file), Path.join(context, file))
      ChildProcess.execFileSync('docker', ['build', '--platform', 'linux/amd64', '-t', localReference, '-f', 'relay.Dockerfile', '.'],
        { cwd: context, stdio: 'inherit' })
    } finally {
      await Fs.rm(context, { recursive: true, force: true })
    }
    const container = Path.join(out, 'containers/chatgpt')
    await Fs.mkdir(container, { recursive: true })
    await Fs.writeFile(Path.join(container, 'container.config.json'), JSON.stringify({
      name, image: { localReference }, maxInstances: 1, instanceType: 'lite', observability: { enabled: false },
    }, null, 1))
    env.CHATGPT_RELAY = { type: 'durable-object', worker: value.name, exportName: 'RelayContainer' }
    exports.RelayContainer = { type: 'durable-object', storage: 'sqlite', container: name }
  }
  // Code Mode cells for the development hand's tools.
  if (value.machine) env.LOADER = { type: 'worker-loader' }
  await Fs.writeFile(Path.join(out, 'config.json'), JSON.stringify({ buildContext: { isPreview: false } }, null, 1))
  await Fs.writeFile(Path.join(dir, 'worker.config.json'), JSON.stringify({
    // The Worker is reachable only on the hostname that Access protects: no workers.dev URL, no preview URLs.
    name: value.name, compatibilityDate: '2026-10-16', workersDev: false, previewUrls: false, domains: [value.hostname],
    observability: { enabled: true }, env, exports,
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
const { PLAN_SECRET, RELAY_SECRET, ATTENTION_READER_TOKEN, GITHUB_ISSUES_TOKEN, BOXD_API_KEY, GITHUB_APP_SECRET } = JSON.parse(await Fs.readFile(secrets, 'utf8'))
if (value.githubApp && !GITHUB_APP_SECRET) throw new Error('GitHub pushes need the GitHub App client secret as GITHUB_APP_SECRET')
if (value.machine && !BOXD_API_KEY) throw new Error('The development machine needs its own BOXD_API_KEY secret')
if (value.attentionReader && !ATTENTION_READER_TOKEN) throw new Error('Attention reader needs its own ATTENTION_READER_TOKEN secret')
if (value.githubIssues && !GITHUB_ISSUES_TOKEN) throw new Error('GitHub Issues needs its own GITHUB_ISSUES_TOKEN secret')
PlanTransport.routes({ ...variables(value), PLAN_SECRET, RELAY_SECRET })
ChildProcess.execFileSync(Path.join(harness, 'scripts/verify-cloudflare-sdk'), {
  cwd: harness,
  env: { ...process.env, NANOCODE_AGENT_WASM: Path.join(harness, 'output/cloudflare-sdk/agent.wasm') },
  stdio: 'inherit',
})
const out = await pack(value)
console.log(`built ${out}`)
const result = ChildProcess.spawnSync('cf', ['deploy', '--prebuilt', '--secrets-file', secrets, ...process.argv.slice(2)], { cwd: root, stdio: 'inherit' })
process.exit(result.status ?? 1)
