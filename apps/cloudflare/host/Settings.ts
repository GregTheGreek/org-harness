import type * as Plans from '../../../.deps/nanocode-ts/src/plans/Plans.ts'
import type * as PlanTransport from './PlanTransport.ts'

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
  const { input, provider } = options
  if (!input || typeof input !== 'object' || Array.isArray(input)) throw new Error('Invalid settings command')
  const command = input as Record<string, unknown>
  const op = command.op
  const fields = op === 'settings_complete' ? ['op', 'code'] : ['op']
  if (Object.keys(command).some(key => !fields.includes(key))) throw new Error('Invalid settings fields')
  if (typeof op !== 'string' || !['settings', 'settings_sign_in', 'settings_sign_out', 'settings_complete'].includes(op)) throw new Error('Unsupported settings command')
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
    : 'All members and task turns use the connected ChatGPT plan through the configured relay.'
  return {
    backend: provider, provider, subscription_selected: true,
    account: { state, signed_in: uncertain ? null : state === 'authenticated' },
    credential_file: 'Sealed plan vault on this host', warning, sign_in: signIn,
    chat_waiting: state !== 'authenticated', chat_error: error,
  }
}

export declare namespace control {
  type Options = { readonly input: unknown; readonly provider: PlanTransport.Route['provider'] }
}
