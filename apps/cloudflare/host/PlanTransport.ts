import * as Egress from '../../../.deps/nanocode-ts/src/plans/Egress.ts'
import type * as Plans from '../../../.deps/nanocode-ts/src/plans/Plans.ts'
import type * as Chat from '../src/Chat.ts'

export function create(account: Plans.Account, send: typeof fetch = fetch): Chat.create.Options['dispatch'] {
  return async (request, signal, _timing, beforePhysicalDispatch) => {
    if (request.provider !== 'claude') throw new Error('The plan transport requires the configured Claude backend')
    if (typeof beforePhysicalDispatch !== 'function') throw new Error('Current physical-dispatch authorization required')
    let dispatched = false
    return Egress.send(account, {
      provider: 'claude', endpoint: request.endpoint, method: request.method, headers: request.headers,
      body: new Uint8Array(await new Response(request.body as BodyInit).arrayBuffer()),
    }, {
      signal,
      fetch: async (input, init) => {
        if (dispatched) throw new Error('Automatic plan retry refused: a new native dispatch reservation is required')
        await beforePhysicalDispatch()
        signal.throwIfAborted()
        dispatched = true
        return send(input, init)
      },
    })
  }
}
