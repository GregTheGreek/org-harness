# Attached tasks

Tasks keep work attached to one organizational scope, account, session and pinned
operating policy. A new task pins one stored role revision (`role.<revision>.<id>`).
Tasks created from a stored-role binding inherit its exact role revision.
Catalog-bound children retain the parent context, including procedures and
personal preference pins. Legacy bindings without a catalog select their role's
latest revision for new children; existing `task-v1` and catalog-bound `desk-v3`
tasks keep their original compiled policy. They use the same authorized memory and imported-source tools
as the foreground operator. Task execution runs through nanocode's native inbox.

## Local task API

Use the `tasks` API or `scripts/task` to record a title, rationale, execution context
and operating role. Recording starts no work; explicit `start` makes a durable
continuation ready.

Use the opt-in worker to execute tasks while the local API remains available. Configure
the operator model authorization and per-turn limits in the README, plus:

```sh
export TASK_WORKER_AUTHORIZE=periodic-workspace-data-to-anthropic
export TASK_WORKER_MEMBER='an-active-member-id'
export TASK_WORKER_MAX_TURNS_PER_PROCESS='positive-maximum-task-turn-attempts'
export TASK_WORKER_MAX_REQUESTS_PER_PROCESS='positive-maximum-model-request-attempts'
scripts/desk-tasks /path/to/desk-state
```

The existing operator settings are required, not inferred from a key:
`OPERATOR_AUTHORIZE=workspace-data-to-anthropic`, `ANTHROPIC_API_KEY`,
`OPERATOR_MODEL`, `OPERATOR_MAX_REQUESTS`, `OPERATOR_MAX_OUTPUT_TOKENS`,
`OPERATOR_MAX_REQUEST_BYTES`, and `OPERATOR_TIMEOUT_MS`. Each turn has these
request/output/byte/time limits; the worker additionally shares the process-wide
request and turn limits above. Limits are not a dollar cap. Turn attempts count
from durable reservation, including setup failures. Request attempts count at the
authorized egress gate, including requests subsequently denied by per-turn limits.
Rejected authorization and already-exhausted process requests are not dispatched.

**Start task**, **Save answer & queue**, explicit user follow-ups and due check-ins
resume the same native session without a manual command. The worker scans on the
desk's configured `sweep_interval_ms`, and drains runnable work sequentially while
budget remains. The HTTP command owner never waits on inference. Only the explicitly
selected member's tasks run; there is no organization-wide impersonation grant.
The task API exposes worker budgets, active session and durable attempt receipts.
Other members cannot see those private execution records.

`scripts/desk-auto-tasks` additionally runs the memory reviewer. It requires the
reviewer's separate authorization and limits from the README; task authorization
never enables learning-model disclosure on its own. Task and review budgets are
separate. The ordinary `scripts/desk` remains model-free even if all credentials
and authorization variables exist. `scripts/desk-auto` enables only memory review.

The separate foreground `scripts/task-run STATE_DIR MEMBER TASK_ID` remains
available with explicit operator authorization and limits. Stop the desk first:
this separate process requires the same exclusive workspace lock. It runs one
queued continuation and exits. No automatic worker runs after the desk process ends.

## Tracking work from an operator turn

Foreground and attached-task operators expose `list_tasks`, `read_task`,
`create_task`, `update_task` and `dismiss_task`. These tools operate on the current
member/project's canonical tasks across sessions. They do not expose another
member's private work, even when both members share organizational memory.

List before creating so a different request ID does not duplicate existing intent.
`list_tasks` returns a host-sized page and explicit `next` cursor; pass it as
`after` to continue. Summaries include details, revision, session, account and
lifecycle, not pinned policy or preference bodies. Read the current task before
editing or claiming progress. Neither an empty page nor a task description proves
anything about live sources.

`create_task` accepts `request_id` and `details` (title, rationale, description).
The host supplies scope, account, department policy and a new attached session.
The request ID is stable within the originating session: identical retries return
the same canonical task, including after reopening the operator. Changed creation
arguments conflict instead of overwriting. Different sessions or request IDs are
not semantic deduplication; list and reconcile first. New tasks use the current
version-2 role pack, including when recorded by a legacy foreground session.

Recording creates no continuation event and consumes no task-worker execution
budget. Start remains an explicit human action in the desk or credential-free
command interface. This intentionally does not reproduce a single-user design’s model-supplied
`start_work` flag. There is no model start, answer, acceptance or external-approval
tool. The automatic memory reviewer does not receive these catalog tools.

`update_task` replaces the complete details at an exact revision while keeping
the same task/session identity. `dismiss_task` requires a reason and exact revision.
Both are restricted to unstarted tasks. Active, waiting and terminal work uses
human follow-up/cancel controls; the catalog cannot supersede native work in flight.
Explicit abandonment or authorized supersession is a prompt requirement, not a
semantic intent verifier. A catalog dismissal cannot undo an external operation.
The API/CLI also supports `change` with `{"command":"edit","details":{...}}`
for unstarted tasks. No task or native durability format changes are required.

