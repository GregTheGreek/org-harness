# Brain composition

`org_harness::brain::Brain` assembles the organizational harness above nanocode.
It accepts nanocode's `Sql` interface. It does not open files, bind sockets,
read environment variables, start a model loop, or provision a hand.
The local operator and automatic task worker use this composition.

## Ownership

| Layer | Owns |
| --- | --- |
| Organizational harness | Shared knowledge, membership, pinned session policy, source provenance, learning review, tasks and action approvals |
| Nanocode brain | Provider-native prompts, inference, GateLog, session intake, Code Mode dispatch and recovery |
| Hand | Code Mode execution and explicitly supplied device capabilities |
| Host | Authentication, storage routing, writer fencing, credentials, request budgets, wakeups and hand connections |

The organization database belongs to the organization, not a member or session.
Memory spaces retain their organization, project and personal access boundaries.
Task, source and action stores retain their existing principal/account boundaries.
Sharing knowledge does not grant permission to another member's private work.

## Compose

The host authenticates the caller and supplies the organization owner's scope.
It creates or loads the caller's exact `SessionBinding` through trusted policy.
Do not construct that binding from model-supplied role, account or scope fields.

For a private session, follow the [operator](../apps/local/src/operator.rs)
and [provider adapter](../apps/local/src/backend.rs). This Rust fragment
assumes host-supplied storage, limits, a task binding factory and a backend
configured with authorized provider transport.

```rust
let brain = Arc::new(Brain::open(
    organization_sql,
    organization_owner,
    binding,
    BrainLimits { state_bytes, memory: memory_limits },
).await?);
let policy = HarnessPolicy::from_brain(brain.clone())?.foreground();
let tools = brain.tools(task_binding_factory)?;
let runtime = org_harness::compose_harness(
    configure, policy, model, gate_facts, remote_hand, tools,
).await?;
```

