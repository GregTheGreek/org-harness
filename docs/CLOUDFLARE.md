# Cloudflare organization service

`apps/cloudflare` hosts the existing Rust organizational brain in a SQLite-backed
Durable Object. `Session.connect` binds that behavior to nanocode's Rust
inference loop through nanocode-ts. It also supplies authenticated hosted conversation APIs. Production identity, session provisioning and deployment remain host responsibilities.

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
scripts/bootstrap-cloudflare /path/to/nanocode-ts /path/to/nanocode
```

Bootstrap defaults to the public pinned SDK and wrapper forks. Optional local
repository paths must contain the same revisions. This is a source build, not an
upstream release claim.

Then build and check without dependency downloads:

```sh
SHIPPY_REMOTE_BUILD=0 scripts/check
SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

The cloud check requires Node, the repository Rust toolchain, the WASM target and
permission to open a loopback socket. It uses pinned workerd and local disk SQL.
No account token, model credential or Cloudflare resource is used. Its workerd
configuration contains no outbound network service. Generated bundles, logs and
databases stay under ignored `output/`.

`build-cloudflare` compiles pinned nanocode-ts TypeScript with its upstream strict
settings, the application WASM, and nanocode-ts's `front` agent WASM with Antigravity and Pi enabled. The agent
build uses nanocode-ts's `sdk-revision.json` in `.deps/nanocodex`. Bootstrap applies the same carried Rust patches to both checkouts; verification requires identical trees.
`scripts/verify-cloudflare-sdk` requires that revision to equal the application's
`nanocode.rev` and verifies both clean checkouts. It also requires `.deps/nanocode-ts` to equal
`nanocode-ts.rev` plus `patches/nanocode-ts`. Both builds are locked and offline.
The application applies stricter indexed-access and optional-property checks against
compiled dependency declarations. This is a focused source build, not a full
nanocode-ts release build. Generated agent WASM lives in `output/cloudflare-sdk/agent.wasm`.

A host can instead supply the agent module built by nanocode-ts:

```sh
NANOCODE_AGENT_WASM=/path/to/verified/nanocode_wasm.wasm SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

This explicit artifact input preserves the application's compiler wrapper and avoids
rebuilding the SDK inside a host workspace. The artifact must come from the exact
`nanocode-ts.rev` and its SDK pin. The inference checks reject an old module without
the callback ABI. An adjacent `artifact.json` must record `nanocode_ts`, `nanocode_ts_tree`, `sdk`, `sdk_tree`,
`sha256` and `bytes`. The verifier checks both revisions and the artifact bytes
before compiling or running checks. A receipt is local provenance, not a signed release.
The local installed check uses this route: its inherited compiler
cache currently fails the nested SDK source build on proc-macro probing and a macOS
dylib. No wrapper or source pin is silently disabled to avoid that failure.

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
from the model tool manifest. Recording a task does not start it. Persisting a
reviewable outcome does not accept it, approve an action or send anything.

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
const organization = await Session.connect({ organization: stub, scope, session })
const runtime = await AgentRuntime.instantiate(agentModule, sql, { resume: true })
await runtime.open({
  ...organization.configuration,
  scope: session,
  provider: 'claude',
  model,
  subscription: false,
  endpoint,
  code_mode: false,
  claude_orchestration: 'direct',
}, {
  ...organization.options,
  dispatch,
})
```

