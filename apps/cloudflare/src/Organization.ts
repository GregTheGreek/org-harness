import { DurableObject } from 'cloudflare:workers'
import * as Engine from './Engine.ts'

export function create<E>(options: create.Options<E>) {
  return class Organization extends DurableObject<E> {
    #cached: { policy: string; organization: Engine.create.ReturnType; desk: Engine.create.ReturnType } | undefined

    #engines() {
      const limits = options.limits(this.env)
      const sqlValueBytes = options.sqlValueBytes(this.env)
      const policy = JSON.stringify([limits, sqlValueBytes])
      if (this.#cached?.policy !== policy) {
        const config = { module: options.module, storage: this.ctx.storage, limits, sqlValueBytes }
        this.#cached = {
          policy,
          organization: Engine.bind(config, 'organization'),
          desk: Engine.bind(config, 'desk'),
        }
      }
      return this.#cached
    }

    execute(command: unknown): unknown {
      return this.#engines().organization.execute(command)
    }

    desk(command: { policy: unknown; principal: string; automatic?: string; request: { kind: string; [field: string]: unknown } }): unknown {
      return this.#engines().desk.execute(command)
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
