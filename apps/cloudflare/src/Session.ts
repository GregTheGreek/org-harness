import type * as Hand from './Hand.ts'
import type { Contracts } from 'nanocode-ts'

export type Scope = { organization: string; principal: string; project: string }
export function spaceId(scope: Scope): string | undefined {
  const { principal, project } = scope
  if (!principal.startsWith('space:') && !project.startsWith('space:')) return
  if (principal !== project || principal === 'space:') throw new Error('Invalid Space scope')
  return principal.slice('space:'.length)
}

export type HistoryRead = { target_session: string; read: unknown }

type ToolResult = { success: boolean; output: unknown; note_read?: unknown; task_ready?: boolean }
type ToolReply = ToolResult | { source_correction: { draft: unknown; session: string } } | { github_read: { read: unknown; revision: number; grant?: object } } | { history_read: HistoryRead } | { history_search: { reads: { target: { session: string } }[] } }

export type Organization = { execute(command: unknown): Promise<unknown> }

type Manifest = {
  binding: { session: string; context: { scope: Scope } }
  policy_hooks: { turn_start: boolean; before_tool: boolean; turn_stop: boolean }
  memory_only?: boolean
  catalog_execution?: { provider: string; model: string } | null
  project_instructions: string
  tools: Contracts.HostTool[]
}

function isTurnCommand(command: unknown) {
  const { op, invocation } = command as { op?: string; invocation?: Contracts.GuardInvocation }
  return op === 'manifest' || op === 'tool' || (op === 'guard' && invocation?.event.event === 'turn_start')
}

const machineTool: Contracts.HostTool = { name: 'dev_machine_attach', effect: 'idempotent', parameters: { type: 'object', additionalProperties: false, properties: {} },
  description: 'Attach this thread\'s own development machine (a boxd Linux VM with a shell, git, the code repository and a build toolchain) as the `workbench` hand, waking it, or making a fresh copy of the organization template when the thread has none. No other thread, chat or Space uses it, and it is deleted when the thread ends. Takes up to a minute. Follow what it returns: its result says how you reach the shell.' }
const execTool: Contracts.HostTool = { name: 'dev_machine_exec', effect: 'external', parameters: { type: 'object', additionalProperties: false, required: ['cmd'], properties: { cmd: { type: 'string', description: 'A bash command, run as the agent user in a login shell.' }, workdir: { type: 'string', description: 'Directory to run in. Default ~/work/remorse, the organization\'s checkout.' } } },
  description: 'Run one shell command on the development machine dev_machine_attach attached in this reply, and return its exit code with stdout and stderr together. Each call gets up to five minutes. A failed call is reported, never run again.' }
const pushTool: Contracts.HostTool = { name: 'github_push', effect: 'external', parameters: { type: 'object', additionalProperties: false, properties: {} },
  description: 'Push the committed work in ~/work/remorse on the attached development machine to master on GitHub, as the person who sent the current message and from their GitHub account. The checkout must be clean and contain origin/master. GitHub records each commit as authored by the Remorse agent with that person as co-author, and signs it; afterwards the checkout moves to the published master. Master releases automatically, so push only after the checks pass.' }
/** How pushing works this turn, from whether the sender connected GitHub and whether a machine is attached. */
function pushInstructions(push: NonNullable<connect.Options['push']>) {
  const how = `Pushing to GitHub works only through the harness: each person connects their own GitHub account in Settings, and the github_push tool pushes the attached development machine's commits to ${push.repository} master from the account of the person who sent the current message, with a one-time pass the harness gives the machine for that one push. The machine holds no GitHub credential by design, so never use gh auth, git credentials, tokens or SSH keys, and never ask anyone for a token.`
  if (!push.login) return `${how} The person who sent this message has not connected GitHub. When they ask to push or whether GitHub is connected, tell them to click Connect next to GitHub in Settings, then ask again. Never push with another person's account.`
  return `${how} The person who sent this message is connected to GitHub as @${push.login}. ${push.run ? 'Call github_push after the checks pass.' : 'Pushes happen inside a thread: the thread that changes the code calls github_push from its own development machine once its checks pass.'}`
}
/** Where a thread's virtual filesystem keeps its files. */
export const vfsRoot = '/workspace'
const vfsInstructions = `This thread works in its own virtual filesystem under ${vfsRoot}: files and a shell of builtin commands (grep, sed, jq, awk and similar) that persist for the thread's life. It has no network, package installs, compilers, git or code repository.`
const machineInstructions = 'When the work needs more than the virtual filesystem, this thread can get its own dedicated remote development machine (boxd), asleep while unused. When the work needs a real shell, a repository, a build, tests or git, call dev_machine_attach instead of saying you cannot, then follow what it returns. Until its shell is attached you have no machine: never say you ran, downloaded, cloned or changed anything on one, and never ask a person to run commands, run the app locally or send screenshots: check visual work on the machine yourself. Commit there without asking, with git -c user.name=\'Remorse agent\' -c user.email=agent@remorse.invalid commit: github_push remakes each commit as the GitHub App\'s bot with the person who asked as co-author.'
/** A chat or space turn holds no machine, so its reply stays short and the next message never waits behind shell work. */
const taskInstructions = `This conversation is a coordination space: it never runs shell work itself, so its replies stay short and the next message never waits. Running commands, reading or changing code, builds, tests, git and pushes each happen in a thread it spins off. A thread works in the background as the person who asked, in its own virtual filesystem or on its own dedicated development machine, and pushes as that person. People open a thread to follow it and message it directly.
Threads are tasks in your tools. Route every requested job before replying, including when some belong to existing threads. Briefly name the new and updated threads and distinguish work saved for later.
Never do the work here, wait for a thread, poll it or claim its result: people follow each thread, its progress and its result in the thread itself.`

