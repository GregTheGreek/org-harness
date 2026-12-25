import * as Engine from './Engine.ts'
import type { Organization } from './Session.ts'

export function create(options: create.Options): create.ReturnType {
  const { execute } = Engine.bind(options, 'history')
  const authorize = async (command: unknown) => {
    const value = await options.organization.execute(command) as { authorized?: boolean }
    if (value.authorized !== true) throw new Error('history authorization was not confirmed')
  }
  return {
    async bind(binding) {
      execute({ op: 'bind', binding })
    },
    async read(read) {
      const authorization = execute({ op: 'check', read })
      await authorize(authorization)
      const result = execute({ op: 'read', read }) as { success: boolean; output: unknown }
      await authorize(authorization)
      return result
    },
  }
}

export declare namespace create {
  type Options = Engine.bind.Options & {
    organization: Organization
  }
  type ReturnType = {
    bind(binding: unknown): Promise<void>
    read(read: unknown): Promise<{ success: boolean; output: unknown }>
  }
}
