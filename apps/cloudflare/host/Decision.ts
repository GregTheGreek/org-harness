import * as Native from 'nanocode-ts/cloudflare/session'
import agentModule from './agent.wasm'
import * as Turn from '../src/Turn.ts'
import * as Host from './Host.ts'
import * as Model from './Model.ts'

/** One first pass: a single tool-free request to the decision model, with a small prompt and output cap. */
export type Pass = { prompt: string; instructions: string; model: string }

const passBytes = 64_000
const passTokens = 1024
const passTimeoutMs = 60_000

// Codex plans accept only time-ordered (UUIDv7) session IDs.
function uuidv7() {
  const bytes = crypto.getRandomValues(new Uint8Array(16))
  let now = Date.now()
  for (let i = 5; i >= 0; i--) { bytes[i] = now % 256; now = Math.floor(now / 256) }
  bytes[6] = (bytes[6]! & 0x0f) | 0x70
  bytes[8] = (bytes[8]! & 0x3f) | 0x80
  const hex = [...bytes].map(byte => byte.toString(16).padStart(2, '0')).join('')
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`
}

/** Returns the decision model's answer text, or an empty answer when the pass fails. */
export async function run(storage: DurableObjectStorage, env: Host.Env, pass: Pass): Promise<string> {
  const attempt = uuidv7()
  const signal = AbortSignal.timeout(passTimeoutMs)
  const check = async () => { signal.throwIfAborted() }
  const send = Model.dispatch(env)
  const configuration = Model.configuration(env, { provider: env.MODEL_PROVIDER, model: pass.model }, passTokens)
  let requests = 0
  try {
    const report = await Native.run({
      module: agentModule, sql: Native.Sql.create(storage, { valueLimit: Host.sqlValueBytes }),
      session: attempt, request: attempt, metadata: {}, recover: null, prompt: pass.prompt, signal, check,
      configuration: { ...Turn.configuration({ scope: attempt, session_id: attempt, ...configuration }, attempt), tools: [] },
      runtime: {
        instructions: pass.instructions,
        tools: { call: async () => { throw new Error('No first pass tools') } },
        dispatch: Turn.dispatch({ send, signal, check, charge: bytes => {
          // One request per pass, of bounded size.
          if (++requests > 1 || bytes > passBytes) throw new Error('First pass budget exceeded')
        } }),
      },
    })
    return report.ok ? report.ok.message ?? '' : ''
  } catch (error) {
    console.error('space first pass failed:', error instanceof Error ? error.message.slice(0, 300) : 'error')
    return ''
  }
}
