import * as Host from './Host.ts'
import type { TeamReply, Env, Member, Setup } from './Host.ts'
import * as Images from './Images.ts'
import * as Model from './Model.ts'

/** Why the agent did not take a mention. The organization records it on the message. */
export type Refusal = 'no_model' | 'model_unconfirmed' | 'busy' | 'too_long' | 'turn_limit' | 'failed'
type TurnState = { status: string; [field: string]: unknown }
type Turn = { request: string; state: TurnState }
type Open = { binding: Setup['binding']; request: string; admitted_at_ms: number }
/** A question the running reply asked the member whose message started it (conversation/questions.rs `Receipt`). */
type Question = { id: string; ticket: { request: string; prompt: { question: string; choices: string[] } }; state: { status: string } }

// A reply the session object never admitted, after its organization turn opened, failed to start.
const startGraceMs = 30_000

/**
 * Runs the space's agent on the mention `message`, which `who` just posted. The post stands either way:
 * when the agent cannot answer, the organization records why on the message and this returns normally.
 */
export async function start(env: Env, who: Member, space: string, message: { request: string; seq: number }, url: URL): Promise<void> {
  const agent = command(env, who, space)
  const refuse = async (reason: Refusal) => {
    const reply = await agent({ op: 'refuse', request: message.request, reason })
    if (!('ok' in reply)) console.error('space refusal not recorded:', reply.error.slice(0, 300))
  }
  try {
    // An open reply that cannot settle yet makes the organization answer `busy`.
    await settle(env, who, space).catch(error => console.error('space reply not settled:', error instanceof Error ? error.message.slice(0, 300) : 'error'))
    const { chat } = await Host.roles(env, who.principal)
    const selection = Model.selection(env, chat, who.principal)
    const signedIn = await model(env, chat, selection.chatgpt)
    if (signedIn) return await refuse(signedIn)
    await Host.organization(env).execute({ op: 'initialize', owner: Host.owner(env) })
    // Even the same model needs a new session when the sender's personal account changes.
    const current = ok(await agent({ op: 'session' })) as Setup['binding'] | null
    const pinned = current && await Host.session(env, current.session).provision({ binding: current, ...selection })
    const fresh = pinned && (pinned.model !== chat || pinned.chatgpt !== selection.chatgpt)
    const opened = ok(await agent({ op: 'start', request: message.request, seq: message.seq, ...(fresh ? { fresh } : {}) })) as { binding?: Setup['binding']; prompt?: string; text?: string }
    if (!opened.binding || opened.prompt === undefined) return
    const { stub, identity } = await session(env, opened.binding, selection)
    // A space holds no development machine: its agent hands shell work to tasks, which each get their own and reach it through
    // the host's origin.
    const turns = await read(stub, identity)
    const last = turns.at(-1)
    // The reply sees the images posted since the last reply received any, with the messages its prompt carries.
    const store = Images.store(env, { space })
    const images = await store.undeliveredImages(message.seq, Host.imagePolicy.images)
    await stub.converse(identity, { op: 'send', request: message.request, prompt: opened.prompt, images: images.map(Images.dataUrl),
      after: last?.request ?? null, acknowledge: last?.state.status === 'interrupted' ? last.request : null },
      { sender: who.principal, origin: url.origin })
    if (images.length) await store.imagesDelivered(images.map(({ seq, ord, id }) => ({ seq, ord, id })))
  } catch (error) {
    const text = error instanceof Error ? error.message : String(error)
    console.error('space agent did not start:', text.slice(0, 300))
    // Refusing closes the organization's turn, so a session that did accept it stops at its next check.
    await refuse(/turn budget exhausted/.test(text) ? 'turn_limit' : 'failed').catch(() => {})
  }
}

/**
 * The first pass over `message`, which `who` posted without mentioning the agent. The organization decides whether a pass
 * runs and records its decision; the decision model reads only the space's recent messages, with no tools. When the
 * pass chooses to act, the agent replies on the chat model as if mentioned. Every failure leaves the agent quiet.
 */
export async function consider(env: Env, who: Member, space: string, message: Post, url: URL): Promise<'retry' | void> {
  const agent = command(env, who, space)
  const retry = () => Date.now() - message.at_ms < passWindowMs ? 'retry' as const : undefined
  try {
    const { decision } = await Host.roles(env)
    if (await model(env, decision)) return retry()
    const work = ok(await agent({ op: 'consider', request: message.request, seq: message.seq })) as { prompt?: string; instructions?: string; skip?: string }
    // The log names why a message got no pass, or what its pass chose, without its text.
    if (work.prompt === undefined || work.instructions === undefined) {
      if (work.skip === 'busy') return retry()
      if (work.skip === 'resume') await start(env, who, space, message, url)
      return console.log('space first pass skipped:', work.skip ?? 'no prompt')
    }
    const answer = await Host.decisions(env).decide({ prompt: work.prompt, instructions: work.instructions, model: decision })
    const { act } = ok(await agent({ op: 'decide', request: message.request, answer })) as { act: string }
    console.log('space first pass chose:', act, answer ? '' : '(no answer)')
    if (['reply', 'remember', 'task'].includes(act)) await start(env, who, space, message, url)
  } catch (error) {
    console.error('space first pass did not finish:', error instanceof Error ? error.message.slice(0, 300) : 'error')
  }
}