The portable catalog lives in `org_harness::tasks::TaskCatalog`; its host-supplied
`TaskBindingFactory` must return the requested task/session IDs in the caller's
exact scope. The local host attaches current directory authorization, rechecked
on each call. This is not an atomic revocation boundary for already-admitted work.

## Lifecycle

A task starts as `recorded`. An explicit start changes it to `running` and creates
an outbox event in the same SQL transaction. Recording alone creates no event.

The model persists one current stop condition: `waiting_for_input`,
`waiting_for_followup`, or `reviewable`. This host deliberately supports one stop
condition per task, not a single-user design’s multiple simultaneous pending requests and slots.

Questions return immediately. Updating a question requires its current request ID
and exact task revision. Answers preserve the exact question and supplied answer,
then atomically create a continuation event. Stale or deleted questions reject answers.

Follow-ups contain a due time and instructions covering both possible external
outcomes. Updating or cancelling requires the pending ID and exact task revision.
A due check-in resumes the existing task once. It proves no external event occurred.

Withdrawing a question or follow-up queues a reassessment. If the current model
turn persists a newer stop condition, the older reassessment becomes superseded.
A human accepts `reviewable` as `completed`. Models have no acceptance or answer tool.

Cancellation prevents later dispatch of queued task events. It does not undo any
external effect. The task tools and native hook reject terminal tasks.

## Durability

Task records use independent format-1 SQL tables. Automatic execution has a separate
scoped attempt table; it retains the latest reserved/finished/failed event revision
per task. Existing desk and nanocode state
formats do not change. The native inbox uses the task's existing session ID.

Start, answer, due and explicit user-follow-up transitions atomically save their
outbox event. Delivery uses a deterministic request ID and flushes native admission
before acknowledging the outbox. A restart between these steps reuses that admission.

The host cancels superseded queued events before dispatch. It refuses automatic
replay when a prior native inbox turn remains `running`. Inspect native history
and canonical task/action state before recovery. A timeout is not proof of no effect.

A failed native turn does not automatically retry. If the task remains runnable,
an explicit human follow-up can supply new instructions after inspecting its effects.
An unresolved dispatched turn still blocks automatic execution, including newer events.

The automatic worker durably reserves an event before runtime setup. It never
retries that event, even after setup failure or a restart that leaves a reservation
unconfirmed. A new explicit human instruction creates a new event; it cannot bypass
an unresolved native `running` turn. A reservation without an active matching session is unconfirmed, not proof of
active work. Native inbox state and
canonical task/draft state remain the recovery evidence. Failed turns can leave a
useful question, draft or outcome; inspect those before giving new instructions.

A single worker owns admission for its selected member. Its desk `tick` and `admit`
API calls explicitly reject concurrent manual inbox access. Task state changes and
questions remain usable. Ordinary desk/CLI admission remains unchanged when this
worker is absent. On timeout the host shuts down the native runtime and local hand;
shutdown is awaited before the worker can start another task. Teardown can exceed
the turn's execution window. A dispatched request or admitted tool cannot be unsent.

Offline time does not execute work. On restart, the next sweep queues overdue
check-ins and unattempted queued work can run within freshly authorized process
budgets. Failed and unconfirmed attempts do not retry. No service installer,
external delivery provider or deployed cloud service is included.

## Command interface

The credential-free interface accepts one JSON command on stdin:

```sh
scripts/task /path/to/desk-state owner <<'JSON'
{"command":"create","id":"release-review","role":"executive","details":{"title":"Review the release","rationale":"Resolve readiness before launch","description":"Inspect imported evidence and prepare a reviewable outcome. Do not send anything."}}
JSON
scripts/task /path/to/desk-state owner <<'JSON'
{"command":"change","id":"release-review","revision":1,"change":{"command":"start"}}
JSON
scripts/task /path/to/desk-state owner <<'JSON'
{"command":"read","id":"release-review"}
JSON
```

Other commands are `list`, `tick` and `admit` with a task `id`. `tick` processes
due work and admits pending events for this member. `admit` queues one task's
pending events without model calls. Start and answer remain durable if admission fails.

Use the returned task revision and pending request ID when answering:

```json
{"command":"change","id":"release-review","revision":3,"change":{"command":"answer","request":"RETURNED_REQUEST_ID","answer":"Release A, public scope"}}
```

For a human follow-up after inspecting an outcome or failed turn:

```json
{"command":"change","id":"release-review","revision":7,"change":{"command":"followup","message":"Include the unresolved caveat. Reuse the existing draft."}}
```

`change` also accepts `accept`, `cancel` with `reason`, and the typed task
operations exposed by the desk. Identities come from the authenticated member and
stored binding, never from model-supplied task or account overrides.

## Boundaries

