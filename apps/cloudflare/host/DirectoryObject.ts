import { DurableObject } from 'cloudflare:workers'
import * as Host from './Host.ts'
import type { Admitted, Env, Member } from './Host.ts'

type TaskPass =
  | { state: 'start'; task: Admitted; next_due_ms: number }
  | { state: 'settle'; task: Admitted }
  | { state: 'waiting'; next_due_ms: number }
  | { state: 'idle'; next_due_ms: number | null }
type DirectoryTask = { task: Admitted; session: string; started_ms: number } & ({ state: 'waiting' } | { state: 'settling'; error: string })

export class DirectoryObject extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env)
    ctx.storage.sql.exec('CREATE TABLE IF NOT EXISTS members (email TEXT PRIMARY KEY, principal TEXT NOT NULL UNIQUE, project TEXT NOT NULL)')
  }
  /** Returns the member for a verified email. The configured owner email is admitted on first use. */
  member(email: string): Member | null {
    if (email !== this.env.OWNER_EMAIL.toLowerCase()) return null
    const sql = this.ctx.storage.sql
    const found = sql.exec('SELECT principal, project FROM members WHERE email = ?', email).toArray()[0] as Member | undefined
    if (found) return found
    sql.exec('INSERT INTO members (email, principal, project) VALUES (?, ?, ?)', email, 'owner', this.env.OWNER_PROJECT)
    return { principal: 'owner', project: this.env.OWNER_PROJECT }
  }
  async wake(): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.getAlarm(), soon = Date.now() + 1_000
      if (current === null || current > soon) await transaction.setAlarm(soon)
    })
  }
  async taskActive(): Promise<string | null> {
    const legacy = await this.ctx.storage.get<DirectoryTask>('taskRun')
    if (legacy) return legacy.session
    return await this.#desk({ kind: 'task_active' }) as string | null
  }
  async taskDone(session: string, request: string): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      const legacy = await transaction.get<DirectoryTask>('taskRun')
      if (legacy?.session === session && legacy.task.request === request) await transaction.delete('taskRun')
      await transaction.setAlarm(Date.now())
    })
  }
  async #desk(request: unknown) {
    const reply = await Host.organization(this.env).desk({ policy: Host.deskPolicy(this.env), principal: Host.taskMember, automatic: Host.taskMember, request })
    if (!('ok' in reply)) throw new Error('Task schedule unavailable')
    return reply.ok
  }
  async #tasks(retry: number): Promise<number | null> {
    const legacy = await this.ctx.storage.get<DirectoryTask>('taskRun')
    if (legacy?.state === 'settling') {
      await Host.session(this.env, legacy.task.binding.session).settleTask(legacy.task, legacy.error)
      return retry
    }
    const pass = await this.#desk({ kind: 'task_pass', stale_ms: Host.taskStaleMs }) as TaskPass
    if (pass.state === 'idle' || pass.state === 'waiting') return pass.next_due_ms
    const task = pass.task, stub = Host.session(this.env, task.binding.session)
    if (pass.state === 'settle') {
      await stub.settleTask(task, Host.taskUnconfirmed)
      return retry
    }
    if (pass.state !== 'start') throw new Error('Unknown task admission')
    try {
      const organization = Host.organization(this.env)
      const owner = Host.owner(this.env)
      await organization.execute({ op: 'initialize', owner })
      await organization.execute({ op: 'attach_task', scope: owner, task: task.binding.context.task })
      await stub.provision({ binding: task.binding, provider: this.env.MODEL_PROVIDER, model: this.env.MODEL })
      await stub.startTask(task)
      return pass.next_due_ms
    } catch {
      await stub.settleTask(task, Host.taskUnconfirmed)
      return retry
    }
  }
  override async alarm(): Promise<void> {
    const retry = Date.now() + Host.taskRetryMs
    await this.ctx.storage.setAlarm(retry)
    const next = await this.#tasks(retry)
    await this.ctx.storage.transaction(async transaction => {
      await transaction.delete('taskDue')
      const current = await transaction.getAlarm()
      if (current !== retry && current !== null && (next === null || current <= next)) return
      if (next === null) await transaction.deleteAlarm()
      else await transaction.setAlarm(next)
    })
  }
}
