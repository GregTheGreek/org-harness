# Cloudflare embedding APIs

These are private Rust/WASM and TypeScript integration contracts. To change
what a signed-in member can call, check the [installed Worker routes](CLOUDFLARE.md#worker-and-adapter-coverage)
and [HTTP entry point](../apps/cloudflare/host/Worker.ts). The host supplies
identity, limits and bindings. A library export alone grants no access.

## Compose a private object

Import the generated `remorse_cloudflare.wasm` as a Worker WASM module. Pass it
to `Organization.create` with host-selected positive request, response, state,
page, tool-output token and SQL binding limits. Export the returned class as a Durable Object class.
The object requires SQLite storage.

Call `execute` only through a private Durable Object service binding. Its HTTP
`fetch` returns 404. The optional `HandControl` HTTP adapter delegates authentication
to the host; it is not an identity provider.
The trusted caller must authenticate the user and map the organization to its
object before selecting scope or sending commands. These fields are not identity
proofs. Never expose the command endpoint or raw SQL to model tools or clients.
The loopback worker in `checks/` is a test fixture, not a deployment entrypoint.

The first `initialize` command pins the complete owner scope. A repeated identical
initialization succeeds; a different owner or organization fails. `register` pins
an exact session binding after checking membership. Reusing a session with changed
account, policy, task or scope fails instead of silently replacing its authority.

Host-only commands include member administration, an exact authorized memory
correction, task attachment, and explicit human task transitions. They are separate
from the model tool manifest. The [task catalog](TASKS.md#tracking-work-from-an-operator-turn)
records work by default. The agent sets `start:true` for each new job the person
asks it to do. A [running tool result](SCHEDULING.md#hosted-execution) wakes the task
scheduler even while the parent reply is in flight.
A reviewable outcome still requires separate acceptance and gives no permission to send.

Every command runs inside a synchronous Durable Object transaction. SQL errors,
domain errors, traps and oversized responses roll back the command. An engine that
throws is discarded; the next invocation recreates it over durable state. Changed
host limits also recreate the engine rather than retaining a stale policy. A command
cannot spawn or await background work. The Rust command ABI has no network imports.
The optional hand host owns WebSocket I/O separately.
It never automatically retries a command or an external effect.

See [backend policy](BACKENDS.md) for the shared Rust policy and current native
adapter limits. The connected inference entrypoint supports Claude, Codex, Antigravity and Pi.

## Storage upgrades

Stop older writers and back up the stores. For local state, check the
[policy and file layout](LOCAL.md) before opening the database. To roll back,
pair the old binary with that backup.

On first open [Rust](../crates/core/harness/src/migration.rs) renames earlier
tables and [updates scope keys](../crates/core/harness/src/migration/scopes.rs)
through nanocode SQL. The scope update commits in one transaction per store.
Thread IDs, retired IDs, approvals, note revisions and pinned instructions
survive. A member keeps their own records. Existing Space notes retain their
Space. Former project notes move into a dedicated `notes-<id>` Space. Writers
become contributors and readers become viewers. The organization owner owns
the Space if they were a writer. Otherwise the first writer in principal ID
order owns it. Empty groups create no Spaces.

Resolve colliding IDs, conflicting private histories or groups without an
eligible writer in the original directory before retrying. A heartbeat pinned
to a retired audience pauses. Review and enable it with an organization note
or the built-in policy. The upgrade never republishes a note to the organization.

## Behavioral endpoints

`session.manifest` returns the registered Rust tool definitions and the same
`HarnessPolicy::project_instructions` used by the native composers. Its
`lifecycle_events` lists only hooks that the registered Rust prompt handles. Project
instructions augment the native prompt; they do not replace it.

For all four guarded backends, [`Session.connect`](../apps/cloudflare/src/Session.ts)
routes `loopGuard` to `session.guard`. [Rust policy](PROMPTS.md#inside-one-turn)
decides admission. The following lifecycle endpoint supports the Claude
compatibility API.

`session.lifecycle` accepts nanocode's serialized `ClaudeLifecycleInvocation` plus
an explicit `root_session_id`. Nanocode omits the root identity from its serialized
invocation, so the host must carry it separately. Both identities are checked.
`UserPromptSubmit` loads current authorized context. A task session also gets its
canonical `task_start`. `Stop` rejects an attached task without a durable question,
external wait or reviewable outcome. Unsupported lifecycle events fail explicitly.

`session.before_tool` exposes the same native pre-tool hook for runtime dispatch.
An allow result is only the organizational check, not external-action approval.
`session.tool` applies that check and invokes the same Rust tool used locally.
Both preserve nanocode's tool-call identity, model, turn, instruction revision and
origin. Subagent calls fail rather than inheriting a parent's private scope.
The tool endpoint cannot dispatch host-only commands. Memory reads retain uncertainty and
source age. Shared memory is organization-scoped; member-private tasks, sources and
actions do not become shared merely because they occupy the same object.

## Connect native inference

`apps/cloudflare/src/Session.ts` loads the manifest from an authenticated, private
organization binding. It returns nanocode-ts configuration and runtime options:

```ts
import * as Native from 'nanocode-ts/cloudflare/session'
import * as Session from './Session.ts'

const connection = await Session.connect({
  organization: stub, scope, session, provider, model, signal,
})
const report = await Native.run({
  module: agentModule, sql,
  session, request, prompt, metadata, recover, signal, check,
  configuration: { ...configuration, ...connection.configuration, scope: session },
  runtime: { ...connection.options, dispatch },
})
```

This TypeScript fragment assumes a provisioned private session. The host
supplies the selected backend configuration and a guarded dispatch
function. Pass the same provider and model to `Session.connect` and the
runtime. A catalog-bound session checks both together with the installed tools.
`check` revalidates the admitted Rust permit. Supply `recover: null`
for ordinary turns. Only a newly authorized request may name an acknowledged
prior request to cancel. Use `Chat.create` for the full admission, event,
cancellation and settlement contract. Review uses a separate private session.

Instructions augment the native prompt. `TurnStart` loads current memory and task
context. `BeforeTool` and `Resume` check current authority. `TurnStop` blocks incomplete
attached tasks; ordinary sessions may finish without a task record.
Each fresh turn also compares explicitly selected memory pins with current authorized
records. Changed, forgotten and missing pins are marked without rewriting the binding
or automatically injecting new bodies. See [pinned memory drift](PROMPTS.md#pinned-memory-drift).

The generic nanocode-ts API is `RuntimeOptions.loopGuard`. The callback transports
session, root, turn and tool identity to `session.guard`. The Rust WASM bridge installs
nanocode `LoopGuard`; the organizational Rust policy evaluates the decision. Old WASM
modules without this capability fail before guarded execution. Guarded sessions use
the full native runtime, not the resume-only optimization. Existing `claudeHooks`
and the legacy organizational lifecycle endpoints remain available.

Guard callbacks are read-only and may repeat on recovery. Tools own mutations and
explicit human commands own approvals. Unknown external outcomes require reconciliation,
not automatic execution. Shared memory grants neither tool permission nor permission
to accept a task. A reviewable task is not runnable until its human-controlled lifecycle
allows it.

## Hosted directory API

`Directory.create` exposes authenticated JSON commands only. It uses `Api.create`
for the HTTPS, same-origin bearer, bounded-body and no-store boundary. No static
assets or browser credential storage are supplied. Mount it on a host-selected
`/directory/api` endpoint; former page, script and style routes are rejected.

The host selects the authenticated member's exact scope, organization stub and
enabled choices. Each choice has `id`, `label`, an exact `execution` provider/model,
and an unselected `ContextSnapshot`. Rust adds current personal preferences and the
admitted account catalog, selected procedures and immutable context digest. Client
commands cannot supply scope, account, policy, model, catalog or execution grants.

```ts
const directory = Directory.create({
  authenticate: authenticateHostBearer,
  requestBytes: env => env.apiRequestBytes,
  target: async (principal, request, env) => {
    const admitted = await resolveMemberDirectory(principal, request, env)
    if (!admitted) return null
    return {
      organization: admitted.organization,
      scope: admitted.scope,
      choices: admitted.enabledChoices,
      open: async ({ binding, execution }) =>
        provisionPrivateChat(binding, execution, admitted),
    }
  },
})
```

The resolver and provisioner are host functions, not identity or provisioning
services supplied by the library. `provisionPrivateChat` must idempotently bind one
private object to the exact registered binding and backend/model, install its
configured transport/budgets and `Chat.create`, and return a same-origin conversation
resource path without query credentials. Clients send commands to that resource's `/api`; the path does not serve a page. `Chat.create` rechecks current authority and actual
installed contracts before opening. Never map a new ID onto another private object,
reset an existing budget, silently replace configuration or expose fixture setup RPCs.
Refresh host choices from the actual enabled configuration on each directory request.

Rust `records::hosted::Directory` owns the commands:

- `read`: current private foreground sessions, preference/catalog drift, host
  choices and only spaces the authenticated member belongs to. Overflow fails
  explicitly; this catalog is not paginated yet.
- `session_new` / `session_review`: generate a native UUIDv7 or rereview that exact
  ID, choice and optional predecessor without starting inference.
- `session_create`: confirm the exact digest and call `SessionRegistry::prepare`.
  Changed preferences, catalog, role or account require new review. After a lost
  response, retry the same ID/digest to recover the receipt, not another session.
- `session_open`: recheck the stored digest, current preferences/catalog and enabled
  host choice, then return the registered binding for the host provisioner. Opening
  neither submits input nor grants publication, sending, learning or task execution.
- `space_create`, `space_member`, `archive_space`: organization-revision CAS over
  existing Rust space rules. Active members can create; space/organization owners
  manage members and archive/reopen. Viewers cannot manage. Revoked members lose
  access; archived spaces remain visible to their members.

Space creation reserves a `space-<id>` account identifier, not a credential or a
connected-account grant. Space chat (`space_send`, `space_messages`)
runs through the full Team handler on the host Worker's `/api`, not this adapter;
see [Spaces](SPACES.md#spaces). On the Worker, `space_member` also accepts the
email a teammate signs in with and maps it through `MEMBERS`; an unknown address
answers 409 naming it. `candidates` also lists `MEMBERS` teammates who have not signed
in yet, and adding one admits them to the team as their first sign-in would. Members
the owner revoked are neither offered nor readmitted. The host Worker runs [the agent in a
space](SPACES.md#the-agent-in-a-space) on a contributor's `@agent` mention
when the host's model plan is signed in. Rust admits the turn in organization
SQL: it records the sender, creates the space's session with the space's
account and builds the prompt from the space's messages. The space session's
object runs the turn with the shared `chatPolicy` limits and no member
connectors. The organization service admits a space scope only for that open
turn's session commands and rechecks the sender's contributor role on every
check. The Worker copies a finished reply into organization SQL when a member
reads the space. Any contributor can stop the running reply with `space_stop`.
The reply can [ask its sender one question](TASKS.md#tool-questions), which
only that contributor answers with `space_question`.
When the agent cannot answer, the message records why: no signed-in or
unconfirmed plan, a running reply, an oversized thread, a spent reply
budget or a start failure. Eligible posts without an agent mention can get a [first
pass](SPACES.md#the-agent-in-a-space) after the post returns. A busy
space can defer that decision until a later read. Rust builds
it and records its decision, and the Worker runs it as one tool-free request
to the decision model in a separate directory object. The owner picks the
model for each role with `model_roles {roles: {chat, decision, hand}}`, from
the models the plan serves; the snapshot shows them as `models`. Chat defaults
to `MODEL`, decision to the plan's cheapest model (or `MODEL`) and hand to
`MODEL`. A session keeps the model it started with, so a new chat model applies
to new private threads and starts a space's next reply in a new session. Tasks
and attention keep `MODEL`. The `hand` setting is stored. The
[task provisioner](../apps/cloudflare/host/DirectoryObject.ts) uses the
host model even when a machine attaches. A client cannot choose another
member's private account.
A new post cannot steer a running space reply. A contributor can
[follow up on an existing space task](TASKS.md#space-task-decisions).
Private threads support [correction and queued messages](CLOUDFLARE.md#correct-a-running-conversation).
`delete_session` and `delete_space` run in Rust first; the Worker then erases
each returned session's object (transcript, memory review, hand grant and
lease, and alarm) and
answers 409 if any erase fails, so a repeat finishes it. See [archive and
delete a chat](LOCAL.md#archive-and-delete-a-chat). For [shared proposal
review](SPACES.md#space-learning), the Team route accepts `space_learning`.
The Worker passes the authenticated principal and command to Rust.
An open-space contributor can nominate one existing post. An organization
publication requires the reviewer's own write grant. No agent runs.
For [space draft review](SPACES.md#space-writers), bind `SPACE_WRITERS`
as host configuration. The Worker forwards the configuration separately from
the public operation. Rust validates each grant on preview and approval.
No credential or external dispatch is involved.

The Team API supports [archive and reopen](SPACES.md#archive-and-reopen)
and exposes the [space session catalog](SPACES.md#space-history).
The Worker creates the space reply session on its first admitted
turn, including one triggered by a first pass. Use `space_messages` even
before a session exists. A [space task](SCHEDULING.md#hosted-execution) uses
a separate session and admission. Only eligible task sessions can attach
a machine. Space replies have no private member connectors or private thread
review. Management controls do not
grant organization-memory publication or access to private transcripts.

Use the [Team API](CLOUDFLARE.md#worker-and-adapter-coverage) for action review and task
answers. Directory does not forward those commands. Directory does not support
one-turn binary inputs or paged session lists. The [chat fixture](../apps/cloudflare/checks/chat.ts)
exercises authenticated native chat, artifact readback and space management
through Directory in local workerd on all four scripted backends. These checks
do not establish real identity, deployment, model effectiveness or space execution.

## Team command handler

The bridge calls the [portable Team handler](../crates/runtime/team/src/api/team.rs)
through `team_execute`. `Organization.team()` runs a command against the
organization object's SQL for a principal authenticated by the host. The
handler still checks current membership on every operation. CRM egress and local
hands are refused. Conversation and provider sign-in operations stay with the host:
a `binding` request returns a member's registered foreground binding, after the same
access and operator-role checks as the native conversation handler, so the host can
run that conversation with `Chat.create` in a private session object.

This is a private RPC over the same Rust handler, not a public authenticated route.
[The host Worker](CLOUDFLARE.md#host-worker) supplies verified principal mapping and JSON routing.
The Rust handler is headless. The Worker bundles [the client](../apps/cloudflare/host/ui.mjs).
The generic directory API is a separate adapter for host-configured
account and backend choices and space management.

### Host integration

1. Provision and register an immutable, user-reviewed foreground `SessionBinding`
   through the trusted organization service. Use a native UUIDv7 session ID for Codex.
   Route that session to its own private object. Do not take scope, account, model,
   operating policy or binding from a client command. Task-attached sessions are refused
   here; they run only through an admitted task event.
2. Create and retain **one** `Chat.create` promise for the private object's lifetime.
   Supply the pinned application and nanocode WASM modules, the object's SQLite storage,
   authenticated organization stub, registered binding and host-selected provider/model.
   `configuration` is nanocode's `AgentConfiguration`, with explicit positive
   `max_tokens`; credentials belong only in the host's `dispatch` implementation.
3. Supply positive `policy` limits: `max_turns` per session, `requests_per_turn`,
   `request_bytes` per provider request and `timeout_ms` per admitted turn. The timeout
   must fit the host's signed 32-bit timer range. Also supply normal engine/SQL limits.
   They are caller policy, not library defaults. Persisted turns and dispatch counts
   prevent an object restart or repeated request ID from resetting admission budgets.
4. Mount `Api.create` on a host-selected `/private/<resource>/api` route.
   The adapter accepts JSON POSTs only; GET/static asset requests return 405.
   The host authenticator verifies a bearer and the target resolver selects an exact
   organization-qualified private session resource. A URL ID alone is not authority.

Private-object composition, with host-owned values:

```ts
const chat = await Chat.create({
  module: organizationModule, agentModule, storage: ctx.storage,
  organization, binding, configuration, policy, limits, sqlValueBytes,
  dispatch: authenticatedProviderDispatch,
  waitUntil: work => ctx.waitUntil(work),
})

// Private RPC only; identity comes from the verified HTTP host, never the body.
return chat.control(identity, command)
```

The HTTP composition mirrors the existing hand-control adapter:

```ts
const api = Api.create({
  authenticate: authenticateHostBearer,
  requestBytes: env => env.apiRequestBytes,
  target: async (principal, request, env) => {
    const resource = await authorizedPrivateSession(principal, request, env)
    if (!resource) return null
    return { control: command => resource.stub.converse(resource.identity, command) }
  },
})
```

The authenticator, resolver, provider dispatch and `converse` RPC are host functions,
not built-in identity services. The RPC delegates to the retained `chat.control` above.
Keep configuration, raw organization commands and SQL private. The fixture worker's
unauthenticated setup routes and synthetic bearers are **not** deployment entrypoints.

A host can pass the existing `connection.history` and `connection.hand` transports;
hand-backed Code Mode also requires nanocode `cells`. Setup checks the manifest and
optional attachment without calling a provider. No disconnected/unsupported hand is
silently replaced with unrestricted local tools. The text-only foreground checks do
not establish combined hand/chat application acceptance; the independent hand checks remain.

The chat command surface is read/send/stop over one provisioned binding. The
directory API separately lists, reviews and creates immutable private sessions.
The full Rust control RPC supports canonical action/task operations; the narrower
directory/chat routes do not compose human answers or binary attachments.
Task-attached sessions are refused by foreground admission unless the host presents
the exact admitted task event (see [hosted execution](SCHEDULING.md#hosted-execution)).
The session checks the outgoing task request in Rust. Only the event revision
and request ID travel back to the organization for the
[receipt](TASKS.md#task-event-receipts) after a match. Reading a receipt
does not schedule a turn. [Space replies](#hosted-directory-api) cannot
record private task input. The Worker coordinates [session recovery, review
and reply watches](REVIEW.md#one-alarm-per-private-session). Live acceptance remains open.

### API admission and recovery

Clients submit explicit request IDs and poll authenticated `read` responses for
public assistant progress, provider/model, budgets and canonical turn state.
The embedded JSON endpoint serves no browser assets. The [Worker](CLOUDFLARE.md#host-worker)
serves the signed-in client separately. Clients must not
silently replay writes or treat HTTP success as model or business success.

The embeddable [`Api.create`](../apps/cloudflare/src/Api.ts) adapter requires
HTTPS outside loopback development. Its API accepts same-origin JSON bearer
POSTs with bounded bodies and no cookies. The [host Worker](CLOUDFLARE.md#host-worker)
instead verifies the Access assertion. A local server bearer cannot authenticate
a Worker request.
The Team adapter rejects foreign origins, query parameters and client-supplied authority fields.
Responses are no-store with a restrictive content-security policy. Authentication runs
on every HTTP request. Rust checks exact binding and current organization membership
before reads, admission, hooks, tools and provider dispatch/release. Revoking a host
credential blocks new HTTP access; independently revoke execution authority in the
organization when an admitted turn must stop. Neither can retract already-disclosed text.

Admission is persisted before native submission. A retry of the same request ID and
prompt returns its receipt, not another provider call. Changed payloads, stale predecessors
and overlapping turns fail. Stop marks the Rust permit before native cancellation.
The next message after cancellation, failure or an unresumable restart needs explicit
acknowledgment of the interrupted turn. Cancellation cannot undo dispatched work. Missing native state
is an error, never a silent fresh session. Existing unmanaged native logs require an
explicit migration rather than automatic adoption.

A restart preserves the submitted input and the last partial reply. Recovery
depends on who owns the running turn.

| Evidence after restart | Next step |
| --- | --- |
| No matching host handoff, including markers from an older host | Keep `host_restarted` and the partial text. A read or duplicate submission cannot launch a model call. |
| A prior completed turn and a valid native checkpoint | After an interruption the member can acknowledge the exact request and submit a new message. The SDK may cancel only the identified pending work. |
| First reply interrupted and no usable native checkpoint | Acknowledgment alone cannot recreate the session. Review a replacement session. |
| Matching host handoff for an eligible ordinary reply | Resume the same native request within its original deadline and remaining budget. |

The [session object](../apps/cloudflare/host/SessionObject.ts) persists the
request ID, process ID and deadline supplied to `waitUntil`, retaining the
sender and origin when available. It also schedules a wake. A host that supplies no saved `handoff` to `Chat.create`
gets explicit recovery. The [Rust bridge](../apps/cloudflare/bridge/src/chat.rs)
matches all three fields to the running SQL turn before restoring any context.
The next authorized command or alarm can resume it. Task machine leases
have their own [recovery rules](MACHINES.md#development-machine). The original tool result or an unknown outcome goes back to the model.
A failed resume can start a replacement request only before native input
acceptance, any request charge and any correction dispatch.

Task turns, automatic updates, research, routed turns, unanswered
[tool questions](TASKS.md#tool-questions) and unconfirmed corrections remain
interrupted. An unanswered question stays available for the next turn.
Unrelated or multiple pending entries require inspection.
The [workerd checks](../apps/cloudflare/checks/chat.ts) cover managed recovery
during a streamed answer and after a tool call. The [frozen cases](IDEAS.md#offline-evaluation-coverage)
exercise both interruption paths without a persisted handoff.

On the private read path, `host.turn_evidence` reports the latest observed
phase for a request, including input acceptance, model activity, tool starts
and unmatched results. A deadline or a missing final is distinct from
a completed answer. The markers store no message text, arguments or result
bodies. Missing telemetry cannot prove that a tool did nothing. A partial
answer or a final text event without a terminal receipt remains uncertain.

The [Rust chat host](../apps/cloudflare/bridge/src/chat.rs) counts each
model request before dispatch. It sets nanocode's `hedge.cap_percent` to
zero for budgeted chat and attached tasks. A slow response therefore
cannot start a speculative duplicate that consumes the remaining budget
or cancels the final answer. The turn-start guard reports the available
budget. Once the last request is in flight, a final answer is still valid.
The pre-tool guard blocks another tool because there is no request left
to inspect its result. Earlier writes and pending approvals survive.

Spaces, private Threads and task Threads reuse native session history. Each
request includes tool results from the current reply. The host limits the
whole encoded request to 2,000,000 bytes, independently of the 200-call budget.

[`Chat.ts`](../apps/cloudflare/src/Chat.ts) caps nanocode's automatic compaction
window at one token per eight budget bytes (250,000 tokens on the Worker).
At roughly four bytes per token this leaves half for growth, escaping, signatures
and images. That estimate never replaces the exact byte check.

Existing sessions can already exceed the limit, even on a summary call.
For oversized Claude and Codex requests, [the bridge](../apps/cloudflare/bridge/src/chat/inputs.rs)
selects older exchanges to omit, oldest first. Within one long reply it can
replace older tool outputs with explicit notices, keeping call IDs and the
newest batch of results. [The transport](../apps/cloudflare/src/Turn.ts)
marks omissions for the model and checks the encoded size again before sending.
This changes only the outgoing request. The current prompt, new attachments,
instructions and saved conversation stay intact. The model may need a reminder
of an older decision. The host never resubmits an earlier tool call to recover it.

An automatic summary can itself hit a provider limit before the next message
reaches the model. On HTTP 400 or 413 for an explicit Claude or Codex summary,
the Worker tries once with less history. It aims for half the rejected bytes
and sends only a strictly smaller request. A refusal of Claude's server summary
can still use nanocode's tool-free text summary. Neither path reruns the turn.
The Worker logs summary start, completion or failure without message content.
An interrupted summary in a resumable chat follows the same saved turn as other
model calls. A lost task execution still requires settlement before new work.

On a host size refusal or provider HTTP 413, Claude can summarize once with
media placeholders and continue. The host skips this fallback for turns with
new images. Summary and follow-up calls use the original budget and deadline.
If no summary fits, the turn stops.

| Interrupted reason | What to do |
| --- | --- |
| `budget_exhausted` | The next model request exceeded `requests_per_turn`. Hosted task Threads [can resume automatically](SCHEDULING.md#hosted-execution) after this limit or the turn deadline. For a direct chat or Space reply, inspect existing work and submit a fresh, scoped message with the interrupted ID in both `after` and `acknowledge` if more work is needed. |
| `request_too_large` | The host or provider rejected the request size and automatic recovery was unavailable or failed. Inspect earlier effects and [review a clean continuation](LOCAL.md#clean-continuation-after-an-oversized-request). The session and organization objects check the source snapshot and current permissions. Concurrent work can advance the original session. |
| `recovery_required` | A continuation stopped before the host observed native admission or a model request. Inspect native pending state and receipts. Preserve the session for review. |

For terminal local budget refusal the bridge records the cause, then signals
cancellation while the pinned SDK still owns the active request. The refused
request never goes to the provider. This avoids the [earlier pending-request
failure](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#request-limit-recovery). It cannot clear a pre-existing
unconfirmed cancellation. Never resubmit an uncertain effect. Reconcile
the last saved revision and action receipts before a reviewed replacement.
Acknowledgment authorizes no external action, approval or memory publication.
The total session limit, deadlines and attached task permit still apply.

`waitUntil` is host scheduling, not an exactly-once completion guarantee. The deadline
uses cooperative native cancellation, not a CPU-preemption guarantee.

Memory injection and tool decisions still run through the same Rust `HarnessPolicy`.
Drafts stay pending. The chat transport cannot send business messages or
publish memory. The Worker separately enables [private review](REVIEW.md#private-scheduled-memory-review)
by default on first input. A custom host must install its own schedule.
The organization object receives authorized tool intents, never the thread receipt store.

The conversation API opens an already-provisioned private session. Directory
commands support reviewed creation/replacement and host-configured backend choices;
the host still provisions the object. The full private projection has a byte limit.
Use [receipt pages](CLOUDFLARE.md#private-receipts-and-waits) for bounded reads.
One-turn file inspection is [local only](PROMPTS.md#disposable-attachment-inspection).
The hosted session adapter uses durable gates and must keep transient bytes out.
These are embeddable backend adapters, not a deployed identity service or UI.

## Authenticated computation hand

The optional `Hand.create` adapter belongs to a **private session object**, not the
organization object. It uses nanocode's existing `Remote.accept` transport and the
portable Rust `HandHost`/`HandCore` contract. Rust owns the binding, one-use grant,
lease, catalog validation and permitted wire operations. TS owns WebSocket and SQL I/O.
There is no role-to-tool matrix or general RBAC engine.

Create one adapter instance for the object lifetime:

```ts
const hand = Hand.create({
  module: organizationModule, storage: ctx.storage, organization: stub,
  limits, sqlValueBytes, timeoutMs,
})
```

Through an **authenticated private host command**, bind the exact registered
`SessionBinding`, then call `hand.issue(expiresAtMs, workbenchLimits)`. The caller
must prove its identity and its grant for that session before invoking either
method. User-supplied scope fields are not proof. Only the WebSocket upgrade goes
through `hand.fetch(request)`; never expose `issue`, `revoke`, organization commands
or raw SQL as unauthenticated HTTP endpoints or model tools.

The issue response contains `{token, binding, workbench, expires_at_ms}`. Deliver it
only to the authorized hand operator. The object persists its token hash, not the
bearer itself. Keep the response out of logs and transcripts. Start the native hand
with the response on stdin, not in its arguments or environment:

```sh
target/debug/remorse-local hand-attach \
  wss://your-host.example/your-private-session-hand 2097152 30000 < grant.json
```

The local `hand_attach` API accepts the same grant after explicit scope/limit
review and starts the same Rust client. The authenticated snapshot reports Connecting until the host
accepts the catalog, then Connected or Stopped with a recovery hint; `hand_disconnect`
stops the owned transport. No browser form is supplied.

The server accepts at most one active attachment per member. Grant limits must fit its
configured workbench policy; they are never silently reduced. Other members cannot
inspect or disconnect it. Membership changes and access-link reissue stop the old
attachment; computations recheck local membership before execution and result release.
The cloud host independently checks its own exact binding, membership and task state.
Possession of a local member link is not proof of a cloud identity.

Bearer grants are not stored in organization SQL, snapshots or exports.
Only the current process retains non-secret connection metadata. Disconnecting an
API client leaves the hand running; stopping or restarting the service
closes it without reconnecting. A lost HTTP response is uncertain: refresh status
before retrying. Local disconnect is not cloud grant revocation. Use the server's
authenticated cloud controls below to revoke an unused or retained lease. The loopback
check routes are not a production control plane.

### Authenticated grant controls

`apps/cloudflare/src/HandControl.ts` composes with the host's existing authenticator,
in the same callback style as nanocode-ts `App.create`. It adds no roles, tool-permission
matrix, credential database or login service. The host must verify a bearer credential
and select an authorized private session resource before invoking the Rust controls:

```ts
const controls = HandControl.create({
  authenticate: authenticateHostBearer,
  requestBytes: env => env.controlRequestBytes,
  target: async (principal, request, env) => {
    const resource = await authorizedSessionControl(principal, request, env)
    if (!resource) return null
    return {
      handUrl: resource.handUrl,
      control: command => resource.stub.controlHand(resource.identity, command),
    }
  },
})
```

Here `authenticateHostBearer` is the application's real, verified authentication
implementation, not a decoded token or user-supplied identity header.
`authorizedSessionControl` maps that identity and route to its authorized organization,
member and exact registered session. These are host functions, not library
exports. Neither function may take trusted scope from the command body.
The private session object's `controlHand(identity, command)` delegates to
`hand.control(identity, hostSelectedPolicy, command)`. Its policy has `provider`,
canonical `workbench` limits and positive `max_lease_ms`; derive the provider from the
session's actual backend configuration. Bind the registered session first. Keep this
RPC private. Mount `controls.fetch(request, env)` only on the authenticated control
route; other organization commands remain private.

The HTTP adapter requires native bearer POSTs with JSON, no ambient cookies or
browser-origin headers, and host-bounded request bytes. It returns no-store responses
and redacted errors. The Rust control checks the authenticated exact binding and
current organization membership before inspection or mutation. Issuance also checks
task execution authority and backend support. Revocation still works after a task
becomes terminal or the configured backend no longer supports hands. Host credential
revocation is enforced by the authenticator on every control request; it does not
itself cancel an already-issued hand lease. Explicitly revoke that lease when needed.

The local server exposes the same controls: `hand_host_connect` to a reviewed HTTPS
control endpoint with a host-issued credential, then `hand_host_command` with
`issue` (exact binding, policy and expiry review; the one-use bearer is never
returned), `inspect` or `revoke` (stale revisions fail). `hand_host_forget` drops
the credential, which lives only in process memory, without revoking a cloud lease.
The client requires HTTPS outside loopback, follows no redirects, rejects
credential-bearing URLs and refuses limits above host policy. Lost responses stay
uncertain: inspect before revoking or reissuing, and never replay. Revocation
cannot undo a computation already dispatched. Loopback checks
imply no deployment or production sign-in.

Protect and remove the grant file according to your credential-retention policy.
The last two arguments are maximum frame bytes and connection timeout milliseconds.
WSS is required except for loopback development. Credential-bearing URLs and query
strings are rejected by the client. A bearer can establish only one connection to
its exact bound object. Expired, reused and wrong-object tokens fail.

After `hand.ready()`, compose the session and install nanocode's existing host-cell
adapter. Spread the host's provider settings and limits first so the connection
supplies the bound session, tools and hand configuration.

```ts
const connection = await Session.connect({
  organization: stub, scope, session, provider, model, hand,
})
await runtime.open({
  ...configuration, ...connection.configuration, scope: session, provider, model,
}, {
  ...connection.options,
  dispatch,
  cells: HostCells.create({
    evaluate: LoaderCells.create({ loader: env.LOADER }),
  }),
})
```

The host needs a Cloudflare Worker Loader binding for these isolated orchestration
cells. The pinned `LoaderCells` implementation gives them no outbound service.
The local workerd fixture demonstrates the binding without a Cloudflare account.
Do not replace it with unrestricted `eval` in the organization object.

Rust supplies the canonical tool definition and invocation guidance. Code Mode
calls `tools.workbench_run({hand: "workbench", script, files, outputs})`; nanocode's
Rust hand router performs the nested call. Do not override the returned Code Mode
configuration with direct orchestration. A direct host call cannot dispatch this
hand through the organization tool endpoint.

For [artifact inputs and private saves](WORKBENCH.md#private-artifact-revisions),
the session checks the connection around staging and settlement. Rust on
the organization object verifies the binding and task policy, resolves the
revision, and checks returned bytes before writing. Only the session holds
the pending destination in memory. Loss of a reply requires readback.
The workbench tool schema changed. Update the attaching CLI and Worker
together. A stale hand catalog fails attachment.

Claude, Codex and Antigravity are checked through their native loops. **Pi cannot
enable this Cloudflare hand adapter:** its pinned embedded path lacks the required
Code Mode hand calls. Setup reports that limitation before inference. Pi still
supports the organizational tools and the separate native local server hand. No
provider substitution or unguarded fallback occurs.

The only advertised capability is the bounded offline workbench. Its catalog must
exactly match the issued limits and canonical schema. Host files, peer transfer,
network grants, capability requests, brain callbacks and arbitrary remote cells
are rejected. No transcript, source store or credential directory is mounted.

Each dispatch and result release revalidates current session membership and task
state through Rust. Protocol frames also check session/root/connection identity.
Tokens are transport grants, not approval to send, publish shared memory or accept
tasks. Scratch results remain private unless a separately authorized tool saves or
publishes them. See [workbench limits](WORKBENCH.md).

Runtime disposal, lease expiry or disconnection closes the attachment. Object or
hand restart does not reconnect or replay dispatched work. After interruption,
reconcile the native turn; explicitly revoke any retained lease, issue a new grant
and reconnect. A new connection is not authority to repeat an uncertain operation.
Authenticated grant issue/inspect/revoke controls exist in the local server through
the host-control adapter above. The host Worker's only grant client is the
[development machine](MACHINES.md#development-machine). WebSocket hibernation, automatic
reconnect and external business connectors are not supplied here.
