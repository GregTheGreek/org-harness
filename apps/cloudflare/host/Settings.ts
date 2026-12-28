import type { Plans } from 'nanocode-ts/plans'
import * as Body from '../src/Body.ts'
import type * as Model from './Model.ts'
import * as PlanTransport from './PlanTransport.ts'

type SignIn =
  | { state: 'idle' }
  | { state: 'failed'; error: string }
  | { state: 'pending'; authorization_url: string; expires_at: number }
  | Extract<Plans.Status['codex'], { state: 'pending' }>

const states = {
  claude: new Set(['authenticated', 'signed_out', 'pending', 'expired', 'account_on_hold', 'exchange_uncertain', 'validating']),
  codex: new Set(['authenticated', 'signed_out', 'pending', 'expired']),
}

export async function control(account: Plans.Account, options: control.Options) {
  const { input, provider, keys } = options
  if (!input || typeof input !== 'object' || Array.isArray(input)) throw new Error('Invalid settings command')
  const command = input as Record<string, unknown>
  const op = command.op
  const fields = ['op', 'provider']
  if (op === 'settings_complete') fields.push('code')
  if (op === 'settings_sign_in' && keys) fields.push('key')
  if (Object.keys(command).some(key => !fields.includes(key)) || (command.provider ?? provider) !== provider) throw new Error('Invalid settings fields')
  if (typeof op !== 'string' || !['settings', 'settings_sign_in', 'settings_sign_out', 'settings_complete'].includes(op)) throw new Error('Unsupported settings command')
  if (keys) return await keyed(keys, op, command.key, options.fetch ?? fetch)
  if (op === 'settings_complete' && provider !== 'claude') throw new Error('Complete device sign-in with the provider and poll settings')
  let signIn: SignIn = { state: 'idle' }
  let device: Plans.Status['codex'] | undefined
  try {
    if (op === 'settings_sign_out') await account.signOut({ provider })
    if (op === 'settings_sign_in') {
      const started = await account.signIn({ provider })
      if (started.provider !== provider) throw new Error('Unexpected sign-in')
      if (started.provider === 'codex') device = started.status
      else signIn = { state: 'pending', authorization_url: started.authorization_url, expires_at: started.expires_at }
    }
    if (op === 'settings_complete' && provider === 'claude') {
      if (typeof command.code !== 'string' || !command.code.trim()) throw new Error('Sign-in code required')
      await account.complete({ provider, code: command.code.trim() })
    }
  } catch {
    signIn = { state: 'failed', error: 'The plan vault did not confirm the operation. Inspect status before retrying.' }
  }
  let state = 'unavailable'
  try {
    if (provider === 'codex') {
      device ??= (await account.status()).codex
      if (states.codex.has(device.state)) state = device.state
      if (device.state === 'pending' && signIn.state !== 'failed') {
        const { verification_url, user_code, expires_at, poll_after_ms } = device
        signIn = { state: 'pending', verification_url, user_code, expires_at, poll_after_ms }
      }
    } else {
      const reported = (await account.status()).claude.state
      if (states.claude.has(reported)) state = reported
    }
  } catch {}
  const uncertain = ['unavailable', 'exchange_uncertain', 'validating'].includes(state)
  const error = uncertain ? 'The plan vault cannot confirm sign-in. Inspect its state before starting another sign-in.' : null
  const warning = provider === 'claude'
    ? 'Anthropic may not support subscription access through third-party clients, and it can restrict the account.'
    : 'OpenAI models use the connected ChatGPT plan through the configured relay.'
  return {
    backend: provider, provider, method: 'plan', subscription_selected: true,
    account: { state, signed_in: uncertain ? null : state === 'authenticated' },
    credential_file: 'Sealed plan vault on this host', warning, sign_in: signIn,
    chat_waiting: state !== 'authenticated', chat_error: error,
  }
}

export declare namespace control {
  type Options = { readonly input: unknown; readonly provider: PlanTransport.Route['provider']; readonly keys?: Model.Keys; readonly fetch?: typeof fetch }
}

/** OpenAI by API key: the owner enters a key, OpenAI confirms it, and the host stores it sealed. The key is never sent back. */
async function keyed(keys: Model.Keys, op: string, key: unknown, send: typeof fetch) {
  if (op === 'settings_complete') throw new Error('An API key connects without a code')
  let signIn: { state: 'idle' } | { state: 'failed'; error: string } = { state: 'idle' }
  if (op === 'settings_sign_out') await keys.write(null, [])
  if (op === 'settings_sign_in') {
    if (typeof key !== 'string' || !/^sk-[!-~]{16,500}$/.test(key.trim())) signIn = { state: 'failed', error: 'Enter an OpenAI API key.' }
    else {
      const checked = await send(PlanTransport.openaiApi + '/models', { headers: { authorization: `Bearer ${key.trim()}` }, redirect: 'manual', signal: AbortSignal.timeout(15000) }).catch(() => null)
      if (!checked?.ok) {
        await checked?.body?.cancel()
        signIn = { state: 'failed', error: checked?.status === 401 || checked?.status === 403 ? 'OpenAI did not accept this key.' : 'OpenAI could not check the key. Try again.' }
      } else {
        const result = await Body.read(checked, { limit: 1_000_000, tooLarge: 'Model list too large', invalid: 'Invalid model list' })
        let data: unknown
        try { if ('text' in result) data = JSON.parse(result.text).data } catch {}
        const models = Array.isArray(data) ? data.map(item => item?.id).filter(PlanTransport.apiModel) : []
        if (models.length) await keys.write(key.trim(), models)
        else signIn = { state: 'failed', error: 'No supported GPT models found.' }
      }
    }
  }
  let state = 'unavailable'
  try { state = (await keys.models()).length ? 'authenticated' : 'signed_out' } catch {}
  const uncertain = state === 'unavailable'
  return {
    backend: 'codex', provider: 'codex', method: 'key', subscription_selected: true,
    account: { state, signed_in: uncertain ? null : state === 'authenticated' }, sign_in: signIn,
    chat_waiting: state !== 'authenticated', chat_error: uncertain ? 'The host cannot read the stored key.' : null,
  }
}
