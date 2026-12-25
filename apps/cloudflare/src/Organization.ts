import { DurableObject } from 'cloudflare:workers'
import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Engine from './Engine.ts'

export function create<E>(options: create.Options<E>) {
  return class Organization extends DurableObject<E> {
    #engine: { policy: string; runtime: Engine.create.ReturnType } | undefined
    #desk: Engine.create.ReturnType | undefined

    execute(command: unknown): unknown {
      const limits = options.limits(this.env)
      const valueLimit = options.sqlValueBytes(this.env)
      const policy = JSON.stringify([limits, valueLimit])
      try {
        if (this.#engine?.policy !== policy) {
          this.#engine = {
            policy,
            runtime: Engine.create({ limits, module: options.module, sql: Sql.create(this.ctx.storage, { valueLimit }) }),
          }
        }
        const engine = this.#engine.runtime
        return this.ctx.storage.transactionSync(() => engine.execute(command))
      } catch (error) {
        this.#engine = undefined
        throw error
      }
    }

    /** Runs one full-desk operation over this organization's storage. The host has already authenticated `principal`. */
    desk(command: { policy: unknown; principal: string; request: { kind: 'operation'; operation: unknown } | { kind: 'binding'; session: string } }): unknown {
      const limits = options.limits(this.env)
      const valueLimit = options.sqlValueBytes(this.env)
      try {
        this.#desk ??= Engine.create({ desk: true, limits, module: options.module, sql: Sql.create(this.ctx.storage, { valueLimit }) })
        const engine = this.#desk
        return this.ctx.storage.transactionSync(() => engine.execute(command))
      } catch (error) {
        this.#desk = undefined
        throw error
      }
    }

    override fetch(): Promise<Response> {
      return Promise.resolve(new Response('Not found', { status: 404 }))
    }
  }
}

export declare namespace create {
  type Options<E> = {
    limits(env: E): Engine.Limits
    module: WebAssembly.Module
    sqlValueBytes(env: E): number
  }
}
