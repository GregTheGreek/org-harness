import type * as Contracts from '../../../output/cloudflare-sdk/Contracts.js'

export type Limits = {
  page_items: number
  request_bytes: number
  result_bytes: number
  state_bytes: number
  tool_output_tokens: number
}

type Exports = {
  execute(): void
  history_execute(): void
  hand_execute(): void
  chat_execute(): void
  desk_execute(): void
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

export function create(options: create.Options): create.ReturnType {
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

  return {
    execute(command) {
      const encoded = encoder.encode(JSON.stringify(command))
      if (encoded.byteLength > options.limits.request_bytes) throw new Error('organization request exceeds host policy')
      const request = encoder.encode(JSON.stringify({
        command,
        ...(options.review ? { provider: options.review.provider } : {}),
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
      if (options.alarm) exports.alarm_execute()
      else if (options.review) exports.review_execute()
      else if (options.chat) exports.chat_execute()
      else if (options.desk) exports.desk_execute()
      else if (options.hand) exports.hand_execute()
      else if (options.history) exports.history_execute()
      else exports.execute()
      const length = exports.output_length()
      if (length > options.limits.result_bytes) throw new Error('organization response exceeds host policy')
      const reply = JSON.parse(decoder.decode(new Uint8Array(exports.memory.buffer, exports.output(), length))) as Reply
      if (reply.status === 'error') throw new Error(reply.message)
      if (reply.status !== 'ok') throw new Error('invalid organization response')
      return reply.value
    },
  }
}

export declare namespace create {
  type Options = { alarm?: boolean; review?: { provider: Contracts.ModelProvider }; chat?: boolean; desk?: boolean; hand?: boolean; history?: boolean; limits: Limits; module: WebAssembly.Module; sql: Contracts.SqlHost }
  type ReturnType = { execute(command: unknown): unknown }
}