/**
 * Copies a finished reply from the space session into the organization and closes its turn.
 * Returns the reply that is still running, with its progress, for the reader to see.
 */
export async function settle(env: Env, who: Member, space: string): Promise<(Turn & { question?: Question }) | null> {
  const agent = command(env, who, space)
  const open = ok(await agent({ op: 'open' })) as Open | null
  if (!open) return null
  let turn: Turn | undefined, readable = true, question: Question | undefined
  try {
    const { stub, identity } = await session(env, open.binding)
    turn = (await read(stub, identity)).find(t => t.request === open.request)
    // A running reply may wait on its question; every reader sees it, and only its sender can answer (`answer`).
    if (turn?.state.status === 'running') {
      const page = (await stub.converse(identity, { op: 'question', command: { op: 'pending', after: null } }) as { conversation: { pending: Question[] } }).conversation
      question = page.pending.find(q => q.ticket.request === open.request)
    }
  } catch (error) {
    readable = false
    console.error('space reply unreadable:', error instanceof Error ? error.message.slice(0, 300) : 'error')
  }
  if (turn?.state.status === 'running') return question ? { ...turn, question } : turn
  const age = Date.now() - open.admitted_at_ms
  // A reply nobody can read stays open until its own deadline could have passed.
  const lost = !turn && age > (readable ? startGraceMs : Host.chatPolicy.timeout_ms + startGraceMs)
  if (turn || lost) {
    const state = turn?.state ?? { status: 'interrupted', reason: 'failed', partial: '' }
    ok(await agent({ op: 'settle', request: open.request, state }))
  }
  return null
}

export const passWindowMs = 30 * 60_000
export type Post = { at_ms: number; space: string; who: Member; origin: string; request: string; seq: number; mention?: boolean }

export async function queued(env: Env, post: Post) {
  ok(await command(env, post.who, post.space)({ op: 'refuse', request: post.request, reason: 'busy' }))
}

/** Answers or cancels the question the running reply `request` asked. Only the contributor whose message started the reply can. */
export async function answer(env: Env, who: Member, space: string, request: string, reply: unknown): Promise<unknown> {
  const open = ok(await command(env, who, space)({ op: 'question', request })) as Open
  const { stub, identity } = await session(env, open.binding)
  return (await stub.converse(identity, { op: 'question', command: reply }) as { conversation: unknown }).conversation
}

/** Stops the space's running reply. Any contributor can. */
export async function stop(env: Env, who: Member, space: string, request: string): Promise<void> {
  const open = ok(await command(env, who, space)({ op: 'stop', request })) as Open
  const { stub, identity } = await session(env, open.binding)
  await stub.converse(identity, { op: 'stop', request })
}

function command(env: Env, who: Member, space: string) {
  return (command: unknown) => Host.organization(env).team({ policy: Host.teamPolicy(env), principal: who.principal,
    request: { kind: 'space_agent', space, command } })
}

function ok(reply: TeamReply): unknown {
  if (!('ok' in reply)) throw new Error(reply.error)
  return reply.ok
}

/** The space's session object, provisioned with `model` when it is new. An existing session keeps its own model. */
async function session(env: Env, binding: Setup['binding'], selection?: ReturnType<typeof Model.selection>) {
  const stub = Host.session(env, binding.session)
  if (selection) await stub.provision({ binding, ...selection })
  return { stub, identity: { scope: binding.context.scope, session: binding.session } }
}

async function read(stub: ReturnType<typeof Host.session>, identity: { scope: Setup['binding']['context']['scope']; session: string }) {
  const result = await stub.converse(identity, { op: 'read' }) as { conversation: { turns: Turn[] } }
  return result.conversation.turns
}

/** Null when the provider of the chat model is signed in, else why the agent cannot answer. */
async function model(env: Env, chat: string, chatgpt?: string): Promise<Refusal | null> {
  const provider = Model.providerOf(chat)
  if (provider === 'codex' && env.CHATGPT_RELAY && !chatgpt) return 'no_model'
  let state: string | undefined
  try {
    state = Model.method(env, provider) === 'key' ? ((await Model.keys(env).models()).includes(chat) ? 'authenticated' : 'signed_out')
      : (await Model.account(env, provider).status())[provider]?.state
  }
  catch { return 'model_unconfirmed' }
  if (state === 'authenticated') return null
  return state === 'signed_out' || state === 'expired' || state === 'pending' ? 'no_model' : 'model_unconfirmed'
}
