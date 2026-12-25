import { DurableObject } from 'cloudflare:workers'
import agentModule from './agent.wasm'
import organizationModule from './organization.wasm'
import * as Alarm from '../src/Alarm.ts'
import * as Review from '../src/Review.ts'
import * as Chat from '../src/Chat.ts'
import * as Host from './Host.ts'
import type { Admitted, Env, Setup } from './Host.ts'
import * as Model from './Model.ts'

type Active = { request: string; abort: AbortController; chat?: Awaited<ReturnType<typeof Chat.create>> }
type TaskRun = Admitted & ({ state: 'due' | 'sent' } | { state: 'settling'; error: string | null })
const taskIdentity = (run: Admitted) => JSON.stringify([run.binding, run.event, run.attempt, run.request, run.prompt])

export class SessionObject extends DurableObject<Env> {
  #schedule = Alarm.create({ storage: this.ctx.storage, module: organizationModule, limits: Host.limits, sqlValueBytes: Host.sqlValueBytes,
    taskPending: transaction => this.#taskPending(transaction) })
  #review: Promise<ReturnType<typeof Review.create>> | undefined
  #chat: ReturnType<typeof Chat.create> | undefined
  #active: Active | undefined

  async #setup(): Promise<Setup> {
    const setup = await this.ctx.storage.get<Setup>('hostSetup')
    if (!setup) throw new Error('Session is not provisioned')
    return setup
  }
  #options(setup: Setup) {
    return { module: organizationModule, agentModule, storage: this.ctx.storage, organization: Host.organization(this.env), binding: setup.binding,
      limits: Host.limits, sqlValueBytes: Host.sqlValueBytes, policy: Host.chatPolicy,
      configuration: { scope: setup.binding.session, session_id: setup.binding.session, ...Model.configuration(this.env, setup) } }
  }
  /** Stores the registered binding one time. A session never changes its binding or model selection. */
  async provision(setup: Setup): Promise<void> {
    Model.configuration(this.env, setup)
    await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<Setup>('hostSetup')
      if (!current) await transaction.put('hostSetup', setup)
      else if (JSON.stringify(current) !== JSON.stringify(setup)) throw new Error('Session binding is immutable')
    })
  }
  #open() {
    return this.#chat ??= (async () => {
      const setup = await this.#setup()
      return Chat.create({ ...this.#options(setup),
        dispatch: Model.dispatch(this.env),
        waitUntil: work => this.ctx.waitUntil(work) })
    })().catch(error => { this.#chat = undefined; throw error })
  }
  #reviewer() {
    return this.#review ??= this.#setup().then(setup => Review.create({
      ...this.#options(setup), dispatch: Model.dispatch(this.env), schedule: this.#schedule,
    })).catch(error => { this.#review = undefined; throw error })
  }
  async review(identity: Chat.Identity, command: Review.Command) {
    return (await this.#reviewer()).control(identity, command)
  }
  async converse(identity: Chat.Identity, command: Chat.Command) { return (await this.#open()).control(identity, command) }
  /** Accepts one admitted task turn. A task keeps its session, so each new task event arrives here. */
  async startTask(run: Admitted): Promise<void> {
    const setup = await this.#setup()
    if (JSON.stringify(setup.binding) !== JSON.stringify(run.binding)) throw new Error('Task binding does not match this session')
    await this.ctx.storage.transaction(async transaction => {
      const known = await transaction.get<Admitted>(`taskIdentity:${run.request}`)
      if (known) {
        if (taskIdentity(known) !== taskIdentity(run)) throw new Error('Task request identity is immutable')
        return
      }
      if (await transaction.get('taskRun')) throw new Error('Previous task execution or settlement is still pending')
      await transaction.put(`taskIdentity:${run.request}`, run)
      await transaction.put<TaskRun>('taskRun', { ...run, state: 'due' })
      await this.#schedule(transaction, { op: 'task_ready' })
    })
  }
  async settleTask(run: Admitted, error: string): Promise<void> {
    await this.ctx.storage.transaction(async transaction => {
      const known = await transaction.get<Admitted>(`taskIdentity:${run.request}`)
      if (known && taskIdentity(known) !== taskIdentity(run)) throw new Error('Task request identity is immutable')
      const current = await transaction.get<TaskRun>('taskRun')
      if (current && current.request !== run.request) {
        if (!known) throw new Error('Another task execution or settlement is still pending')
        await transaction.put(`taskAck:${run.request}`, run)
      } else if (!current && known) {
        await transaction.put(`taskAck:${run.request}`, run)
      } else {
        if (current && taskIdentity(current) !== taskIdentity(run)) throw new Error('Task request identity is immutable')
        if (!known) await transaction.put(`taskIdentity:${run.request}`, run)
        if (current?.state !== 'settling') await transaction.put<TaskRun>('taskRun', { ...run, state: 'settling', error })
      }
      await this.#schedule(transaction, { op: 'task_ready' })
    })
    const active = this.#active
    if (active?.request === run.request) {
      active.abort.abort()
      if (active.chat) this.ctx.waitUntil(active.chat.dispose())
    }
  }
  async #notifyTask(run: Admitted): Promise<void> {
    await Host.directory(this.env).taskDone(run.binding.session, run.request)
    await this.ctx.storage.delete(`taskAck:${run.request}`)
  }
  async #finishTask(task: TaskRun & { state: 'settling' }): Promise<void> {
    const organization = Host.organization(this.env)
    const reply = await organization.desk({ policy: Host.deskPolicy(this.env), principal: task.binding.context.scope.principal, automatic: Host.taskMember,
      request: { kind: 'task_finish', binding: task.binding, attempt: task.attempt, error: task.error } })
    if (!('ok' in reply) || (reply.ok as { finished?: boolean } | null)?.finished !== true) throw new Error('Task settlement was not confirmed')
    await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<TaskRun>('taskRun')
      if (!current || taskIdentity(current) !== taskIdentity(task) || current.state !== 'settling' || current.error !== task.error) throw new Error('Task settlement identity changed')
      await transaction.put(`taskAck:${task.request}`, task)
      await transaction.delete('taskRun')
    })
    await this.#notifyTask(task)
  }
  async #runTask(task: TaskRun): Promise<void> {
    if (task.state === 'settling') { await this.#finishTask(task); return }
    const outcome: { report: { status?: string } | null } = { report: null }
    if (task.state === 'due') {
      const admitted = await this.ctx.storage.transaction(async transaction => {
        const current = await transaction.get<TaskRun>('taskRun')
        if (!current || taskIdentity(current) !== taskIdentity(task) || current.state !== 'due') return false
        await transaction.put<TaskRun>('taskRun', { ...task, state: 'sent' })
        return true
      })
      if (!admitted) return
      const abort = new AbortController()
      const active: Active = { request: task.request, abort }
      this.#active = active
      try {
        const setup = await this.#setup()
        if (JSON.stringify(setup.binding) !== JSON.stringify(task.binding)) throw new Error('Task binding does not match this session')
        const identity = { scope: task.binding.context.scope, session: task.binding.session }
        const dispatch = Model.dispatch(this.env)
        const checkTaskDispatch = async () => {
          abort.signal.throwIfAborted()
          const current = await this.ctx.storage.get<TaskRun>('taskRun')
          if (current?.state !== 'sent' || taskIdentity(current) !== taskIdentity(task)) throw new Error('Task execution was withdrawn')
          abort.signal.throwIfAborted()
        }
        const taskDispatch: Chat.create.Options['dispatch'] = (request, signal, timing, beforePhysicalDispatch) =>
          dispatch(request, AbortSignal.any([signal, abort.signal]), timing, async () => {
            await checkTaskDispatch()
            await beforePhysicalDispatch()
            await checkTaskDispatch()
          })
        const work: Promise<unknown>[] = []
        const chat = await Chat.create({ ...this.#options(setup), dispatch: taskDispatch, event: task.event,
          finished: (_request, report) => { outcome.report = report as { status?: string } | null },
          waitUntil: pending => { work.push(pending); this.ctx.waitUntil(pending) } })
        active.chat = chat
        await checkTaskDispatch()
        await chat.control(identity, { op: 'send', request: task.request, prompt: task.prompt, after: null, acknowledge: null, event: task.event })
        await Promise.all(work)
      } catch (error) { console.error('task turn failed:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
      finally {
        try { await active.chat?.dispose() }
        finally { if (this.#active === active) this.#active = undefined }
      }
    }
    const settling = await this.ctx.storage.transaction(async transaction => {
      const current = await transaction.get<TaskRun>('taskRun')
      if (!current || taskIdentity(current) !== taskIdentity(task)) return undefined
      if (current.state === 'settling') return current
      const next: TaskRun & { state: 'settling' } = { ...task, state: 'settling', error: outcome.report?.status === 'completed' ? null : Host.taskUnconfirmed }
      await transaction.put<TaskRun>('taskRun', next)
      return next
    })
    if (settling) await this.#finishTask(settling)
  }
  async #taskPending(transaction: DurableObjectTransaction) {
    return !!await transaction.get('taskRun') || (await transaction.list({ prefix: 'taskAck:', limit: 1 })).size > 0
  }
  override async alarm() {
    const source = await this.ctx.storage.transaction(async transaction => this.#schedule(transaction, {
      op: 'poll', task_pending: await this.#taskPending(transaction), retry_ms: Host.taskRetryMs,
    }))
    if (source === null) return
    if (source === 'review') {
      await (await this.#reviewer()).alarm()
      return
    }
    try {
      let startAfter: string | undefined
      for (;;) {
        const acknowledgments = await this.ctx.storage.list<Admitted>({ prefix: 'taskAck:', ...(startAfter ? { startAfter } : {}) })
        if (acknowledgments.size === 0) break
        for (const [key, run] of acknowledgments) { await this.#notifyTask(run); startAfter = key }
      }
      const task = await this.ctx.storage.get<TaskRun>('taskRun')
      if (task) await this.#runTask(task)
    } catch (error) { console.error('task settlement or execution remains pending:', error instanceof Error ? error.message.slice(0, 300) : 'error') }
    finally {
      await this.ctx.storage.transaction(async transaction => {
        if (!await this.#taskPending(transaction)) await this.#schedule(transaction, { op: 'task_drained' })
      })
    }
  }
}
