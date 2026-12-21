import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Engine from './Engine.ts'
import type { Organization } from './Session.ts'

export function create(options: create.Options): create.ReturnType {
  const engine = Engine.create({ ...options, history: true, sql: Sql.create(options.storage, { valueLimit: options.sqlValueBytes }) })
  const execute = (command: unknown) => options.storage.transactionSync(() => engine.execute(command))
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
  type Options = {
    limits: Engine.Limits
    module: WebAssembly.Module
    organization: Organization
    sqlValueBytes: number
    storage: DurableObjectStorage
  }
  type ReturnType = {
    bind(binding: unknown): Promise<void>
    read(read: unknown): Promise<{ success: boolean; output: unknown }>
  }
}