export async function connect(options: connect.Options): Promise<connect.ReturnType> {
  const scope = { ...options.scope }
  const session = options.session
  let previous: unknown, note: unknown, issue: unknown
  const execute = async (command: unknown, signal?: AbortSignal): Promise<unknown> => {
    signal?.throwIfAborted()
    const value = await options.organization.execute({ op: 'session', scope, session, command, ...(options.readback ? { readback: options.readback } : {}), ...(options.history ? { history: true } : {}), ...(options.turn && isTurnCommand(command) ? { turn: options.turn } : {}), ...(options.github ? { github: options.github.source } : {}), ...(options.sourceEvent ? { source_event: options.sourceEvent } : {}) })
    signal?.throwIfAborted()
    return value
  }
  const manifest = await execute({ op: 'manifest' }, options.signal) as Manifest
  if (manifest.binding.session !== session ||
      manifest.binding.context.scope.organization !== scope.organization ||
      manifest.binding.context.scope.principal !== scope.principal ||
      manifest.binding.context.scope.project !== scope.project)
    throw new Error('organization session authority does not match')

  if (manifest.policy_hooks?.turn_start !== true || manifest.policy_hooks?.before_tool !== true)
    throw new Error('organization manifest does not provide required loop guards')

  if (manifest.memory_only && (options.hand || options.machine || options.exec || options.vfs))
    throw new Error('A memory turn cannot operate a development machine')
  if (options.history && !manifest.memory_only) await options.history.bind(manifest.binding)
  options.signal?.throwIfAborted()

  if (options.hand) await options.hand.bind(manifest.binding)
  const remote = options.hand ? await options.hand.remote(options.provider ?? '') : undefined
  options.signal?.throwIfAborted()
  if (remote?.tools.some(tool => manifest.tools.some(existing => existing.name === tool.name)))
    throw new Error('brain and hand tool names must be distinct')

  const vfs = remote ? undefined : options.vfs
  const tools = manifest.memory_only ? manifest.tools : [...manifest.tools, ...(remote?.tools ?? []), ...(options.machine ? [machineTool] : []), ...(options.exec ? [execTool] : []), ...(options.push?.run ? [pushTool] : []), ...(options.questionTools ?? [])]
  if (new Set(tools.map(tool => tool.name)).size !== tools.length) throw new Error('Host tool names must be distinct')
  if (manifest.catalog_execution) {
    const contracts = tools.map(({ name, description, parameters }) => ({ name, description, parameters }))
    const result = await execute({ op: 'installation', provider: options.provider ?? '', model: options.model ?? '', tools: contracts }, options.signal) as { authorized?: boolean }
    if (result.authorized !== true) throw new Error('Installed catalog authority was not confirmed')
  }

  return {
    memoryOnly: manifest.memory_only === true,
    configuration: { session_id: session, tools, ...(remote?.configuration ?? {}), ...(vfs ? { workspace: vfsRoot, environment: { cwd: vfsRoot }, workspace_tools: 'all' as const } : {}) },
    options: {
      ...(remote ? { remote } : {}),
      ...(vfs ? { workspace: vfs } : {}),
      instructions: [manifest.project_instructions, remote?.instructions, vfs ? vfsInstructions : null, options.machine ? machineInstructions : null, !manifest.memory_only && options.tasks ? taskInstructions : null, !manifest.memory_only && options.push ? pushInstructions(options.push) : null].filter(Boolean).join('\n\n'),
      loopGuard: async (invocation, signal) => {
        const { resolutions, ...decision } = await execute({
          op: 'guard', invocation,
          ...(options.budget ? { budget: await options.budget() } : {}),
        }, signal) as Contracts.GuardDecision & { resolutions?: unknown }
        if (resolutions) options.onResolutions?.(resolutions)
        if (invocation.event.event === 'turn_start' && decision.decision === 'continue')
          options.onTurnContext?.(decision.context)
        return decision
      },
      tools: {
        call: async (name, input, signal, context) => {
          if (manifest.memory_only && !tools.some(tool => tool.name === name)) throw new Error('Tool unavailable during memory maintenance')
          if (options.machine && name === machineTool.name) return await options.machine.attach(signal)
          if (options.exec && name === execTool.name) {
            const { cmd, workdir } = (input ?? {}) as { cmd?: unknown; workdir?: unknown }
            if (typeof cmd !== 'string' || !cmd.trim()) throw new Error('cmd must be a non-empty string')
            return await options.exec.run(cmd, typeof workdir === 'string' && workdir ? workdir : undefined, signal)
          }
          if (options.push?.run && name === pushTool.name) return await options.push.run(signal)
          const reply = await execute({ op: 'tool', root_session_id: session, context, name, input }, signal) as ToolReply
          let result: ToolResult
          if ('source_correction' in reply) {
            if (!options.github?.propose || !issue || !note) throw new Error('Read the current memory and issue detail first.')
            const { session, draft } = reply.source_correction
            signal.throwIfAborted()
            const output = await options.github.propose(scope.principal, { op: 'propose', proof: { ...issue, session, note }, draft })
            signal.throwIfAborted()
            return output
          }
          if ('github_read' in reply) {
            issue = undefined
            if (!options.github) throw new Error('GitHub transport is not installed')
            const { read, revision } = reply.github_read
            const response = await options.github.read(read, previous, signal)
            const check = await execute({ op: 'github_validate', revision }, signal) as { authorized?: boolean }
            if (check.authorized !== true) throw new Error('GitHub authorization was not confirmed')
            if ('continuation' in response) previous = response.continuation
            if (response.observation && reply.github_read.grant) issue = { ...reply.github_read.grant, observation: response.observation }
            result = response
          } else if ('history_search' in reply) {
            if (!options.history) throw new Error('history transport is not installed')
            const plan = reply.history_search
            const items = []
            for (const read of plan.reads) {
              const item = await options.history.read({ target_session: read.target.session, read }, signal)
              items.push(item.success ? item.output : null)
            }
            result = await execute({ op: 'history_rank', plan, items }, signal) as ToolResult
          } else if ('history_read' in reply) {
            if (!options.history) throw new Error('history transport is not installed')
            const read = reply.history_read
            result = await options.history.read(read, signal)
            const authorization = await execute({ op: 'history_validate', read: read.read }, signal) as { authorized?: boolean }
            if (authorization.authorized !== true) throw new Error('history authorization was not confirmed')
          } else {
            result = reply
            if (name === 'memory_read') note = reply.note_read
          }
          if (!result.success) throw new Error(typeof result.output === 'string' ? result.output : JSON.stringify(result.output))
          if (result.task_ready) options.onTaskReady?.()
          return result.output
        },
      },
    },
  }
}

