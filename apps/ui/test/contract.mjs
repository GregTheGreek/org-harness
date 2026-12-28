// The request half of the mock's contract, read from the Rust source so it cannot drift from the server.
// `Operation` in crates/runtime/team/src/api/backend.rs is `#[serde(tag = "op", deny_unknown_fields)]`: the server
// refuses an unknown op, an unknown field or a missing required field. The mock applies the same rule to every request.
import { readFileSync } from 'node:fs'

const root = new URL('../../../', import.meta.url)
const read = path => readFileSync(new URL(path, root), 'utf8')
export const BACKEND = 'crates/runtime/team/src/api/backend.rs'
export const WORKER = 'apps/cloudflare/host/Worker.ts'

const snake = name => name.replace(/(?<=[a-z0-9])([A-Z])/g, '_$1').toLowerCase()

// Variants of one `#[serde(tag = "op")] pub enum NAME { ... }` block: op name to {required, optional} field names.
// Serde treats an `Option<_>` or `#[serde(default)]` field as optional; every other field is required.
export function rustOps(source, name) {
  const start = source.indexOf(`pub enum ${name} {`)
  if (start < 0) throw new Error(`pub enum ${name} not found`)
  const ops = {}
  let depth = 0, variant = null, optional = false
  for (const raw of source.slice(source.indexOf('{', start) + 1).split('\n')) {
    const line = raw.trim()
    if (depth === 0 && line === '}') break
    if (depth === 0) {
      const head = line.match(/^([A-Z]\w*)\s*(\{\s*\}|\{|,)?/)
      if (head && !line.startsWith('#')) {
        variant = ops[snake(head[1])] = { required: [], optional: [] }
        // A one-line variant such as `Read { id: RequestId },` carries its fields inline.
        const inline = line.match(/\{(.+)\}/)
        if (inline) for (const [, name, type] of inline[1].matchAll(/(\w+):\s*([^,]+)/g)) variant[/^Option</.test(type.trim()) ? 'optional' : 'required'].push(name)
        else if (head[2] === '{') depth = 1
      }
      continue
    }
    if (line.startsWith('}')) { depth = 0; continue }
    if (line.startsWith('#[serde(default')) { optional = true; continue }
    if (line.startsWith('#') || line.startsWith('//')) continue
    const field = line.match(/^(\w+):\s*(.+?),?$/)
    if (field && depth === 1) { variant[optional || /^Option</.test(field[2]) ? 'optional' : 'required'].push(field[1]); optional = false }
    depth += (line.match(/\{/g) || []).length - (line.match(/\}/g) || []).length
    if (depth < 1) depth = 1
  }
  return ops
}

// Ops the hosted Worker answers itself before the server (see Worker.ts teamApi), with the fields it accepts there.
// The contract test checks each name still appears in Worker.ts.
const WORKER_OPS = {
  standing_list: { required: ['page'], optional: [] },
  standing: { required: ['assignment', 'control'], optional: [] },
  teammate_sign_ins: { required: [], optional: [] },
  attention: { required: ['control'], optional: [] },
  connection_learning: { required: ['control'], optional: [] },
  memory_review: { required: ['session', 'command'], optional: [] },
  settings_complete: { required: ['code'], optional: [] },
  model_roles: { required: [], optional: ['roles'] },
  github: { required: [], optional: [] },
  github_disconnect: { required: [], optional: [] },
  conversation_question: { required: ['session', 'command'], optional: [] },
  conversation_steer: { required: ['session', 'request', 'after', 'prompt'], optional: [] },
  conversation_promote_now: { required: ['session', 'request', 'after', 'revision'], optional: [] },
  space_question: { required: ['space', 'request', 'command'], optional: [] },
  task_conversation: { required: ['session'], optional: [] },
}

// Fields the hosted Worker takes off a team operation before the server reads it. The contract test checks each line in Worker.ts.
export const WORKER_FIELDS = {
  conversation_send: [['images', "images = operation.op === 'conversation_send' || operation.op === 'conversation_queue' ? await Images.read(operation.images)"]],
  conversation_queue: [['images', "images = operation.op === 'conversation_send' || operation.op === 'conversation_queue' ? await Images.read(operation.images)"]],
  space_send: [['images', "delete (operation as { images?: unknown }).images"]],
  space_task_change: [['images', "(op === 'space_task_change' || op === 'tasks') && (operation as { images?: unknown }).images !== undefined"]],
  tasks: [['images', "(op === 'space_task_change' || op === 'tasks') && (operation as { images?: unknown }).images !== undefined"]],
  // OpenAI beside the host's plan: the owner names the provider, and enters an API key when the host has no relay.
  settings: [['provider', "const { provider = Model.configuration(env).provider } = operation as { provider?: unknown }"]],
  settings_sign_out: [['provider', "const { provider = Model.configuration(env).provider } = operation as { provider?: unknown }"]],
  settings_sign_in: [['provider', "const { provider = Model.configuration(env).provider } = operation as { provider?: unknown }"], ['key', "keys: Model.keys(env)"]],
}

export function operations() {
  const ops = { ...rustOps(read(BACKEND), 'Operation'), ...WORKER_OPS }
  for (const [op, fields] of Object.entries(WORKER_FIELDS)) ops[op] = { ...ops[op], optional: [...ops[op].optional, ...fields.map(([field]) => field)] }
  return ops
}
export const workerSource = () => read(WORKER)

export function rustFields(source, name, input = false) {
  const fields = { required: [], optional: [] }
  let optional = false
  for (const raw of source.match(new RegExp(`(?:pub )?struct ${name} \\{([^}]*)\\}`))[1].split('\n')) {
    const line = raw.trim(), field = line.match(/^(?:pub(?:\([^)]*\))? )?(\w+):/)
    if (line.startsWith('#[serde(default')) optional = true
    else if (field) { fields[optional || input && line.includes(': Option<') ? 'optional' : 'required'].push(field[1]); optional = false }
  }
  return fields
}

