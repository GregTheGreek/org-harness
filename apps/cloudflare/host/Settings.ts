import type * as Plans from '../../../.deps/nanocode-ts/src/plans/Plans.ts'

const warning = 'Anthropic may not support subscription access through third-party clients, and it can restrict the account.'
const states = new Set(['authenticated', 'signed_out', 'pending', 'expired', 'account_on_hold', 'exchange_uncertain', 'validating'])

export async function control(account: Plans.Account, input: unknown) {
  if (!input || typeof input !== 'object' || Array.isArray(input)) throw new Error('Invalid settings command')
  const command = input as Record<string, unknown>
  const op = command.op
  const fields = op === 'settings_complete' ? ['op', 'code'] : ['op']
  if (Object.keys(command).some(key => !fields.includes(key))) throw new Error('Invalid settings fields')
  if (!['settings', 'settings_sign_in', 'settings_sign_out', 'settings_complete'].includes(String(op))) throw new Error('Unsupported settings command')
  let signIn: Record<string, unknown> = { state: 'idle' }
  try {
    if (op === 'settings_sign_out') await account.signOut({ provider: 'claude' })
    if (op === 'settings_sign_in') {
      const started = await account.signIn({ provider: 'claude' })
      if (started.provider !== 'claude') throw new Error('Unexpected sign-in')
      signIn = { state: 'pending', authorization_url: started.authorization_url, expires_at: started.expires_at }
    }
    if (op === 'settings_complete') {
      if (typeof command.code !== 'string' || !command.code.trim()) throw new Error('Sign-in code required')
      await account.complete({ provider: 'claude', code: command.code.trim() })
    }
  } catch {
    signIn = { state: 'failed', error: 'The plan vault did not confirm the operation. Inspect status before retrying.' }
  }
  let state = 'unavailable'
  try {
    const reported = (await account.status()).claude.state
    if (states.has(reported)) state = reported
  } catch {}
  const uncertain = ['unavailable', 'exchange_uncertain', 'validating'].includes(state)
  const error = uncertain ? 'The plan vault cannot confirm sign-in. Inspect its state before starting another sign-in.' : null
  return {
    backend: 'claude', provider: 'claude', subscription_selected: true,
    account: { state, signed_in: uncertain ? null : state === 'authenticated' },
    credential_file: 'Sealed plan vault on this host', warning, sign_in: signIn,
    chat_waiting: state !== 'authenticated', chat_error: error,
  }
}
