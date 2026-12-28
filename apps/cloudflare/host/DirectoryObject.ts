import { DurableObject } from 'cloudflare:workers'
import * as SourceTurn from './SourceTurn.ts'
import * as Attention from './Attention.ts'
import * as SpaceAgent from './SpaceAgent.ts'
import * as Standing from './Standing.ts'
import * as Machine from './Machine.ts'
import * as MachineBoxd from './MachineBoxd.ts'
import * as Host from './Host.ts'
import * as Decision from './Decision.ts'
import * as GitHubPush from './GitHubPush.ts'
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

/** boxd's own hibernate backstop on every copy, behind the host's idle sleep (5 minutes by default). */
const lockdownIdleSeconds = 600

/** One machine of the pool and the task session it belongs to. A machine from before tasks owned machines has none, and the next sweep deletes it. */
type Fork = { id: string; name: string; session?: string }
type Pooled = Fork & { key: string }
type Assigned = { name: string | null; record: Machine.Record }
const asleep: Machine.Record = { state: 'Hibernated', session: null, changed_at_ms: 0, expires_at_ms: null, reason: null }
function summary<T extends Machine.Record>(records: T[]): Machine.Record {
  const { state, session, changed_at_ms, expires_at_ms, reason } = records.find(record => record.state !== 'Hibernated') ?? records[0] ?? asleep
  return { state, session, changed_at_ms, expires_at_ms, reason }
}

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
  /** `origin` is the host's address as the owner's request reached it; task turns reach the development machine through it. */
  async wake(origin?: string): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      if (origin) await transaction.put('hostOrigin', origin)
      const current = await transaction.getAlarm(), soon = Date.now() + 1_000
      if (current === null || current > soon) await transaction.setAlarm(soon)
    })
  }
  async taskActive(): Promise<string | null> {
    const legacy = await this.ctx.storage.get<DirectoryTask>('taskRun')
    if (legacy) return legacy.session
    return await this.#team({ kind: 'task_active' }) as string | null
  }
  async taskDone(session: string, request: string): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      const legacy = await transaction.get<DirectoryTask>('taskRun')
      if (legacy?.session === session && legacy.task.request === request) await transaction.delete('taskRun')
      await transaction.setAlarm(Date.now())
    })
  }
  async #team(request: unknown) {
    const reply = await Host.organization(this.env).team({ policy: Host.teamPolicy(this.env), principal: Host.taskMember, automatic: Host.taskMember, request })
    if (!('ok' in reply)) throw new Error('Task schedule unavailable')
    return reply.ok
  }
  async #tasks(retry: number): Promise<number | null> {
    const legacy = await this.ctx.storage.get<DirectoryTask>('taskRun')
    if (legacy?.state === 'settling') {
      await Host.session(this.env, legacy.task.binding.session).settleTask(legacy.task, legacy.error)
      return retry
    }
    const pass = await this.#team({ kind: 'task_pass', stale_ms: Host.taskStaleMs, quota: this.env.TASK_QUOTA, parallel: Host.taskParallel(this.env) }) as TaskPass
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
      await organization.execute({ op: 'attach_task', scope: task.binding.context.scope, task: task.binding.context.task })
      await stub.provision({ binding: task.binding, provider: this.env.MODEL_PROVIDER, model: this.env.MODEL })
      await stub.startTask(task, await this.ctx.storage.get<string>('hostOrigin'))
      // Another task may start beside this one at once, on its own session and machine.
      return Date.now()
    } catch {
      await stub.settleTask(task, Host.taskUnconfirmed)
      return retry
    }
  }
  /** The owner's model choice for each role. Unset roles use defaults. */
  async modelRoles(personal = false): Promise<Partial<Model.Roles>> {
    const roles = await this.ctx.storage.get<Partial<Model.Roles>>('modelRoles') ?? {}
    const chat = personal && await this.ctx.storage.get<string>('ownerChat')
    return chat ? { ...roles, chat } : roles
  }
  async setModelRoles(roles: Model.Roles): Promise<void> {
    if (!this.env.CHATGPT_RELAY) return this.ctx.storage.put('modelRoles', roles)
    // Preserve the team's chat model while the owner uses their own plan.
    await this.ctx.storage.transaction(async tx => {
      if (roles.chat.startsWith('gpt-')) {
        const shared = await tx.get<Partial<Model.Roles>>('modelRoles')
        await tx.put('ownerChat', roles.chat)
        await tx.put('modelRoles', { ...shared, decision: roles.decision, hand: roles.hand })
      } else {
        await tx.delete('ownerChat')
        await tx.put('modelRoles', roles)
      }
    })
  }
  /** The owner's OpenAI API key, sealed by Model.keys. */
  async openaiKey(): Promise<{ sealed: string; models: string[] } | null> {
    return await this.ctx.storage.get<{ sealed: string; models: string[] }>('openaiKey') ?? null
  }
  async setOpenaiKey(sealed: { sealed: string; models: string[] } | null): Promise<void> {
    if (sealed) await this.ctx.storage.put('openaiKey', sealed)
    else await this.ctx.storage.delete('openaiKey')
  }
  /** Runs one first pass over a space message on the decision model. */
  async decide(pass: Decision.Pass): Promise<string> {
    return Decision.run(this.ctx.storage, this.env, pass)
  }
  async learn(principal: string, control: unknown) {
    const input = control as { op: string; account?: string; configuration?: string; command?: unknown }
    if (input?.op === 'permissions') {
      const accounts: { account: string; configuration: string }[] = []
      if (this.env.ATTENTION_READER && this.env.ATTENTION_READER_TOKEN) {
        const catalog = await Attention.catalog(this.env, principal, false)
        for (const entry of catalog?.accounts ?? []) {
          if (entry.status !== 'available') continue
          const sample = { account: entry.id, configuration: entry.configuration }
          const key = JSON.stringify(sample)
          if (!await this.ctx.storage.get('learned:' + key) && !await this.ctx.storage.get('retain:' + key)) accounts.push(sample)
        }
      }
      return { accounts, items: Host.learningPolicy.items }
    }
    if (input?.op === 'sample') {
      const { account, configuration } = input
      if (!account || !configuration) throw new Error('Choose the exact account and configuration')
      const sample = { account, configuration }
      const command = SourceTurn.bind(this.env, 'connection_learning', principal, sample)
      if ((input.command as { op?: string })?.op === 'retain') {
        const catalog = await Attention.catalog(this.env, principal, false)
        if (!this.env.ATTENTION_READER || !this.env.ATTENTION_READER_TOKEN || !catalog?.accounts?.some(a => a.id === account && a.configuration === configuration && a.status === 'available'))
          throw new Error('Account not available')
        await this.ctx.storage.put('retain:' + JSON.stringify(sample), true)
        await this.learnConnected(principal, true)
        return command({ op: 'control', control: { op: 'read' } })
      }
      if (!['read', 'edit_guide', 'approve_guide', 'discard'].includes((input.command as { op: string }).op)) throw new Error('Invalid sample command')
      return command({ op: 'control', control: input.command })
    }
    const command = SourceTurn.bind(this.env, 'connection_learning', principal)
    return SourceTurn.run(this.ctx.storage, this.env, command, await command({ op: 'control', control }))
  }
  async learnConnected(principal: string, changed = false) {
    const storage = this.ctx.storage
    const last = await storage.get<number>('learningChecked')
    if (!changed && last !== undefined && Date.now() - last < Host.attentionRecheckMs) return
    const catalog = await Attention.catalog(this.env, principal, false)
    if (catalog?.status !== 'recorded') return
    await storage.put('learningChecked', Date.now())
    for (const entry of catalog.accounts ?? []) {
      if (entry.status !== 'available') continue
      const sample = { account: entry.id, configuration: entry.configuration }
      const key = JSON.stringify(sample)
      if (await storage.get('learned:' + key)) continue
      const consented = this.env.ATTENTION_READER && await storage.get('retain:' + key)
      if (!consented && !this.env.GITHUB_ISSUES) continue
      const policy = consented ? { ...Host.learningPolicy, provider: 'feed', retain_private_session: true } : Host.learningPolicy
      const command = SourceTurn.bind(this.env, 'connection_learning', principal, sample)
      try {
        const state = await command({ op: 'control', control: { op: 'read' } })
        if (state.status !== 'idle' && state.status !== 'quiet' && state.status !== 'review') continue
        const reply = state.status === 'idle'
          ? await SourceTurn.run(storage, this.env, command, await command({ op: 'control', control: {
            op: 'start', revision: state.revision, pin: catalog.pin, ...sample, policy } }))
          : state
        if (reply.status === 'quiet' || reply.status === 'review') await storage.put('learned:' + key, true)
      } catch { console.warn('Connection sample unavailable for this grant') }
    }
  }
  async standing(identity: Standing.Identity, control: unknown) {
    return Standing.control(this.ctx.storage, this.env, identity, control)
  }
  async attention(control: unknown) {
    const result = await Attention.control(this.ctx.storage, this.env, control)
    await Attention.remember(this.ctx.storage, control)
    return { ...result, setup: await Attention.setup(this.ctx.storage, this.env) }
  }
  // The development machines. Only the `machine/<organization>` object holds their state: each one is a copy restored from the
  // template snapshot for one task's session, stored under `machine:<id>` and listed in `machineForks` with that session.
  // `machineIdle` maps the key of each automatic attachment to the time its idle sleep is due; an explicit enable has none.
  #settings() {
    const settings = Host.devMachine(this.env)
    if (!settings) throw new Error('The development hand is not configured.')
    return settings
  }
  async #pool(): Promise<Pooled[]> {
    const forks = await this.ctx.storage.get<Fork[]>('machineForks') ?? []
    return forks.map(fork => ({ key: `machine:${fork.id}`, ...fork }))
  }
  #where() {
    const { apiKey, region, endpoint } = this.#settings()
    return { apiKey, timeoutMs: Host.handPolicy.machine_timeout_ms, ...(region ? { region } : {}), ...(endpoint ? { endpoint } : {}) }
  }
  #fleet() { return MachineBoxd.fleet({ ...this.#where(), idleSeconds: lockdownIdleSeconds }) }
  #lifecycle(entry: Pooled) {
    const where = this.#where()
    return Machine.create({ storage: this.ctx.storage, key: entry.key, machine: MachineBoxd.create({ ...where, id: entry.id, wakeMs: where.timeoutMs }) })
  }
  async #records() {
    return Promise.all((await this.#pool()).map(async entry => ({ entry, record: await this.#lifecycle(entry).read() })))
  }
  #hand(session: string): Machine.Hand {
    const stub = Host.session(this.env, session)
    return { issue: expires => stub.handIssue(expires), ready: () => stub.handReady(), revoke: () => stub.handRevoke() }
  }
  async #idleMap(): Promise<Record<string, number>> {
    const stored = await this.ctx.storage.get<Record<string, number>>('machineIdle') ?? {}
    // Only machines still in the pool: deleted machines drop out.
    const keys = new Set((await this.#pool()).map(entry => entry.key))
    return Object.fromEntries(Object.entries(stored).filter(([key, until]) => keys.has(key) && typeof until === 'number'))
  }
  async #setIdle(key: string, until: number | null) {
    const idle = await this.#idleMap()
    if (until === null) delete idle[key]
    else idle[key] = until
    if (Object.keys(idle).length) await this.ctx.storage.put('machineIdle', idle)
    else await this.ctx.storage.delete('machineIdle')
    const next = Math.min(...Object.values(idle))
    if (Number.isFinite(next)) await this.ctx.storage.setAlarm(next)
  }
  async #attach(entry: Pooled, session: string, url: string) {
    const { leaseMs } = this.#settings()
    return this.#lifecycle(entry).attach({ session, url, hand: this.#hand(session), expiresAtMs: Date.now() + leaseMs,
      maxFrameBytes: Host.limits.state_bytes, timeoutMs: Host.handPolicy.timeout_ms, waitMs: Host.handPolicy.attach_wait_ms })
  }
  /**
   * The owner's explicit attach from the console, to one of their task sessions. It holds the task's machine until revoke, so it
   * clears any idle sleep. A machine the session holds in another state, such as Uncertain after a lost reply, is refused until
   * the owner releases it.
   */
  async machineAttach(session: string, url: string) {
    const held = (await this.#records()).find(({ record }) => record.session === session && record.state !== 'Hibernated')
    if (held && held.record.state !== 'Attached')
      throw new Error(`The development machine ${held.entry.name} is ${held.record.state} for session ${session}. Release it first.`)
    const { name, record } = held ? { name: held.entry.name, record: held.record } : await this.machineAuto(session, url)
    const kept = (await this.#records()).find(({ record }) => record.session === session)
    if (kept) await this.#setIdle(kept.entry.key, null)
    if (record.session !== session) throw new Error(record.reason ?? `The development machine ${name} is ${record.state}.`)
    return { name, ...record }
  }
  /** Every machine of the pool with the task session it belongs to, and a summary for the console: the first machine that is not asleep, else the first one. */
  async machineView() {
    const records = await this.#records()
    const machines = await Promise.all(records.map(async ({ entry, record }) =>
      ({ id: entry.id, name: entry.name, task_session: entry.session ?? null, ...await this.#lifecycle(entry).view(record.session ? this.#hand(record.session) : undefined) })))
    return { ...summary(machines), machines }
  }
  /** Puts every machine that is not asleep to sleep, and returns the summary. Each machine stays with its task. */
  async machineRelease() {
    const released: Machine.Record[] = []
    for (const { entry, record } of await this.#records()) {
      const settled = record.state === 'Hibernated' ? record : await this.#lifecycle(entry).release(record.session ? this.#hand(record.session) : null)
      if (settled.state === 'Hibernated') await this.#setIdle(entry.key, null)
      released.push(settled)
    }
    return summary(released)
  }
  /**
   * Gives the task session `session` its own machine for a turn that needs one, as Amp gives a thread an orb. A task keeps the
   * machine it was given until the task ends; no other session ever uses it. A dropped or failed attachment is settled and
   * started again on the same machine. A task without a machine gets a fresh copy of the template. At most `maxMachines` are
   * awake at once: to make room, an idle machine of another task goes to sleep, keeping its disk for that task.
   */
  async machineAuto(session: string, url: string): Promise<Assigned> {
    const settings = this.#settings()
    const records = await this.#records()
    const owned = records.find(({ entry }) => entry.session === session)
    if (owned) {
      // A grant that would expire during the coming turn is renewed now: an expired lease refuses every hand call mid-turn.
      const lasts = (owned.record.expires_at_ms ?? 0) - Date.now() >= Math.min(Host.chatPolicy.timeout_ms, settings.leaseMs / 2)
      if (owned.record.state === 'Attached' && owned.record.session === session && lasts && await this.#hand(session).ready().catch(() => false)) {
        await this.machineTouch(session)
        return { name: owned.entry.name, record: owned.record }
      }
      if (attaching(owned.record)) return { name: owned.entry.name, record: owned.record }
      if (owned.record.state !== 'Hibernated') {
        const released = await this.#lifecycle(owned.entry).release(owned.record.session ? this.#hand(owned.record.session) : null)
        if (released.state !== 'Hibernated') return { name: owned.entry.name, record: released }
      }
      const taken = await this.#take(owned.entry, session, url)
      if (taken) return taken
    }
    if (!await this.#room(records.filter(({ entry }) => entry.session !== session), settings.maxMachines))
      return { name: null, record: { state: 'Failed', session: null, changed_at_ms: Date.now(), expires_at_ms: null,
        reason: `All ${settings.maxMachines} development machines are busy with other tasks. Try again when one finishes.` } }
    try {
      // boxd names are host names, so the owner's email gives a lowercase name; the task session's ID tells machines apart.
      const user = this.env.OWNER_EMAIL.toLowerCase().split('@')[0]!.replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 20) || 'owner'
      const made = await this.#fleet().fork(settings.template, settings.keepSeconds, { name: `${user}-${session.replace(/-/g, '').slice(-6)}`, user, session })
      const forks = await this.ctx.storage.get<Fork[]>('machineForks') ?? []
      await this.ctx.storage.put('machineForks', [...forks, { ...made, session }])
      const taken = await this.#take({ key: `machine:${made.id}`, ...made, session }, session, url)
      if (taken) return taken
    } catch (error) {
      console.error('fresh development machine not made:', error instanceof Error ? error.message.slice(0, 300) : 'error')
    }
    return { name: null, record: { state: 'Failed', session: null, changed_at_ms: Date.now(), expires_at_ms: null, reason: 'A fresh development machine could not be made.' } }
  }
  /**
   * Whether one more machine may wake. Machines asleep cost no CPU or memory, so only awake ones count. When `others` hold the
   * cap, their idle automatic attachments go to sleep, oldest idle period first, until one fits.
   */
  async #room(others: { entry: Pooled; record: Machine.Record }[], max: number) {
    const idle = await this.#idleMap()
    const awake = others.filter(({ record }) => record.state !== 'Hibernated')
    let count = awake.length
    const movable = awake.filter(({ entry }) => entry.key in idle).sort((a, b) => idle[a.entry.key]! - idle[b.entry.key]!)
    for (const { entry, record } of movable) {
      if (count < max) break
      if (await this.#inUse(entry, record)) continue
      const released = await this.#lifecycle(entry).release(record.session ? this.#hand(record.session) : null).catch(() => null)
      if (released?.state !== 'Hibernated') continue
      await this.#setIdle(entry.key, null)
      count--
    }
    return count < max
  }
  /** Attaches one machine automatically, or returns null when boxd deleted it, which drops it from the pool. */
  async #take(entry: Pooled, session: string, url: string): Promise<Assigned | null> {
    const { keepSeconds, idleMs } = this.#settings()
    const fleet = this.#fleet()
    if (!await fleet.exists(entry.id)) {
      await this.#forget(entry)
      return null
    }
    // boxd deletes a machine by itself once it goes unused this long, behind the delete when its task ends.
    await fleet.keep(entry.id, keepSeconds).catch(error => console.error('machine keep not renewed:', error instanceof Error ? error.message.slice(0, 200) : 'error'))
    await this.#setIdle(entry.key, Date.now() + idleMs)
    return { name: entry.name, record: await this.#attach(entry, session, url) }
  }
  async #forget(entry: Pooled) {
    const forks = await this.ctx.storage.get<Fork[]>('machineForks') ?? []
    await this.ctx.storage.put('machineForks', forks.filter(fork => fork.id !== entry.id))
    await this.ctx.storage.delete(entry.key)
    await this.#setIdle(entry.key, null)
  }
  /**
   * Deletes the machine of every task that ended: completed, cancelled, archived or gone. A machine never waits asleep for an
   * ended task. A failed read of the tasks deletes nothing; a failed delete stays in the pool and is tried again at the next sweep.
   */
  async machineSweep(): Promise<void> {
    if (!Host.devMachine(this.env)) return
    const pool = await this.#pool()
    if (!pool.length) return
    const sessions = [...new Set(pool.flatMap(entry => entry.session ? [entry.session] : []))]
    const open = new Set(sessions.length ? await this.#openTasks(sessions) : [])
    for (const entry of pool) {
      if (entry.session && open.has(entry.session)) continue
      try {
        const record = await this.#lifecycle(entry).read()
        if (record.session) await this.#hand(record.session).revoke().catch(error =>
          console.error('hand revoke before delete failed:', error instanceof Error ? error.message.slice(0, 200) : 'error'))
        await this.#fleet().delete(entry.id)
        await this.#forget(entry)
      } catch (error) {
        console.error('development machine not deleted:', error instanceof Error ? error.message.slice(0, 200) : 'error')
      }
    }
  }
  async #openTasks(sessions: string[]): Promise<string[]> {
    const reply = await Host.organization(this.env).team({ policy: Host.teamPolicy(this.env), principal: Host.taskMember, automatic: Host.taskMember,
      request: { kind: 'task_open', sessions } })
    if (!('ok' in reply)) throw new Error('Open tasks unavailable')
    return reply.ok as string[]
  }
  /** Restarts the idle period when a turn ends in a session holding an automatic attachment. */
  async machineTouch(session: string): Promise<void> {
    const idle = await this.#idleMap()
    const held = (await this.#records()).find(({ record }) => record.session === session)
    if (held && held.entry.key in idle) await this.#setIdle(held.entry.key, Date.now() + this.#settings().idleMs)
  }
  /**
   * Whether a machine is in use, so neither idle sleep nor making room may stop it: it is attaching, a turn runs in its session,
   * or a process the agent started, such as a build left running after the turn, still runs there. Stopping the hand would kill
   * that process. A check that fails counts as idle, so a broken machine still goes to sleep; an asleep one is not woken to ask.
   */
  async #inUse(entry: Pooled, record: Machine.Record): Promise<boolean> {
    if (attaching(record)) return true
    if (record.state !== 'Attached' || !record.session) return false
    if (await Host.session(this.env, record.session).handBusy()) return true
    return this.#agentBusy(entry).catch(error => {
      console.error('machine process check failed:', error instanceof Error ? error.message.slice(0, 200) : 'error')
      return false
    })
  }
  /** A pending continuation waits for the same attachment only. Never wake a machine to check it. */
  async machineBusy(session: string): Promise<boolean> {
    const held = (await this.#records()).find(({ record }) => record.session === session && record.state === 'Attached')
    return !!held && (held.record.expires_at_ms ?? 0) > Date.now() && await this.#agentBusy(held.entry)
  }
  async #agentBusy(entry: Pooled): Promise<boolean> {
    const where = this.#where()
    const machine = MachineBoxd.create({ ...where, id: entry.id, wakeMs: where.timeoutMs })
    const status = await machine.status()
    if (status === 'asleep') return false
    if (status !== 'awake') throw new Error('Unknown machine state')
    const { exitCode } = await machine.runDetached(['pgrep', '-u', 'agent'])
    if (exitCode !== 0 && exitCode !== 1) throw new Error(`Process check failed (exit ${exitCode})`)
    return exitCode === 0
  }
  /** Puts idle automatic attachments to sleep, then deletes machines of ended tasks. A failed release is retried after another idle period; it never resends a lost call. */
  async #idleAlarm(idle: Record<string, number>) {
    const { idleMs } = this.#settings()
    for (const { entry, record } of await this.#records()) {
      const until = idle[entry.key]
      if (until === undefined || Date.now() < until) continue
      if (await this.#inUse(entry, record)) {
        await this.#setIdle(entry.key, Date.now() + idleMs)
        continue
      }
      const released = record.state === 'Hibernated' ? record
        : await this.#lifecycle(entry).release(record.session ? this.#hand(record.session) : null).catch(error => {
          console.error('idle machine release failed:', error instanceof Error ? error.message.slice(0, 200) : 'error')
          return null
        })
      await this.#setIdle(entry.key, released?.state === 'Hibernated' ? null : Date.now() + idleMs)
    }
    await this.machineSweep().catch(error => console.error('machine sweep failed:', error instanceof Error ? error.message.slice(0, 200) : 'error'))
    const next = Math.min(...Object.values(await this.#idleMap()))
    if (Number.isFinite(next)) await this.ctx.storage.setAlarm(next)
  }
  /** Runs one command on the machine attached to `session`, or returns null when none is. A failed call is reported, never sent again. */
  async machineRun(session: string, argv: string[], timeoutMs?: number): Promise<{ exitCode: number; stdout: string } | null> {
    const held = (await this.#records()).find(({ record }) => record.session === session && record.state === 'Attached')
    if (!held) return null
    const where = this.#where()
    return MachineBoxd.create({ ...where, ...(timeoutMs ? { timeoutMs } : {}), id: held.entry.id, wakeMs: where.timeoutMs }).runDetached(argv)
  }
  // Each member's GitHub connection and the one-use push grants, only in the `github/<organization>` object.
  #githubStore: ReturnType<typeof GitHubPush.store> | undefined
  #github() { return this.#githubStore ??= GitHubPush.store(this.ctx.storage, this.env) }
  async githubBegin(principal: string, callback: string) { return this.#github().begin(principal, callback) }
  async githubFinish(principal: string, state: string, code: string) { return this.#github().finish(principal, state, code) }
  async githubAccount(principal: string) { return this.#github().account(principal) }
  async githubDisconnect(principal: string) { return this.#github().disconnect(principal) }
  async githubGrant(principal: string) { return this.#github().grant(principal) }
  async githubRedeem(grant: string, consume: boolean) { return this.#github().redeem(grant, consume) }
  async githubRevoke(grant: string) { return this.#github().revoke(grant) }
  async githubPublish(principal: string, ref: string) { return this.#github().publish(principal, ref) }
  /** Whether a hand connection for this session may reach its session object. */
  async machineExpects(session: string): Promise<boolean> {
    return (await this.#records()).some(({ record }) => record.session === session && (record.state === 'Attaching' || record.state === 'Attached'))
  }
  #spaceRun: Promise<void> | undefined
  async enqueuePost(post: SpaceAgent.Post) {
    const key = 'post:' + String(post.seq).padStart(String(Number.MAX_SAFE_INTEGER).length, '0')
    await this.ctx.storage.transaction(async tx => {
      await tx.put('spaceQueue', true)
      await tx.put(key, post)
      if (await tx.getAlarm() === null) await tx.setAlarm(Date.now() + Host.taskRetryMs)
    })
    if (post.mention) {
      const live = await SpaceAgent.settle(this.env, post.who, post.space)
      if (live && live.request !== post.request) await SpaceAgent.queued(this.env, post)
    }
    this.ctx.waitUntil(this.drainPosts())
  }
  async drainPosts() {
    if (this.#spaceRun) return this.#spaceRun
    this.#spaceRun = this.#processPosts().finally(() => { this.#spaceRun = undefined })
    return this.#spaceRun
  }
  async #processPosts() {
    const storage = this.ctx.storage
    let deferred: string | undefined
    for (;;) {
      const next = await storage.transaction(async tx => {
        const [row] = await tx.list<SpaceAgent.Post>({ prefix: 'post:', limit: 1, ...(deferred ? { startAfter: deferred } : {}) })
        if (!row && !deferred) await tx.deleteAlarm()
        else await tx.setAlarm(Date.now() + Host.taskRetryMs)
        return row
      })
      if (!next) return
      const [key, post] = next
      const { space, who, origin } = post
      try {
        if (await SpaceAgent.settle(this.env, who, space)) return
        if (post.mention) await SpaceAgent.start(this.env, who, space, post, new URL(origin))
        else if (await SpaceAgent.consider(this.env, who, space, post, new URL(origin)) === 'retry') {
          deferred = key
          continue
        }
      } catch (error) {
        console.error('Space post unavailable', error instanceof Error ? error.message : 'unknown')
      }
      await storage.delete(key)
    }
  }
  async attentionByDefault(changed = false) {
    return Attention.byDefault(this.ctx.storage, this.env, changed)
  }
  override async alarm(): Promise<void> {
    // Only the `machine/<organization>` object stores machineIdle, and it runs no attention or tasks.
    if (await this.ctx.storage.get('machineIdle')) return this.#idleAlarm(await this.#idleMap())
    if (await this.ctx.storage.get('spaceQueue')) return this.drainPosts()
    const assignment = await this.ctx.storage.get<Standing.Identity>('standing')
    if (assignment) return Standing.alarm(this.ctx.storage, this.env, assignment)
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