The normal nanocode session APIs submit and drive turns. The application adds no
inference loop. Select `provider` and its native model in the configuration above.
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
see [Spaces](LOCAL-DESK.md#spaces). The host Worker does not run agents in spaces yet:
an `@agent` mention posts and reports `reply.status = "unavailable"`, and
`space_stop` is refused. A client cannot choose a member's private account. Shared
conversation admission, per-turn sender records, space-owned grants/execution,
shared review/history and native-transcript deletion are **not installed**. The
service's space-scope execution refusal stays in place. Management controls do not
grant organization-memory publication or access to private transcripts.

The adapter composes session control, not a frontend. Hosted canonical action/task
review, exact human task answers, binary artifact transport and bounded session/
transcript paging remain backend gaps. Presentation is a separate project.
`checks/chat.ts` exercises authenticated workspace-to-native-chat/artifact readback
and space management over local workerd on all four scripted backends. These checks
do not establish real identity, deployment, model effectiveness or space execution.

## Hosted conversation API

`Chat.create` belongs to one **private session Durable Object**, alongside its native
nanocode gate store. `Desk.create` supplies authenticated JSON
read/send/stop HTTP transport, not static assets or a browser application. Neither adapter belongs in the shared organization object.
The Rust `bridge/src/chat.rs` contract reuses `ConversationLog`, `SessionRegistry`
and nanocode's native gate store. TS drives the native durable inbox; it does not
implement a model/tool loop or memory policy.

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
The example Worker coordinates task and review alarms. Live acceptance remains open.
Space scopes stay rejected until authenticated sender admission and space-owned
grants are composed. No presentation is bundled.

### Private scheduled memory review

Review starts paused. Send an authenticated JSON POST to `/api` with the
registered private foreground session ID. The Worker derives the principal,
organization, project and model from authenticated state and the stored binding.
Task and space sessions are refused. Generated task prompts cannot become human
evidence.

```json
{"op":"memory_review","session":"<session-id>","command":{"op":"read"}}
```

Use the returned revision in the next command. For example, if the revision
is 0, the following policy allows up to two attempts and eight requests total.
Choose the limits explicitly before enabling paid inference.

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
The same envelope accepts [proposal controls](#hosted-proposal-review-api).
An ambiguous response calls for a fresh read before any further mutation.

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
`checks/review-worker.ts` shows fixture composition; its unauthenticated setup
routes are test-only and must not be deployed.

### Hosted proposal review API

1. Authenticate and read the private proposal's human excerpt, source session,
   request, timestamp or omission, interpretation and uncertainty.
2. Search/inspect the current authorized audience before choosing a correction
   target. A replacement carries its exact base revision and complete new text.
3. `edit` saves an audience-specific copy, evidence and uncertainty privately.
   Shared publication must not automatically copy private source text or identifiers.
4. `approve` is a separate human command over the saved revision. Rust creates an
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

The hosted review state is now provider-qualified `review-v2`. Existing unversioned
review records are read without losing pending drafts and upgraded on the next
write using their exact stored CAS bytes. Earlier readers reject the new marker;
do not roll back to a build that cannot read approval intents. Nanocode gate and
organization memory formats are unchanged.

Review starts paused. `enable` requires the current revision and an explicit policy:
`interval_ms`, `timeout_ms`, lifetime `attempts` and provider `requests`,
`requests_per_attempt`, `request_bytes`, `page_gates`, `page_bytes` and pending
`proposals`. All limits are positive. The provider output limit is the host's
`configuration.max_tokens`; `dispatch` must not hide unbudgeted retries.
These are request/attempt limits, not a dollar-denominated billing guarantee.
Increasing lifetime limits is an explicit new policy decision. Enable, pause and
retry never reset accumulated counts.

Rust decides when work is due. The adapter commits SQL state and alarm scheduling
in the same storage transaction. Duplicate alarms do not dispatch duplicate work.
A still-running conversation defers without charging a model request. Missed
intervals coalesce instead of issuing a catch-up burst. Budget exhaustion, missing
history, unsupported human input and interrupted native execution remain visible;
none means "successfully reviewed nothing." A restart or deadline fences the old
attempt. `retry` requires the current revision, exact incomplete attempt ID in
`acknowledge`, and explicit policy. It starts a new attempt; it never resumes an
uncertain provider call. The shared alarm never retries publication.

The reviewer must read its source, check current authorized memory, ground each
proposal in an exact human excerpt, and finish consistently with its proposal
count. A native completed receipt is also required before advancing the cursor.
Every model request is charged durably **before** transport. Authorization is
checked around model/tool egress and export release. Pause/revocation cannot recall
bytes already delivered to a provider, but prevent subsequent authorized work.

`read` returns private proposals, saved edits, publication receipts and schedule status;
`dismiss` removes a draft with revision checking. There is no model-accessible
publication, send, approval, hand or subagent tool. Unapproved proposals do not update existing
notes. Publishing a sanitized copy or applying a revision-targeted correction still
requires a separate explicit human approval path.

The hosted model's draft schema contains excerpt/title/summary/document/uncertainty,
not a typed memory kind or existing target ID/revision. It can describe a conflict
in uncertainty; the human editor still selects and reads the correction target.
The local review tool's typed target support is not hosted model-target parity.

Export includes human/assistant roles, source session and request IDs, gate/entry
positions, recorded gate timestamps (or `null` when absent), committed cursor bounds
and whether the window ends at a turn boundary. Gate time is not necessarily the
message's authoring time. Tool payloads, private reasoning, harness instructions
and unsupported provider content are omitted explicitly, never relabeled human.
Plain inline and uncompressed chunked prompts are supported. Steers/edits,
compressed legacy chunks, external references, attachments and compacted-away
history do not become fabricated complete context. A page cut inside an already
retained turn requires a larger reviewed page policy; old archives need a separate
reconstruction path. The export is a bounded review view, not a full archive.

`scripts/check-review` compares a shared contract natively and in WASM. The
`check:review` workerd fixture exercises real alarms and native loops for Claude,
Codex, Antigravity and Pi, atomic alarm-write rollback, private storage inspection,
live-conversation deferral, pause, persistent budgets, revocation and SIGKILL/no
replay. It uses synthetic provider responses and no credentials or cloud deployment.

### API admission and recovery

Clients submit explicit request IDs and poll authenticated `read` responses for
public assistant progress, provider/model, budgets and canonical turn state.
The API has no ambient cookie session and no browser assets. Clients must not
silently replay writes or treat HTTP success as model or business success.

The desk requires HTTPS outside loopback development. Its API accepts same-origin
JSON bearer POSTs with bounded bodies and no cookies.
It rejects foreign origins, query parameters and client-supplied authority fields;
responses are no-store with a restrictive content-security policy. Authentication runs
on every HTTP request. Rust checks exact binding and current organization membership
before reads, admission, hooks, tools and provider dispatch/release. Revoking a host
credential blocks new HTTP access; independently revoke execution authority in the
organization when an admitted turn must stop. Neither can retract already-disclosed text.

Admission is persisted before native submission. A retry of the same request ID and
prompt returns its receipt, not another provider call. Changed payloads, stale predecessors
and overlapping turns fail. Stop marks the Rust permit before native cancellation.
The next message after cancellation, failure or restart needs explicit acknowledgment
of the interrupted turn. Cancellation cannot undo dispatched work. Missing native state
is an error, never a silent fresh session. Existing unmanaged native logs require an
explicit migration rather than automatic adoption.

Object/process loss leaves the input and available partial output as **uncertain**.
A new object instance marks the orphaned turn interrupted; it does not resume it or
schedule an alarm to replay it. Only a separately admitted, acknowledged new message
opens the native session again, cancels old inbox entries and continues its history.
`waitUntil` is host scheduling, not an exactly-once completion guarantee. The deadline
uses cooperative native cancellation, not a CPU-preemption guarantee.

Memory injection and tool decisions still run through the same Rust `HarnessPolicy`.
A draft remains pending review; this transport neither sends business messages nor approves
or publishes memory. Foreground transcripts are not automatically learning sources.
The organization object receives authorized tool intents, never the chat receipt store.

The conversation API opens an already-provisioned private session. Workspace
commands support reviewed creation/replacement and host-configured backend choices;
the host still provisions the object. The complete private projection is byte-bounded,
not paginated; overflow is explicit. Binary attachment transport remains open.
These are embeddable backend adapters, not a deployed identity service or UI.

## Host Worker

One Worker serves one organization. The deployment entry point and Durable
Object class names are stable.

| Module | Responsibility |
| --- | --- |
| [Worker.ts](../apps/cloudflare/host/Worker.ts) | Verify Access identity, enforce HTTP boundaries and route commands |
| [Host.ts](../apps/cloudflare/host/Host.ts) | Select object names, host limits and owner scope |
| [DirectoryObject.ts](../apps/cloudflare/host/DirectoryObject.ts) | Resolve owner membership and deliver organization task alarms |
| [SessionObject.ts](../apps/cloudflare/host/SessionObject.ts) | Bind one private session, connect chat and review, deliver alarms and acknowledge exact requests |
| [Organization.ts](../apps/cloudflare/src/Organization.ts) | Bind the Rust organization and desk endpoints to the organization's SQL store |

- **Sign-in:** Cloudflare Access protects the hostname. The Worker also verifies the
  Access token itself (signature, issuer, audience, expiry) on every request. It has
  no `workers.dev` URL. The Access application must exist first.
- **Members:** the configured owner email becomes the owner on first sign-in. `members`
  in the settings maps other emails to a principal and a project; the Worker adds such
  a member once with a private project and read access to organization memory. A member that the owner revoked
  stays revoked. Every other email is refused.
- **Headless controls:** authenticated JSON POST `/api` runs the existing Rust
  handler through `Organization.desk()`. Page, asset and old model-form routes
  return 404. The Access edge may use its own sign-in; no harness UI is bundled.
- **Conversations:** a desk session runs in its own session object, with the binding
  that the desk registered.
- **Tasks** — the directory routes a single owner alarm to Rust
  [task scheduling](TASKS.md#hosted-execution). The organization stores
  reservations and nanocode wake deadlines. The private session executes the
  exact inbox request. The turn budget is ten minutes from reservation.
  After twenty minutes an unconfirmed reservation can only settle. The directory
  retains no new copy of the prompt. Legacy settlement records drain through
  the same exact-request acknowledgment.
- **Memory review** starts paused per private foreground session. The authenticated
  `memory_review` operation controls review through the shared session alarm.
  Publishing a saved copy still requires explicit approval.
- **Model** — the owner connects one Claude or ChatGPT plan for this organization.
  Member and task turns use that plan. The SDK vault seals it, and the selected
  model stays fixed for each private session. Switching models requires a new
  session. Other library backends need their own qualified host transport.

### Configure a plan

Run `scripts/bootstrap-cloudflare` to apply the pinned patches before building.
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

With the `cf` CLI installed, `node host/deploy.mjs --dry-run` checks the bundle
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
The example plan transport calls it after credential injection and immediately before
physical egress, reusing Rust's execution/task checks. It sends at most once per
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
session access and deduplicates redelivery.
The separate mocked
`host-tasks.mjs` contract checks lost/denied settlement, exact handoff, sent restart,
acknowledgments and withdrawal without replay. It does not run task inference.
No real Access, plan, provider-backed task turn or deployed service is established.

## Private history

Install optional `Session.connect.history` transport to advertise `history_sessions`
and `history_query`. Without it, neither tool nor its workflow instructions appear.
The manifest and query schema come from Rust, including nanocode's `log_query` arguments.

```ts
const localHistory = History.create({
  module: organizationModule, storage: ctx.storage, organization: stub,
  limits, sqlValueBytes,
})
const connection = await Session.connect({
  organization: stub, scope, session,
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

The target object's private `readHistory(read)` delegates to its own
`History.create(...).read(read)`. `privateSession` is trusted organization-qualified
routing, not a model-controlled URL or HTTP endpoint. Bind each private object to
one immutable registered session before opening its nanocode runtime. Legacy objects
need an explicitly authorized binding migration before retrieval; no scanning adopts
unknown transcripts automatically.

1. Rust checks the native caller/root and current membership, then selects the exact registered target.
2. Only the same member, project and account can appear in the catalog or read plan.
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

Rows and output bytes are host-bounded. Truncation is explicit. Catalog overflow
fails instead of hiding sessions. The current catalog has no paging and scans the
registered bindings. The gate projector does not provide a preemptive CPU deadline;
its timeout argument is not proof of one. Hosts still need RPC cancellation/deadlines.
Compaction, retention and projection can omit text even on an untruncated page.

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
adapter. This is Code Mode orchestration, not a new TS implementation of the harness:

```ts
const connection = await Session.connect({
  organization: stub, scope, session, provider, hand,
})
await runtime.open({ ...connection.configuration, scope: session, provider, model }, {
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
the host-control adapter above. A hosted grant client, WebSocket
hibernation, automatic reconnect, production login, external business connector
and a deployed cloud service are not supplied here.

## Verification boundary

`check:chat-policy` exercises portable Rust admission, exact identity, backend selection,
dispatch budgets, stop, public-event filtering and missing-state refusal. Its trace can
be compared with the native Rust command entrypoint. `check:chat` runs the actual hosted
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

This proves the connected deterministic paths, not live-model effectiveness or full
end-to-end effectiveness. Mid-flight crash recovery for every hook boundary, compaction behavior,
production identity acceptance, aggregate paid-execution limits and
cloud autonomous task intake still require acceptance. Production task execution
also needs the native task-event permit at hook and provider-egress boundaries.
Reconstructing a new permit after an interrupted dispatch must not authorize replay.
