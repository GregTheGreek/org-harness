import wasm from './organization.wasm'
import * as Organization from '../src/Organization.ts'

const limits = { page_items: 10, request_bytes: 100_000, result_bytes: 100_000, state_bytes: 1_000_000, tool_output_tokens: 4096 }
export const OrganizationObject = Organization.create({ module: wasm, limits: () => limits, sqlValueBytes: () => 2_097_152 })
let smallResponseBytes = 200
export const SmallObject = Organization.create({ module: wasm, limits: () => ({ ...limits, result_bytes: smallResponseBytes }), sqlValueBytes: () => 2_097_152 })

export default {
  async fetch(request: Request, env: { ORGANIZATIONS: DurableObjectNamespace; SMALL: DurableObjectNamespace }): Promise<Response> {
    const url = new URL(request.url)
    smallResponseBytes = Number(url.searchParams.get('response') ?? 200)
    const namespace = url.searchParams.has('small') ? env.SMALL : env.ORGANIZATIONS
    const stub = namespace.get(namespace.idFromName(url.pathname)) as unknown as { execute(command: unknown): Promise<unknown>; team(command: unknown): Promise<unknown>; fetch(request: Request): Promise<Response> }
    if (request.method === 'GET') return stub.fetch(request)
    try {
      const command = await request.json()
      return Response.json({ value: url.searchParams.has('team') ? await stub.team(command) : await stub.execute(command) })
    } catch (error) {
      return Response.json({ error: String(error) }, { status: 400 })
    }
  },
}
