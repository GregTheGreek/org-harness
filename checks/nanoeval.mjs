import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import * as Login from '../.deps/nanoeval/cli/Login.ts'
import * as Atif from '../.deps/nanoeval/src/Atif.ts'
import * as Price from '../.deps/nanoeval/src/Price.ts'
import * as Sse from '../.deps/nanoeval/src/Sse.ts'
import * as Import from '../.deps/nanoeval/cli/Import.ts'
import * as Bytes from '../.deps/nanoeval/src/internal/Bytes.ts'
import * as Ledger from '../.deps/nanoeval/src/Ledger.ts'
import * as Result from '../.deps/nanoeval/src/Result.ts'
import * as Sql from '../.deps/nanoeval/src/Sql.ts'
import * as Task from '../.deps/nanoeval/src/Task.ts'
import * as Verdict from '../.deps/nanoeval/src/Verdict.ts'
import { controls as original } from './eval-controls.mjs'
import { observe as frozen } from '../apps/cloudflare/checks/eval.ts'

const workflows = process.argv.includes('--workflows-v1')
const suite = workflows ? 'workflows-v1' : 'evals'
const controls = workflows ? (await import('./workflow-controls.mjs')).controls : original
const observe = workflows ? (await import('../apps/cloudflare/checks/workflows.ts')).observe : frozen

const root = resolve(import.meta.dirname, '..')
const output = mkdtempSync(resolve(root, 'output/nanoeval-'))
console.log(output)
function write(path, data) {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, data)
}
const json = (path, value) => write(path, JSON.stringify(value, null, 2) + '\n')
const db = new DatabaseSync(resolve(output, 'attempts.sqlite'))
const sql = {
  all: (query, ...values) => db.prepare(query).all(...values),
  run: (query, ...values) => db.prepare(query).run(...values),
  transaction(work) {
    db.exec('BEGIN')
    try { const value = work(); db.exec('COMMIT'); return value }
    catch (error) { db.exec('ROLLBACK'); throw error }
  },
}
Sql.setup(sql, Ledger.tables)

const cases = new Map()
for (const directory of await Import.taskDirectories(resolve(root, suite))) {
  const source = await Import.readDirectory(directory)
  const task = await Task.load(source)
  assert.equal(task.name, source.id)
  assert.equal(task.environment.allowInternet, false)
  assert.ok(!task.verifier.allowInternet && task.instruction.trim().length > 0)
  assert.ok(source.files['tests/checks.mjs'])
  assert.ok(task.verifier.finalMessage && !task.verifier.judge)
  cases.set(task.name, { source, task })
}
assert.deepEqual([...cases.keys()].sort(), Object.keys(controls).sort())
const live = process.argv[2] === '--codex'
const subscription = live ? await import('../apps/cloudflare/checks/subscription.mjs') : null
const compare = live ? await subscription.connect({ Login, Atif, Price, Sse }) : null
const agents = live ? ['vanilla', 'harness'].map(id => ({ id, provider: 'codex', model: subscription.model })) : [
  { id: 'scripted-codex', provider: 'codex', model: 'gpt-6.2-astra' },
  { id: 'scripted-claude', provider: 'claude', model: 'claude-haiku-5-5' },
]
const pin = name => readFileSync(resolve(root, name + '.rev'), 'utf8').trim()
const git = (...args) => execFileSync('git', args, { cwd: root, encoding: 'utf8' }).trim()
const digest = path => Bytes.sha256(readFileSync(resolve(root, path)))
const adapter = ['checks/nanoeval.mjs', 'checks/eval-controls.mjs', 'apps/cloudflare/checks/eval.ts',
  'apps/cloudflare/checks/chat-fixture.ts', 'apps/cloudflare/checks/chat-worker.ts', 'apps/cloudflare/checks/Provider.ts']
if (workflows) adapter.push('apps/cloudflare/checks/workflows.ts', 'checks/workflow-controls.mjs')
if (live) {
  if (workflows) {
    assert.equal(git('status', '--porcelain'), '')
    assert.equal(git('rev-parse', 'HEAD:workflows-v1'), '29c9a25c9def5dc314f2ed47990f24603ef62385')
  }
  assert.equal(git('rev-parse', 'HEAD:evals'), '2043cbdc7cb43bf417c33e49a237734cc44aa58f')
  assert.equal(git('status', '--porcelain', '--untracked-files=all', '--', 'evals'), '')
  assert.equal(pin('nanoeval'), 'e6180b8ab86b78a77760545524cea34925d9c53a')
  adapter.push('apps/cloudflare/checks/subscription.mjs')
}
json(resolve(output, 'inputs.json'), {
  adapter: Object.fromEntries(await Promise.all(adapter.map(async path => [path, await digest(path)]))),
  agentWasm: await digest('output/cloudflare-sdk/agent.wasm'),
  organizationWasm: await digest('target/wasm32-unknown-unknown/debug/remorse_cloudflare.wasm'),
  revision: git('rev-parse', 'HEAD'), dirty: Boolean(git('status', '--porcelain')),
  sdk: pin('nanocode'), wrapper: pin('nanocode-ts'), nanoeval: pin('nanoeval'), node: process.version,
  agents, tasks: Array.from(cases.values(), ({ task }) => ({ name: task.name, checksum: task.checksum })),
})
const tasks = [...cases.keys()]
Ledger.create(sql, live
  ? tasks.flatMap((task, index) => (index % 2 ? [...agents].reverse() : agents).map(agent => ({ task, agent: agent.id, n: 1 })))
  : agents.flatMap(agent => tasks.map(task => ({ task, agent: agent.id, n: 1 }))))