[`compose_harness`](../crates/integrations/nanocode/src/lib.rs) passes the
supplemental instructions to `configure`, checks the selected backend
and installs the native guard. Pass `None` for a missing hand. For a task,
install the [task policy and tools](#task-intake) in place of `foreground()`.
Reserve `compose_ephemeral_harness` for disposable inference without tools.
The [Claude adapter](../crates/backends/claude/src) preserves the earlier
integration API. New shared behavior belongs in the generic path.

`Brain::open` checks current membership and registers the immutable binding.
Conflicting session reuse fails rather than replacing the stored policy.
The prompt reloads authorized workspace context on admitted user turns.
It checks membership before model-visible tool dispatch too.
Memory and catalog tools also check current membership on their own calls.

`WorkspaceContextSource` supplies the same portable context without the complete
brain composition. Review-only callers use it without action metadata or execution tools.

The host still bounds model requests and checks authorization at provider egress.
Membership checks do not cancel an external request that has already left the host.

## State and recovery

| Question | Read first | Recovery rule |
| --- | --- | --- |
| Which member, account and session? | [Session registry](../crates/core/harness/src/session.rs) and current membership | Reuse the reviewed ID and digest to recover a creation receipt. Never replay a claimed start to reconstruct missing native state. |
| Did the model receive the request? | Native gates, intake and [private receipts](CLOUDFLARE.md#private-receipts-and-waits) | Distinguish admission, partial output and completion. Resolve interruption before a new request. |
| What was saved? | [Artifact](DELIVERABLES.md#revisions), [task](TASKS.md#durability), [action](ACTIONS.md#recovery-and-continuation) or [note](ORGANIZATION-MEMORY.md#review-and-retention) by exact identity | Read current state and the original receipt. A missing answer cannot disprove a write. |
| What will wake it? | [Organization reservations](../crates/runtime/desk/src/task/schedule.rs) and [session alarm](../crates/runtime/desk/src/alarm.rs) | Recompute due work from persisted state. A wake grants neither authority nor a new attempt. |

To reopen a session, call `SessionRegistry::load` with the authenticated scope
and exact session ID. Keep runtime handles,
SQL and provider credentials inside that boundary. A session ID is a lookup
key. It carries no proof of identity.

## Shared space sessions

A space session binds the scope `create_space` returned and the space's own account.
`Brain::open` checks both. The host records who sent each turn before prompting, and
who sent each message it steers into the running turn. The `agent` below must be
constructed for that request using `Brain::for_space_turn(request.clone())`, its
`HarnessPolicy`, and the `authorize_requests` provider layer described below:

```rust
let turns = SpaceTurns::open(organization_sql).await?;
turns.admit(&directory.load().await?, &binding, request.clone(), sender, now_ms).await?;
let turn = agent.prompt(PromptRequest::new(text).request_id(request.as_str())).await?;
// A second contributor writes while the turn runs:
turns.steer(&directory.load().await?, &binding, steer.clone(), other, now_ms).await?;
turn.steer_with_id(steer.as_str().to_owned(), more).await?;
let result = turn.result().await?;
turns.finish(&binding, &request).await?;
```

`Brain::authorize` then requires an open turn whose sender and steer senders are
still contributors of an open space, so `HarnessPolicy` blocks turn start, resume
and tool calls otherwise. The turn context names the space, its goal and the sender.
Finish a turn only once its outcome is known; resuming an interrupted turn rechecks
the same senders. Member decisions on space work use `SpaceMember`. See
[shared spaces](ORGANIZATION-MEMORY.md#shared-spaces).

## Task intake

`prepare_task_inbox(session_sql, tasks, binding, result_bytes)` prepares nanocode's
native `SessionLog`. Organization state and session intake can use different SQL hosts.
The function flushes intake before acknowledging the organizational task outbox.
Retrying an unacknowledged event retains its deterministic request ID.

[`advance_due_tasks(tasks, now_ms)`](../crates/runtime/harness/src/tasks/inbox.rs)
checks for verified action results and advances due follow-ups and reply deadlines.
Repeated or early wakeups do not start extra turns. The host must schedule wakeups
and apply its authenticated task-admission and spending policy before inference.

Bind `TaskTools` and the task-aware Rust policy for task execution. Claude
callers can also use the compatibility entry point `ClaudePrompt::task`.
Drive the returned log through nanocode's `TurnInbox`, not a second agent loop.
A queued event superseded by canonical task state can be cancelled before dispatch.
A running event has an uncertain outcome after interruption and requires explicit recovery.
Neither a lost connection nor an expired host lease authorizes automatic replay.

## Execution permit

`TaskPermit::admit` binds one running event to the authenticated membership,
exact session binding and a host-supplied execution deadline. It rejects stale
or already parked work. It uses nanocode's portable clock, not a desktop timer.

Use the same permit for prompt hooks and outbound request authorization:

```rust
let permit = Arc::new(TaskPermit::admit(
    directory, approved_membership, tasks, binding.clone(), event, expires_at,
).await?);
let client = client.with_http_layer(AuthorizedRequests::new(
    binding, permit.clone(), budget_layer,
));
let policy = HarnessPolicy::from_brain(brain)?.authorization(permit);
```

This fragment shows the request layer on a Claude client. Add the task
store and required tools before composition. `ClaudeClient::with_http_layer`
replaces the previous layer. `AuthorizedRequests` delegates to the supplied inner layer,
so callers retain their request, byte and output-token limits instead of discarding them.
The local automatic task worker uses this arrangement.

An admitted turn may finish its handoff after persisting a question or reviewable
outcome. A new user answer, follow-up event, cancellation, membership change or
expired deadline blocks further work under the old permit.
The permit rechecks its deadline after storage reads too.

The permit does not authorize paid automation by itself. The host still needs
explicit user authorization, durable attempt reservation and an appropriate spending policy.
A cloud restart must not silently renew a grant or reset a process-local quota.
Checks cannot revoke a request that already left the host.

## Cloud boundary

The Rust composition builds for native and WASM. The local host supplies SQLite
storage and its local hand transport. The [Cloudflare organization service](CLOUDFLARE.md)
runs the same behavior over nanocode-ts SQL in a private Durable Object. It is not
a deployed Cloudflare service. [`Session.connect`](../apps/cloudflare/src/Session.ts) forwards
guard calls from the SDK's Rust loop to the organizational WASM bridge.

A cloud host must supply an organization SQL adapter and session-specific native
GateLog/intake storage. They need not share one transaction or one Durable Object.
The host must fence session writers and keep model credentials off hands.
Use nanocode's existing remote Code Mode protocol rather than another tool protocol.

The nanocode TypeScript Cloudflare host exposes `App.createSplit`, private SQL
transactions and session writer epochs. Its prebuilt WASM module does not contain
this Rust harness. Loading that module alone does not install these hooks or tools.
The organization service exposes the composition, native hook outcomes and tools.
The pinned local nanocode-ts hook bridge invokes those hooks during inference.
The workerd check covers that path with a scripted provider and persisted storage.
Effective prompts, approval boundaries and interrupted-work behavior must be checked
on that full execution path before deployment.

## History composition

`Brain::history_tool(gates, bounds)` optionally exposes the bound member's native
history. Supply nanocode's existing `SharedGates` store and `QueryBounds`, then add
the returned `FunctionTool` to the normal manifest. Session visibility, current
membership, binding checks and result-release checks stay in Rust.

The local operator supplies its existing `operator-runtime` gate store.
For a private workspace conversation, `Brain::discovery_tool()` adds
[`history_find`](CLOUDFLARE.md#find-a-conversation) to identify candidates
from completed SQL conversations before querying the native gate log.
Standalone runs with only gate logs do not install this locator.
`member_history_tool` includes the member's own sessions and sessions of spaces
they belong to. Shared memory grants no access to another member's private logs.

The [host Worker](CLOUDFLARE.md#worker-and-adapter-coverage) installs
`history_find`, `history_sessions` and `history_query` in private foreground chat. `RemoteHistory`
authorizes paged discovery and exact target reads. Each private session object
reads its own native gate log through nanocode Rust primitives. Automatic tasks
and scheduled reviews do not inherit the foreground transport.
See [the hosted history contract](CLOUDFLARE.md#private-history).

The earlier `history::history_tool` remains available for static trusted-host
composition. It checks caller and root identity but has no live directory source.
Use `member_history_tool` or `Brain::history_tool` for organizational authorization.

## Shared-space transport admission

A shared-space host must authenticate the sender, persist `SpaceTurns::admit`, and
construct a fresh `Brain::for_space_turn(request)` for that exact host request ID.
Use the brain for both `HarnessPolicy::from_brain` and
`prompt::authorize_requests(binding, brain)` around provider dispatch. Record every
steer with `SpaceTurns::steer` before giving it to nanocode. All admitted senders,
space status, membership and catalog pins are checked again before each request.
Close the turn only after native execution settles. Never reuse a prior request's
brain for a replacement turn. Private-session behavior is unchanged.

The local server admits one agent turn for an authorized contributor's mention
through [space conversation handling](../apps/local/src/desk/conversation.rs).
It rechecks the sender before provider dispatch. Ordinary messages run no model.
The [host Worker](ADAPTERS.md#hosted-workspace-api) also screens ordinary
posts in a tool-free first pass. A reply requires a separate space admission.
[Space tasks](TASKS.md#space-task-decisions) have their own session and sender.
The hosted API cannot steer a running space reply. The [comparison](EVALUATION.md#live-codex-comparison)
uses two private sessions with shared memory and does not exercise space turns.
