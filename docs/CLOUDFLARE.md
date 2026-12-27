# Cloudflare organization service

The [example Worker](#host-worker) installs a subset of the [portable
Rust harness](FOUNDATION.md). It verifies Cloudflare Access and serves
one JSON endpoint. A custom host can compose the adapters independently.
Start with the route you actually intend to call.

| Goal | Entry points |
| --- | --- |
| Verify without deployment | [Build](#build-and-verify), [release exercise](#release-decision-check), [verification boundary](#verification-boundary) |
| Understand the installation | [Object topology](#object-topology), [ownership](#ownership), [plan configuration](#configure-a-plan) |
| Embed a backend | [Organization RPC](#compose-a-private-object), [native inference](#connect-native-inference), [Workspace](#hosted-workspace-api), [Team](#full-desk-handler), [chat](#hosted-conversation-api) |
| Resume private work | [Receipts and waits](#private-receipts-and-waits), [budget and interruption](#api-admission-and-recovery), [history](#private-history), [task recovery](TASKS.md#hosted-execution) |
| Review knowledge | [Schedule](#private-scheduled-memory-review), [publish a proposal](#hosted-proposal-review-api), [compare corrections](#joint-correction-review), [review a starter procedure](ORGANIZATION-MEMORY.md#starter-procedures) |
| Connect evidence | [Issues](#github-issues), [corrections](#source-corrections), [one-time sample](#connection-learning), [attention](#scheduled-attention) |
| Add a trusted adapter | [Writer readback](#verified-writer-results), [reply observations](#direct-reply-observations), [computation hand](#authenticated-computation-hand) |

## Worker and adapter coverage

The [example Worker](../apps/cloudflare/host/Worker.ts) authenticates Cloudflare
Access requests to `POST /api`. The owner configures a Claude plan directly
or a ChatGPT plan through the Codex relay. Rust makes the memory, revision,
task and approval decisions. The host supplies identity and transport.

| Entry point | Example Worker commands | Verification boundary |
| --- | --- | --- |
| [Team](../crates/runtime/desk/src/desk/team.rs) through private `Organization.desk` RPC | `sessions`, `session_new`, `session_review`, `session_create`, `session_files` for retained imports, `roles`, `role_read` and owner `role_save` | [Worker checks](../apps/cloudflare/checks/host.ts) use synthetic Access identities and exercise private file selection, member isolation and stale review. Catalog and role contracts also run natively and in WASM. |
| [GitHub Issues](#github-issues) | `github_catalog` previews the configured account and tools. `catalog_read` and `catalog_replace` manage the member's catalog. | Private foreground chat and explicitly enabled task reads with synthetic GitHub responses. |
| [Connection learning](#connection-learning) | `connection_learning` with one-time consent, private review, independent edits and approvals, and discard. | Scripted assignments and Codex. A selected guide appears in a fresh reviewed session. Reconnecting grants no sampling authority. |
| [Scheduled attention](#scheduled-attention) | Owner-only `attention` with `read`, `enable` or `pause`. | Local workerd and scripted Codex. Multiple accounts, pending reply, edited copy, dismissal, separate task start, selected chat and stale result refusal. |
| Team `tasks` | Record, start or explicitly delegate, [wait for a signal](TASKS.md#one-shot-event-waits), [resume on readback](#verified-writer-results), [watch a direct reply](TASKS.md#direct-reply-watches), answer the exact question, inspect outcomes and accept. Hosted callers cannot run `admit` or `tick`. Only the configured owner gets automatic execution. | Scripted Codex traverses the authenticated route, Rust loop and workerd alarms. The optional [`TASK_QUOTA` binding](TASKS.md#hosted-task-quota) meters the owner across sessions. Source-specific webhook verification and deployed recovery remain open. |
| [Team operations](../crates/runtime/desk/src/desk/backend.rs) | `snapshot`, `draft`, `copy_preview`, `revise`, `revise_reply`, `endorse`, `dismiss_action`, [private artifact inspection and downloads](DELIVERABLES.md#opaque-binary-delivery), `morning` planning, attributed space messages, [shared proposal review](LOCAL-DESK.md#space-learning), [space documents](DELIVERABLES.md#space-documents) and [task decisions](TASKS.md#space-task-decisions) | [Desk checks](../checks/desk-contract.rs) reject peer and stale endorsements and verify `send_authorized: false`. The [Worker HTTP check](../apps/cloudflare/checks/host.ts) edits, endorses, restarts and dismisses a draft. A member can [suppress and restore](LOCAL-DESK.md#quiet-unchanged-work) a proposal through Worker HTTP. Other planning controls have portable checks. [Space agent replies](#hosted-workspace-api) run on the host Worker. |
| Private [session object](../apps/cloudflare/host/SessionObject.ts) | `conversation`, `conversation_page`, `conversation_receipt`, `conversation_recovery`, `conversation_send`, `conversation_stop` and `memory_review` for eligible foreground sessions | Each private chat's review starts at its first message with the [default limits](#private-scheduled-memory-review). The host checks exercise private continuation, pending proposals and alarm recovery. Publishing a saved copy requires separate approval. |

For a custom host, `Workspace.create` offers `new_session`, `review_session`,
`create_session` and `open_session` with host-configured choices and space
management. `Desk.create` can route read, send and stop to a private `Chat.create`
instance. The example Worker does not mount these as additional HTTP endpoints.

The [private history](#private-history) and [computation hand](#authenticated-computation-hand)
transports are optional. The example Worker installs history in private foreground
chat only and leaves the hand disconnected. Scripted adapters exercise four
backends for history. The hand also needs Code Mode cells.
Pi rejects that configuration at setup. See [backend coverage](BACKENDS.md#verified-integration)
before selecting a transport. Local workerd checks establish no deployed service
or real plan entitlement.

## Object topology

[`Host.ts`](../apps/cloudflare/host/Host.ts) selects object keys. Only
the [Worker](../apps/cloudflare/host/Worker.ts) accepts public application
traffic. The arrows below represent calls within the example installation.
A private RPC must never be mounted directly on the public API.

```mermaid
flowchart TD
    Access["Access identity and same-origin POST /api"] --> W["Worker"]
    W -->|"Team operations"| O["OrganizationObject"]
    W -->|"Member lookup and wake"| D["DirectoryObject"]
    W -->|"Registered binding"| S["SessionObject"]
    D -->|"Reserve or settle"| O
    D -->|"Exact task request"| S
    S -->|"Guards and scoped tools"| O
    S -->|"Private inference"| N["Nanocode agent WASM"]
    N -->|"Guarded dispatch"| V["SDK plan vault and egress"]
    S -->|"Authorized read"| T["Target private session"]
    O --> R["Rust harness WASM and SQL"]
```

| Object key | Durable responsibility |
| --- | --- |
| `ORGANIZATIONS` by organization | Membership, scoped stores, shared knowledge, immutable bindings, task reservations and the organization wake index. Sharing an object grants no cross-member access. |
| `DIRECTORY` by organization | Owner lookup and task alarm delivery. The [directory](../apps/cloudflare/host/DirectoryObject.ts) requests a Rust scheduling decision before contacting a session. |
| `DIRECTORY` by `attention/organization` or `learning/organization/principal/project` | Separate instances for source sweeps and one-time connection learning. Their consent and checkpoints are independent of foreground chat. |
| `SESSIONS` by organization and session | [Private runtime](../apps/cloudflare/host/SessionObject.ts), native gates, intake, chat receipts, review and [one physical alarm](#one-alarm-per-private-session). An authorized history query reads the target's own log. |
| `PLANS` for the organization | [SDK vault and transport](../apps/cloudflare/host/Model.ts) for the owner's configured plan. No model credential belongs in an organization tool result. |

A transaction protects one object's storage. Across objects, reconcile by
the original request, revision and receipt. A missing reply cannot prove a
write failed. Keep [task settlement](TASKS.md#hosted-execution) separate from
[publication recovery](#hosted-proposal-review-api) and [writer readback](ACTIONS.md).

## Ownership

| Component | Implementation |
| --- | --- |
| Shared organization state | One organization Durable Object, using nanocode-ts `Sql.create` |
| Memory, source, learning, actions, tasks | Existing Rust `Brain` and scoped stores |
| Turn context and completion decisions | Rust `HarnessPolicy` through nanocode `LoopGuard` on every enabled backend |
| Organization tool checks | Shared `HarnessPolicy::before`, followed by existing Rust tools |
| Lifecycle ordering, failure decisions, durable receipts and interrupted-hook recovery | Nanocode Rust SDK |
| Native session, inference and hand transport | Nanocode Rust SDK |
| Callback marshaling and Cloudflare host I/O | Thin nanocode-ts bindings |

The TypeScript layer supplies synchronous SQL, the host clock and randomness.
[`Engine.bind`](../apps/cloudflare/src/Engine.ts) pairs one Rust endpoint with
nanocode-ts `Sql.create` and runs each command inside a storage transaction.
A failed command discards its WASM instance. Changing host limits refreshes both
organization and desk bindings. Private session and organization storage stay
separate. The [Rust bridge](../apps/cloudflare/bridge/src/wasm.rs) decodes each
typed command and refuses unexpected suspension without replaying the operation.

Lifecycle callback failures reach Rust unchanged. The SDK blocks failed
`UserPromptSubmit`, `PreCompact`, `Stop` and `SubagentStop` hooks. Observational
events retain diagnostics without blocking. A persisted intent without an outcome
reports uncertainty and does not repeat the callback. Completed receipts replay
without calling the host again. Application-specific memory, authorization and task
decisions remain in `HarnessPolicy` and the Rust organizational brain. These effectful lifecycle
receipts are separate from read-only loop guards, which may recheck current policy.

## Build and verify

First acquire dependencies explicitly:

```sh
scripts/bootstrap
scripts/bootstrap-cloudflare
```

Both SDK sources are tracked under `vendor/`. Bootstrap acquires locked
dependencies without replacing source. Use the [subtree update workflow](SDK.md#updating-upstream)
for upstream merges. This is a source build, not an upstream release claim.

Then build and check without dependency downloads:

```sh
SHIPPY_REMOTE_BUILD=0 scripts/check
SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

Use Node 26 for the host. The cloud check requires the repository Rust toolchain, the WASM target and
permission to open a loopback socket. It uses pinned workerd and local disk SQL.
No account token, model credential or Cloudflare resource is used. Its workerd
configuration contains no outbound network service. Generated bundles, logs and
databases stay under ignored `output/`.

Bootstrap installs the pinned wrapper's locked dependencies and links the local
package through the host's npm lockfile. `build-cloudflare` checks that link,
runs the SDK's own `build:ts`, then builds application WASM and the SDK's `front`
agent WASM with Antigravity and Pi enabled. The host imports package exports.
The [boundary check](../apps/cloudflare/checks/boundaries.mjs) verifies the package location and catches deep imports and
direct inbox driving in the application. The agent
build reads the SDK through `vendor/nanocodex`, a tracked symlink to
`vendor/nanocode`. Native and WASM builds share one Rust tree. The wrapper's
`sdk-revision.json` must match the imported baseline in `nanocode.rev`.
`scripts/verify-cloudflare-sdk` checks ancestry, metadata and actual source tree IDs.
Tracked local SDK edits are supported; stage new files before building.
Both builds are locked and offline.
The application applies stricter indexed-access and optional-property checks against
compiled dependency declarations. This is a focused source build, not a full
nanocode-ts release build. Generated agent WASM lives in `output/cloudflare-sdk/agent.wasm`.

A host can instead supply the agent module built by nanocode-ts:

```sh
NANOCODE_AGENT_WASM=/path/to/verified/nanocode_wasm.wasm SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

This explicit artifact input preserves the application's compiler wrapper and avoids
rebuilding the SDK inside a host workspace. The artifact must come from the exact
imported revisions and actual working SDK trees, including local edits.
The inference checks reject an old module without the callback ABI. An adjacent `artifact.json` must record `nanocode_ts`, `nanocode_ts_tree`, `sdk`, `sdk_tree`,
`sha256` and `bytes`. The verifier checks both revisions and the artifact bytes
and both source trees before compiling or running checks. A receipt establishes
local provenance, not a signed release.
If the source build fails, preserve the compiler wrapper and inspect the
toolchain and build logs. For a supplied module, use a source path outside
`output/cloudflare-sdk/agent.wasm`. The build copies it to that destination
after verifying the adjacent receipt. An artifact check cannot establish
that the full wrapper release builds from source.

## Organizational handoff

After the Worker build, run
`(cd apps/cloudflare && node checks/host.ts --decision --handoff)`.
The [scenario](../apps/cloudflare/checks/handoff.ts) uses local workerd,
two synthetic members and the same SQL state across process restarts.
It also runs with `scripts/check-cloudflare`.

1. Correct an active request, inspect the schedule, isolate a calculation
   and delegate two excerpt checks. Require the correction in model input,
   two distinct private completions, the corrected draft and no early run.
2. Confirm the schedule through owner controls. Pass the reviewed copy to
   the [native writer fixture](../crates/org-harness/examples/reviewed_delivery.rs).
   It tests refusal before approval, verifies the exact ticket and simulates
   one acceptance. A fixture-only bridge checks and imports that receipt into
   the originating draft. No production writer or external account is involved.
3. Verify readback, restart, reject a wrong reply and submit duplicate exact
   observations concurrently. Require one automatic reply update. Pause the
   schedule, restart and verify that it remains paused.
4. Extract the corrected method, refuse a bad rehearsal, approve a fresh
   result and transfer only the reviewed packet. Have another member review
   and apply it to unseen inputs. Check stale access, cancellation, delayed
   evidence, a lost child and an attempted tool call during automatic delivery.

This is the scripted recovery check. The [behavioral acceptance gate](IDEAS.md#organizational-handoff-gate)
counts model errors and human interventions separately.

## Release decision check

After [building the Worker](#build-and-verify), run one complete scenario
from the repository root. The full `scripts/check-cloudflare` gate includes it.

```sh
(cd apps/cloudflare && node checks/host.ts --decision)
```

The [host fixture](../apps/cloudflare/checks/host.ts) starts an isolated
local workerd, signs synthetic Access identities and simulates the provider
and source transports. The [driver](../apps/cloudflare/checks/decision.ts)
uses the Worker's normal `POST /api` commands for business operations.
The fixture's separate inspection endpoint checks for selected markers
in model requests. Positive controls confirm the intended text reached
the scripted transport. No inspection route ships in the example Worker.

| Actor | Inputs and authority | Observable result |
| --- | --- | --- |
| Leadership | Reviewed account, release procedure, own private sessions, organization write access | Existing brief and draft revised. Conflicting proposals remain private through inspection and edit. |
| Operations | Explicit organization write access | Concurrent correction adds a rollback requirement. A stale approval cannot erase it. |
| Engineering | Organization read access, owns a release space | An old conversation and a new session retrieve the approved note. A member shares a separate checklist. |
| Legal | Contributor to the release space | Can update the checklist. Cannot read engineering's private artifact or the customer draft. |
| Accounts | Viewer of that space | Reads the checklist, cannot change it. Uses a reviewed excerpt and current organization memory in a private conversation. The customer message stays pending. |

Eight process stops test recovery on the same local disk. Three separate
initial work from revision, a saved edit from approval and the legal update
from the customer draft. Two cover a [source correction](#source-corrections)
before approval and recovery of the saved receipt afterward. Three exercise a separate task across
[writer readback](#verified-writer-results), an armed reply watch and replay
of the same receipt after settlement.
Neither release draft executes. Checks include a changed issue, denied
refresh, repeated approval, stale edits and membership withdrawal. See the
[full sequence and limits](IDEAS.md#first-acceptance-case).

This route exercises private sessions and explicit human contributions.
The [scripted provider](../apps/cloudflare/checks/decision-provider.ts)
controls inference decisions. The test does not run an agent in a space,
send a message, simulate an elapsed week or measure real-model quality.

## Local evaluation transport

Both evaluation modes start the actual private session and organization
objects in local workerd. Neither mode deploys the Worker. The default mode
uses scripted responses. In [live Codex mode](SDK.md#live-codex-comparison)
the local test driver claims a pending model request once, after the host
rechecks authority, and returns the response to the same request ID. Login
material stays in Node. This test transport is absent from production routes.
It does not qualify Access, the production relay, PlanVault or deployment.

The interruption cases buffer a metered provider response, expose its first
text fragment, then kill workerd and reopen the same private storage. The
model has already generated the rest of that response. This measures local
receipt recovery and replay prevention, with the full generation counted.

## Compose a private object

Import the generated `org_harness_cloudflare.wasm` as a Worker WASM module. Pass it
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
can start newly requested work. Record-only proposals stay unstarted.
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

## Hosted workspace API

`Workspace.create` exposes authenticated JSON commands only. It uses `Desk.create`
for the HTTPS, same-origin bearer, bounded-body and no-store boundary. No static
assets or browser credential storage are supplied. Mount it on a host-selected
`/workspace/api` endpoint; former page, script and style routes are rejected.

The host selects the authenticated member's exact scope, organization stub and
enabled choices. Each choice has `id`, `label`, an exact `execution` provider/model,
and an unselected `ContextSnapshot`. Rust adds current personal preferences and the
admitted account catalog, selected procedures and immutable context digest. Client
commands cannot supply scope, account, policy, model, catalog or execution grants.

```ts
const workspace = Workspace.create({
  authenticate: authenticateHostBearer,
  requestBytes: env => env.deskRequestBytes,
  target: async (principal, request, env) => {
    const admitted = await resolveMemberWorkspace(principal, request, env)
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
Refresh host choices from the actual enabled configuration on each workspace request.

Rust `desk::hosted::Desk` owns the commands:

- `read`: current private foreground sessions, preference/catalog drift, host
  choices and only spaces the authenticated member belongs to. Overflow fails
  explicitly; this catalog is not paginated yet.
- `new_session` / `review_session`: generate a native UUIDv7 or rereview that exact
  ID, choice and optional predecessor without starting inference.
- `create_session`: confirm the exact digest and call `SessionRegistry::prepare`.
  Changed preferences, catalog, role or account require new review. After a lost
  response, retry the same ID/digest to recover the receipt, not another session.
- `open_session`: recheck the stored digest, current preferences/catalog and enabled
  host choice, then return the registered binding for the host provisioner. Opening
  neither submits input nor grants publication, sending, learning or task execution.
- `create_space`, `space_member`, `archive_space`: organization-revision CAS over
  existing Rust space rules. Active members can create; space/organization owners
  manage members and archive/reopen. Viewers cannot manage. Revoked members lose
  access; archived spaces remain visible to their members.

Space creation reserves a `space-<id>` account identifier, not a credential or a
connected-account grant. People-only space chat (`space_send`, `space_messages`)
runs through the full desk handler on the host Worker's `/api`, not this adapter;
see [Spaces](LOCAL-DESK.md#spaces). On the Worker, `space_member` also accepts the
email a teammate signs in with and maps it through `MEMBERS`; an unknown address
answers 409 naming it. `candidates` also lists `MEMBERS` teammates who have not signed
in yet, and adding one admits them to the team as their first sign-in would. Members
the owner revoked are neither offered nor readmitted. The host Worker runs [the agent in a
space](LOCAL-DESK.md#the-agent-in-a-space) on a contributor's `@agent` mention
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
unconfirmed plan, a running reply, an oversized conversation, a spent reply
budget or a start failure. Every other message gets a [first
pass](LOCAL-DESK.md#the-agent-in-a-space) after the post returns. Rust builds
it and records its decision, and the Worker runs it as one tool-free request
to the decision model in a separate directory object. The owner picks the
model for each role with `model_roles {roles: {chat, decision, hand}}`, from
the models the plan serves; the snapshot shows them as `models`. Chat defaults
to `MODEL`, decision to the plan's cheapest model (or `MODEL`) and hand to
`MODEL`. A session keeps the model it started with, so a new chat model applies
to new private chats and starts a space's next reply in a new session. Tasks
and attention keep `MODEL`. A client cannot choose a member's private account.
Steering a running space reply and executing space tasks remain unavailable; private chats support [correction and queued messages](#correct-a-running-conversation).
`delete_session` and `delete_space` run in Rust first; the Worker then erases
each returned session's object (transcript, memory review, hand grant and
lease, and alarm) and
answers 409 if any erase fails, so a repeat finishes it. See [archive and
delete a chat](LOCAL-DESK.md#archive-and-delete-a-chat). For [shared proposal
review](LOCAL-DESK.md#space-learning), the Team route accepts `space_learning`.
The Worker passes the authenticated principal and command to Rust.
An open-space contributor can nominate one existing post. An organization
publication requires the reviewer's own write grant. No agent runs.
For [space draft review](LOCAL-DESK.md#space-writers), bind `SPACE_WRITERS`
as host configuration. The Worker forwards the configuration separately from
the public operation. Rust validates each grant on preview and approval.
No credential or external dispatch is involved.

The Team API supports [archive and reopen](LOCAL-DESK.md#archive-and-reopen)
and exposes the [space session catalog](LOCAL-DESK.md#space-history).
The hosted desk creates a space's agent session on the first mention it
starts. A space containing only human messages has no session IDs. Read the
messages with `space_messages`. The service refuses every other space-scope
command, including hands, memory review, task turns and source reads. Management controls do not
grant organization-memory publication or access to private transcripts.

Use the [Team API](#worker-and-adapter-coverage) for action review and task
answers. Workspace does not forward those commands. Workspace does not support
one-turn binary inputs or paged session lists. The [chat fixture](../apps/cloudflare/checks/chat.ts)
exercises authenticated native chat, artifact readback and space management
through Workspace in local workerd on all four scripted backends. These checks
do not establish real identity, deployment, model effectiveness or space execution.

## Hosted conversation API

`Chat.create` belongs to one **private session Durable Object**, alongside its native
nanocode gate store. `Desk.create` supplies authenticated JSON
read/send/stop HTTP transport, not static assets or a browser application. Neither adapter belongs in the shared organization object.
The Rust `bridge/src/chat.rs` contract reuses `ConversationLog`, `SessionRegistry`
and nanocode's native gate store. The SDK owns native inbox execution. Rust owns
memory policy, task admission and approval. A foreground turn's tool list and
tool calls carry its admitted message, so the agent can file a
[remember request](ORGANIZATION-MEMORY.md#remember-requests) for approval.

### Branch at an earlier answer

To try another approach from a previous answer, finish the active turn and
read the latest conversation revision. Choose the request ID that produced
the answer and a fresh canonical UUIDv7 for the destination.

```json
{"op":"conversation_branch","session":"<parent>","command":{"destination":"<fresh-uuidv7>","request":"first","revision":8}}
```

Check the returned `branch.transcript`, role, current catalog and preferences.
Repeat the command with `digest` inside `command` to create the branch.
Send its first new request with no predecessor. A changed conversation,
context or destination invalidates the reviewed digest. Repeat the exact
creation request to recover a lost acknowledgement while the inputs are
current. If installation in the private object fails, the child cannot start
empty. A changed source needs fresh review and a fresh destination.

The host obtains the cut from the idle source session. Rust preserves
completed text turns in order, including corrections confirmed in model
input. The last selected entry must have a substantive assistant answer.
The cut excludes later messages, tools, pending work, credentials, approval
state and files. It refuses images in the prefix, interrupted or waiting
turns, generated turns, uncertain corrections, clean-recovery sources and
oversized evidence. Pi lacks the inherited transcript path. The provider
receives the historical roles through nanocode. There is no resubmission
of the original prompts or cloning of hidden provider state.

The organization registry holds the cut's source, revision, request and
digests. The destination session holds the private transcript. Its own
conversation log starts empty. Branches also block cross-session history
lookup so the parent’s later text cannot return through that tool.
Ordinary current memory and separately authorized tools still apply.
For an oversized request, use [clean continuation](LOCAL-DESK.md#clean-continuation-after-an-oversized-request).

### Correct a running conversation

Use the running request as `after` on the authenticated hosted desk.
Each private message has its own request ID. Use a fresh UUID. The host
reserves generated IDs for task, machine, action and SDK completion events.

| Intent | Command | What happens |
| --- | --- | --- |
| Save a draft | [Queue `enqueue`](LOCAL-DESK.md#queued-private-messages) | Stays outside the model until explicit promotion. |
| Send after this turn | `conversation_queue` with `send_next` | Admits a new turn on successful settlement. Multiple instructions keep their order. |
| Use a saved correction now | `conversation_promote_now` | Moves exact queued text into the active turn's correction receipts. |
| Correct this turn | `conversation_steer` | Offers the correction to the active nanocode request at the next available model boundary. |

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"send_next","revision":0,"request":"next","after":"running","prompt":"Summarize the unresolved decisions."}}
```

```json
{"op":"conversation_steer","session":"session-id","request":"correction","after":"running","prompt":"Use the last closed period."}
```

To move saved text into its original running turn, supply the queued
request ID and current queue revision. Omit the text. This consumes the
queue entry and records the correction in one transaction. Retry the same
command to read its receipt. Check the status before acting on the result.
A retained or uncertain correction never resubmits itself.

```json
{"op":"conversation_promote_now","session":"session-id","request":"next","after":"running","revision":1}
```

For `enqueue` or `send_next`, you can include `images` beside `command`
using the same data URLs and limits as a direct send. For an image-only
message, use an empty prompt. The private queue lists ordered image IDs.
The session stages bytes separately until the message is deleted or
admitted as a new turn. A restart preserves both. A missing image or
changed limit blocks admission without consuming the item. Images cannot
steer a running turn. Use normal promotion or send next.

Read the queue revision before changing it. A successful promotion consumes
that queue entry and appends its turn in one SQL transaction. A stop, error
or host interruption leaves pending text available for inspection. Review
the interrupted turn before explicitly acknowledging and promoting anything.
A queued human response can answer a wait. An automatic result cannot.

Read `turn.corrections` or repeat the same steering request to check its receipt.
Reusing its ID with different content or a different parent fails. One
unresolved correction is allowed at a time. Existing request and page limits
still apply. A correction cannot undo a dispatch or approve a revised draft.

| Receipt | Evidence |
| --- | --- |
| `retained` | The host kept the correction privately. The current execution could not take it. |
| `uncertain` | The host recorded the offer and has no conclusive SDK outcome. |
| `accepted` | Nanocode accepted the correction. The provider request is unconfirmed. |
| `model_input` | The complete, uniquely marked correction appeared in a recognized user input on a successful provider request. This cannot prove compliance. |

After a host restart, an `accepted` or `uncertain` correction interrupts the turn.
Inspect the partial reply and the correction before deciding how to continue.
A confirmed `model_input` allows resuming the same native request. The host
cannot start over from the original prompt alone after dispatching a correction.
A `retained` correction stays private and does not block recovery.

No receipt triggers a retry as a new instruction. After explicit acknowledgment
of an interrupted turn, the SDK can cancel a remaining queued correction only
when the parent receipt identifies it exactly and cancellation confirms removal.
Other pending work still requires review. For a successful example, use
[procedure learning](CATALOG.md#learn-from-a-private-conversation) to generalize
the corrected method.

### Isolated analysis and background research

A private foreground conversation offers three tools for selected text.
`analyze_excerpt` waits for one answer. `delegate_research` returns a child
ID after budget admission. `cancel_research` discards a pending result by ID.
Cancellation cannot recall a dispatched request. Supply `question` and
`excerpt`. Optional `fields` require an exact object of string values. Missing,
extra or malformed fields fail visibly. No attachment handles are accepted.

The child gets the source wording alongside the question. Its instructions
ask it to preserve relevant names, labels, quantities and qualifications
even if the question paraphrases them, and to separate what the source says
from independent verification. These are [model instructions](IDEAS.md#organizational-handoff-gate).
Rust validates the output shape and budget. It does not certify factual
accuracy or retain an extra copy of the excerpt for matching.

[Rust](../apps/cloudflare/bridge/src/chat/research.rs) binds each child to
the session, parent request, tool call, owning process and deadline.
[FirstPass](../apps/cloudflare/src/FirstPass.ts) starts a fresh nanocode
session on the configured turn model with one dispatch charged to the parent.
Only the submitted text and contract enter that call. There is no inherited
history, search, hand, connector or approval authority. The parent chooses
the excerpt, so sensitive details included in that text reach the model.

The session alarm drains explicit member input, pending action updates and
then eligible background results. A child that lost its process before
recording a result is reported as interrupted. Settled evidence survives
restart. The host never repeats a lost dispatch. A generated
`org-research-` turn cannot call tools or supply human instructions. The
provider may still see prior tool definitions in a resumed session. Execution
checks remain mandatory. These are single-request excerpt checks, with no
autonomous ability to gather new evidence from an account.

### Automatic status updates

An ordinary private conversation can also [wait for a reply or its deadline](ACTIONS.md#private-conversation-reply-watches)
through the same delivery path. A trusted host adapter must attest a match.

A trusted [verified action readback](ACTIONS.md#private-action-updates) can
resume the originating private session. The existing session alarm coordinates
pending chat work, task recovery and review. On settlement the Rust controller
selects an explicit next message before a status update. One request can carry
several eligible results. Additional pages stay pending. Normal permission,
session, model and budget checks apply. A generated status turn gets no hand,
cells or host tools. It cannot dispatch a follow-up. Task waits and spaces keep
their own paths.

Archiving a private chat blocks new automatic queue, result and machine
wakes at admission. Already admitted work can settle. Pending messages
remain visible to their owner. Reopening alone leaves the queue intact.
Explicitly promote the first saved input to resume the chain.

The session rereads the canonical outstanding revisions. Delivery requires the
complete block in a successful provider request. An idle duplicate readback can
repair a missed host notification without replaying a delivered revision. The
organization commit and session notification cross two objects. If the call
fails between them, redeliver the identical trusted receipt. If admission is
blocked, `host.continuation` reports `review_required`. Inspect the queue,
turn state and permissions. The host retains the work without repeated alarm
attempts. An interruption requires human recovery.

### Adaptive model routing

The hosted desk uses the discussion model assigned at session creation.
There is no automatic model-selection call. Changing the chat role applies
to new sessions. The decision role still handles separate work such as
choosing whether to reply in a space. It cannot switch the chat model.
The deployment script warns about obsolete `modelRouting` settings and
omits them. The Worker ignores an old `MODEL_ROUTING` binding.

For an older session that allowed per-turn changes, Rust returns to the
configured model at the next settled turn through nanocode's native resume
API. A session that pinned its opening model keeps that model, even when it
was the alternate. Acknowledged interruption recovery still checks the
restored model before submitting new work. The receipt for a previously
routed chat records `configured_model` and `charged: false`. For a previous
selector with reasoning settings, `thinking` resets to nanocode's default
for the model actually restored, including on recovery. An existing
hand restriction or model conflict still requires a reviewed replacement.
The [restart checks](../apps/cloudflare/checks/routing.ts) and
[model transition checks](../apps/cloudflare/checks/escalation.ts) verify
one executor request, preserved history and the pending draft on both plans.

#### Isolated classification experiment

[Classification remains open](IDEAS.md#model-classification). The following
describes the low-level test fixture, including how to reproduce earlier
experiments. Only the fixture passes a routing configuration directly to
`Chat.create`. The deployed host passes `routing: 'configured'`. Clients
cannot submit a model, routing policy or reasoning setting with a turn.

1. [Rust](../crates/core/harness/src/routing.rs) checks the current prompt
   and up to 23 prior entries, plus compactions and token pressure. User and
   assistant messages, calls and results count separately. A failed tool
   blocks selection on the next turn. Later in the window, a failure
   combined with browser, authentication or financial activity still
   keeps the base model. A subsequent successful call does not erase it.
   Rust skips classification for slash commands,
   attachments, tasks, spaces, exact catalog pins, hands, recovery, unsafe
   or incomplete context, and turns with just one request available.
   For an image turn the wrapper passes only the attachment count to
   routing. With per-turn routing this skips the selector and uses the
   base executor. The executor receives the images through nanocode.
2. An eligible turn gets one isolated nanocode request to the alternate,
   with no organizational tools, hand, memory injection or approval authority.
   The Rust classifier instructions occupy the system prompt. The input
   contains the current request once, up to seven preceding entries and
   aggregate signals. Tool arguments and result bodies stay out.
   `signals.history_limited` flags compaction or entries omitted from the
   local scan’s summary, including private commentary and prior images.
   The router remembers only the most recent inline attachment’s request
   ID within the scan window. Older sessions have no such marker until
   another attachment arrives. Oversized requests use the base model.
   The selector has its own session ID in the same private SQL store.
   The selector shares the turn's request count, byte limit and deadline.
   `timeout_ms` must be shorter than the turn deadline. A charged attempt
   counts even on failure.

   The selector judges the hardest operation in the entire next turn,
   including unfinished work. It should reserve `easy` for low-risk
   transformations of visible material. Deriving a conclusion, checking a
   rule or using a tool calls for at least `medium`. Unclear requirements
   call for `needs_info`. Only a valid `{"difficulty":"easy"}` selects the
   light setting. All other answers and selector failures keep the base
   setting. Withdrawal or cancellation stops the turn. If stopped
   during opening classification, an explicitly acknowledged follow-up
   can start the executor on the base model without replaying the selector.
3. With `per_turn: true`, each eligible turn starts from the configured
   base. A light opening can lead to a harder follow-up on the base and
   back to the alternate. Nanocode changes the executor only between
   settled turns. It retains the session ID, native message roles, tool
   results, memory hooks and pending approvals. No transcript is resubmitted
   as a new instruction. All tool rounds in the turn use the same choice.
4. After an interruption, inspect the receipts and explicitly acknowledge the
   interrupted request. Recovery skips classification and checks the model
   restored by nanocode before submitting the new prompt. A choice recorded
   before an outage can differ from the last model that actually ran.
   An unexpected session or model blocks submission. Acknowledgment grants
   no approval and the host never retries the old request automatically.

The [routing history](../apps/cloudflare/bridge/src/chat/routing/history.rs)
uses the conversation already in SQL. It adds tool names, call fingerprints
and outcome or activity flags to the session record. It does not copy
transcript text, raw tool payloads or commentary into those flags. They
cannot grant authority, change shared memory or approve a draft. Older
sessions can supply only the last tool observations saved before upgrade.
Earlier tool events are unavailable. An explicitly truncated tool preview
keeps the base model while it remains in the window. The [measured
results](IDEAS.md#routing-under-uncertainty) separate
selection costs from the quality of the routing decisions.

Omitting `per_turn` keeps the opening model pinned. With an effort pair
the selector can still change reasoning on that model. Keep a single
routing policy per session. A host-supplied `escalate` policy conflicts
with per-turn routing.

Read `host.routing` on the latest turn for the selected model, reason,
request ID, whether the selector was charged and optional thinking level.
`previous_model` records a change of selection. An interrupted turn's
selection alone cannot establish dispatch or completion.
Existing fixed sessions stay fixed. If a routed session's configuration
changes, reads and stops remain available. Restore its exact configuration
or use a fresh session for new work. Use a separate hand session when
the alternate is pinned. [Worker checks](../apps/cloudflare/checks/routing.ts)
inspect the outgoing model, effective effort and isolation across restarts.
[Switch checks](../apps/cloudflare/checks/escalation.ts) exercise both
providers with a draft revision and failures before and after dispatch.

### Private receipts and waits

For a single request use `{"op":"conversation_receipt","session":"…","request":"…"}`.
The private session adapter calls this `{"op":"receipt","request":"…"}` and
returns the receipt under `conversation`. The desk returns it directly.
The receipt identifies the request, current log revision and whether it is
`latest`. Poll only while `poll` is true. Display `state.answer` on completion,
`state.question` on a wait or `state.reason` on interruption. Earlier requests
remain addressable. A historical wait is no longer an open question.
The receipt omits submitted text, partial output and process identity.
The hosted desk can read it after a host model change. Sending on the old
binding keeps the original model while the plan serves it.

On the local desk or example Worker, post
`{"op":"conversation_page","session":"…","window":{"limit":5}}`.
On the private session adapter use `{"op":"page","window":{"limit":5}}`
and read `conversation`. Pass the returned `next` as `window.cursor` until
it is null. The cursor identifies one session, revision and preceding request.
If the log advances, restart paging. Oversized pages fail explicitly. Paging
bounds the response. The underlying SQL conversation still has a total byte budget.

Only final private foreground answers can signal a handoff. A first line of
`[waiting:human]` or `[waiting:browser]` followed by a nonempty question produces
`{"status":"waiting","kind":"human","question":"…"}` or the browser equivalent.
The model run ends. Waiting consumes no active timer, holds no provider call
and schedules no automatic resumption. Earlier waits remain historical receipts.
Only a wait at the end of the log is pending. Stop polling that request on
`waiting` as well as `completed` or `interrupted`. Show the question and retain the handoff kind.
A marker without a question interrupts the turn as a missing final answer.
On the immediate next turn the Rust guard supplies the question as historical
context. It cannot authorize work or certify a result.

Reply with `conversation_send`, a fresh request ID and `after` set to the waiting
request ID. Existing membership, session, model, budget and approval checks still
apply. A reply can redirect the work. It grants no browser access or effect approval.
Interrupted turns still require acknowledgment. Task questions use their own tools.
Upgrade readers before enabling writers that emit `waiting` receipts.

Private and space replies may end with a line holding only `[replies]`, then
one to three replies of at most 80 characters, one per line. The log removes
the block and records `"suggestions":["Push","Keep it local"]` on the
`completed` or `waiting` state. A block with another shape stays in the text.
The app shows suggestions on the latest reply only and sends a pick as a
normal message. Task turns receive no reply guidance.

### Full desk handler

The bridge exports the shared portable operation handler (`desk_execute`) from
`org-harness-desk`, not the native application. `Organization.desk()` runs one desk operation over the
organization object's SQL for a principal that the host already authenticated. The
handler still checks current membership on every operation. CRM egress and local
hands are refused. Conversation and provider sign-in operations stay with the host:
a `binding` request returns a member's registered foreground binding, after the same
access and operator-role checks as the native conversation handler, so the host can
run that conversation with `Chat.create` in a private session object.

This is a private RPC over the same Rust handler, not a public authenticated route.
[The host Worker](#host-worker) supplies verified principal mapping and JSON routing.
No presentation is bundled. The generic workspace API remains the narrower path
for host-configured account/backend choices and space management.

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
4. Mount `Desk.create` on a host-selected `/desk/<resource>/api` route.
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
const desk = Desk.create({
  authenticate: authenticateHostBearer,
  requestBytes: env => env.deskRequestBytes,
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
workspace API separately lists, reviews and creates immutable private sessions.
The full Rust control RPC supports canonical action/task operations; the narrower
workspace/chat routes do not compose human answers or binary attachments.
Task-attached sessions are refused by foreground admission unless the host presents
the exact admitted task event (see [hosted execution](TASKS.md#hosted-execution)).
The session checks the outgoing task request in Rust. Only the event revision
and request ID travel back to the organization for the
[receipt](TASKS.md#task-event-receipts) after a match. Reading a receipt
does not schedule a turn. [Space replies](#hosted-workspace-api) cannot
record private task input. The example Worker coordinates task and review
alarms. Live acceptance remains open.

### Private scheduled memory review

Every private chat is reviewed by default. A member's first message in a
private foreground session enables review with the host's
[`reviewPolicy`](../apps/cloudflare/host/Host.ts): a pass at most every 15
minutes, only after new human messages and once the reply has finished, up to
6 model requests a pass and 20 passes (120 requests) over the chat's life.
Review stops while 10 proposals wait for the member. A review left incomplete
resumes at the member's next message while that budget lasts. The budget never
renews. Proposals appear in Memories and save only after the member approves them.
An explicit `enable`, `retry` or `pause` replaces the default for that chat.

To read or change one chat's review, send an authenticated JSON POST to `/api` with the
registered private foreground session ID. The Worker derives the principal,
organization, project and model from authenticated state and the stored binding.
Task and space sessions are refused. Generated task prompts cannot become human
evidence.

```json
{"op":"memory_review","session":"<session-id>","command":{"op":"read"}}
```

Use the returned revision in the next command. For example, the following
policy replaces the default with up to two attempts and eight requests total.

```json
{
  "op": "memory_review",
  "session": "<session-id>",
  "command": {
    "op": "enable", "revision": 0,
    "policy": {
      "interval_ms": 60000, "timeout_ms": 10000, "attempts": 2,
      "requests": 8, "requests_per_attempt": 8, "request_bytes": 500000,
      "page_gates": 1000, "page_bytes": 1000000, "proposals": 2
    }
  }
}
```

Use `pause` with the latest revision to stop review and keep pending proposals.
The same envelope accepts [joint review](#joint-correction-review) and
[proposal controls](#hosted-proposal-review-api).
An ambiguous response calls for a fresh read before any further mutation.

#### Context at review boundaries

Set `adjacent_gates` to a positive integer in the `enable` or `retry` policy
to let a reviewer resolve a reference across a page boundary. Omit it to
keep the default of one review window. Choose a gate count that can cover
a complete turn. This option extends private reads within the bound session.
It grants no access to another session. Upgrade the Worker before setting it.
Older controllers reject policies containing the new field.

The model calls `org_review_source` with `{}` first. When the window starts
after the beginning of the session, it can then request
`{"adjacent":"before"}`. When `through` is below `available`, it can request
`{"adjacent":"after"}`. Each request scans at most `adjacent_gates` native
gates under the same `page_bytes` bound. The read cannot pass the end
of the history available when the attempt began. It returns only the neighboring turn on that side.
Repeated reads cannot walk farther. The normal model request and time
limits still apply.

The [Rust reader](../crates/runtime/harness/src/memory/hosted/adjacent.rs)
uses nanocode's gate ranges and the same role projection and human
receipts as the review window. Missing, compacted, unfinished or
unverifiable context cannot stand in for a complete turn. The reviewer
must leave uncertain changes alone. It can cite only a human excerpt
from the current window in a proposal. Before advancing the cursor, Rust
rereads each returned neighbor and checks its digest. A mismatch leaves
the attempt incomplete. Only the current window advances.

#### One alarm per private session

`SessionObject.alarm()` calls Rust `org_harness_desk::alarm`. Nanocode's
`WakeIndex` stores only deadlines under `private/task` and `private/review`
in this object's SQL. The host commits each schedule change and the earliest
physical alarm together. Before outbound work, Rust selects one due source and
arms its recovery deadline. The other source keeps its deadline, even on a tie.
Early delivery dispatches nothing. Draining the last task acknowledgment clears
only the task deadline. A review read or pause also checks for pending task
records from before the index existed. Missing entries become due immediately.
Indexed retries keep their original deadlines.

The alarm grants no authority to dispatch. Task settlement still requires the
exact admitted request. The directory handles organization task reservations
separately. Rust `memory::hosted` owns review admission, completion, provenance,
private proposals, cursors and budgets. Nanocode owns inference and gates.

#### Embedding the review adapter

Retain one reviewer in the **private source-session object**, alongside its native
gate SQL. Supply the same organization binding and source backend configuration as
foreground chat; the export format is pinned when the reviewer is bound. The
reviewer creates a fresh Rust UUIDv7 native session per attempt, so it never learns
recursively from its own transcript. Raw source text, exported context, model
responses and proposals stay private. Only authorized memory reads and explicitly
approved audience-specific copies reach the organization object.
The cursor belongs to this one source session. An authorized cross-session review
coordinator with per-session cursors is not installed.

For a standalone reviewer that owns the object's only alarm, use the default
scheduler. When embedding alongside tasks, pass the same `Alarm.create` scheduler
to `Review.create` and the session's task handler as in [`SessionObject.ts`](../apps/cloudflare/host/SessionObject.ts).

```ts
const review = Review.create({
  module: organizationModule, agentModule, storage: ctx.storage,
  organization, binding, configuration, limits, sqlValueBytes,
  dispatch: authenticatedProviderDispatch,
})

async function alarm() { await review.alarm() }

// Private RPC: identity is selected by the authenticated host, not the request body.
await review.control(identity, { op: 'read' })
await review.export(identity, afterGateSequence, gateCount)
```

Use `Desk.create<Env, Principal, Review.Command>` to apply the existing bearer,
same-origin, no-cookie, bounded-body and no-store HTTP boundary to review commands.
Export can be a separately authenticated host route invoking `review.export`.
The host must route these calls to the correct organization-qualified private
object; exposing raw organization commands or fixture setup endpoints is unsafe.
Mount `Desk.create<Env, Principal, Review.Command>` on a private review API route.
The host's `target` returns `{ control: command => privateSession.reviewControl(identity, command) }`;
that RPC delegates to `review.control`. Select the identity and organization-qualified
object from authenticated host state, never client-supplied scope.
The [review fixture](../apps/cloudflare/checks/review-worker.ts) shows how to
compose these objects. Never deploy its unauthenticated setup routes.

### Hosted proposal review API

1. Authenticate and read the private proposal's human excerpt, source session,
   request, timestamp or omission, interpretation and uncertainty.
2. Search/inspect the current authorized audience before choosing a correction
   target. A replacement carries its exact base revision and complete new text.
3. `edit` saves an audience-specific copy, evidence and uncertainty privately.
   Shared publication must not automatically copy private source text or identifiers.
   The source conversation must be settled. Editing stamps its SQL revision.
   A new turn before approval or an older unstamped copy requires a fresh
   edit. This check covers the originating chat only.
4. `approve` is a separate human command over the saved revision. Rust checks
   that conversation revision while recording publication intent and creates an
   immutable mutation and request ID; memory CAS enforces current authority. The
   model reviewer has no publication tool. No frontend confirmation is synthesized.
5. Read the receipt and canonical note. Stale corrections preserve the private edit
   but require rereview; dismissing a proposal does not delete canonical memory.

`edit`, `approve`, `dismiss`, `reconcile` and `retry_publication` carry the current
private review revision and proposal ID. `inspect` and paged `search` take only an
audience plus ID/query; Rust derives the actual space from the bound identity.
The approved note's `MemberReview` provenance contains the reviewer and the
**reviewed** evidence/uncertainty, not private source identifiers or automatic
quotations. Sanitization is a human review duty, not a DLP guarantee. Memory
approval does not grant external-action or hand authority.

Publication intent persists before organization RPC. A lost response, restart or
revocation leaves it **writing/uncertain**, not editable, dismissed or approved
again. `reconcile` is read-only. If no receipt is found, the intent remains
uncertain; only `retry_publication` resends the same immutable mutation.
Its request-bound receipt prevents duplicate application, even if a prior call
arrives late. No alarm or refresh retries publication. Revocation cannot undo an
already-committed note. A recovered receipt remains valid if the note was later
changed; the response distinguishes that current revision from the approval revision.

The private controller reads unversioned, `review-v2`, `review-v3` and `review-v4`
records for the bound provider. The next write upgrades older records to
`review-v4` using their exact stored bytes for the revision check. Existing
drafts, publication intents and receipts survive. Older readers reject
the new marker. Upgrade readers before enabling writes and keep them in
place for recovery. Nanocode gates and organization memory are unchanged.

A session's review stays paused until its first message arms the default.
`enable` requires the current revision and an explicit policy:
`interval_ms`, `timeout_ms`, lifetime `attempts` and provider `requests`,
`requests_per_attempt`, `request_bytes`, `page_gates`, `page_bytes` and pending
`proposals`. All limits are positive. The provider output limit is the host's
`configuration.max_tokens`; `dispatch` must not hide unbudgeted retries.
These are request/attempt limits, not a dollar-denominated billing guarantee.
Increasing lifetime limits is an explicit new policy decision. Enable, pause and
retry never reset accumulated counts.

Rust decides when work is due. The adapter commits SQL state and alarm scheduling
in the same storage transaction. Duplicate alarms do not dispatch duplicate work.
A window with no completed turn yet defers without a model request while
the turn is running. Missed intervals coalesce. Budget exhaustion, missing
history, unsupported human input and interrupted native execution remain visible;
none means "successfully reviewed nothing." A restart or deadline fences the old
attempt. `retry` requires the current revision, exact incomplete attempt ID in
`acknowledge`, and explicit policy. It starts a new attempt; it never resumes an
uncertain provider call. The shared alarm never retries publication.

`org_review_source` returns the private window alongside `memory_index`,
the same bounded SQL hints as a foreground turn. The session and current
membership are checked before release. Each page has a cursor when more
entries remain. Titles and summaries are untrusted clues. Only an explicit
read supplies a body. An index failure leaves the source unread.

A reviewer can finish with `no_durable_signal` after inspecting the window
and index. A proposal also requires a successful memory search or read
and an exact human excerpt. A correction needs the specific read described
below. The finish result must match the number of proposals.

Once a model review starts, advancing the cursor also requires a native
completion receipt and a final authorization check. Rust rereads the exact
range and its human receipts before committing the cursor and private
proposals together. The same commit replaces `last_review` with any brief
`skipped` explanation and `question` from `org_review_finish`, or null if
both are absent. Only the member can read this private review detail.
A question does not start a task, send a message or authorize a write.

Newer appended turns wait for the next review. A missing, changed or
compacted range leaves the attempt incomplete. A
verified window without eligible human input can advance without dispatch.
A local history copy never advances hosted review.

Every model request is charged durably **before** transport. Authorization is
checked around model/tool egress and export release. Pause/revocation cannot recall
bytes already delivered to a provider, but prevent subsequent authorized work.

`read` returns private proposals, saved edits, publication receipts and schedule status;
`dismiss` removes a draft with revision checking. There is no model-accessible
publication, send, approval, hand or subagent tool. Unapproved proposals do not update existing
notes. Publishing a sanitized copy or applying a revision-targeted correction still
requires a separate explicit human approval path.

For an existing note the reviewer supplies `correction` in
`org_learning_propose` alongside the source coordinates, exact excerpt,
title, summary, complete replacement document and uncertainty.

```json
{
  "correction": {
    "target": {
      "space": { "visibility": "organization", "organization": "example" },
      "id": "brief-format",
      "revision": 3,
      "kind": "preference"
    },
    "conflict": "The member now wants an evidence link in every brief."
  }
}
```

A search hit alone is insufficient. The attempt must have read the exact
note with `memory_read`. Rust keeps its typed identity in private attempt
state and requests another authorized read before staging. A changed or
forgotten note fails that check. Only the space and ID go to the memory
reader. The excerpt and explanation stay private. For a new concept,
omit `correction` or use `null`.

[Related search and comparison](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes)
can locate a concept under another ID. The comparison peer never counts
as the proposal target read. A verified proposal repeating the current body
returns `unchanged` without consuming a proposal slot. Request charges and
finish checks still apply.

The suggested target never fills the publication copy. Inspect the current
revision and choose the audience, target, kind and safe text explicitly in
`edit`. A later change still triggers the approval conflict path.

Export includes input and assistant roles, source session and request IDs, gate/entry
positions, recorded gate timestamps (or `null` when absent), committed cursor bounds
and whether the window ends at a turn boundary. Gate time is not necessarily the
message's authoring time. Tool payloads, private reasoning, harness instructions
and unsupported provider content are omitted explicitly, never relabeled human.
The private review export accepts inline text and same-gate chunks decoded
by nanocode, including plain and Zstd-framed records. The Rust controller checks nanocode IDs and
metadata, then matches the exact request and text against private chat admission.

| Export role | Eligible evidence |
| --- | --- |
| `human` | The admitted prompt. A direct correction in a later turn keeps its own request. |
| `edit` | The final keyed replacement of a prompt in this window, before output or steering. Its text must match the parent's final admission. |
| `steer` | A keyed correction bound to its parent in this turn with its own matching admission. |
| `assistant` or `omitted` | Never eligible. Task, timer, action and subagent events, pending steers and superseded text appear as omission reasons without their bodies. |

A proposal based on an edit or steer retains its request and `change` with
the parent request privately. A generated-only complete window can advance
without a model call. An unknown input, missing receipt, orphan change or
mismatch blocks progress. [Hosted steering](#correct-a-running-conversation)
requires both a matching keyed gate and a model input receipt for memory review.
In scripted Pi checks the correction reached the model without a corresponding
keyed gate, so memory export omitted it. The procedure review can still use
the private wire receipt. This endpoint cannot rewrite past messages.
The contract exercises these records directly through nanocode gates.

Export returns the exact requested gate range within the retained log.
Scheduled review uses the same gate and byte limits but stops at the last
complete turn in the window. A trailing partial turn stays beyond the cursor
and is read again next time. If the first retained turn alone exceeds the
policy, review needs explicit recovery with a sufficient budget. A missing
gate, unreadable legacy compressed chunk, attachment, external reference or
compacted prefix remains a gap. Each session has its own cursor and opt-in.
Cross-session comparison requires a separate opt-in.

`scripts/check-review` compares a shared contract natively and in WASM. The
`check:review` workerd fixture exercises real alarms and native loops for Claude,
Codex, Antigravity and Pi, atomic alarm-write rollback, private storage inspection,
overlapping windows, independent restart, typed corrections, live-conversation
deferral, pause, persistent budgets, revocation and SIGKILL recovery.
It uses synthetic provider responses and no credentials or cloud deployment.

### Joint correction review

Use the authenticated `memory_review` envelope. Enable each private
session separately and let it finish its current window. The coordinator
is itself a participating session. All sessions must belong to the same
organization, member, project and read account. Use the latest revision
from each session’s `read`.

1. In each additional source session, issue
   `{"op":"link","revision":7,"coordinator":"<coordinator-session>"}`.
   A source can link to one coordinator. History access alone grants no link.
2. In the coordinator, issue
   `{"op":"consolidate","revision":12,"sources":["<source-session>"]}`.
   Provide the entire desired peer list, without duplicates or the coordinator.
   This compares now and enables refresh after successful scheduled reviews,
   including verified empty windows. The default comparison makes no extra model call.
3. Inspect `comparison.coverage` and `comparison.groups` in that response.
   Each group shows the current full note, candidate proposals, original
   timestamps when known, conflict explanations and uncertainty. Different
   replacements set `competing`. A changed revision or kind sets `stale`.
   Resolve any conflict privately. Use the original session’s `edit` and
   `approve` on a separately reviewed copy, then inspect the receipt and index.
4. Use `read` to check `group.last`. The coordinator stores counts and link
   metadata only. Repeat `consolidate` at the current revision for fresh
   evidence. To disconnect, issue `{"op":"link","revision":15,"coordinator":null}`
   in that session. Pausing also clears its link. Disabling a coordinator
   stops joint review. Source sessions retain their independent schedules.

The controller compares pending corrections by exact memory space and note
ID. When current notes in separate groups share the same space, kind and
title, later groups include `related` with the first note's ID, revision
and [comparison finding](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes).
Title matching lowercases and collapses whitespace. `additional_relations`
can point to earlier equivalent content under another title or conflicting
fields in other same-title notes. These are compact examples from the same
space and kind. `matches_current_body` identifies proposals whose document
already matches the current body. Other fields may still differ. The
comparison reuses the requested notes, reads no other sessions and never
automatically merges or rejects a proposal. Only competing replacements
for one target count toward the stored conflict total.

New concepts, saved copies and transcripts stay outside the comparison.
The coordinator gets private excerpts for this request only. It never sends
them to the organization to read a note. Unknown dates stay unknown.
Ordering does not decide a winner. The comparison is a checked snapshot,
and publication still checks the selected note revision independently.

The same private alarm tracks exclusive ownership and the comparison
deadline. A process loss leaves `comparing` until the deadline, then
`incomplete`. Acknowledge that exact attempt with `retry`. An unavailable
source, a lagging cursor, compacted evidence, an uncertain publication,
a changed source revision or a failed read withholds the comparison.
`group.last.status` becomes `incomplete` and `unavailable` identifies the
source if its RPC failed. A later scheduled check can compare again.
Comparison never advances a source cursor, replays a model call or retries
publication.

A custom host must wire `Review.create`’s `evidence` callback to the
named private object’s `evidence` method over trusted RPC. Keep that method
off public routes. The Worker bounds peer count by `page_items` and the
combined evidence and note payloads by `result_bytes`. Each source
rechecks the link, binding, authority and cursor before release and again
before settlement. Only the authenticated member receives the comparison.

### Repeated corrections across private chats

To discover a pattern even when individual queues are empty, include
`"patterns":true` in **each** source’s `link` and the coordinator’s
`consolidate` in [joint correction review](#joint-correction-review).
The same enrollment covers subsequent scheduled reviews. The coordinator
automatically reads the most recent bounded window at each reviewed cursor.
A member does not have to select messages or nominate a correction.

This option adds one tool-free judgment when the verified windows change,
the coordinator and a peer have genuine human evidence, there is no pending
pattern and the review budget allows it. It charges an attempt and a request
before dispatch. The model receives eligible human text from completed
turns and the scoped memory index. The reviewer checks a final edit against
its completed parent turn while preserving the edit ID for citations. It
includes steering only with a delivery receipt. Superseded input and
interrupted work stay out of the pattern scan. It
should stay quiet for exceptions, contradictions, uncertain repairs and
existing guidance. It can suggest one private rule with a reason, application
and uncertainty. Rust checks literal evidence from the coordinator and a
distinct peer. The coordinator keeps the local excerpt and private verification
references. It does not copy the peer transcripts into shared memory.

Read `last_pattern` for the most recent reservation or outcome
(`reserved`, `quiet`, `duplicate` or `suggested`). A reservation without a
confirmed answer does not automatically replay the same window. Check
`group.last` for incomplete coverage. Review and edit the exact proposed
copy, then approve it separately. Source changes, unlinking, changing the
enrolled group or pausing invalidate old evidence. An existing note needs
its current target revision. Installing a procedure follows the separate
[review and rehearsal process](CATALOG.md#revise-a-procedure-after-repeated-use).
This is bounded pattern discovery. It cannot establish that older or
unselected conversations agree.

### API admission and recovery

Clients submit explicit request IDs and poll authenticated `read` responses for
public assistant progress, provider/model, budgets and canonical turn state.
The API has no ambient cookie session and no browser assets. Clients must not
silently replay writes or treat HTTP success as model or business success.

The embeddable [`Desk.create`](../apps/cloudflare/src/Desk.ts) adapter requires
HTTPS outside loopback development. Its API accepts same-origin JSON bearer
POSTs with bounded bodies and no cookies. The [example Worker](#host-worker)
instead verifies the Access assertion. A local desktop bearer cannot authenticate
a Worker request.
The desk adapter rejects foreign origins, query parameters and client-supplied authority fields.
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

A release or any other restart of the session object does not end a running private
chat or space reply. The new instance resumes it at its first command, or at the
object's alarm, which stays due every minute while a turn runs. Rust hands the turn
to the new process, and the [chat host](../apps/cloudflare/src/Chat.ts) drives the
same native request from the saved gates. Only the model call that the restart cut
off runs again. A tool call that already ran keeps its saved result. A result that
was not saved yet reaches the model as an unknown outcome, never as a second run.
The turn keeps its deadline and request budget. The resumed turn takes back its
sender, development machine and pending wake. A machine still held for the session
attaches again with a new grant. If native resume fails, an ordinary turn without
dispatched corrections can start once more in the same reply under a new native
request after the SDK cancels the old one. The host interrupts a corrected turn
when delivery is unconfirmed or the same native request cannot resume. The [workerd check](../apps/cloudflare/checks/chat.ts) kills the host during a
streamed answer and after a tool call.

Task turns, automatic status updates, background research and routed turns still end
as `host_restarted`. So does a reply that waits on a member's [tool question](TASKS.md#tool-questions):
the SDK would answer the waiting call as an unknown outcome and lose the question, so
the question stays answerable for the next turn instead. Only a separately admitted, acknowledged new message opens the
native session again and may cancel the single acknowledged entry. Unrelated or
multiple pending entries stop execution for review.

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

| Interrupted reason | What to do |
| --- | --- |
| `budget_exhausted` | The next model request exceeded `requests_per_turn`. Inspect existing work. Submit a fresh, scoped message with the interrupted ID in both `after` and `acknowledge` if more work is needed. |
| `request_too_large` | The host rejected the request size or the provider returned HTTP 413. Inspect earlier effects and [review a clean continuation](LOCAL-DESK.md#clean-continuation-after-an-oversized-request). The session and organization objects check the source snapshot and current permissions. Concurrent work can advance the original session. |
| `recovery_required` | A continuation stopped before the host observed native admission or a model request. Inspect native pending state and receipts. Preserve the session for review. |

For local budget refusal the bridge records the cause, then signals
cancellation while the pinned SDK still owns the active request. The refused
request never goes to the provider. This avoids the [earlier pending-request
failure](IDEAS.md#request-limit-recovery). It cannot clear a pre-existing
unconfirmed cancellation. Never resubmit an uncertain effect. Reconcile
the last saved revision and action receipts before a reviewed replacement.
Acknowledgment authorizes no external action, approval or memory publication.
The total session limit, deadlines and attached task permit still apply.

`waitUntil` is host scheduling, not an exactly-once completion guarantee. The deadline
uses cooperative native cancellation, not a CPU-preemption guarantee.

Memory injection and tool decisions still run through the same Rust `HarnessPolicy`.
A draft remains pending review; this transport neither sends business messages nor approves
or publishes memory. Foreground transcripts are not automatically learning sources.
The organization object receives authorized tool intents, never the chat receipt store.

The conversation API opens an already-provisioned private session. Workspace
commands support reviewed creation/replacement and host-configured backend choices;
the host still provisions the object. The full private projection has a byte limit.
Use [receipt pages](#private-receipts-and-waits) for bounded reads.
One-turn file inspection is [local only](PROMPTS.md#disposable-attachment-inspection).
The hosted session adapter uses durable gates and must keep transient bytes out.
These are embeddable backend adapters, not a deployed identity service or UI.

## Host Worker

One Worker serves one organization. The deployment entry point and Durable
Object class names are stable.

| Module | Responsibility |
| --- | --- |
| [Worker.ts](../apps/cloudflare/host/Worker.ts) | Verify Access identity, enforce HTTP boundaries and route commands |
| [Host.ts](../apps/cloudflare/host/Host.ts) | Select object names, host limits and owner scope |
| [DirectoryObject.ts](../apps/cloudflare/host/DirectoryObject.ts) | Resolve owner membership, keep teammate sign-in days and deliver organization task alarms |
| [SessionObject.ts](../apps/cloudflare/host/SessionObject.ts) | Bind one private session, connect chat and review, deliver alarms and acknowledge exact requests |
| [Organization.ts](../apps/cloudflare/src/Organization.ts) | Bind the Rust organization and desk endpoints to the organization's SQL store |

- **Sign-in:** Cloudflare Access protects the hostname. The Worker also verifies the
  Access token itself (signature, issuer, audience, expiry) on every request. It has
  no `workers.dev` URL. The Access application must exist first.
- **Members:** the configured owner email becomes the owner on first sign-in. `members`
  in the settings maps other emails to a principal and a project; the Worker adds such
  a member once with a private project and read access to organization memory. A member that the owner revoked
  stays revoked. Every other email is refused.
- **Teammate sign-ins:** owner-only `teammate_sign_ins` lists each configured
  teammate with the first and last UTC day a request of theirs passed Access, and
  the day recording began. `null` means no visit since then; earlier visits are
  unknown. Configured is not the same as allowed by Access, and seen is not online.
  The directory keeps only those days, never pages, operations, times or devices.
  The owner opens it from the people button in the chat client's rail.
- **Personal settings:** any member sets their own display name with the shared
  desk's `profile_set`; see [Display names](LOCAL-DESK.md#display-names). The
  Worker adds the member's Access email to `snapshot.member`, and the chat
  client's Settings dialog shows it with a sign-out link to Access's logout path.
- **Controls:** authenticated JSON POST `/api` runs the existing Rust handler
  through `Organization.desk()`.
- **Chat client:** the build bundles the `apps/ui` files (`host/ui.mjs`). After
  Access sign-in, GET `/` and each file name return them with `no-store` and a
  same-origin content policy. The page carries the edge-session marker, so it
  holds no token. Chat links such as `/?chat=ID`, `/?space=ID` and `/?view=spaces` return
  the same page, which opens only what the member's own lists hold
  ([chat links](LOCAL-DESK.md#preview-the-chat-ui)). Other pages and old
  model-form routes return 404.
- **Conversations:** a desk session runs in its own session object, with the binding
  that the desk registered.
- **Images:** `conversation_send` and `space_send` take up to four PNG, JPEG,
  GIF or WebP data URLs of at most 256 KB each (`Host.imagePolicy`). The chat
  client shrinks larger pictures before it sends them. The Worker takes the type
  from the bytes and stores each image in the chat's session object, or for a
  space in one object named for the space. Reads add the image IDs to each turn or
  message as `images`. GET `/images/chat/<session>/<id>` and
  `/images/space/<space>/<id>` return an image to a member who can read that chat.
  Every other request returns 404. A message needs text, images or both. A
  private turn passes its images to the model as image input. Private message
  admission and attachment storage share a transaction. Retrying a request
  requires the same images in the same order, even when there were none.
  A rejected turn cannot leave new readable images behind. A space reply
  takes up to four pending images, newest batch first and in message order
  within a batch. Only the selected positions are marked on admission.
  Earlier images stay pending for a later reply, including repeated images.
  Admission alone does not prove the provider received them.
  Deleting the chat or space erases its images.
- **Tasks** — the directory routes a single owner alarm to Rust
  [task scheduling](TASKS.md#hosted-execution). The organization stores
  reservations and nanocode wake deadlines. The private session executes the
  exact inbox request. The turn budget is ten minutes from reservation.
  After twenty minutes an unconfirmed reservation can only settle. The directory
  retains no new copy of the prompt. Legacy settlement records drain through
  the same exact-request acknowledgment.
- **Memory review** starts with default limits at each private chat's first message. The authenticated
  `memory_review` operation controls review through the shared session alarm.
  Publishing a saved copy still requires explicit approval.
- **Model** — the owner connects one Claude or ChatGPT plan for this organization.
  Member and task turns use that plan. The SDK vault seals it. Each discussion
  keeps its [configured model](#adaptive-model-routing).
  Other library backends need their own qualified host transport.

### Configure a plan

Run `scripts/bootstrap-cloudflare` to install the vendored SDK's locked dependencies
before building.
Use Node 26 for the host. From the repository root, build both WASM modules and
prepare a private deployment file.

```sh
SHIPPY_REMOTE_BUILD=0 scripts/build-cloudflare
SHIPPY_REMOTE_BUILD=0 cargo build --release --locked --offline -p org-harness-cloudflare \
  --config 'profile.release.build-override.strip=false' --target wasm32-unknown-unknown
cd apps/cloudflare
cp host/deploy.example.json host/deploy.local.json
```

The build override preserves host build tools and procedural macros on macOS.
The release WASM still uses the workspace's symbol stripping policy.

Set the Access, membership and organization fields for the deployment. For Claude,
keep `modelProvider` as `claude` and select an enabled Claude model. For OpenAI,
use these fields with an enabled GPT model and a trusted relay origin.

```json
{
  "modelProvider": "codex",
  "model": "gpt-6.2-astra",
  "relayUrl": "https://relay.example.com"
}
```

The name shown is a fixture example. The SDK checks plan family at setup.
Only the provider can confirm account entitlement. The relay handles credentials
and private model traffic, so run the SDK's `nanocode-ts/plans/relay` on a host
you control behind HTTPS. The pinned checkout includes `relay.Dockerfile` and
`src/plans/relay/main.ts`. Use its default upstream. Set the same random
`RELAY_SECRET` on the relay and in ignored `host/.secrets.json` alongside a
different `PLAN_SECRET`. Use independent random values of at least 32 printable
ASCII characters without spaces. Preserve an existing vault key. Keep secrets
out of `deploy.local.json`. A missing relay, a non-HTTPS origin, a mismatched
plan family or a stale agent receipt blocks packaging.

With the `cf` CLI 1.0 or later installed, `node host/deploy.mjs --dry-run` checks the bundle
without upload. Omitting `--dry-run` deploys it. The script creates a local
secrets file with a vault key if absent. It never invents a shared relay secret.

Use authenticated, same-origin JSON POST `/api` as the owner.

1. Send `{"op":"settings_sign_in"}`. With ChatGPT, visit `sign_in.verification_url`
   and enter `sign_in.user_code` there. With Claude, visit `sign_in.authorization_url`
   and submit `{"op":"settings_complete","code":"code#state"}` to the host.
2. Send `{"op":"settings"}` to check the selected plan. For a pending device login
   wait `sign_in.poll_after_ms` between calls. The SDK polls and completes the
   exchange. Codex refuses manual code submission. Treat the device code as
   sensitive. Responses use `no-store` and exclude tokens and account identifiers.
   Unavailable or uncertain state returns `signed_in: null`.
3. Send `{"op":"settings_sign_out"}` to disconnect the configured plan.
   Clients cannot select a different plan or relay in a command.

Chat and review adapters pass a current-authority callback to the host dispatch.
The host passes it through the SDK's `Egress.send` option `beforeDispatch`.
The SDK invokes it after credential injection and before physical egress,
reusing Rust's execution and task checks. It sends at most once per
already-reserved native dispatch. The SDK's internal 401 refresh retry is explicitly
refused before another network call; a new native dispatch must reserve its own budget.
There is no cached-injection fast path, provider substitution or uncounted retry.

The Codex configuration uses Rust HTTPS Responses with full input history and
`store: false`. Each request goes through the same pre-send checks. Full history
does not resubmit a previous turn or retry its effects.

`npm run check:host` runs the Worker in local workerd. Claude status cases use a
fixture vault. Codex uses the SDK's sealed PlanVault and relay client with synthetic
device authorization and provider responses. The native turn reads reviewed
organization memory and carries it into a follow-up. The host rejects foreign
session access and deduplicates redelivery. The same Codex fixture delegates a
task, answers a durable question, resumes that session for a timed follow-up,
rejects a peer's acceptance and verifies the owner's acceptance. It also checks
that draining a task acknowledgment preserves a private review deadline.

The separate mocked
`host-tasks.mjs` contract checks lost/denied settlement, exact handoff, sent restart,
acknowledgments and withdrawal without replay. It does not run task inference.
No real Access, plan, provider-backed task turn or deployed service is established.

## GitHub Issues

The optional source gives **one member in one project** read access to issues
in one repository during private foreground chat. It starts disabled.
The host fixes the route and holds a separate read credential. Neither model
sign-in nor catalog edits can select a different repository or grant access.

**Decide whether tasks may read this account before reviewing the catalog.**
The default is foreground only. To grant read access to explicitly started
tasks too, set `"task_reads":true` inside `githubIssues`, update `configuration`
and inspect the new account label in `github_catalog`. The host and the
reviewed catalog must agree. A task pinned to required issue tools cannot
run without this grant. A changed catalog invalidates old bindings. Use
separate member scopes if tasks should have a different tool set.

The Rust bridge requires an active, reserved event for that task and session.
It rechecks the event and the catalog when releasing results. Task sessions
receive no cross-session history transport. Shared spaces and scheduled
memory reviews receive no issue tools.

1. In the [private deployment file](#configure-a-plan) copied from the
   [example](../apps/cloudflare/host/deploy.example.json), add `githubIssues` with the
   following shape. Use the actual scope, GitHub login, viewer node ID,
   canonical repository name and repository node ID. Assign a stable catalog
   account ID and change `configuration` when routing or access changes.

```json
{
  "githubIssues": {
    "scope": {"organization":"example","principal":"teammate","project":"work"},
    "account": "product-issues",
    "configuration": "v1",
    "login": "example-reader",
    "viewer_id": "USER_NODE_ID",
    "repository": "example/product",
    "repository_id": "REPOSITORY_NODE_ID"
  }
}
```

2. Set `GITHUB_ISSUES_TOKEN` in the host's ignored `.secrets.json`. Use a
   dedicated credential with read access only to the intended repository
   and issues. Keep the token out of deployment variables, prompts and
   catalog JSON. The corresponding nonsecret Worker variable is
   `GITHUB_ISSUES`, the serialized object above.
3. As that member, call `POST /api` with `{"op":"github_catalog"}` to preview
   the exact account and tool schemas. This checks scope and configuration
   shape. GitHub verifies the actual identity on reads. Inspect
   `{"op":"catalog_read"}` before applying changes. For a first catalog,
   send `{"op":"catalog_replace","expected":null,"catalog":C}` with `C`
   replaced by the preview. For an existing catalog, preserve its other
   entries, procedures and selections, maintain sorted IDs and use its
   current revision as `expected`. Review and create a new private session.
4. Ask the agent to verify a decision against the current issue. It can
   call `github_issues_list` with `{"limit":5}`, then `github_issue_read`
   with one exact `detail_inputs` entry. Inspect detail before paging on.
   Use `{"after":"…"}` only with `next` from the latest page in this turn.
   Relist after restart or a changed issue. The [result contract](CATALOG.md#compact-source-results)
   explains gaps, failures and repair.

Omit unused list fields. Explicit nulls, positional arrays and unrecognized
fields fail before transport. Use the returned argument guidance to correct
the call. A permission failure leaves coverage incomplete. Report the gap,
continue with authorized evidence and leave any access change to the member.

The [transport](../apps/cloudflare/host/GitHub.ts) sends only fixed Rust
queries to `https://api.github.com/graphql` with redirects disabled. Tool calls
use the Worker limit of 50 and GitHub's [pagination contract](https://docs.github.com/en/graphql/guides/using-pagination-in-the-graphql-api).
Each read checks the returned viewer and repository. The organization
rechecks membership, directory revision and the catalog before release.
Raw responses stay in the private object during processing. Projected text
can reach the selected provider and persist in the caller's private tool
history. An agent can copy evidence into a work product. Existing memory
publication and action approval rules still apply. This integration has
no issue mutation, comment or automatic retry. A separate, explicitly
scheduled check can read listing metadata.

## Verified writer results

Only a trusted writer integration should call [`Host.actionReadback`](../apps/cloudflare/host/Host.ts)
for the automatic owner. Authenticate the provider and check the live account
in the adapter. Install [`TASK_WRITER_READBACK`](TASKS.md#verified-action-waits)
only for a working integration. Send `action`, accepted `revision`,
`connection_revision` from the observing connection, and `readback` with
`provider_id`, the exact observed `message` and `observed_at_ms`. Never copy
the connection identity from the model or infer it from the pending draft. Rust checks current member access and
verifies the accepted receipt against the observation. The directory schedules
a pass around the durable write and after settlement. A receipt confirms
persistence, never turn completion. Inspect the [task and its outcome](TASKS.md#verified-action-waits).

There is no public readback operation, provider webhook or bundled sender.
The [workerd check](../apps/cloudflare/checks/decision.ts) starts a real task
against a scripted provider, seeds a synthetic accepted record in the test
object, restarts and races matching callbacks. The [portable check](../checks/action-wait-contract.rs)
uses the actual writer review, claim and reconciliation methods.

## Direct reply observations

For a private conversation without an attached task, use the
[conversation watch](ACTIONS.md#private-conversation-reply-watches) and
its session-specific host callback.

A trusted adapter can report a reply to the [owner's watch](TASKS.md#direct-reply-watches)
through [`Host.replyObserved(env, observation)`](../apps/cloudflare/host/Host.ts)
or `Team::observe_reply` in Rust. The Worker uses the configured
`TASK_WRITER_READBACK` route for the automatic owner. Keep that route
current on reconnection. The provider adapter must validate the upstream
event, account, direction and parent linkage before calling the host.
Supply canonical provider IDs unique within the account and connection.
A thread ID, subject match or undirected notification is insufficient.

```json
{"task":"release","session":"session-from-task","revision":6,"action":"copy","verified_revision":5,"account":"local-imports","connection_revision":"connection-v1","in_reply_to":"sent-id","provider_id":"incoming-id","received_at_ms":1893455000000}
```

Use the watch revision and the provider's receipt time. Retry with exactly
the same fields. Rust matches the current scope, binding, catalog, connection,
parent and time window. Success returns `request`, event `revision` and
`duplicate`. The private callback schedules a pass through the existing
directory alarm. There is no public `reply_observed` operation, bundled
inbox reader or webhook verifier. The [workerd exercise](../apps/cloudflare/checks/decision.ts)
uses a test-only callback and checks duplicate delivery, restart, cancellation,
foreign membership and a single reviewable continuation.

## Source corrections

With `source-learning` enabled, the foreground Worker can call
`org_propose_correction` after reading an existing note and current issue
detail in the same turn. A changed lookup procedure can be discovered
during ordinary work. Nobody has to retype the observation. The [conversation
reviewer](IDEAS.md#human-evidence) still requires human evidence for human
instructions. Keep commitments, preferences and policy decisions with people.

Use authenticated `POST /api` with `{"op":"source_correction","control":{"op":"read"}}`.
One pending suggestion per member and project can be inspected at a time.
The private record contains the proposed interpretation, uncertainty,
conflict, note identity, issue reference and content digest. The source
adapter supplies the reference separately from model arguments. Check
the paraphrase for sensitive details and errors. Private model text may
quote a source. The host keeps the private draft until approval or discard.
Reading a proposal checks local authority and note state only. A failed
refresh leaves the proposal pending. On HTTP 409, read the current review
and check the source before trying again. Discard a superseded proposal.

1. Compare `pending.draft` with the original evidence and the current note.
   Use `{"op":"discard","revision":1}` to drop the suggestion or clear a
   blocked review. Use the actual revision from each response.
2. Submit `edit` with a complete replacement for exactly the original note,
   audience, revision and kind. Only observations, references and procedures
   qualify. Supply evidence suitable for that audience. For example

```json
{"op":"source_correction","control":{"op":"edit","revision":1,"copy":{"audience":"organization","target":{"id":"release-method","revision":1},"kind":"reference","title":"Release reference","summary":"Updated lookup","document":"Check the release record for current status.","evidence":"Reviewed tracking procedure","uncertainty":"Applies to release status only."}}}
```

3. Inspect `pending.edited`. To approve that exact copy submit
   `{"op":"source_correction","control":{"op":"approve","revision":2}}`.
   Read the returned receipt and the note by ID. After interruption read
   the review again before taking further action. A saved receipt and
   private proof survive until you acknowledge the current revision with
   `{"op":"acknowledge","revision":3}`. A competing proposal cannot replace
   them. Local membership, learning or catalog drift hides the proof.
   Remote credential revocation is detected only on a fresh source request.
   Acknowledgment clears
   the review slot and leaves the approved note intact.

### Recheck a private source correction

To diagnose a refusal, read the private slot again. If it still holds the
proposal, send its current revision to the same authenticated endpoint.

```json
{"op":"source_correction","control":{"op":"recheck","revision":2}}
```

| Result | What to do |
| --- | --- |
| `evidence.status = current` | Inspect the edited copy again. The source still matched at this read. |
| `evidence.status = changed` | The content differs even though the issue key still matches. Review the new detail and discard a superseded proposal. |
| `evidence.status = unavailable` | Follow `evidence.reason`. Access, account, issue identity or update time may have changed. Start a fresh list and detail read when appropriate. |
| `status = blocked` | Follow `reason`. Check the note, membership, learning consent and bound account. The response withholds the private proof. |
| HTTP 409 | The requested review cannot be checked. Read the current slot again before deciding. |

The check returns no source text, saves no changes and grants no approval.
Edit and approval each re-fetch the issue. A changed detail, denied read,
stale membership, learning pause, catalog change or concurrent note edit
prevents publication. The member supplies the public evidence wording.
The private proposal, issue reference and transcript do not automatically
enter the note. This approval grants no task, connector or messaging authority.

## Connection learning

The connected member can request **one sample**. The default reader uses
recent open assignments in the reviewed repository. A generic
[account reader](#connected-account-reader) can instead supply a page of
summaries. The automatic first `read` applies to the assignment source only.
It attempts one sample per member on the first available account of the owner's catalog.
The default allows up to 10 items and one model request. A refused start is not
retried. Any other control replaces the default.
Change `configuration` on rebind and review the new catalog. To sample by hand:

1. Check `host_health.catalog.pin`, the account, configuration and
   `source-learning` switch in [workflows](LOCAL-DESK.md#workflows).
   Send `{"op":"connection_learning","control":{"op":"read"}}` to `POST /api`.
2. After consent to read assignments and send titles to the chosen model,
   use that revision and the exact reviewed pin. This example permits one
   page of ten issues and one model request within a minute.

```json
{"op":"connection_learning","control":{"op":"start","revision":0,"account":"release","configuration":"v1","pin":{"revision":1,"digest":"replace-with-reviewed-digest"},"policy":{"items":10,"timeout_ms":60000,"request_bytes":500000}}}
```

3. Check the response or use `read` after a lost reply. `quiet` reports the
   sample size and total. Fewer than two issues skip inference. A `review`
   includes citations, uncertainty, an observation or guide or both, and
   any previous guide. Check the cited issues before deciding.
4. Submit each control below in the same envelope. Use the **latest review
   revision** after every change. Each suggestion needs an edit and its own
   approval. Approving one leaves the other untouched.

| Control fields | Effect |
| --- | --- |
| `op: "edit_memory"`, `revision`, `copy` | Edit `review.proposal.observation`. Supply `title`, `summary`, `document`, `audience: "personal"`, `kind: "observation"` or `"reference"`, `uncertainty` and `evidence`. Rust replaces supplied evidence with the actual citations. Set `target` to `null` for a new note or the current same-kind personal note's `{id, revision}` for a correction. |
| `op: "approve_memory"`, `revision` | Verify the saved note and return `review.memory.receipt`. Read and edit again on conflict. Sharing requires its own review. |
| `op: "edit_guide"`, `revision`, `copy`, `select` | Edit `review.proposal.guide` as a complete `{title, description, instructions}`. Use `select: true` to include it in newly reviewed sessions. Inspect the resulting procedure and required tools. |
| `op: "approve_guide"`, `revision` | Replace the exact [procedure](CATALOG.md#reviewed-connection-guides) and return `review.guide.pin`. Old session and task bindings go stale. |
| `op: "discard"`, `revision` | Stop outstanding work or clear the private review before a new sample. Prior approvals remain effective. |

The [query](../crates/runtime/harness/src/evidence/github/sample.rs) uses
the [GitHub issue filter](https://raw.githubusercontent.com/octokit/graphql-schema/main/schema.graphql)
and requests 1–100 entries. Viewer and repository must match. There is
no claim of complete coverage. The model receives titles, identifiers,
the count, read capability names and prior guidance. It gets no issue
bodies, comments, tools, private history or memory. The provider and private
source object can retain this exchange. Organization SQL stores a
member-scoped review with references and suggestions. Rust rejects full
title copies and foreign or duplicate citations. Review paraphrases for
privacy and accuracy. Discard does not erase native model logs.

For a generic account, use the same control and catalog pin with that
account's ID and configuration. Replace `policy` with the following only
after the owner accepts retention of summaries in private session logs.

```json
{"provider":"feed","retain_private_session":true,"items":10,"timeout_ms":60000,"request_bytes":500000}
```

This reads just the first page. `total` includes unsampled rows. Rust
excludes supporting observations and repeats by thread, reference or
normalized summary. With fewer than two independent entries it stays
quiet without inference. Otherwise a tool-free request carries numbered
summaries, time, kind and direction or work status. A proposal must cite
at least two entries for each observation. Inspect `review.sample.records`
and each observation's evidence. The generic
catalog has no callable read tools, so it cannot install a procedure.
The private inference session may retain submitted summaries. Review
storage holds references, revisions and the proposed wording.

A feed review can return up to seven distinct observations in
`review.proposal.observations`. Each has its own sources and uncertainty.
Inspect the matching `review.observations[index]` for evidence and editing
state. The index is zero-based. Submit an edited personal copy, inspect
the returned wording and evidence, then approve that index at the new
revision. For example, after editing the second observation with
`edit_observation`, use this control if the returned revision is 12.

```json
{"op":"connection_learning","control":{"op":"approve_observation","revision":12,"index":1}}
```

`edit_observation` takes the same index and current revision plus the
`copy` object used by `edit_memory`. Each save has its own receipt.
The other observations stay pending until individually reviewed or
discarded. The original single-observation shape still uses `edit_memory`
and `approve_memory`. Those commands cannot approve the array.

A recurring pattern can produce up to three private drafts with or
without a memory proposal. Look in
`review.proposal.workflows`. Each requires two or more distinct records
from the same sample. Inspect `sources`, `evidence`, the `draft` procedure
and `run_prompt`. An optional `cadence` describes a useful interval in
plain language. These suggestions have no executable controls. Saving a
personal observation never installs a procedure or schedules a check.
Use `discard` to close the review. A generic account still needs explicit
sampling and retention consent.

`running` is a single attempt. An interrupted request is never resubmitted.
Read after expiry for `incomplete`. A reserved request may already have
reached the model. Changed membership, catalog, account or a learning pause
can make a review `blocked`. Discard it and obtain fresh consent.
Sampling cannot schedule checks, start tasks or authorize external actions.

## Scheduled attention

The [standing assignment](TASKS.md#standing-assignments) control schedules
one reviewed procedure. Attention instead evaluates changes in selected
sources and private sessions under its own budget.

For each open source item with an individual verdict, the private SQL state
keeps its latest decision, review time and any reason code or revisit time.
If that item needs another decision, `prior_review` accompanies the current
evidence. It survives unrelated quiet checks. It contains no draft, source
body or approval. A capacity deferral leaves the previous verdict intact.
Items leaving the open set lose this history. Changing the source route or
reviewed priority clears it. A previous verdict cannot trigger a check,
authorize work or settle a new question.

The owner can authorize a finite series of private checks. Choose a
[connected account reader](#connected-account-reader) or the existing
[issue listing](#github-issues). Once either is configured, attention runs
by default. The owner's next visit records the source's catalog if none is
recorded, then grants a series pinned to it: a check every 4 hours, 6 checks
a grant, up to 4 pages of 25 items and one model request a check. An
account reader's series includes the [owner briefing](#owner-briefing). When a
series ends, the owner's next visit grants a new one, at most once an hour. An
explicit `enable` or `pause` replaces the default. Each grant pins
the reviewed catalog, host model and source route. It permits bounded
reads and a summary for the selected model. Reply drafting requires
per-account opt-in. The series grants no task starts, memory writes,
business actions or recurring delegation.

1. Install and review the source for the owner. Check `host_health.catalog.pin`
   and the independent `source-attention` switch in [workflows](LOCAL-DESK.md#workflows).
   Turning the switch back on does not restore a previous series.
2. Call `POST /api` with `{"op":"attention","control":{"op":"read"}}`.
   Use its `revision` and the reviewed catalog pin in an enable request.
   These example limits allow three checks, at least one hour apart, with
   up to four pages of 25 items and one model request per check.

```json
{"op":"attention","control":{"op":"enable","revision":0,"pin":{"revision":1,"digest":"replace-with-reviewed-digest"},"policy":{"interval_ms":3600000,"attempts":3,"pages":4,"page_items":25,"timeout_ms":60000,"request_bytes":500000}}}
```

3. Read again to inspect `current`, `last`, `coverage` and `handoff`. To stop,
   use `{"op":"attention","control":{"op":"pause","revision":4}}` with the
   current revision. Pause fences late results. It cannot recall a request
   already sent. After interruption, inspect the last outcome and issue a
   fresh grant if needed. A stale revision is refused.

The first check is due immediately. With `interval_ms`, later checks wait
from the previous completion. For local hours, replace `interval_ms` with
`schedule` in the policy. Use the owner's confirmed clock revision and
zone, as for [standing assignments](TASKS.md#standing-assignments).
For example, to check at 07:00 and 16:00 on weekdays after the initial run,
use the following policy.

```json
{"schedule":{"revision":1,"zone":"America/New_York","cron":"0 7,16 * * 1-5","gap":"skip","fold":"earlier"},"attempts":3,"pages":4,"page_items":25,"timeout_ms":60000,"request_bytes":500000}
```

A late alarm coalesces missed slots into one check. Inspect `current.timing`
or `last.occurrence.timing` for the first deadline (`earliest_due_ms`) and
latest elapsed slot (`scheduled_ms`, null before the first slot).
After completion the next slot is strictly in the future. A changed clock
requires a new grant. The same limits, pause and recovery rules apply.

The Worker uses a
dedicated object in the existing directory namespace. Rust owns the series,
the per-attempt deadline, catalog and account checks and the checkpoint.
The host arms recovery before requesting work. A lost reply can leave
an attempt unconfirmed. Expiry stops the series without resubmission.

The legacy issue sweep starts at the first page and verifies the viewer, repository,
cursor chain, distinct IDs and URLs, stable total count and final count.
The page size is 1–100. Host input, output and storage limits still apply
to the aggregate. Incomplete pages, errors and budget exhaustion leave
the prior checkpoint intact. Coverage describes the visible listing
during traversal. Concurrent edits can evade detection. Bodies, comments,
deleted issues and hidden history are outside coverage.

`coverage` records the latest complete traversal independently of model
success. The organization keeps fingerprints, compact receipts and any
recorded tasks or drafts. Eligible changes can reach a fresh tool-free nanocode
turn with the account map, last handoff, private task titles and statuses,
attempt times, suppression IDs and action statuses. This private object
can retain native gates. Private chat excerpts require separate selection.
The issue reader supplies metadata only. Treat titles as untrusted.
An unchanged issue or one with an active proposal requires no model call.
After completion or cancellation, a changed issue can produce a new
recorded task. The earlier task stays closed.

`requests` counts reserved model calls, including uncertain dispatch.
`last.occurrence` identifies the check and its last stage. A quiet decision
acknowledges the offered changes. A proposal acknowledges only its selected
item. An active task with the same title defers a proposed item as
`possible_duplicate`. The item stays quiet while that exact task revision
and source fingerprint remain current. A later sweep reconsiders it after a
change or closure, even if the other issue still has the same title. Inspect
the recorded task via `tasks/read` before choosing to start it.
This distinction applies to new checks. Older reviewed fingerprints do
not distinguish title collisions from quiet decisions.
`execution.task` shows the live task and attempt state for the last handoff.
`execution.actions` lists separate action states. A finished turn, a
reviewable task, an accepted action and verified readback are different
observations. No check can approve its own proposal.

### Reviewed interruption priorities

Add optional `priorities` to the owner's attention `enable` policy.

```json
{"priorities":{"organization":{"id":"interruptions","revision":2},"project":{"id":"release-week","revision":1}}}
```

Each selected rule refers to a member-reviewed note. The project rule wins.
Omit it to use the organization rule, or omit both by leaving out
`priorities` for built-in judgment. A missing, changed or withdrawn selected
rule blocks the run. It never silently selects a less specific rule.
A rule guides relevance and urgency only. The model gets its document and
uncertainty. The private decision receipt includes `last.priority` with the
audience, ID and revision. The transaction checks that revision again.

Re-enable with a different pin to reconsider the same open evidence. Mutes,
closed tasks and existing drafts still apply. Dedicated task sweeps and
commitment preparation keep their own instructions. A priority rule never
grants access, starts a proposed task or approves a message.

### Unattended account checks

When a standing assignment or an attention check uses the generic reader,
Rust requests its current `/catalog` before the first `/page`. Attention
repeats discovery at the start of its post-inference evidence check.
Each request uses the original deadline. A catalog lookup consumes no
evidence pages. A run without account reads skips discovery.

The [Rust check](../crates/runtime/desk/src/desk/team/discovery.rs)
validates the returned scope and registry and matches each selected account
to its reviewed record, including identity, configuration and health. New
unselected accounts grant nothing. Each page still needs exact source proof.

Inspect `last.catalog` after `last.reason: "catalog_declined"` in attention,
or `result.catalog` in a [standing receipt](TASKS.md#standing-assignments).

| Value | What happened | Recovery |
| --- | --- | --- |
| `unavailable` | Network failure, HTTP 429 or server error | Check availability and rate limits before another attempt. |
| `access_denied` | HTTP 401 or 403 | Check the reader credential and the upstream account permission. |
| `changed` | A selected account disappeared or differs from the approved record | Review the current connection and update the catalog explicitly. |
| `invalid` | Wrong scope, malformed registry, invalid response or other unexpected status | Fix the adapter before resuming. |

A decline ends that attempt. It cannot trigger a page retry, replace the
saved catalog or advance the successful review time. An initial refusal
spends no inference request. A refusal during recheck leaves the first
traversal visible in `coverage` and the request charged, with no new
decision, draft or task. Timeouts and interrupted transports can instead
leave an unconfirmed attempt. Resolve those through the usual recovery path.

### Connected account reader

A trusted reader can supply normalized participants for [addressed replies](ACTIONS.md#addressed-replies).
Keep raw message bodies and quoted history out of summaries.

A reader is a trusted, read-only adapter for the owner's accounts. The
Worker supplies the transport and Rust supplies the [protocol](../crates/runtime/harness/src/evidence/feeds.rs).
The operator supplies the reader and its source connections. A single reader
can expose several services or several accounts at one service. A catalog
entry identifies a connection. It grants no authority to read or send.

1. Set `attentionReader` to the HTTPS origin of the reader in the host
   deployment settings, for example `https://reader.example.org` with no
   trailing slash. Put its separate `ATTENTION_READER_TOKEN` in
   `host/.secrets.json`. The host sends a bearer token to two fixed POST
   paths, refuses redirects and accepts no endpoint from the browser or model.
2. As owner, call `POST /api` with `{"op":"attention_catalog"}`. Review
   account IDs, self identities, configuration revisions and health.
   Discovery returns a proposed catalog with no tools. Merge the reviewed
   accounts into the catalog you want to keep before `catalog_replace`.
   Replacement is a full write against the current revision. Check the new
   pin with `host_health`.
3. Add `feeds` inside the [attention policy](#scheduled-attention). For
   example, monitor a private inbox and a team queue, and allow private
   response drafts for the inbox alone.

```json
{"feeds":{"accounts":[{"account":"inbox","drafts":true},{"account":"team"}],"links":[{"primary":{"account":"inbox","thread":"review","id":"m1"},"other":{"account":"team","id":"w2"}}]}}
```

Omit `links` unless both records really represent the same request.
Set `feeds.draft_limit` to a positive integer to allow several independent
drafts in one check. The default is one. Each account still needs
`drafts: true` to prepare a reply. For example, two inboxes can each
supply a conversation in the same review.

```json
{"feeds":{"accounts":[{"account":"inbox","drafts":true},{"account":"chat","drafts":true}],"draft_limit":2}}
```

A linked pair has one eligible primary. A missing counterpart stops the
check. A resolved or cancelled counterpart suppresses both. Independent
items with the same local ID or similar wording stay distinct. The model
can use context to recognize other duplicates. It cannot add links.

**Reader contract.** Both calls take and return JSON. Authenticate every
request and check the current member, account and upstream access on each
read. Increment `configuration` on reconnection, identity or permission
changes. Fail a read if the source is incomplete or unavailable.

- `/catalog` receives `{"scope":...}`. Return that exact scope and an
  `accounts` array with one [account](../crates/core/harness/src/catalog/mod.rs)
  per connection. Only healthy, explicitly selected accounts can be read.
- `/page` receives `scope`, the complete reviewed `account`, `limit`,
  `after` and `snapshot`. Both cursors start at null. Return the exact
  scope, account and requested `after`, a nonempty snapshot ID, the total
  number of items in that account's snapshot, at most `limit` items and
  an explicit `next` cursor or null. Keep the snapshot and count stable
  through pagination. A new traversal starts with a fresh read.

Example of a final page from the inbox follows.

```json
{
  "scope":{"organization":"example","principal":"owner","project":"executive"},
  "account":{"id":"inbox","service":"mail","label":"Direct","self_identity":"me","configuration":"v1","health":{"status":"available"}},
  "after":null,"snapshot":"s1","total":1,"next":null,
  "items":[{"id":"m1","revision":"r1","reference":"inbox:m1","at_ms":1760000000000,
    "summary":"A colleague asks when the review starts.",
    "event":{"kind":"message","thread":"review","author":"peer","in_reply_to":null}}]
}
```

Use a stable item ID within its account and thread, a revision and
an event time in Unix milliseconds (`at_ms`). `in_reply_to` names the
immediate parent in the same thread. For work records replace `event`
with `{"kind":"work","status":"open"}`, `resolved` or `cancelled`.
Supply compact summaries and safe references. Omit raw bodies, media,
credentials and signed links. The adapter owns redaction and completeness.
The schema rejects extra fields but cannot detect secrets inside a summary.
The private inference object can retain input in native request records.

A host can supply an independent record for a message on a selected
account. Return it as another item on a selected feed, for example

```json
{"id":"event-4","reference":"calendar:event-4","revision":"v3","at_ms":1710000000000,"summary":"Workshop starts at 11 UTC.","event":{"kind":"observation","subject":{"account":"inbox","thread":"schedule","id":"question-2"}}}
```

The exact subject must be a message in this traversal. An observation
counts toward coverage and the second read but cannot receive a reply
or start a task. The host must verify what its summary represents. A
valid reference alone cannot prove the draft's wording.

**Decision and recovery.** The page budget covers all selected accounts
together per traversal. A complete pass compares current messages,
commitments, linked work, prior receipts and optional private chats.
A later direct reply across the owner's side of a conversation supersedes
its exact parent. The reply can itself contain new work. Rust gives the
model numbered changes, earlier messages in those threads, other selected
conversations, inactive records and relevant action statuses. Status
lookups exclude draft bodies. A previous draft is evidence of a proposal.
It cannot prove delivery or completion.

A `review` records one decision per change in priority order. Choose the
output when enabling the grant. Set `feeds.mode` to `{"kind":"communication"}`
for messaging and private review, or choose [task sweeps](#task-sweeps)
for proposals. Omitting `mode` keeps existing behavior. A legacy check
can propose a single unstarted task instead of a batch when briefing,
private session review and independent observations are absent.
A batch containing independent observations cannot create shared work.
`last.review` records the source key, reference, revision and decision.

| Decision | Effect |
| --- | --- |
| `task` | Suggest, revise or dismiss one review-only task on the cited change in task mode. |
| `draft` | Prepare an answer or a due follow-up. Allow one per account and thread within the owner's limit. |
| `covered` | Cite an exact draft, evidence of resolution, or supporting context. Reconsider if that evidence changes or disappears. |
| `finding` | In briefing mode only, record a material update that needs no action. |
| `attention` | Flag a personal decision, commitment or blocker in the owner’s inbox with its exact source reference. |
| `quiet` | Record noise, handled work, ambiguity or no reply owed. |
| `revisit` | Keep a specific future time. |
| `later` | Leave excess work eligible when the applicable draft or task limit is full. |

Missing or repeated references, chained coverage, invented routes and
excess drafts invalidate the batch. Before accepting a model result, Rust requires a
second complete pass over the same accounts. A changed record, failed
read, stale scope or late result stops the attempt. This detects drift
between reads. It cannot guarantee a simultaneous view of several services.

- `follow_ups` shows the count and earliest time. A deferred item becomes
  eligible on the first authorized sweep at or after that time. A change
  can surface it earlier. Deferral adds no alarm, attempt or permission.
- A single SQL transaction saves the review checkpoint, pending drafts,
  outbox events and [organization result](TASKS.md#organization-work).
  A failed insert rolls the whole batch back. Members see only the time,
  revision, outcome and counts for each check.
- For `last.outcome: "drafted"`, look up `last.actions` in priority order in
  `snapshot.actions`. `last.action` keeps the first ID for earlier clients.
  `execution.actions` reads the current revision and status of each draft.
  The owner can use `copy_preview`, `revise_reply` with `id`, `revision`
  and `body`, `endorse` or `dismiss_action`. Rust fixes the account,
  conversation and parent from evidence. The model chooses only a change,
  reply intent, wording and evidence. A preview or endorsement never sends.
- Private `last.review[].basis` distinguishes a reported claim, question,
  coordination and a read record. `record` and `linked_record` use separate
  one-based indices into the primary and linked message's observations.
  Rust resolves the exact source ID, account, reference, time and revision.
  Missing basis is accepted as `unspecified` only without attached records.
  A `report` must refer to a numbered input. It identifies the source of
  a statement, without independently verifying its content.
- A later direct response or linked closure expires an untouched pending
  suggestion. For a draft with a cited report or attached evidence, a
  complete sweep over the same reader and account identities also expires
  it when its parent, attached evidence or cited report changes or
  disappears. A partial read or different selection cannot establish
  withdrawal. Edited and endorsed copies remain for human review.
  A previous reply action on the exact account, thread and parent
  suppresses a duplicate even when a different workflow created it.
  Only a separately authorized writer can dispatch an action.
- Old paired-provider schedules stop as incomplete. Review and enable a
  new selection explicitly. For a single legacy issue listing omit `feeds`.

### Timed preparation

Use [preparation mode](TASKS.md#preparing-for-upcoming-work) to join selected
work revisions, stable correspondent IDs and reviewed organization notes.
It shares the existing attention grant, reader and alarm. No source integration
is implicit. [Member time](PROMPTS.md#confirmed-member-time) supplies local
context for an observation. Window selection still uses absolute instants.

### Task sweeps

Within the owner's existing attention `enable` policy, use a connected
[account reader](#connected-account-reader) with a selection like this.

```json
{"feeds":{"accounts":[{"account":"inbox"},{"account":"chat"}],"mode":{"kind":"tasks","limit":2,"labels":[{"id":"ops","name":"Operations"}]},"retry_unavailable":true}}
```

1. Use read-only accounts. Omit `draft_limit`, `recent_sessions` and
   `review_sessions`. The [owner briefing](#owner-briefing) is on.
   `limit` counts task operations per review. `labels` accepts existing
   IDs or ID/name pairs. The owner supplies that vocabulary. The model
   cannot create a label, change projects, draft messages or execute work.
2. The worker compares current task, attempt and action headings with
   the selected sources. It checks all headings for duplicates even if
   the full private histories would exceed the budget. If the headings
   themselves exceed the limit, the review cannot establish coverage.
   Never use that error as evidence that the queue is empty.
3. A suggestion includes a short title, why it matters, a handoff with
   the source revision to check, and optional labels and checks. The
   **title is visible to the organization**. Supply summaries suitable
   for this purpose. The model receives a privacy instruction. It cannot
   guarantee redaction of a sensitive summary. Keep private transcripts
   outside these feeds. An independent observation blocks task changes
   across that entire batch.
4. After a second complete read, one SQL transaction records the task
   changes, private decisions and briefing, shared outcome and checkpoint.
   Unknown IDs, unsupported labels, stale revisions or a duplicate active
   title reject the batch. `last.tasks` lists proposed or revised IDs in
   priority order, or dismissed IDs for a dismissal-only batch. Read
   `last.review` for every decision and `execution.tasks` for current state.
   The singular `task` remains the first handoff.
5. Read `suggestions` for the owner's pending reviews, including the
   current task revision. A matching later sweep can replace the details,
   labels and pending checks, or dismiss the suggestion. Changed evidence
   anywhere in the same selection can put an untouched suggestion back
   in review, even without a direct reply or a due check. The original
   source must still be present. A reply alone cannot prove completion.
   A dismissal-only sweep reports `dismissed`.

To keep one exact suggestion and end automated revisions, send the
current attention revision and the task revision to the owner API.

```json
{"op":"attention","control":{"op":"adopt","revision":17,"id":"task-id-from-suggestions","task_revision":1}}
```

Adoption consumes only that suggestion's review authority and leaves the
task recorded. Edit, cancel and start also protect the new revision. Start
and any external approval remain separate. An active review blocks adoption.
Changing the task limit preserves ownership. Changing readers, accounts,
links or allowed label IDs cannot transfer the old sweep's authority.

A suggestion can carry up to three ordered future checks. Each specifies
`at_ms`, an `instruction` for both outcomes and an optional `agent_message`.
The next authorized check with the same source at or after the due time
reconsiders the suggestion. A deadline crossed during inference stays
pending on an unchanged suggestion. Replacing the list reschedules or
cancels checks. They grant no extra attempts, background execution or
sends. Once adopted, use the [task lifecycle](TASKS.md#lifecycle).

For any connected feed, opt into `retry_unavailable` to use **one remaining
attempt** after a page returns HTTP 502, 503 or 504 before model dispatch.
The failed occurrence stays incomplete. The next interval begins a fresh
read with current authority. A repeated failure stops the grant. A server
`Retry-After` header, an uncertain dispatch, a failed verification pass,
a revoked grant or an exhausted allowance never triggers this retry.

### Owner briefing

Set `briefing: true` inside `policy.feeds` on the owner's attention grant.
Task mode enables it automatically, and so does the default series for an account reader. For a read-only briefing without task proposals, choose communication mode and leave `drafts` off on
each account. Explicit draft permissions still require individual review.
Changing mode resets the previous review baseline. A feed check that has
nothing new can still finish without inference.

The model returns `briefing` alongside `items`. Each line has `section`,
`refs` and `text`. References name current numbered changes. Rust checks
the decisions, rejects invented or repeated references, and prints up to
1,000 UTF-16 units in section order. The limit includes headings. Oversize
responses fail the review. Each line in `last.briefing.lines` gives
the source keys for lookup in `last.review`.

A message marked `covered` can contribute evidence to the same line
as the task or draft that covers it. Include both references there.
Rust lists primary sources first. A supporting reference cannot stand
alone, point to a different line or turn a quiet item into an alert.
A rejected line prevents the whole review from committing. Citations explain
the briefing. They confer no permission, leave the draft's evidence basis
unchanged and never replace the approval checks.

| Section | Admitted decisions |
| --- | --- |
| What's hot | A proposed task, a reply prepared for review or a personal decision, commitment or blocker |
| Watching | A timed revisit |
| Heads-up | One non-actionable finding per line |

Empty sections disappear. A quiet review can use `[]`. An update without
an action can produce `briefed` as the shared outcome. Only the owner can
read the generated prose and `findings`, which are separate from requests
in `inbox`. Treat the wording as a paraphrase to check against the cited
records. The validator checks references and shape, not factual accuracy.

Dismiss a finding with `{"op":"attention","control":{"op":"dismiss_finding","revision":7,"id":"source-key"}}`.
For several findings from the same read, use
`{"op":"attention","control":{"op":"dismiss_findings","revision":7,"ids":["key-a","key-b"]}}`.
Select 1–200 distinct keys. A stale revision, active review, duplicate or
missing key rejects the whole set. This owner control leaves the previous
briefing, tasks, drafts, personal notices and mutes intact.
Dismissed findings stay suppressed while unchanged. A later
complete check removes withdrawn findings and can reassess changed ones.
The previous briefing is a point-in-time receipt. Its prose is withheld
from the next model request. No finding starts a task, publishes memory,
grants send authority or promises a future check.

### Selected private sessions

Suppose a staging issue just changed and you already reviewed the checklist
in chat. To give the check that context, add this field inside the enable
request’s `policy`, using the session ID from your private session list.

```json
{"recent_sessions":["01a29970-b4fd-7569-bbcb-214eb1e7e612"]}
```

Choose up to ten distinct private chats you own under the reviewed catalog
pin. Task sessions, spaces and other members’ chats are ineligible. This
authorizes the **latest visible turns**, including future replies in those
chats, for the duration of this series. Pause and enable a new series to
change the selection. Omit the field or pass `[]` for checks without
chat access. Existing grants keep that default.

By default, only eligible changes or due items trigger a read. In each selected
session, Rust reads the SQL conversation and pairs user messages and
received corrections with final answers or waiting questions. Both modes
exclude generated wakes and undelivered corrections. Rust skips interrupted turns, tool calls, tool
results and reasoning. Visible messages can themselves quote private material, including
source text. Each excerpt draws from the newest 5,000 UTF-16 units of trimmed
messages, taking a prefix at the boundary and preserving conversation
order. Joined text under 100 units is omitted. Longer excerpts stop after
2,000 Unicode code points with an ellipsis. The private attention object
orders excerpts by the latest included turn time, newest first. The existing
request byte limit covers the complete provider request.

The selected model receives these excerpts as untrusted history. Native
request records can retain them in the private attention object. The
owner can read `last.recent_sessions` after inference, with session and
binding IDs, revision, time, inclusion, clipping and interrupted-turn count.
Excerpts stay out of that receipt and shared memory. With context-only
access, a proposed task can reflect the conversation. Its title is visible
to members. Choose this mode only for material suitable for that use.

To look for new commitments even when the selected accounts have no
changes, set `review_sessions: true` alongside `feeds` and a nonempty
`recent_sessions`. This is a separate opt-in on a bounded scheduled grant.
In this mode Rust separates human and assistant messages, preserving the
ends of the latest exchange within 2,000 characters. Excerpts below 100
UTF-16 units still stay out. A changed eligible revision calls for one
decision per changed session. Active notices are reconsidered when other
selected evidence changes. Unchanged work skips inference. This mode
rejects task proposals. A session can only produce a private reminder or
a quiet decision. A pending draft still requires a verified feed parent
and separate approval. No check can send.

A later change can clear an earlier private finding during a review.
`retire` pairs a prior context reference with a newer change judged
`handled` or `no_reply`. With session review enabled, the model can also
cite an unclipped, newer selected conversation judged quiet to clear
a finding or source reminder. Rust checks the references, times, session
revision and disposition. The model must decide whether the latest human
message actually settles the same issue. The owner sees the references
in `last.retired`. No task is completed and no draft is sent or dismissed.
Changed or withdrawn feed evidence can reopen the earlier finding.

Read `{"op":"attention","control":{"op":"read"}}`. The owner’s `inbox`
maps each ID to a reason and a source reference or private session with
its revision. It contains no model-written message. Mixed batches can
both prepare drafts and add reminders. Other members see the check outcome
and counts through `organization_work`. The latest attempt, complete source
coverage and `last_completed_ms` are separate. An incomplete attempt never
advances the last successful check. An unchanged pass keeps open reminders.

Use the current attention revision and an exact inbox key between attempts.

```json
{"op":"attention","control":{"op":"mute","revision":12,"id":"session:01a29970-b4fd-7569-bbcb-214eb1e7e612"}}
```

A mute survives revisions of the same item. Use `restore` with a key from
`muted` and the latest revision to make it eligible again. Neither operation
authorizes a new run. Muting addresses the specific item. It cannot remove
references to it from other evidence or previously retained requests.

An active or unavailable chat stops the attempt. The host rechecks the grant
around each read and checks revisions again before sending and before
accepting the result. A detected change leaves the attempt incomplete.
These checks span separate objects and cannot lock all chats at once or
withdraw a request already sent. Chat activity never creates a grant or alarm.

## Private history

The example Worker installs three history tools in authenticated private foreground
chat. They use the existing conversation route and private session RPC.
They add no public history endpoint, scheduled review access, task access
or space access.

### Find a conversation

When you remember the subject but not the session, call `history_find`
with `{"words":"harbor closing","limit":4}`. Use distinctive terms. The
limit counts sessions scanned per page. Keep the words unchanged and pass
`next` as `after` until null. Check `incomplete` even if there are no matches.

The [Rust search](../crates/runtime/harness/src/history/remote/find.rs)
reads the authorized private conversation on its owning object. It skips
the caller, archived chats, generated turns and unsettled work. It covers
completed human prompts, confirmed corrections and assistant answers.
Each chat contributes at most 5,000 UTF-16 units, newest messages first.
`limited` marks sessions beyond that window and sessions with no available conversation yet. Inherited branch prefixes
do not enter the search. Branches cannot search other chats.

Every term must match. Ranking favors exact words and the latest visible
message preview (up to 150 UTF-16 units). Prefix and one-edit matches on
eligible terms are separate from the fallback where every term must occur
literally. A typo cannot combine with an interior substring to create a hit. Scores order one page
at a time. Each candidate gives a session, revision, originating request,
turn time, role and one short excerpt. The excerpt is a lead. Verify the
decision and check for a later change. The directory stores no search index
of transcript content. The caller can retain returned excerpts.

On the Worker, pass the candidate's session and revision to `history_query`
with a gate page. If the transcript advanced or the chat was archived,
search again. An explicit ID lookup without a revision retains the existing
historical review behavior. On a local private turn, use the native log
query tool to verify the session. Empty results cannot establish absence.

### Read a known session

1. Call `history_sessions` with `{"limit":1}`. Pass the returned `next` object
   as `after` until `next` is null. IDs are in ascending order, including the
   caller when eligible. Restart discovery after a directory change. A cursor
   belongs to one caller and directory revision. New sessions with earlier IDs
   require a new listing.
2. Pick an exact ID. For a short log, call `history_query` with
   `{"session":"earlier","query":{"sql":"SELECT prompt, response FROM nanocode_log_turns ORDER BY seq"}}`.
   Inspect the SDK truncation indicator and any `compacted_before` marker.
3. For longer logs use `{"session":"earlier","page":{"after":0,"gates":4}}`.
   Supply just one of `query` and `page`. Continue with `through` as `after`
   until it reaches `available`. Check `entries` for omitted input, and inspect
   `compacted_before` and `ends_at_turn_boundary` before drawing conclusions.
   Reduce the window on byte refusal. A single oversized gate can remain unreadable.

The registry indexes binding metadata when a session is registered or prepared.
For older registries, each discovery call indexes at most one row- and byte-bounded
batch. Repeat the same request on `incomplete`. An empty list during that migration
says nothing about prior conversations. The Worker requires the target's persisted
host setup and matching chat binding and provider. It never adopts an unbound log.

For a custom host, supply `history` to `Session.connect` to advertise `history_find`,
`history_sessions` and `history_query`. Without it, these tools and their instructions stay absent.
The manifest and query schema come from Rust, including nanocode's `log_query` arguments.

```ts
const localHistory = History.create({
  module: organizationModule, storage: ctx.storage, organization: stub,
  limits, sqlValueBytes,
})
const connection = await Session.connect({
  organization: stub, scope, session, provider, model,
  history: {
    bind: localHistory.bind,
    read: async ({ target_session, read }, signal) => {
      signal.throwIfAborted()
      const result = await privateSession(target_session).readHistory(read)
      signal.throwIfAborted()
      return result
    },
  },
})
```

For a chat-backed store, set `chat: true` on `History.create` to enable gate
pages using the persisted provider. A raw gate store supports SQL only.
The target object's private `readHistory(read)` delegates to its own
`History.create(...).read(read)`. `privateSession` is trusted organization-qualified
routing, not a model-controlled URL or HTTP endpoint. Bind each private object to
one immutable registered session before opening its nanocode runtime. Legacy objects
need an explicitly authorized binding migration before retrieval; no scanning adopts
unknown transcripts automatically.

1. Rust checks the native caller/root and current membership, then selects the exact registered target.
2. The target must match organization, member, project, read account and session
   class. Prepared conversations cannot read registration-only task sessions.
3. The target Rust reader verifies its locally persisted binding, preventing misrouting.
4. Private RPC rechecks the organization revision before reading the target's gate log.
5. Rust uses `SqlGates::sole`, `GateLogIndex` and `LogQueryTools`, with only that target visible.
6. The reader revalidates after reading. The caller revalidates again before returning model-visible text.

Read plans are private RPC data, not signed bearer credentials or public authorization
proofs. Keep prepare/validate/read endpoints behind trusted service bindings. The
organization receives query intent and bindings, not result text. Recalled text can
be retained in the caller's private native transcript as its tool result.
It does not become a source, candidate, memory, approval or task answer automatically.

The reader uses the existing native SQL gate format. It creates only its local binding
row and performs the SDK's normal schema initialization when opening the gate store.
Model SQL passes through nanocode's read-only projection, never directly to SQLite.
A missing native log is an error, not an empty successful search.

The example Worker allows up to 50 session IDs, SQL result rows or gates per
request. Discovery reads an indexed page plus one ID for continuation. SQL
requires the entire retained log to fit the gate budget even with `LIMIT 1`.
Rust checks the gate range, decoded payload and declared chunk lengths before
the SDK query and rejects a changed tip. Gate pages use the existing role-aware
range export. Separate 2 MiB policies bound cumulative storage values returned
by the gate reader (including rereads) and result bytes. Tool output also has
a token budget. Compaction, retention and projection can omit text.

Storage accounting happens after the SQL driver returns each batch. These limits
do not guarantee peak memory or preempt CPU work. Hosts still need RPC deadlines.
Run `scripts/check` for portable recall checks and `scripts/check-cloudflare` for
the local Worker restart and peer-denial case with synthetic identity and scripted
Codex. The separate management session list remains unpaged.

A directory change invalidates an in-flight plan conservatively. Revocation after
text already reached a provider cannot retract that text. Production provider-egress
authorization, private routing, retention policy and hosted identity remain required.
No read or remote failure automatically retries, and cancellation drops returned text.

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
target/debug/org-harness-local hand-attach \
  wss://your-host.example/your-private-session-hand 2097152 30000 < grant.json
```

The local `hand_attach` API accepts the same grant after explicit scope/limit
review and starts the same Rust client. The authenticated snapshot reports Connecting until the host
accepts the catalog, then Connected or Stopped with a recovery hint; `hand_disconnect`
stops the owned transport. No browser form is supplied.

The desk accepts at most one active attachment per member. Grant limits must fit its
configured workbench policy; they are never silently reduced. Other members cannot
inspect or disconnect it. Membership changes and access-link reissue stop the old
attachment; computations recheck local membership before execution and result release.
The cloud host independently checks its own exact binding, membership and task state.
Possession of a local member link is not proof of a cloud identity.

Bearer grants are not stored in desk SQL, snapshots or exports.
Only the current process retains non-secret connection metadata. Disconnecting an
API client leaves the hand running; stopping or restarting the service
closes it without reconnecting. A lost HTTP response is uncertain: refresh status
before retrying. Local disconnect is not cloud grant revocation. Use the desk's
authenticated cloud controls below to revoke an unused or retained lease. The loopback
check routes are not a production control plane.

### Authenticated desk grant controls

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
member, project and exact registered session. These are host functions, not library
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

The local API exposes the same Rust host controls:

1. `hand_host_connect` connects to a reviewed HTTPS session-control endpoint with
   a host-issued credential, not a model key or Cloudflare account token.
2. `hand_host_command` with `issue` requires the exact current binding, policy and expiry review;
   it issues once and connects the native hand. The one-use bearer is not returned.
3. `hand_host_command` with `inspect` rereads the canonical lease and distinguishes its limits from
   policy for the next grant. Policy changes do not retrofit existing leases.
4. `hand_host_command` with `revoke` rejects stale revisions and invalidates the reviewed lease.
   It does not accept a task, publish memory or approve external actions.
5. Lost responses remain uncertain. Inspect state before explicit revoke/reissue;
   an issued-but-lost one-use bearer cannot be recovered or automatically replayed.

The native desk keeps the host credential only in process memory, scoped to the
local member. It is absent from SQL, snapshots, exports and logs.
Restart, membership changes, access-link reissue and `hand_host_forget` discard it. Forgetting does not revoke a cloud lease or
stop an attached hand. Credential recovery/sign-in remains a host responsibility.

The native HTTP client requires HTTPS except for loopback development, rejects URL
credentials/query/fragment, follows no redirects, bounds responses and applies the
desk's request deadline. The returned hand endpoint must have the same origin.
Issuance refuses limits exceeding desk policy instead of silently reducing them;
inspection and revocation remain available for an existing larger lease.

The review fingerprint covers the immutable binding, grant revision and host-selected
policy. It is a stale-review check, not an authentication credential. Rust changes the
lease transactionally before closing transport. An already-dispatched computation
may have completed; revocation does not undo it or authorize replay. Private transcripts,
organizational memory and business-action approvals retain their existing boundaries.
No deployment, production sign-in or real-credential verification is implied by the
loopback checks.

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
supports the organizational tools and the separate native local-desk hand. No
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
Authenticated grant issue/inspect/revoke controls exist in the local desk through
the host-control adapter above. The host Worker's only grant client is the
[development machine](#development-machine). WebSocket hibernation, automatic
reconnect and external business connectors are not supplied here.

### Development machine

The host Worker attaches remote machines, each restored from one template
snapshot, to the owner's private sessions and to spaces. Each machine runs the same `hand-attach` client as above and offers
`workbench_run` plus the [development shell](WORKBENCH.md#development-shell):
the host policy grants root `/home/agent`, 4 sessions, 64 KiB of output per
call and a 30 s yield. The hand stays off,
with no route, operation or tools, unless the Worker has all three of:
`BOXD_API_KEY` (a secret in `host/.secrets.json`), `BOXD_MACHINE`
(`machine` in the deploy settings: `lease_minutes` up to 60, optional
`region`, `idle_seconds`, `template`, `max_machines` and `keep_hours`; an `id`
or `name` left from the single machine is ignored) and the `LOADER` Worker Loader binding for Code Mode cells.

| Module | Responsibility |
| --- | --- |
| [Machine.ts](../apps/cloudflare/host/Machine.ts) | The five machine calls and the attachment's lifecycle state |
| [MachineBoxd.ts](../apps/cloudflare/host/MachineBoxd.ts) | The boxd implementation, on `@boxd-sh/sdk/web` |
| [DirectoryObject.ts](../apps/cloudflare/host/DirectoryObject.ts) | Keeps the state in the `machine/<organization>` object's storage |
| [SessionObject.ts](../apps/cloudflare/host/SessionObject.ts) | Owns `Hand`, issues and revokes the grant, and passes the hand to chat and task turns while it is ready |

- **Request:** owner-only desk operation `development_hand` on `/api`.
  `{"action":"enable","session":ID}` attaches a machine from the pool to that
  private session and holds it until revoke, `{"action":"inspect"}` returns
  every machine with a summary and the summary session's lease view, and
  `{"action":"revoke"}` releases every machine. Members get 403. No reply
  carries the grant.
- **Attach:** the host records `Waking`, wakes the machine, records
  `Attaching`, issues the grant through the reviewed `Hand.control` path
  (owner identity, provider check, lease at most one hour), writes it to
  `/run/harness/grant.json` with mode 0600, and runs
  `sudo -n /opt/harness/hand/start wss://HOST/hand/SESSION FRAME TIMEOUT`.
  The start script detaches the hand with `systemd-run` and exits 0, or 2 for
  bad arguments, 3 when a hand already runs and 4 without a grant file. The
  state becomes `Attached` once the session accepts the hand's catalog.
- **Route:** `/hand/<session>` is handled before Access sign-in, because
  the hand sends only its grant as a bearer. Access bypasses `/hand/*`. The
  route answers 404 unless the machine is attaching or attached to that exact
  session, and the one-use grant then authenticates the connection.
- **Who:** the owner's messages in their private chats, the owner's private
  task turns (see [Tasks](#github-pushes) below), and every contributor's
  messages in any space. Viewers cannot start a space reply.
  The organization admits hand commands in a space scope only between turns
  or during an admitted contributor's turn. Every machine bills the owner's
  boxd account.
- **Automatic attach:** before each of those messages, the
  decision model answers YES or NO to whether the reply needs the machine (a
  shell, a repository, a build, tests or git). Messages in the session that
  already holds the machine skip this pass. The pass runs at the start of the
  turn, after the send has returned, so a slow decision or wake never holds
  the message box. On YES the session attaches the machine before the turn
  reads its tools, so the turn waits for the wake (about 20 to 40 seconds). An automatic attachment moves to another session only
  while its own session runs no turn. An explicit `enable` holds the machine
  until `revoke` and never moves or sleeps by itself. A failed attach leaves
  the turn to run without the hand.
- **Agent attach:** while no hand is attached, those turns offer the
  `dev_machine_attach` tool and tell the agent the machine exists, so it
  wakes the machine itself instead of refusing. A hand cannot join a running
  turn: in a private chat the host continues the request in a new turn that
  has the shell; a space reply instead gets `dev_machine_exec`, which runs one
  bash command as the agent user (default directory `~/work/remorse`, five
  minutes per call, output tail of 50,000 characters with the omitted length
  stated) on the machine it just attached, and the next message gets the full
  hand. A failed call is reported, never run again. The attached
  hand is named `workbench`, and its instructions say that it is the boxd
  machine and that reports of shell work name the machine and full paths.
- **Pool:** like Amp gives a thread an orb, each conversation that needs a
  machine gets one. A session keeps the machine it holds, and a dropped or
  failed attachment of it is settled and started again. Otherwise it reuses a
  free machine, then an idle automatic attachment of a session that runs no
  turn, and while the pool is under `max_machines` (default 5) it restores a
  fresh machine from the `template` snapshot (default `org-harness-template`). The agent's
  `dev_machine_attach({fresh: true})` forks first, for work that should not
  share a machine. Fresh machines are named after the person they serve and
  the conversation, such as `greg-1a2b3c`, labelled `user=greg` and
  `harness=fork`, and isolated. Before its first attach each one gets a boxd
  sign-in on its web address, SSH off and boxd auto-hibernate after 600 s,
  which a snapshot does not carry; outbound internet stays open, and a copy
  that cannot be locked down is deleted. boxd deletes each one by
  itself `keep_hours` (default 24) after its last attach; a deleted one leaves
  the pool at the next attempt to use it. `inspect` lists every machine.
- **Idle sleep:** each automatic attachment is released after `idle_seconds` (in
  `machine`, default 300) with no running turn in its session. The
  `machine/<organization>` object's alarm runs the release; a failed release
  waits another idle period and never resends a lost call.
- **Turns:** while the hand is ready, the session's chat and task turns get
  the hand tools and Code Mode cells. Other sessions, and the same session
  after release, run without them.
- **Release:** revoke the grant, run `sudo -n /opt/harness/hand/stop`,
  hibernate, then read the status and record `Hibernated`. Hibernation keeps
  processes, so when `stop` fails the machine stays awake, the state becomes
  `Uncertain` and the owner releases again. The hand also stops at grant
  expiry; boxd auto-hibernate is the backstop.
- **Lost replies:** the boxd client never retries. A call that may have
  reached the machine records `Uncertain`, and a refused start records
  `Failed`. Neither is sent again. Enable is refused until the owner releases;
  release reads the status first and records `Hibernated` without another call
  when the machine is already asleep.

The boxd API key acts as the `boxd` user, which has passwordless sudo on the
machine, so it is effectively root there. Isolation keeps the in-machine
boxd CLI and metadata endpoint out, so the agent user cannot act on the boxd
account. [`scripts/boxd-template`](../scripts/boxd-template) refreshes the
template: it restores an isolated copy that deletes itself within an hour,
runs `boxd-setup --rev SHA --no-warm` there, checks that no grant, hand or
credential remains and that the agent user reaches neither boxd nor the
metadata endpoint, and saves the copy as the template's next version.
`boxd snapshots promote TEMPLATE@N` rolls back. `@boxd-sh/sdk` is pinned at 0.3.11;
the bundle uses only its `web` entry, without `nodejs_compat`.
[`scripts/boxd-setup`](../scripts/boxd-setup) installs the root-owned
[`/opt/harness/hand/*`](../scripts/boxd-hand) scripts and creates
`/run/harness` with mode 0700 before the first attach.

### GitHub pushes

The agent pushes the development machine's commits to GitHub from the
account of the member whose message asked for the push, never from a shared
token. Each member connects their own GitHub account to one GitHub App in
Settings. [GitHubPush.ts](../apps/cloudflare/host/GitHubPush.ts) keeps each
member's user token sealed in the `github/<organization>` directory object and
adds it to one push at a time. The machine holds no GitHub credential. Each
pushed commit shows on GitHub like an Amp commit: authored by the App's bot,
with the member as co-author and GitHub's Verified badge.

```mermaid
sequenceDiagram
  participant A as Agent turn
  participant W as Host Worker
  participant M as Machine
  participant G as GitHub
  A->>W: github_push
  W->>W: one-use grant for the sender
  W->>M: push script as agent (boxd exec)
  M->>W: git push HEAD to a temporary branch via /hand/git/GRANT
  W->>G: same push with the sender's token
  W->>G: remake each commit as the App's bot (installation token)
  W->>G: move master to them (sender's token), delete the branch
  W->>M: reset the checkout to the new master
  W->>W: revoke the grant
```

- **Connect:** Settings shows a GitHub row only when the host has the App.
  `GET /github/connect` sends the member to GitHub with a single-use state and
  a PKCE challenge, and `GET /github/callback` stores the token for the member
  who started it. Operations `github` and `github_disconnect` return
  `{available, login}`. Disconnect forgets the token and asks GitHub to revoke
  the authorization. The token is sealed with AES-GCM under a key that HKDF
  derives from `PLAN_SECRET`. Expiring user tokens refresh before a push, one
  refresh per member at a time.
- **Tool:** while a hand is attached and the turn has a sender, the turn offers
  `github_push`. It runs [the push script](../apps/cloudflare/host/GitHubPush.ts)
  as `agent` in `~/work/remorse` through boxd exec. The script requires a
  clean checkout whose HEAD contains `origin/master` and pushes HEAD to the
  grant's branch `remorse-agent/push-<id>`. Hooks are off, and the output never
  repeats the push URL.
- **Publish:** the host signs a JWT with the App's private key, takes an
  installation token limited to contents on the repository, and creates each
  commit of the branch again on top of master through `POST git/commits` with
  the same tree and message plus a `Co-authored-by:` trailer for the sender's
  GitHub no-reply address. GitHub records the bot as author and committer and
  signs the commit. The sender's own token then moves master with
  `force: false`, so GitHub shows the push as theirs and refuses anything but a
  fast-forward. The branch is deleted either way, and the machine's checkout is
  reset to the new master only while its HEAD is still what it pushed.
- **Exit codes:** the script stops with 10 when `~/work/remorse` is missing,
  11 for uncommitted changes, 12 when fetching `origin/master` fails, 13 when
  HEAD does not contain `origin/master`, 14 when HEAD already is
  `origin/master` (nothing to push) and 16 when GitHub rejects the push.
- **Status:** each turn's instructions say whether the sender connected GitHub and as which login, so the agent answers without pushing. A sender who is not connected is told to click Connect in Settings. The instructions also say the machine holds no credential, so the agent never tries `gh auth` or a token.
- **Tasks:** a task turn's sender is the member the scheduler runs it as: a
  private task's member, or the member who last started or answered a space
  task. It gets the machine where that member's chat turn would: the owner in
  a private chat, any contributor in a space. The turn may wake the machine for
  the task and reaches it through the host address of the last task request or
  chat turn; a machine attached during the turn is used through
  `dev_machine_exec`. A space task, like the space's agent, never uses member
  connectors.
- **Spaces:** the sender is the member who wrote the message, so a push in a
  space uses that member's account. A sender who has not connected GitHub gets
  no push, and no other member's token is used instead.
- **Forwarder:** `/hand/git/<grant>/<owner>/<name>.git` passes Access like the
  rest of `/hand/*`. It forwards only `info/refs` for receive-pack and one
  `git-receive-pack` that creates the grant's own branch, only for the
  configured repository. The receive-pack uses the grant up. A grant lasts
  two minutes and is revoked once the push returns.
- **Limits:** the agent runs as the same user as the push script, so it could
  read a grant during its two minutes. A grant allows only creating its own
  branch, and only the host moves master. A push holds at most 250 commits,
  the most GitHub's compare returns.

To turn pushes on:

1. Register a GitHub App with repository permission Contents read and write,
   no webhook, "Expire user authorization tokens" on and the callback URL
   `https://HOST/github/callback`.
2. The repository owner installs the App on that repository only, and adds a
   ruleset on `master` that blocks force pushes.
3. Add `githubApp` (`client_id` and `repository`) to the deploy settings, and
   put the App's client secret in `host/.secrets.json` as `GITHUB_APP_SECRET`.
   Generate a private key under the App's Credentials and put the whole PEM in
   `host/.secrets.json` as `GITHUB_APP_PRIVATE_KEY`. Connecting works without
   it; pushes do not.
4. Each member needs write access to the repository on GitHub, then connects
   GitHub in Settings.

## Verification boundary

`check:chat-policy` exercises portable Rust admission, exact identity, backend selection,
dispatch budgets, stop, public-event filtering and missing-state refusal. By default
it runs the WASM trace. [The check](../apps/cloudflare/checks/chat-policy.ts)
also compares its trace when `CHAT_POLICY_NATIVE` points to a compatible
native command executable supplied by the host. Check the printed mode
before claiming a direct comparison. `check:chat` runs the actual hosted
HTTP desk and native WASM loop for all four backends, including partial output before
completion, cancellation, explicit continuation, pending-review drafts, timeout, durable
budgets, member revocation and a SIGKILL/restart without replay. Organization SQL is
inspected for leaked chat text. The fixtures use no outbound network service.

`check:hand-policy` exercises Rust lease, binding, catalog, frame, authenticated identity
and reviewed control decisions.
`check:hand` connects the real native CLI to local workerd, computes and reads back
an exact file body, verifies fresh scratch, token/session/expiry/catalog failures,
process restart, unsupported-backend rejection, attached-task start/Stop/handoff
and authorization before dispatch and after polling. It also drives the authenticated local desk HTTP controls through connection, computation,
cancellation during handshake, stale disconnect, member isolation, local revocation/link
reissue, bad catalog, expiry and process restart. It checks that bearer tokens are not
stored in plaintext. Authenticated HTTP checks cover stale reviews, policy drift,
unused/connected/terminal-task revocation, credential isolation, redirect refusal and
lost-response reconciliation without retry. They also check that implicit hand state/results do not enter either the
organization store or the local desk stores.

`checks/machine.ts`, part of `check:host`, drives the development machine
through the host Worker against a local grpc-web stub of boxd that runs the
real `hand-attach` client. It covers settings-off inertness, member refusal,
the route before sign-in, attach, a workbench turn through the hand, one
attachment, one-use grants, release, and lost or refused calls without replay.
It calls no boxd service.

`check-cloudflare` runs the original organization checks and actual native inference
inside workerd. Both use private local Durable Objects and a scripted provider, with
no outbound network service. The inference check verifies fresh shared memory,
private-memory isolation, provenance, blocked unstarted tasks, native Stop continuation,
persisted questions, process restart, human answers, reviewable outcomes, blocked
acceptance and membership revocation between submit and tool dispatch. Evidence stays
under `output/inference-check-*`. History checks exercise retained user/assistant
turns across objects and restart, scoped discovery, invalid caller/root/subagent,
wrong target, unavailable store, mutation denial, explicit truncation and revocation
between read and release. They also inspect organization tables for private text
and confirm no native gate-log table exists there.

The [session continuity check](PROMPTS.md#session-continuity) drives the SDK's
automatic compaction with a scripted high-usage tool response. It observes
[three compactions](../apps/cloudflare/checks/compaction.ts) on each
backend, the following input and two process restarts. Claude suppresses
one rapid pressure event before the third compaction. All four preserve
a scripted unresolved decision and selected guidance. Only Pi carries
the entire dynamic turn context unchanged in the immediate continuation
in these fixtures. The next turn refreshes the scoped references. A
summary cannot establish that the original messages remain retrievable.
All four backend fixtures inspect the first provider request for current file
and task references and then read the corresponding records through real tools.
The same checks use the Team API to import a private document, review its
[session selection](LOCAL-DESK.md#select-private-documents) and read it after
restart. They inspect selected server guidance after compaction and reject
changed content. Removing the import produces a missing reference. The
authenticated host check also exercises cross-member denial and a stale
review before creation. These paths require no new public upload endpoint.
The Pi fixture includes a long user turn to move prior work outside the SDK's
20,000-token recent history window. The Antigravity fixture reports the
Gemini profile's compaction threshold. Codex and Claude use the SDK window
setting. No production threshold changes.

The [Rust bridge](../apps/cloudflare/bridge/src/chat.rs) carries the task
event into authorization. Rust checks the binding, brain, current event, task
state and reservation. [Chat](../apps/cloudflare/src/Chat.ts) checks authority
at the guard and tool boundaries. The [session host](../apps/cloudflare/host/SessionObject.ts)
and [plan transport](../apps/cloudflare/host/PlanTransport.ts) recheck before
provider egress. An interrupted dispatch cannot acquire authority to replay.

Remaining gates include cancellation and process loss across those boundaries,
broader compaction, production identity, aggregate execution limits and
provider-specific event transports. Scripted turns establish no live-model effectiveness.