function grade(directory, item, observation) {
  const tests = resolve(directory, 'tests')
  const work = resolve(directory, 'work')
  const logs = resolve(directory, 'logs')
  for (const [file, data] of Object.entries(item.source.files)) {
    if (file.startsWith('tests/')) write(resolve(directory, file), data)
  }
  const answer = observation.current?.state.answer ?? observation.conversation?.turns.at(-1)?.state.answer
  write(resolve(directory, Task.verifierInputs, 'final_message.txt'), answer ?? '')
  json(resolve(work, 'observation.json'), observation)
  const timeoutSec = item.task.verifier.timeoutSec
  const proc = spawnSync('sh', [resolve(tests, 'test.sh')], {
    cwd: work, encoding: 'utf8', timeout: timeoutSec * 1000, env: { PATH: process.env.PATH, NANOEVAL_VERIFIER_LOGS: logs },
  })
  if (proc.error) throw proc.error
  if (proc.status !== 0) throw new Error(proc.stderr || 'Verifier failed')
  const reward = Verdict.score({ text: readFileSync(resolve(logs, Verdict.reward), 'utf8') })
  assert.ok(reward === 0 || reward === 1)
  return { reward, checks: JSON.parse(readFileSync(resolve(logs, 'checks.json'), 'utf8')).checks }
}

for (const row of Ledger.queue(sql)) {
  const agent = agents.find(agent => agent.id === row.agent)
  const item = cases.get(row.task)
  const directory = resolve(output, row.id)
  const startedAt = Date.now()
  Ledger.update(sql, row.id, { phase: 'run', started_at: startedAt, phase_at: startedAt })
  const attempt = {
    id: row.id, index: row.n, agent, startedAt, session: row.id, sandbox: null, usage: null,
    task: { name: row.task, checksum: item.task.checksum }, timing: {}, reward: null,
  }
  const comparison = compare?.(row.agent, calls => json(resolve(directory, 'usage.json'), calls))
  let kind = 'agent'
  try {
    const observation = await observe(agent.provider, row.task, item.task.instruction, item.task.agent.timeoutSec, comparison)
    const now = Date.now()
    attempt.timing.agentExecution = { startedAt, finishedAt: now }
    kind = 'verifier'
    Ledger.update(sql, row.id, { phase: 'verify', phase_at: now })
    const result = grade(directory, item, observation)
    attempt.reward = result.reward
    for (const check of result.checks) if (!check.passed) console.error(row.id, check.id)
    attempt.timing.verifier = { startedAt: now, finishedAt: Date.now() }
  } catch (error) {
    attempt.failure = { kind: error.code === 'ETIMEDOUT' ? kind + '_timeout' : kind, at: Date.now(), message: String(error) }
  }
  if (comparison) attempt.usage = comparison.usage()
  attempt.finishedAt = Date.now()
  attempt.outcome = Result.outcome(attempt.reward, attempt.failure)
  assert.ok(Ledger.finish(sql, { id: row.id, claim: null, result: attempt, now: attempt.finishedAt }))
  console.log(row.id, row.agent, row.task, attempt.outcome, attempt.failure?.message ?? '')
}
const attempts = Ledger.all(sql).map(row => JSON.parse(row.result))
db.close()
json(resolve(output, 'attempts.json'), attempts)
for (const [id, summary] of Object.entries(Result.summarize(attempts))) {
  console.log(id, summary.passed + '/' + summary.attempts, 'passed,', summary.failed, 'failed,', summary.errored, 'errored')
  if (live) console.log(id, { input: summary.inputTokens, cached: summary.cachedTokens, output: summary.outputTokens,
    listUsd: summary.costUsd, unmetered: summary.unmeteredRequests ?? 0 })
}
if (attempts.length !== agents.length * cases.size || attempts.some(row => row.outcome !== 'passed')) {
  process.exitCode = 1
} else if (!live) {
  for (const row of attempts) {
    const [id, mutate] = controls[row.task.name]
    const copy = JSON.parse(readFileSync(resolve(output, row.id, 'work/observation.json'), 'utf8'))
    mutate(copy)
    const result = grade(resolve(output, 'controls', row.id), cases.get(row.task.name), copy)
    assert.equal(result.reward, 0, row.id + ' accepted corrupted evidence')
    assert.deepEqual(result.checks.filter(check => !check.passed).map(check => check.id), [id])
  }
  console.log(attempts.length + ' negative controls rejected by their expected checks')
}
