import { Boxd, NotFoundError } from '@boxd-sh/sdk/web'
import type { Machine } from './Machine.ts'

const awake = new Set(['pending', 'starting', 'running', 'suspended', 'migrating'])
const asleep = new Set(['hibernated', 'stopped'])

/**
 * The boxd machine. File writes and commands run as the `boxd` user, which has passwordless sudo on the machine,
 * so the API key is effectively root there and stays a Worker secret.
 * The client never retries: a call that may have reached boxd is reported, not sent again.
 */
export function create(options: create.Options): Machine {
  const boxd = client(options)
  const where = options.region ? { region: options.region } : {}
  const read = async () => (await boxd.machines.get(options.id, where)).status
  return {
    async wake() {
      await boxd.machines.wake(options.id, where)
      const deadline = Date.now() + options.wakeMs
      for (;;) {
        const status = await read()
        if (status === 'running') return
        if (!awake.has(status) || Date.now() >= deadline) throw new Error(`machine is ${status} after wake`)
        await new Promise(resolve => setTimeout(resolve, 250))
      }
    },
    async writeFile(path, text, mode) {
      // An atomic replace with the mode set; boxd creates a missing parent directory with mode 0755, so the setup creates it first.
      await boxd.machines.fs.write(options.id, path, text, { mode, ...where })
    },
    async runDetached(argv) {
      const result = await boxd.machines.exec(options.id, { command: argv, timeout: options.timeoutMs, ...where })
      return { exitCode: result.exitCode, stdout: result.stdout }
    },
    async sleep() {
      // boxd reports `suspended` while it writes the memory image, then `hibernated` some seconds later.
      await boxd.machines.hibernate(options.id, where)
      const deadline = Date.now() + 90_000
      for (;;) {
        const status = await read()
        if (asleep.has(status)) return
        if (status !== 'suspended' && status !== 'running' || Date.now() >= deadline) throw new Error(`machine is ${status} after hibernate`)
        await new Promise(resolve => setTimeout(resolve, 1000))
      }
    },
    async status() {
      const status = await read()
      return awake.has(status) ? 'awake' : asleep.has(status) ? 'asleep' : 'unknown'
    },
  }
}

export declare namespace create {
  type Options = { apiKey: string; id: string; region?: string; endpoint?: string; timeoutMs: number; wakeMs: number }
}

function client(options: { apiKey: string; endpoint?: string; timeoutMs: number }) {
  return new Boxd({ apiKey: options.apiKey, maxRetries: 0, timeout: options.timeoutMs, ...(options.endpoint ? { baseURL: options.endpoint } : {}) })
}

/**
 * Making, keeping and deleting the pool's machines, one per task. A machine restores the template snapshot, isolated, and boxd
 * deletes it by itself `keepSeconds` after the last `keep`, asleep or not, behind the host's own delete when its task ends.
 */
export function fleet(options: fleet.Options) {
  const boxd = client(options)
  const where = options.region ? { region: options.region } : {}
  return {
    /** `name` and the `user` and `session` labels say on the boxd dashboard whom and which task the machine serves. */
    async fork(template: string, keepSeconds: number, person: { name: string; user: string; session: string }): Promise<{ id: string; name: string }> {
      const made = await boxd.machines.create({ fromSnapshot: template, isolated: true, deleteAfter: keepSeconds, name: person.name,
        labels: { harness: 'fork', user: person.user, session: person.session }, ...where })
      // A snapshot does not carry these, so each copy gets them before its first attach: its web address needs a boxd sign-in,
      // SSH is off, and boxd hibernates it after `idleSeconds` without activity, behind the host's own idle release.
      // Outbound internet stays open. A copy that cannot be locked down is deleted, not used.
      try {
        await boxd.machines.proxies.setAuth(made.id, 'on', where)
        await boxd.machines.setSsh(made.id, false, where)
        await boxd.machines.setAutoHibernateTimeout(made.id, options.idleSeconds, where)
      } catch (error) {
        await boxd.machines.delete(made.id, where).catch(() => console.error('unlocked development machine not deleted; boxd deletes it at its timer:', made.id))
        throw error
      }
      return { id: made.id, name: made.name }
    },
    async keep(id: string, keepSeconds: number) { await boxd.machines.setDeleteAfter(id, keepSeconds, where) },
    /** Deletes the machine and its disk. A machine boxd already deleted counts as deleted. */
    async delete(id: string) {
      try { await boxd.machines.delete(id, where) }
      catch (error) { if (!(error instanceof NotFoundError)) throw error }
    },
    /** False only when boxd says the machine is gone, such as after its delete timer fired. */
    async exists(id: string) {
      try { await boxd.machines.get(id, where); return true }
      catch (error) { return !(error instanceof NotFoundError) }
    },
  }
}

export declare namespace fleet {
  type Options = { apiKey: string; region?: string; endpoint?: string; timeoutMs: number; idleSeconds: number }
}