export declare namespace connect {
  type Options = {
    organization: Organization
    provider?: string
    questionTools?: readonly Contracts.HostTool[]
    model?: string
    hand?: Pick<Hand.create.ReturnType, 'bind' | 'remote'>
    /** Offers a task's agent a tool that wakes the task's own development machine and attaches it. Set only in a task turn while no hand is attached. */
    machine?: { attach(signal: AbortSignal): Promise<string> }
    /** A thread's virtual filesystem, its native workspace until it attaches a hand. Set only in a task turn while no hand is attached. */
    vfs?: Contracts.WorkspaceHost | undefined
    /** A chat or space turn, which hands shell work to tasks. Set when the host has development machines. */
    tasks?: boolean
    /** GitHub pushes for the member who sent the message: their connected login, and `run` while a hand is attached. Set when the host has the GitHub App. */
    push?: { repository: string; login: string | null; run?: ((signal: AbortSignal) => Promise<string>) | undefined }
    /** Offers a task's agent a shell tool for a machine attached during its turn, whose hand cannot join that turn. Set with `machine`. */
    exec?: { run(cmd: string, workdir: string | undefined, signal: AbortSignal): Promise<string> }
    budget?(): Promise<unknown>
    onTaskReady?(): void
    onResolutions?(page: unknown): void
    onTurnContext?(context: readonly string[]): void
    sourceEvent?: unknown
    readback?: unknown
    /** The member's message that started this foreground turn. Rust checks memory evidence against the original post in a space. */
    turn?: { request: string; prompt: string }
    github?: {
      source: unknown
      propose?(principal: string, command: unknown): Promise<unknown>
      read(read: unknown, previous: unknown, signal: AbortSignal): Promise<ToolResult & { continuation?: unknown; observation?: unknown }>
    }
    history?: {
      bind(binding: unknown): Promise<void>
      read(request: HistoryRead, signal: AbortSignal): Promise<{ success: boolean; output: unknown }>
    }
    scope: Scope
    session: string
    signal?: AbortSignal
  }
  type ReturnType = {
    memoryOnly: boolean
    configuration: Pick<Contracts.AgentConfiguration, 'session_id' | 'tools'> & Hand.Configuration
    options: Pick<Contracts.RuntimeOptions, 'loopGuard' | 'instructions' | 'tools' | 'remote'>
  }
}
