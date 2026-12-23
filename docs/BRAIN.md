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

```rust
let brain = Arc::new(Brain::open(
    organization_sql,
    organization_owner,
    binding,
    BrainLimits { state_bytes, memory: memory_limits },
).await?);
let prompt = ClaudePrompt::from_brain(brain.clone())?;
let tools = brain.tools(task_binding_factory)?;
let runtime = compose_claude_with_prompt(
    prompt,
    client,
    options,
    gate_facts,
    Some(remote_hand),
    tools,
).await?;
```

`Brain::open` checks current membership and registers the immutable binding.
Conflicting session reuse fails rather than replacing the stored policy.
The prompt reloads authorized workspace context on admitted user turns.
It checks membership before model-visible tool dispatch too.
Memory and catalog tools also check current membership on their own calls.

`WorkspaceContextSource` supplies the same portable context without the complete
brain composition. Review-only callers use it without action metadata or execution tools.

The host still bounds model requests and checks authorization at provider egress.
Membership checks do not cancel an external request that has already left the host.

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

`advance_due_tasks(tasks, now_ms)` advances eligible one-shot follow-ups.
Repeated or early wakeups do not start extra turns. The host must schedule wakeups
and apply its authenticated task-admission and spending policy before inference.

Attach `TaskTools` and `ClaudePrompt::task` for task-bound execution.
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
let prompt = ClaudePrompt::from_brain(brain)?.authorization(permit);
```

Build the complete request layer once. `ClaudeClient::with_http_layer` replaces
the previous layer. `AuthorizedRequests` delegates to the supplied inner layer,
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
a deployed Cloudflare service. Its `Session.connect` binding now invokes the same
behavior inside nanocode-ts's native inference loop.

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

The local operator supplies its existing `operator-runtime` gate store. Shared
organizational memory does not grant access to another member's transcripts.
The Cloudflare host optionally installs `history_sessions` and `history_query`.
`RemoteHistory` authorizes discovery and exact target reads. Each private session
object reads its own native gate log through nanocode Rust primitives.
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

Desk and hosted adapters currently refuse shared-space execution. The Rust API and
portable checks are not a claim that a multiplayer desk is deployed.
