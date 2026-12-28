import * as Api from './Api.ts'
import type * as Session from './Session.ts'

export type Command =
  | { op: 'read' }
  | { op: 'new_session'; choice: string; previous: string | null }
  | { op: 'review_session'; session: string; choice: string; previous: string | null }
  | { op: 'create_session'; session: string; choice: string; previous: string | null; digest: string }
  | { op: 'open_session'; session: string; digest: string }
  | { op: 'create_space'; revision: number; id: string; name: string; goal: string }
  | { op: 'space_member'; revision: number; id: string; principal: string; role: 'contributor' | 'viewer' | null }
  | { op: 'archive_space'; revision: number; id: string; archived: boolean }

export type Choice = { id: string; label: string; execution: { provider: string; model: string }; context: unknown }
export type Open = { binding: { session: string; context: { scope: Session.Scope } }; execution: { provider: string; model: string } }

export function create<E, Principal>(options: create.Options<E, Principal>) {
  return Api.create<E, Principal, Command>({
    authenticate: options.authenticate,
    requestBytes: options.requestBytes,
    async target(principal, request, env) {
      const target = await options.target(principal, request, env)
      if (!target) return null
      return { async control(command) {
        const value = await target.organization.execute({ op: 'workspace', scope: target.scope, choices: target.choices, command })
        const result = value as { open?: Open }
        if (!result.open) return value
        const url = new URL(await target.open(result.open), request.url)
        if (url.origin !== new URL(request.url).origin || url.username || url.password || url.search || url.hash)
          throw new Error('Conversation route must remain on the authenticated host')
        return { url: url.pathname }
      } }
    },
  })
}

export declare namespace create {
  type Options<E, Principal> = {
    authenticate(request: Request, env: E): Principal | null | Promise<Principal | null>
    requestBytes(env: E): number
    target(principal: Principal, request: Request, env: E): Target | null | Promise<Target | null>
  }
  type Target = {
    organization: Session.Organization
    scope: Session.Scope
    choices: Choice[]
    open(session: Open): Promise<string>
  }
}