const recovery = read('crates/core/harness/src/conversation/recovery.rs')
const branchCommand = rustFields(read('crates/core/harness/src/conversation/branch.rs'), 'BranchCommand', true)
const recoveryCommand = rustFields(recovery, 'RecoveryCommand', true)
const recoveryFile = rustFields(recovery, 'RecoveryFile', true)

function fieldsError(name, spec, value) {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return `${name}: invalid fields`
  const unknown = Object.keys(value).filter(k => !spec.required.includes(k) && !spec.optional.includes(k))
  const missing = spec.required.filter(k => !(k in value))
  if (unknown.length) return `${name}: unknown field ${unknown.join(', ')}`
  if (missing.length) return `${name}: missing field ${missing.join(', ')}`
  return null
}

// The server's answer to a request it cannot parse, or null when the request matches an op.
export function refusal(ops, request) {
  if (!request || typeof request !== 'object' || Array.isArray(request)) return 'Invalid operation or fields'
  const spec = ops[request.op]
  if (!spec) return `Unknown op ${JSON.stringify(request.op)}`
  const { op, ...fields } = request
  const error = fieldsError(op, spec, fields)
  if (error) return error
  if (op === 'conversation_branch') return fieldsError(op, branchCommand, request.command)
  if (op === 'conversation_recovery') {
    const issue = fieldsError(op, recoveryCommand, request.command)
    if (issue) return issue
    const { attachments, artifacts } = request.command
    if (!Array.isArray(attachments) || !Array.isArray(artifacts)) return 'Invalid recovery references'
    for (const file of artifacts) {
      const problem = fieldsError(op, recoveryFile, file)
      if (problem) return problem
    }
  }
  if (request.op === 'member_clock') return refusal(clockCommands, request.command)
  if (request.op === 'conversation_queue') return refusal(queueCommands, request.command)
  if (request.op === 'standing') return refusal(reportControls, request.control)
  if (request.op === 'space_writer') return refusal(writerCommands, request.command)
  if (request.op === 'attention') return refusal(controls, request.control)
  return null
}

const clockCommands = rustOps(read('crates/core/harness/src/records/store/clock.rs'), 'Command')
const queueCommands = rustOps(read('crates/core/harness/src/conversation/queue.rs'), 'QueueCommand')
const reportControls = rustOps(read('crates/runtime/team/src/api/team/standing.rs'), 'Control')
const writerCommands = rustOps(read(BACKEND), 'SpaceWriter')
const controls = rustOps(read('crates/runtime/team/src/api/team/attention.rs'), 'Control')
