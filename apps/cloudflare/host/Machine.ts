/** What the host needs from one remote machine. A vendor adapter implements these five calls and nothing else. */
export type Machine = {
  /** Returns when the machine accepts commands. Safe on a machine that is awake. */
  wake(): Promise<void>
  /** Writes one file. Used only for the grant. */
  writeFile(path: string, text: string, mode: number): Promise<void>
  /** Runs a command that returns at once and reports its exit code. A long-lived process must detach itself. */
  runDetached(argv: string[]): Promise<{ exitCode: number; stdout: string }>
  /** Stops billing for CPU and memory. The disk stays. */
  sleep(): Promise<void>
  /** Read after a lost reply. */
  status(): Promise<'awake' | 'asleep' | 'unknown'>
}

export type State = 'Hibernated' | 'Waking' | 'Attaching' | 'Attached' | 'Releasing' | 'Uncertain' | 'Failed'
export type Record = { state: State; session: string | null; changed_at_ms: number; expires_at_ms: number | null; reason: string | null }

/** The session side of an attachment. The session object owns the grant; this module only moves it to the machine. */
export type Hand = {
  issue(expiresAtMs: number): Promise<string>
  ready(): Promise<boolean>
  revoke(): Promise<void>
}

// The machine-side contract: root-owned scripts that the setup installs under /opt/harness/hand.
export const grantPath = '/run/harness/grant.json'
const script = (name: string, ...args: string[]) => ['sudo', '-n', `/opt/harness/hand/${name}`, ...args]
const started = { 0: null, 2: 'The machine refused the hand arguments.', 3: 'A hand is already running on the machine.', 4: 'The machine found no grant file.' } as { [code: number]: string | null }

const idle: Record = { state: 'Hibernated', session: null, changed_at_ms: 0, expires_at_ms: null, reason: null }

/**
 * One development machine and its single attachment, kept in Durable Object storage.
 * Every transition is stored before the call it guards, so a lost reply leaves a state that names what may have happened.
 * A dispatched call is never sent again: after a lost reply the state is Uncertain until a status read settles it.
 */
export function create(options: create.Options) {
  const { storage, machine, key } = options
  const read = async () => await storage.get<Record>(key) ?? idle
  const write = async (state: State, change: Partial<Record> = {}) => {
    const next = { ...await read(), ...change, state, changed_at_ms: Date.now() }
    if (state === 'Hibernated') Object.assign(next, { session: null, expires_at_ms: null, reason: null })
    await storage.put(key, next)
    return next
  }
  /** Runs one call that may have reached the machine. A failure records Uncertain, because the call may have taken effect. */
  const dispatched = async <T>(call: () => Promise<T>, reason: string) => {
    try { return await call() }
    catch (error) {
      console.error('machine call outcome unknown:', reason, error instanceof Error ? error.message.slice(0, 200) : 'error')
      await write('Uncertain', { reason })
      throw new Error(`${reason} Its outcome is unknown, so nothing was repeated. Release the hand to read the machine status.`)
    }
  }
  const view = async (hand?: Hand) => {
    const current = await read()
    if (current.state === 'Attaching' && hand && await hand.ready()) return write('Attached')
    return current
  }

  return {
    read,
    view,
    /** Wakes the machine, issues a grant for the session, writes it and starts the hand. Refused unless the machine is Hibernated. */
    async attach(request: { session: string; hand: Hand; url: string; expiresAtMs: number; maxFrameBytes: number; timeoutMs: number; waitMs: number }) {
      const claimed = await storage.transaction(async transaction => {
        const current = await transaction.get<Record>(key) ?? idle
        if (current.state !== 'Hibernated') return current
        const next: Record = { state: 'Waking', session: request.session, changed_at_ms: Date.now(), expires_at_ms: request.expiresAtMs, reason: null }
        await transaction.put(key, next)
        return null
      })
      if (claimed) throw new Error(`The development machine is ${claimed.state}${claimed.session ? ` for session ${claimed.session}` : ''}. Release it first.`)
      await dispatched(() => machine.wake(), 'Waking the machine failed.')
      await write('Attaching')
      let grant: string
      try { grant = await request.hand.issue(request.expiresAtMs) }
      catch (error) {
        await write('Failed', { reason: 'The session refused the hand grant.' })
        throw error
      }
      await dispatched(() => machine.writeFile(grantPath, grant, 0o600), 'Writing the grant failed.')
      const { exitCode } = await dispatched(() => machine.runDetached(script('start', request.url, String(request.maxFrameBytes), String(request.timeoutMs))), 'Starting the hand failed.')
      if (!(exitCode in started) || started[exitCode] !== null) {
        const reason = started[exitCode] ?? `The hand start exited with ${exitCode}.`
        await write('Failed', { reason })
        throw new Error(reason)
      }
      const deadline = Date.now() + request.waitMs
      for (;;) {
        const current = await view(request.hand)
        if (current.state !== 'Attaching' || Date.now() >= deadline) return current
        await new Promise(resolve => setTimeout(resolve, 250))
      }
    },
    /**
     * Revokes the grant, stops the hand and puts the machine to sleep. Outside Attached the last call may have been lost,
     * so the status is read first, and a machine that is already asleep is recorded as Hibernated without another call.
     */
    async release(hand: Hand | null) {
      const current = await read()
      if (current.state === 'Hibernated') return current
      // Stopping the machine ends the hand even when the session cannot revoke, so a failed revoke does not keep it awake.
      let revoked = true
      if (hand) await hand.revoke().catch(error => {
        revoked = false
        console.error('hand revoke failed:', error instanceof Error ? error.message.slice(0, 200) : 'error')
      })
      if (current.state !== 'Attached') {
        const status = await machine.status().catch(() => 'unknown' as const)
        if (status === 'unknown') return write('Uncertain', { reason: 'The machine status is unknown.' })
        if (status === 'asleep') return settled(await write('Hibernated'))
      }
      await write('Releasing')
      const stopped = await dispatched(() => machine.runDetached(script('stop')), 'Stopping the hand failed.')
      // Hibernation keeps processes, so a hand that did not stop must not be put to sleep with the machine.
      if (stopped.exitCode !== 0) {
        await write('Uncertain', { reason: `The hand stop exited with ${stopped.exitCode}.` })
        throw new Error(`The hand did not stop (exit ${stopped.exitCode}). The machine stays awake; release again to retry.`)
      }
      await dispatched(() => machine.sleep(), 'Hibernating the machine failed.')
      const status = await machine.status().catch(() => 'unknown' as const)
      return status === 'asleep' ? settled(await write('Hibernated')) : write('Uncertain', { reason: `The machine reads ${status} after sleep.` })
      function settled(record: Record) {
        if (!revoked) throw new Error('The machine is asleep, but the session did not confirm the revoke. The grant still ends at its expiry.')
        return record
      }
    },
  }
}

export declare namespace create {
  /** `key` is where this machine's record lives in `storage`; each machine of a pool has its own. */
  type Options = { storage: DurableObjectStorage; machine: Machine; key: string }
}
