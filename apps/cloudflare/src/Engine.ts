import { Sql } from 'nanocode-ts/cloudflare/session'
import type { Contracts } from 'nanocode-ts'

export type Limits = {
  page_items: number
  request_bytes: number
  result_bytes: number
  state_bytes: number
  tool_output_tokens: number
}

type Exports = {
  execute(): void
  github_execute(): void
  history_execute(): void
  hand_execute(): void
  chat_execute(): void
  team_execute(): void
  review_execute(): void
  alarm_execute(): void
  initialize(): void
  input(length: number): number
  memory: WebAssembly.Memory
  output(): number
  output_length(): number
}

type SqlRequest = {
  operation: string
  statements: Contracts.Statement[]
}

type Reply = { status: 'ok'; value: unknown } | { status: 'error'; message: string }

const endpoints = ['alarm', 'chat', 'team', 'github', 'hand', 'history'] as const
type Endpoint = typeof endpoints[number] | 'organization' | { review: Contracts.ModelProvider }

export function create(options: create.Options): create.ReturnType {
  const selected: Endpoint[] = endpoints.filter(name => options[name])
  if (options.review) selected.push({ review: options.review.provider })
  if (selected.length > 1) throw new Error('Select one organization WASM endpoint')
  return open(options, selected[0] ?? 'organization')
}

export declare namespace create {
  type Options = Partial<Record<typeof endpoints[number], boolean>> & {
    review?: { provider: Contracts.ModelProvider }
    limits: Limits
    module: WebAssembly.Module
    sql: Contracts.SqlHost
  }
  type ReturnType = { execute(command: unknown): unknown }
}

export function bind(options: bind.Options, endpoint: Endpoint) {
  const { storage } = options
  const sql = Sql.create(storage, { valueLimit: options.sqlValueBytes })
  const config = { module: options.module, limits: { ...options.limits }, sql }
  let engine: create.ReturnType | undefined
  const execute = (command: unknown, commit?: (result: unknown) => void) => {
    try {
      const current = engine ??= open(config, endpoint)
      return storage.transactionSync(() => {
        const result = current.execute(command)
        commit?.(result)
        return result
      })
    } catch (error) {
      engine = undefined
      throw error
    }
  }
  return { sql, execute }
}

export declare namespace bind {
  type Options = {
    limits: Limits
    module: WebAssembly.Module
    sqlValueBytes: number
    storage: DurableObjectStorage
  }
}

function open(options: Pick<create.Options, 'module' | 'limits' | 'sql'>, endpoint: Endpoint): create.ReturnType {
  for (const [name, value] of Object.entries(options.limits)) {
    if (!Number.isSafeInteger(value) || value <= 0 || value > 0xffff_ffff)
      throw new Error(`invalid ${name} policy`)
  }
  const encoder = new TextEncoder()
  const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: false })
  let sqlReply: Uint8Array | undefined
  let exports: Exports
  const instance = new WebAssembly.Instance(options.module, {
    organization: {
      clock(monotonic: number) {
        return monotonic ? performance.now() : Date.now()
      },
      random(pointer: number, length: number) {
        crypto.getRandomValues(new Uint8Array(exports.memory.buffer, pointer, length))
      },
      sql_call(pointer: number, length: number) {
        if (sqlReply) throw new Error('unconsumed SQL response')
        try {
          const request = JSON.parse(decoder.decode(new Uint8Array(exports.memory.buffer, pointer, length))) as SqlRequest
          const rows = options.sql.transaction('store', request.operation, request.statements)
          if (rows instanceof Promise) throw new Error('organization SQL must be synchronous')
          const encoded = rows.map((set) => set.map((row) => row.map((cell) => {
            if (cell === null || typeof cell === 'string') return cell
            if (typeof cell === 'number' && Number.isSafeInteger(cell)) return String(cell)
            throw new Error('unsupported or imprecise organization SQL value')
          })))
          sqlReply = encoder.encode(JSON.stringify({ status: 'ok', rows: encoded }))
        } catch (error) {
          sqlReply = encoder.encode(JSON.stringify({ status: 'error', message: String(error) }))
        }
        return sqlReply.byteLength
      },
      sql_read(pointer: number, length: number) {
        if (!sqlReply || sqlReply.byteLength !== length) throw new Error('invalid SQL response read')
        new Uint8Array(exports.memory.buffer, pointer, length).set(sqlReply)
        sqlReply = undefined
      },
    },
  })
  exports = instance.exports as unknown as Exports
  exports.initialize()
  const name = typeof endpoint === 'object' ? 'review' : endpoint
  const run = name === 'organization' ? exports.execute : exports[`${name}_execute` as const]

  return {
    execute(command) {
      const encoded = encoder.encode(JSON.stringify(command))
      if (encoded.byteLength > options.limits.request_bytes) throw new Error('organization request exceeds host policy')
      const request = encoder.encode(JSON.stringify({
        command,
        ...(typeof endpoint === 'object' ? { provider: endpoint.review } : {}),
        limits: {
          page_items: options.limits.page_items,
          result_bytes: options.limits.result_bytes,
          state_bytes: options.limits.state_bytes,
          tool_output_tokens: options.limits.tool_output_tokens,
        },
      }))
      if (request.byteLength > 0xffff_ffff) throw new Error('organization request exceeds the WASM32 ABI')
      const pointer = exports.input(request.byteLength)
      new Uint8Array(exports.memory.buffer, pointer, request.byteLength).set(request)
      run()
      const length = exports.output_length()
      if (length > options.limits.result_bytes) throw new Error('organization response exceeds host policy')
      const reply = JSON.parse(decoder.decode(new Uint8Array(exports.memory.buffer, exports.output(), length))) as Reply
      if (reply.status === 'error') throw new Error(reply.message)
      if (reply.status !== 'ok') throw new Error('invalid organization response')
      return reply.value
    },
  }
}
