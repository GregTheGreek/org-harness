import { DurableObject } from 'cloudflare:workers'
import * as SourceTurn from './SourceTurn.ts'
import * as Attention from './Attention.ts'
import * as Machine from './Machine.ts'
import * as MachineBoxd from './MachineBoxd.ts'
import * as Host from './Host.ts'
import * as Decision from './Decision.ts'
import type * as Model from './Model.ts'
import type { Admitted, Env, Member } from './Host.ts'

type TaskPass =
  | { state: 'start'; task: Admitted; next_due_ms: number }
  | { state: 'settle'; task: Admitted }
  | { state: 'waiting'; next_due_ms: number }
  | { state: 'idle'; next_due_ms: number | null }
type DirectoryTask = { task: Admitted; session: string; started_ms: number } & ({ state: 'waiting' } | { state: 'settling'; error: string })

/** An attach still in progress. One older than two minutes was cut off, and release settles it. */
const attaching = (record: Machine.Record) => (record.state === 'Waking' || record.state === 'Attaching') && Date.now() - record.changed_at_ms < 120_000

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
  // Sign-in days: the first and last UTC day a configured teammate passed Access, and the day recording began.
  // Nothing else about a visit is kept: no time of day, page, operation, address or device.
  #signIns() {
    const sql = this.ctx.storage.sql
    sql.exec('CREATE TABLE IF NOT EXISTS sign_ins (email TEXT PRIMARY KEY, first_day TEXT NOT NULL, last_day TEXT NOT NULL)')
    sql.exec('CREATE TABLE IF NOT EXISTS sign_ins_since (day TEXT NOT NULL)')
    sql.exec('INSERT INTO sign_ins_since (day) SELECT ? WHERE NOT EXISTS (SELECT 1 FROM sign_ins_since)', new Date().toISOString().slice(0, 10))
    return sql
  }
  signedIn(email: string): void {
    const day = new Date().toISOString().slice(0, 10)
    this.#signIns().exec('INSERT INTO sign_ins (email, first_day, last_day) VALUES (?, ?, ?) ON CONFLICT (email) DO UPDATE SET last_day = excluded.last_day', email, day, day)
  }
  signIns(): { since: string; days: Record<string, { first: string; last: string }> } {
    const sql = this.#signIns()
    const days: Record<string, { first: string; last: string }> = {}
    for (const row of sql.exec<{ email: string; first_day: string; last_day: string }>('SELECT email, first_day, last_day FROM sign_ins'))
      days[row.email] = { first: row.first_day, last: row.last_day }
    return { since: sql.exec<{ day: string }>('SELECT day FROM sign_ins_since').one().day, days }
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
    const pass = await this.#desk({ kind: 'task_pass', stale_ms: Host.taskStaleMs, quota: this.env.TASK_QUOTA }) as TaskPass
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
  /** The owner's model choice for each role. Unset roles use defaults. */
  async modelRoles(): Promise<Partial<Model.Roles>> {
    return await this.ctx.storage.get<Partial<Model.Roles>>('modelRoles') ?? {}
  }
  async setModelRoles(roles: Model.Roles): Promise<void> {
    await this.ctx.storage.put('modelRoles', roles)
  }
  /** Runs one first pass over a space message on the decision model. */
  async decide(pass: Decision.Pass): Promise<string> {
    return Decision.run(this.ctx.storage, this.env, pass)
  }
  async learn(principal: string, control: unknown) {
    const command = SourceTurn.bind(this.env, 'connection_learning', principal)
    const op = (control as { op?: unknown } | null)?.op
    if (op !== 'read') await this.ctx.storage.put('learningDefault', 'explicit')
    const reply = await command({ op: 'control', control })
    const result = await SourceTurn.run(this.ctx.storage, this.env, command, reply)
    if (op === 'read') return await this.#learnByDefault(principal, result) ?? result
    return result
  }
  /** Each member's one connection sample starts by default at their first read once a source is configured, on the first
   * available account of the owner's catalog. It runs once; a refused start, such as an account the member cannot read,
   * is not retried. Any other control through the API replaces the default. */
  async #learnByDefault(principal: string, current: SourceTurn.Reply) {
    if (await this.ctx.storage.get('learningDefault') || (current as { status?: unknown }).status !== 'idle') return null
    const recorded = await Attention.catalog(this.env).catch(() => null)
    const account = recorded?.status === 'recorded' && recorded.accounts?.find(entry => entry.status === 'available')
    if (!account) return null
    await this.ctx.storage.put('learningDefault', 'on')
    try {
      const command = SourceTurn.bind(this.env, 'connection_learning', principal)
      const reply = await command({ op: 'control', control: { op: 'start', revision: (current as { revision: number }).revision, pin: recorded.pin,
        account: account.id, configuration: account.configuration, policy: Host.learningPolicy } })
      return await SourceTurn.run(this.ctx.storage, this.env, command, reply)
    } catch { return null }
  }
  async attention(control: unknown) {
    await Attention.remember(this.ctx.storage, control)
    return Attention.control(this.ctx.storage, this.env, control)
  }
  // The development machine. Only the `machine/<organization>` object holds its state.
  #machine() {
    const settings = Host.devMachine(this.env)
    if (!settings) throw new Error('The development hand is not configured.')
    const { leaseMs, idleMs, apiKey, ...where } = settings
    const timeoutMs = Host.handPolicy.machine_timeout_ms
    return { leaseMs, idleMs, lifecycle: Machine.create({ storage: this.ctx.storage, machine: MachineBoxd.create({ ...where, apiKey, timeoutMs, wakeMs: timeoutMs }) }) }
  }
  #hand(session: string): Machine.Hand {
    const stub = Host.session(this.env, session)
    return { issue: expires => stub.handIssue(expires), ready: () => stub.handReady(), revoke: () => stub.handRevoke() }
  }
  /** The owner's explicit attach. It holds the machine until revoke, so it clears any idle release. */
  async machineAttach(session: string, url: string) {
    await this.ctx.storage.delete('machineIdle')
    return this.#attach(session, url)
  }
  async #attach(session: string, url: string) {
    const { leaseMs, lifecycle } = this.#machine()
    return lifecycle.attach({ session, url, hand: this.#hand(session), expiresAtMs: Date.now() + leaseMs,
      maxFrameBytes: Host.limits.state_bytes, timeoutMs: Host.handPolicy.timeout_ms, waitMs: Host.handPolicy.attach_wait_ms })
  }
  async machineView() {
    const { lifecycle } = this.#machine()
    const current = await lifecycle.read()
    return lifecycle.view(current.session ? this.#hand(current.session) : undefined)
  }
  async machineRelease() {
    const { lifecycle } = this.#machine()
    const current = await lifecycle.read()
    return lifecycle.release(current.session ? this.#hand(current.session) : null)
  }
  /**
   * Attaches the machine to a session whose turn needs it, and releases it after the idle period. An automatic attachment
   * moves to another session only while its own session runs no turn; a waking or attaching machine is left alone.
   */
  async machineAuto(session: string, url: string): Promise<Machine.Record> {
    const { idleMs, lifecycle } = this.#machine()
    let current = await lifecycle.view(undefined)
    const automatic = !!await this.ctx.storage.get('machineIdle')
    if (current.state === 'Attached' && current.session === session && await this.#hand(session).ready().catch(() => false)) {
      await this.machineTouch(session)
      return current
    }
    if (attaching(current)) return current
    // An explicit attach holds the machine until the owner revokes it.
    if (current.state === 'Attached' && current.session !== session && (!automatic || await Host.session(this.env, current.session!).handBusy())) return current
    if (current.state !== 'Hibernated') {
      current = await lifecycle.release(current.session ? this.#hand(current.session) : null)
      if (current.state !== 'Hibernated') return current
    }
    await this.#idle(idleMs)
    return this.#attach(session, url)
  }
  /** Restarts the idle period when a turn in the session holding an automatic attachment ends. */
  async machineTouch(session: string): Promise<void> {
    const idle = await this.ctx.storage.get<{ ms: number }>('machineIdle')
    if (idle && (await this.ctx.storage.get<Machine.Record>('machine'))?.session === session) await this.#idle(idle.ms)
  }
  async #idle(ms: number) {
    const until = Date.now() + ms
    await this.ctx.storage.put('machineIdle', { ms, until })
    await this.ctx.storage.setAlarm(until)
  }
  /** Releases an idle automatic attachment. A failed release is retried after another idle period; it never resends a lost call. */
  async #idleAlarm(idle: { ms: number; until: number }) {
    if (Date.now() < idle.until) return this.ctx.storage.setAlarm(idle.until)
    const { lifecycle } = this.#machine()
    const current = await lifecycle.read()
    if (attaching(current) || current.state === 'Attached' && current.session && await Host.session(this.env, current.session).handBusy()) return this.#idle(idle.ms)
    const released = current.state === 'Hibernated' ? current
      : await lifecycle.release(current.session ? this.#hand(current.session) : null).catch(error => {
        console.error('idle machine release failed:', error instanceof Error ? error.message.slice(0, 200) : 'error')
        return null
      })
    if (released?.state !== 'Hibernated') return this.#idle(idle.ms)
    if ((await this.ctx.storage.get<{ until: number }>('machineIdle'))?.until === idle.until) await this.ctx.storage.delete('machineIdle')
  }
  /** Whether a hand connection for this session may reach its session object. */
  async machineExpects(session: string): Promise<boolean> {
    const current = await this.ctx.storage.get<Machine.Record>('machine')
    return current?.session === session && (current.state === 'Attaching' || current.state === 'Attached')
  }
  async attentionByDefault() {
    return Attention.byDefault(this.ctx.storage, this.env)
  }
  override async alarm(): Promise<void> {
    // Only the `machine/<organization>` object stores machineIdle, and it runs no attention or tasks.
    const idle = await this.ctx.storage.get<{ ms: number; until: number }>('machineIdle')
    if (idle) return this.#idleAlarm(idle)
    if (await this.ctx.storage.get('attention')) return Attention.alarm(this.ctx.storage, this.env)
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
