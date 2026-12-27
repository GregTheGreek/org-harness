import * as Engine from './Engine.ts'

type Command =
  | { op: 'task_ready' | 'task_drained' }
  | { op: 'review' | 'watch'; due_ms: number | null }
  | { op: 'poll'; task_pending: boolean; retry_ms: number }

type Result = { dispatch: 'task' | 'review' | 'watch' | null; next_due_ms: number | null }

export function create(options: create.Options) {
  const { execute } = Engine.bind(options, 'alarm')
  return async (transaction: DurableObjectTransaction, command: Command) => {
    const input = command.op === 'review' && options.taskPending
      ? { ...command, task_pending: await options.taskPending(transaction) } : command
    const { dispatch, next_due_ms } = execute(input) as Result
    if (next_due_ms === null) await transaction.deleteAlarm()
    else await transaction.setAlarm(next_due_ms)
    return dispatch
  }
}

export declare namespace create {
  type Options = Engine.bind.Options & {
    taskPending?(transaction: DurableObjectTransaction): Promise<boolean>
  }
}
