import * as Sql from '../../../output/cloudflare-sdk/cloudflare/Sql.js'
import * as Engine from './Engine.ts'

type Command =
  | { op: 'task_ready' | 'task_drained' }
  | { op: 'review'; due_ms: number | null }
  | { op: 'poll'; task_pending: boolean; retry_ms: number }

type Result = { dispatch: 'task' | 'review' | null; next_due_ms: number | null }

export function create(options: create.Options) {
  const sql = Sql.create(options.storage, { valueLimit: options.sqlValueBytes })
  let engine: Engine.create.ReturnType | undefined
  return async (transaction: DurableObjectTransaction, command: Command) => {
    try {
      engine ??= Engine.create({ module: options.module, limits: options.limits, sql, alarm: true })
      const input = command.op === 'review' && options.taskPending
        ? { ...command, task_pending: await options.taskPending(transaction) } : command
      const { dispatch, next_due_ms } = engine.execute(input) as Result
      if (next_due_ms === null) await transaction.deleteAlarm()
      else await transaction.setAlarm(next_due_ms)
      return dispatch
    } catch (error) { engine = undefined; throw error }
  }
}

export declare namespace create {
  type Options = {
    storage: DurableObjectStorage; sqlValueBytes: number; limits: Engine.Limits; module: WebAssembly.Module
    taskPending?(transaction: DurableObjectTransaction): Promise<boolean>
  }
}
