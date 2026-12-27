import type { Contracts } from 'nanocode-ts'

export type Research = { id: string; background: boolean; prompt: string; instructions: string }

type Receipt = { id: string; state: { status: 'pending' | 'answered' | 'cancelled' | 'failed' } }

export function create() {
  const waiting = new Map<string, Set<(value: Receipt) => void>>()
  return {
    notify(value: unknown) {
      const receipt = value as Partial<Receipt>
      if (receipt.id && receipt.state && receipt.state.status !== 'pending')
        waiting.get(receipt.id)?.forEach(release => release(receipt as Receipt))
    },
    async call(command: (op: string, fields: object) => unknown, name: string, input: unknown, context: Contracts.ToolCallContext, signal: AbortSignal, research: (request: Research) => Promise<unknown>, plan?: (input: unknown) => Promise<unknown>) {
      signal.throwIfAborted()
      const { call_id, session_id, subagent, origin } = context
      const response = command('question_tool', { call: { call_id, session_id, subagent, origin, name, input } }) as Receipt | { await_member: string } | { standing: unknown } | { research: Research }
      if ('research' in response) return research(response.research)
      if ('standing' in response) {
        if (!plan) throw new Error('Standing controls unavailable')
        return plan(response.standing)
      }
      if (!('await_member' in response)) return response
      const id = response.await_member
      const listeners = waiting.get(id) ?? new Set<(value: Receipt) => void>()
      waiting.set(id, listeners)
      return new Promise<Receipt>((resolve, reject) => {
        const clear = () => {
          signal.removeEventListener('abort', abort)
          listeners.delete(release)
          if (!listeners.size) waiting.delete(id)
        }
        const abort = () => { clear(); reject(signal.reason) }
        const release = (value: Receipt) => { clear(); resolve(value) }
        listeners.add(release)
        signal.addEventListener('abort', abort, { once: true })
      })
    },
  }
}