Tasks and their answers remain private to the bound member/project scope, except
a shared space's tasks, which belong to the space. Any contributor of the space
can start, answer, follow up, accept or cancel them through
`SpaceMember`, which records `answered_by` and `accepted_by`. The task worker does
not run space tasks yet: its permit requires a member scope. Task
execution reads shared organizational memory through existing membership permissions.
No task answer automatically becomes an organizational memory or user approval.
The local executor also installs scoped native history recall. It can retrieve
this member/project/account's retained earlier turns, not other members' transcripts.
Task execution authorization covers retrieved history as accessed workspace data;
it does not enable periodic learning or shared publication.

The native history retains task data and answers. Explicit task-run or recurring
task-worker authorization permits their disclosure, plus accessed workspace data,
to the explicitly selected provider. An enabled worker can transmit an answer as soon as it is saved.
Current membership, pinned scope/grants, event identity, execution deadline and nonterminal task state
are checked before each model request and native top-level tool/lifecycle hook.
Revocation, changed grants/project, cancellation or a newer continuation blocks
further admission. A scheduling authorization/storage error stops the worker and
surfaces in the worker status. Changing grants requires explicit worker restart. These checks
are not atomic revocation of a request or multi-tool Code Mode invocation already
admitted; effects already in flight cannot be recalled. The foreground
history importer does not mistake programmatic task events for human chat prompts.

Model tool timestamps use nonnegative safe JavaScript integer milliseconds. Integral
floating-point JSON from Code Mode retains its exact value. Fractional, negative
and unsafe timestamp values fail before mutation.

Questions and outcome text display as plain text in the desk. They never execute
HTML or source instructions. Local host operators can access the database and
choose members. This is not hosted member authentication.

Credential-free checks exercise scripted model decisions through the real native
runtime, Code Mode, SQL inbox and process reopening. They verify mechanics, not
live model quality, external-source coverage or full end-to-end equivalence.

### Hosted execution

The autonomous worker above is local. A host can run one admitted task turn:

- `Team::task_admit` applies the local worker's admission rules: a running task, no
  attempt at its revision, and one reserved attempt. It returns the task's latest
  event with the stable request ID and prompt of `task_event_turn`, which the native
  inbox also uses. A reserved attempt is never replayed.
- Hosted `Chat.create` still rejects a task-attached session, unless the host
  presents that admitted event. The organization service then checks every step
  (`task_turn_authorize`) with the `TaskPermit` rule: current membership, the exact
  binding, a non-terminal task, and the admitted event still being the latest. The
  chat adapter makes that check before the loop guard, each tool call and each
  provider request. Its execution record persists the wall-clock deadline and the
  request budget.
- `Team::task_finish` records how the attempt ended. An exact reserved attempt and
  identical result replay its durable completion receipt; a changed reservation,
  session, scope or result conflicts. The original terminal timestamp is retained.
  This retries bookkeeping, never native execution or effects.

[The host Worker](CLOUDFLARE.md#host-worker) is the one scheduling owner: its directory
object admits the owner's tasks from a single alarm. The private session records
handoff identity before wake, marks a turn sent before inference, and does not
replay sent work after interruption. It retains a settling record until Rust confirms
finalization, then durably acknowledges the exact request to the directory.
Lost or denied settlement retries only that same receipt, not the model or tool.
A lost startup response is uncertain, never proof that nothing ran. Hosted opening
selects task ownership before its initial sweep; it never spawns a local inbox writer
inside the synchronous WASM command ABI. Native-inbox `tick`/`admit` commands fail
explicitly in hosted mode; recording, human start and the host's admitted-event path
remain available.

A lost `task_admit` response before the directory records the returned reservation
still requires explicit inspection/recovery. The reserved attempt remains visible;
it is not automatically re-admitted or presented as active/completed work.

Credential-free checks cover admission/finalization natively and in WASM plus
headless host authentication/transport. No check establishes a real-provider task
turn on this complete host. Hosted execution still needs aggregate caller quotas,
external event intake, full cancellation and crash-boundary acceptance.

The local `TaskPermit` holds a process-local `Instant`. A hosted adapter must
persist original admission and wall-clock deadline evidence and reconstruct only
the remaining authority, never serialize that `Instant` or renew a stale event.
The current memory-review adapter owns its object's alarm slot; task scheduling
must compose one agenda rather than replace that alarm. See
[S4](IDEAS.md#implementation-order). Space tasks also need authenticated space
admission and space-owned account grants; a contributor's private account is not
an implicit fallback. Dispatched or uncertain work is never silently replayed.

### Atomic quick delegation

The authenticated local `tasks` command `delegate` takes the same `id`, `role` and
`details` as `create`, but explicitly starts the task. `ScopedTasks::delegate`
commits the original `TaskDelegation`, running task and start outbox event in one
SQL transaction. Use a stable ID across ambiguous responses. `delegated` verifies
the original intent and reads current state; a retry never restarts terminal work
or replaces the originally pinned session. This intake deduplication does not
permit replaying dispatched model or external-effect work.
