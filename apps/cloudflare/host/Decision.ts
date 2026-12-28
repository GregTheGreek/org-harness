import * as Native from 'nanocode-ts/cloudflare/session'
import agentModule from './agent.wasm'
import * as FirstPass from '../src/FirstPass.ts'
import * as Host from './Host.ts'
import * as Model from './Model.ts'

/** One first pass: a single tool-free request to the decision model, with a small prompt and output cap. */
export type Pass = { prompt: string; instructions: string; model: string }

const passBytes = 64_000
const passTokens = 1024
const passTimeoutMs = 60_000

/** Returns the decision model's answer text, or an empty answer when the pass fails. */
export async function run(storage: DurableObjectStorage, env: Host.Env, pass: Pass): Promise<string> {
  const signal = AbortSignal.timeout(passTimeoutMs)
  const check = async () => { signal.throwIfAborted() }
  const send = Model.dispatch(env)
  const configuration = Model.configuration(env, { provider: Model.providerOf(pass.model), model: pass.model }, passTokens)
  try {
    return await FirstPass.run({
      module: agentModule, sql: Native.Sql.create(storage, { valueLimit: Host.sqlValueBytes }),
      configuration, instructions: { project: pass.instructions }, prompt: pass.prompt, signal, check, send,
      charge(bytes) {
        if (bytes > passBytes) throw new Error('First pass budget exceeded')
      },
    })
  } catch (error) {
    console.error('space first pass failed:', error instanceof Error ? error.message.slice(0, 300) : 'error')
    return ''
  }
}
