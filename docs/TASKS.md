# Attached tasks

A task binds one scope, account, session and operating policy. It runs
through nanocode's native inbox. Determine which path created it before
changing role inheritance.

| Creation path | What the new task pins |
| --- | --- |
| [Independent desk command](../crates/runtime/desk/src/task.rs) | The selected [stored role revision](LOCAL-DESK.md#roles) at creation. |
| [Hosted model tool](../apps/cloudflare/bridge/src/service.rs) | The factory copies the parent context with a new task ID. The child gets a separate session. |
| [Local operator](../apps/local/src/operator.rs) with a catalog or space | The same context-copy rule, including selected procedures and preference pins. |
| Local operator without a catalog or space | [`for_tasks`](../crates/runtime/desk/src/roles.rs) preserves a stored role pin. A legacy compiled binding resolves the latest saved revision of that role for a new child. |

Existing tasks retain their original bindings. Editing a role cannot rewrite
an active task. See [legacy bindings](LOCAL-DESK.md#roles).

## Organization work

Use the `organization_work` tool in a member session or send
`{"op":"organization_work"}` to the authenticated desk. The first page
includes current tasks and recent attention outcomes for the organization.

- `entries` contains the member, task ID, title, status and revision for
  newly recorded member tasks. Pass `next` as `after` to continue in member
  and task ID order. Use both IDs to distinguish two members' tasks.
- `attention` contains completed checks in reverse revision order. Each
  result includes its time, outcome, number of drafts prepared and number
  of waiting follow-ups. Pass `next_before` as `before` for older results.
  A quiet check leaves previous outcomes available. A draft count describes
  that check only. A `needs_attention` result identifies a check that
  surfaced a personal decision, commitment or blocker. Only the owner
  can read the [private inbox](CLOUDFLARE.md#selected-private-sessions)
  and mute or restore an item.
- The cursors are independent. A null next cursor ends that listing.
  Each call checks current membership, allowed project scopes and the
  directory revision. Start over if membership changes during paging.

**Choose a title safe for the organization.** Keep source excerpts,
recipients and private instructions out of titles and IDs. The listing
omits descriptions, rationale, session bindings, answers, draft text,
source references and approval controls. Use `list_tasks` and `read_task`
within the original scope for full details. Starting, editing, answering
and accepting work still require that scope. Space tasks remain with the
space. Earlier tasks stay unlisted even after an edit. Old private
attention records are never backfilled.

The [SQL reader](../crates/core/harness/src/organization/store/work.rs)
uses current task records and separate compact check receipts. The
[portable contract](../checks/organization-work-contract.rs) exercises
duplicate IDs, pagination, legacy data and revocation.

## Review-only work

For [task sweeps](CLOUDFLARE.md#task-sweeps), the same `recorded` lifecycle
starts with a revision-bound suggestion. Use `list_tasks` with
`{"search":{"review_only":true}}` to see pending suggestions within the
current account. The compact page marks them `review_only: true`.
Filtering happens before pagination. Adoption releases that exact review
claim without starting work. A human edit, start or cancellation also
invalidates the original claim. Labels, check instructions, account
references and handoff details stay out of `organization_work`.

### Preparing for upcoming work

Use a read-only [attention grant](CLOUDFLARE.md#connected-account-reader) to
ask what changed before a scheduled decision, handoff or meeting. Supply
this `feeds` selection inside the owner's policy, with enough pages for
each account and a review interval that reaches the preparation window.

```json
{
  "feeds": {
    "accounts": [{"account": "work"}, {"account": "inbox"}],
    "mode": {
      "kind": "preparation",
      "commitments": [{
        "work": {"account": "work", "id": "handoff"},
        "revision": "v3",
        "messages_since_ms": 1800000000000,
        "prepare_at_ms": 1800043200000,
        "starts_at_ms": 1800046800000,
        "correspondents": [{"account": "inbox", "thread": "delivery", "author": "contact-42"}],
        "memory": [{"id": "release-rule", "revision": 2}]
      }]
    }
  }
}
```

1. The owner binds a confirmed time and correspondence to an exact open
   `work` record. Times are Unix milliseconds. Preparation starts at
   `prepare_at_ms` and ends just before `starts_at_ms`. A changed open
   revision needs a new grant. A resolved or cancelled item is skipped.
2. The reader supplies stable account, thread and author IDs. Each tuple
   belongs to one selected commitment. Only matching `message` summaries
   observed since `messages_since_ms` are considered. A matching name
   carries no authority. With no match, that item consumes no inference.
3. Select exact organization note revisions with human review provenance.
   Use `memory: []` to omit knowledge. Personal notes, private session
   excerpts and unselected conversations stay out. The owner supplies
   the association and schedule. The reader must authenticate its IDs
   and change the work revision when the schedule changes.
4. The [Rust review](../crates/runtime/desk/src/desk/team/attention/preparation.rs)
   can stay quiet, flag personal attention or offer a private finding.
   Read `last.review[].preparation` for the source identities, revisions
   and window. The [portable check](../checks/attention-preparation-contract.rs)
   exercises stale evidence, withdrawal, expiration and SQL rollback.
   A second read checks selected evidence after inference. A stale memory
   revision blocks the write. Recheck sources before relying on an earlier
   briefing. No task, draft, send, publication or additional alarm is
   authorized by this mode.

### Reviewing several changes

When asked to suggest a plan, first inspect a compact `list_tasks`
page. Repeat that selection and cursor with `search.plans`. For example,
if the returned page includes a recorded task `forecast` at revision 3,
the following checks a title change.

```json
{"search":{"plans":[{"title":"Clarify the review","detail":"Rename the open forecast review.","ops":[{"kind":"revise","tasks":[{"id":"forecast","revision":3}],"title":"Review the quarterly forecast"}]}]}}
```

`plan_review` contains up to three distinct plans, or none, and the
positions and reasons for rejected proposals. Keep a mixed request in
one plan. Each plan has one to eight operations. Cite actual page IDs
and revisions on every step. Start with `create` based on cited work,
then `revise` for a recorded title, `reschedule` with future `at_ms` or
`clear_schedule` for a pending follow-up. Put `dismiss` last. A stale
or off-page step rejects the entire plan. The review does not apply
changes, certify the description or grant execution authority.

### Task groups

A group organizes one member's tasks in the current project and read account.
Grouping leaves the task binding, execution state, sharing and approvals
unchanged. The desk accepts the following envelope. The model tool
`task_groups` takes just the inner `request`.

```json
{"op":"tasks","command":{"command":"groups","request":{"op":"create","name":"Launch"}}}
```

1. Use `list` for active IDs and revisions. Use `include_archived:true` to
   find retired IDs. Names are unique case-insensitively, including archived
   groups. A list that exceeds the host byte budget fails explicitly.
2. Use `read` with `task` to get `task_revision` and `assignment_revision`.
   Pass both to `assign` as `task_revision` and `expected`, with the task ID
   and `group: {id, revision}`. Use `clear` without the group to remove a link.
   Read again after conflicts. Clearing a link retains its revision.
3. Use `rename`, `archive` or `restore` with the current group ID and
   revision. Rename also takes `name`. Archive blocks new assignments.
   Existing links remain searchable with `list_tasks` and `search.group_id`.

For a request for suggestions, `list_tasks` accepts review-only plans with
a group on `create` or `assign_group` and exact task and assignment revisions.
No plan changes a link. A scheduled task sweep can select an active group
for a **new suggestion**. The proposal and link commit together or both
fail. A sweep cannot reorganize existing tasks, create groups or start work.

## What the question scenario measures

In the [task-question case](../evals/task-question) the foreground model can
record a task. The host then starts it explicitly and supplies a controlled
question and answer around a restart. The verifier checks the request identity
and revision across that transition. The live model chooses whether to create
the task and how to describe it. The exercise does not measure autonomous
question selection, task acceptance or an external effect.

## Local task API

Use the `tasks` API or `scripts/task` to record a title, rationale, execution context
and operating role. Recording starts no work; explicit `start` makes a durable
continuation ready.

Configure [operator settings and limits](BACKENDS.md#local-setup) first.
This example uses an existing Codex configuration. Replace the suffix in
both consent values for a different [provider](BACKENDS.md#per-run-consent).

```sh
OPERATOR_AUTHORIZE=workspace-data-to-openai \
TASK_WORKER_AUTHORIZE=periodic-workspace-data-to-openai \
TASK_WORKER_MEMBER=owner TASK_WORKER_MAX_TURNS_PER_PROCESS=10 \
TASK_WORKER_MAX_REQUESTS_PER_PROCESS=60 \
  scripts/desk-tasks "$HOME/org-harness-desk"
```

Operator request, output, byte and timeout limits apply to each turn.
The worker also shares the chosen request and turn limits across this
process. These limits cannot guarantee a dollar amount. A turn counts
from durable reservation, including setup failures. Request attempts
count at the authorized egress gate, including subsequent per-turn denials.
Rejected authorization and exhausted process budgets block dispatch.

The worker scans on `sweep_interval_ms` and drains runnable work sequentially
while budget remains. A start, answer, explicit follow-up or due check-in
can resume the task without a manual command. The API stays responsive and
reports the selected member's worker budgets, active session and attempts.
Other members cannot read those private records.

`scripts/desk-auto-tasks` also requires the [reviewer's consent and limits](LOCAL-DESK.md#optional-periodic-reviewer).
The two workers have independent budgets. All [desk modes](LOCAL-DESK.md#choose-a-mode)
can separately enable foreground chat. Ordinary `scripts/desk` runs neither
automatic worker.

The separate foreground `scripts/task-run STATE_DIR MEMBER TASK_ID` remains
available with explicit operator authorization and limits. Stop the desk first:
this separate process requires the same exclusive workspace lock. It runs one
queued continuation and exits. No automatic worker runs after the desk process ends.

## Tracking work from an operator turn

[`TaskCatalog`](../crates/runtime/harness/src/tasks/catalog.rs) installs
`list_tasks`, `read_task`, `create_task`, `update_task` and `dismiss_task`.
Check the installed definitions before assuming an optional tool exists.

| Optional tool | Required configuration |
| --- | --- |
| `follow_up_task` | Host supplies start and sender support through `with_start`. |
| `propose_followup` | Private scope with a source store for grounded suggestions. |
| `task_groups` | Private scope. |
| `organization_work` | Private scope and a membership directory. Returns [summaries](#organization-work) only. |

The catalog works across sessions within the current scope. Organization
visibility does not grant control over someone else's tasks.

List before creating so a different request ID does not duplicate existing intent.
`list_tasks` returns a host-sized page and explicit `next` cursor; pass it as
`after` to continue. Summaries include details, revision, session, account and
lifecycle, not pinned policy or preference bodies. Read the current task before
editing or claiming progress. Neither an empty page nor a task description proves
anything about live sources.

For compact headings use `list_tasks` with a `search` object. For example

```json
{"search":{"status":"waiting_for_followup","scheduled_at_from_ms":1800000000000,"scheduled_at_before_ms":1800086400000,"limit":5}}
```

Search stays on the bound read account and orders by task ID. Pass `next`
as top-level `after`. Each optional time filter applies to a pending
follow-up time or reply deadline. The lower bound is inclusive and the
upper bound exclusive. Use whole nonnegative Unix milliseconds within
JavaScript's safe integer range. Omit the time bounds to include unscheduled
work. The page limit cannot exceed the host limit. Use `read_task` for details.

`create_task` accepts `request_id`, `details` (title, rationale, description) and an optional boolean `start`.
The host supplies scope, account, department policy and a new attached session.
The request ID is stable within the originating session: identical retries return
the same canonical task, including after reopening the operator. Changed task
details conflict instead of overwriting. Different sessions or request IDs can
duplicate work. List and reconcile first. Use the [creation path](#attached-tasks)
to determine which role revision the task will use.
The task records the calling session as its origin in the same transaction, so
the desk's `activity` read can show which chat or task started it. Tasks created
another way have no origin.

| Request on first creation | Result |
| --- | --- |
| Omit `start` or set it to `false` | Record a task for later. Use this when timing is unclear. |
| Set `start` to `true` | Request immediate execution. The host must be able to bind the requester. |
| Scheduled suggestion | Leave the suggestion unstarted. This path has no start switch. |

For immediate work the host uses the private member or the sender of the open
space turn and records that member in `started_by`. Check the returned state
before reporting a start. If creation succeeded but execution did not start,
inspect the existing task and use the authorized start transition at its
current revision.

A retry returns the existing task. Changing the flag on a retry cannot
start an existing record. A recorded task has no continuation event and
consumes no execution budget until started. Scheduled suggestions stay
unstarted. Starting work confers no permission to approve, publish or send.
The automatic memory reviewer has no task catalog.

`update_task` replaces the complete details at an exact revision while keeping
the same task/session identity. `dismiss_task` requires a reason and exact revision.
Both are restricted to unstarted tasks. For active work, [follow up](#follow-ups-from-chat)
where the current state permits it. A newer event can invalidate an earlier
attempt. Already dispatched operations still need reconciliation.
Explicit abandonment or authorized supersession is a prompt requirement, not a
semantic intent verifier. A catalog dismissal cannot undo an external operation.
For unstarted tasks, the API and CLI also support `change` with command
`edit` and a complete `details` object (`title`, `rationale`, `description`).

The portable catalog lives in `org_harness::tasks::TaskCatalog`; its host-supplied
`TaskBindingFactory` must return the requested task/session IDs in the caller's
exact scope. The local host attaches current directory authorization, rechecked
on each call. This is not an atomic revocation boundary for already-admitted work.

### Source-backed proposals

Use `org_sources_read` and `list_tasks` before `propose_followup`. Supply
`source`, `revision`, a specific verbatim `excerpt` and `details` with the title,
rationale and execution description. Name the deliverable and how to verify it.
Only current imports from the same private account qualify. A stale document
pin, captured conversation, missing passage, paused source attention or a desk
change during creation blocks the proposal.

The result includes a task summary and a status. `proposed` means the task is
recorded and awaits human start. `existing` points to work for that passage
in the same source across sessions, including withdrawn work. A matching title
after trimming and ignoring ASCII case returns `possible_duplicate`. Review
these matches before deciding whether a separate job is needed. A shared
passage can support multiple obligations. Matching checks evidence presence,
not the quality of the inference.

The task records the source ID and revision in its rationale. The lookup key
uses a digest of scope, account, source and trimmed passage. Details are durable,
so omit unnecessary private text. No file attachment, execution event, shared
memory publication or approval accompanies the task.

## Lifecycle

The diagram follows the common paths in [`TaskState`](../crates/core/harness/src/tasks/mod.rs).
A running task has a continuation to process. Check its [attempt](#durability)
to find out whether a worker actually ran. Each return to `running` preserves
the task and session IDs. An unresolved attempt can still block dispatch.

```mermaid
flowchart TD
    R["recorded"] -->|"Start"| A["running"]
    R -->|"Arm"| E["waiting_for_event"]
    E -->|"Exact signal"| A
    A --> I["waiting_for_input"]
    A --> F["waiting_for_followup"]
    A --> W["waiting_for_action"]
    A --> V["reviewable"]
    I -->|"Answer"| N["running with a new event"]
    F -->|"Due"| N
    W -->|"Verified readback"| N
    V -->|"Accept"| C["completed"]
    V -->|"Watch verified message"| Q["waiting_for_reply"]
    Q -->|"Reply or expiry"| N
    V -->|"Follow-up"| N
    C -->|"Follow-up"| N
```

The two running boxes represent the same state on different events.
[Follow-ups](#follow-ups-from-chat) can also create a new event during
execution or an action wait. Check the current revision and any existing
writer receipt before resuming.
Cancelling any nonterminal task ends it. Cancelling only a reply watch
restores the prior reviewable outcome. Read the [writer contract](ACTIONS.md)
before attaching an action. A verified readback and a direct reply answer
different questions. Expiry proves only that the deadline passed.

A task starts as `recorded`. An explicit start changes it to `running` and creates
an outbox event in the same SQL transaction. Recording alone creates no event.

A task can have one current stop condition. The model can persist
`waiting_for_input`, `waiting_for_followup`, [`waiting_for_action`](#verified-action-waits)
or `reviewable`. The owner can add a [direct reply watch](#direct-reply-watches)
after verified readback has produced a settled, reviewable outcome.

Questions return immediately. Ask for one decision in at most 4,000 UTF-16
units. Omit `request_id` for a new model question. An old ID cannot create
a replacement after dismissal. Updating a question requires its current request ID
and exact task revision. Answers preserve the exact question and supplied answer,
then atomically create a continuation event. Stale or deleted questions reject answers.

### Earlier task instructions

`current_task_read({})` in a private task adds `prior_user_updates` when
earlier answers or explicit follow-ups exist. Each entry includes its
task revision and cause. A reply includes its question. The current
event is already in `state`. Read the newest update first and resolve
conflicts in favor of newer instructions. Earlier answers cannot authorize
an action, prove delivery or change shared memory.

The tool reads the existing SQL events for the exact task and session.
It keeps up to 20 complete entries. The description and encoded entries
share 12,000 UTF-16 units and the whole result must fit the host byte
budget. `more: true` indicates omitted history, even if no entry fits.
Pass `{"current_only":true}` for just the current task. Browser reports,
scheduled events and generated messages stay outside this history.
The original brief and the organization listing stay unchanged.
Shared-space tasks omit the private history.

### Browser help

A private attached task can ask the owner to perform one browser step with
`request_current_task_browser_action_from_user`. Supply `revision` and a
`reason` of at most 1,000 UTF-16 units. Include `request_id` only to revise
that same request. `delete_current_task_browser_action_request` takes the
current revision and request ID. Neither operation can edit an ordinary
question. Space tasks do not expose these tools.

The task stays in `waiting_for_input` with `input_kind: "browser_action"`.
Use the ordinary authenticated answer operation with the current task
revision and request ID. Only `done` or `blocked` is accepted. The next
turn sees the reason and the report together. Verify the underlying state
through authorized evidence. No browser control, secret, screenshot,
approval or completion is conveyed. Existing questions omit `input_kind`
on the wire. Rust code constructing the variants uses `TaskInputKind::Question`.

### Scheduled task checks

Use `schedule_current_task_follow_up` for one check. Include up to two more
in `additional` when distinct decisions need different times. Each additional
entry takes its own `run_at_ms`, `instruction` and optional `agent_message`.
Rust saves the whole plan at one revision or rejects it. The earliest check
owns the timer. Equal times keep submission order. `current_task_read` shows
the others in `queued_followups`. By default, only the next deadline
appears in the task catalog.

To include later checks, pass `include_queued` inside `list_tasks.search`.
A task matches when its next deadline or any held check falls inside the
window. Each matching heading can include `queued_at_ms` with the held
times. A task appears once even if several times match. The query stays
on the bound account, omits instructions and leaves all timers unchanged.

```json
{"search":{"include_queued":true,"scheduled_at_from_ms":1800000000000,"scheduled_at_before_ms":1800086400000}}
```

Adding to an existing wait requires `append: true`. An unmarked second
request or a fourth check returns `followup_limit_reached` and `created: false`.
An exact duplicate time and instruction in a plan is invalid. Editing a
pending check can change the order. Removing one leaves the next timer armed.
Only removing the last one queues reassessment.

A due check wakes the original session once. The remaining checks stay
disarmed while work is running or awaiting input. After checking fresh
evidence, call `wait_for_current_task_follow_ups` with the current `revision`
to arm the next saved check. An overdue check runs on the next host tick.
Editing or cancelling a queued check by ID during a wake also arms the
earliest remaining check. Scheduling a new check retains the others within
the same limit. A reviewable
outcome or cancellation retires the remaining plan. No timer supplies approval.

Follow-ups contain a due time and instructions covering both possible external
outcomes. Updating or cancelling requires the pending ID and exact task revision.
A due check-in resumes the existing task once. Elapsed time gives no evidence about an external event.

`schedule_current_task_follow_up` accepts a separate `agent_message` of
up to 4,000 UTF-16 units for a caveat or missing context. Keep the condition,
permitted evidence and plan in `instruction`. Use `update_current_task_follow_up`
with the pending ID, task revision and only the fields that changed.
Omitting the note preserves it. A string replaces it and `null` clears it.
A stale edit cannot create a new check.

The private task record carries the note into `current_task_read` and the
due turn’s `task_start`. It stays out of summaries, organization listings
and event payloads. Rust checks each future wake against the tool and prompt budgets before saving.
A note cannot authorize execution, acceptance or a send.

Withdrawing a question or the last follow-up queues a reassessment. If the current model
turn persists a newer stop condition, the older reassessment becomes superseded.
A human accepts `reviewable` as `completed`. An explicit human follow-up can
reopen completed work, supersede a running instruction or replace an action
wait. Cancellation closes the task. Models have no acceptance or answer tool.

The [outcome tool](../crates/runtime/harness/src/tasks/tools.rs) asks for
evidence and outstanding decisions. Its stored result is a summary string.
The stop guard checks the task state. Before relying on a claim, open the
referenced revision and check its contents, source coverage and any external
receipt. A reviewable summary alone proves none of these.

Cancellation prevents later dispatch of queued task events. It does not undo any
external effect. The task tools and native hook reject terminal tasks.

## Tool questions

When a private thread or a space reply needs one fact, the model can call
`request_member_input` with `question` and optional `choices`. In a space,
the question goes to the member whose message started the reply.
The hosted session persists the question before waiting. The existing turn
deadline still applies. A reply resumes the waiting tool in that turn. The [chat client](LOCAL-DESK.md#preview-the-chat-ui)
shows the question inside the running reply and answers it with the commands below.

1. Send the following authenticated request to `POST /api`. Inspect the
   pending tickets. Each has its own ID, originating request, SDK call ID,
   tool name and exact question. Pass the returned `next` as `after` to
   continue the list. Refresh the first page to notice concurrent additions.

   ```json
   {"op":"conversation_question","session":"<session>","command":{"op":"pending"}}
   ```

2. Reply to the selected ID. Give a listed choice exactly, or nonempty text
   if the question is open. Use `cancel` with just the ID to decline.

   ```json
   {"op":"conversation_question","session":"<session>","command":{"op":"answer","id":"<id>","answer":"north"}}
   ```

3. After a lost acknowledgement, use `{"op":"read","id":"<id>"}` as the
   command. Repeating an identical answer or cancellation returns the same
   receipt. Changing the outcome fails. Stopping a turn cancels its remaining
   questions. A failed turn can leave a `failed` receipt. After a Worker
   crash, pending questions still accept a reply. The interrupted tool
   stays interrupted. A new turn can call `member_input_read` with the ID
   to recover the settled result without repeating the original operation.

The app reads the pending page while a private reply runs. It shows the
question in the reply, with any choices as buttons that send the answer.
An open question takes the answer from the message box. Skip cancels it.

In a space, `space_messages` adds the pending receipt to the running reply
as `question`, for every reader. Only the contributor whose message started
the reply can settle it, with `answer` or `cancel`:

```json
{"op":"space_question","space":"<space>","request":"<request>","command":{"op":"answer","id":"<id>","answer":"north"}}
```

The organization checks that member's role and the open reply. The space
session then settles the question. The app shows choices, the answer box and
Skip, which cancels, to that member only. Everyone else sees the question
without controls.

Keep secrets out of questions and answers. The member's response supplies
data only. Login, a task decision, publication and approval of an external
action each require their own controls. The host excludes task and
automatic turns. The question and answer live in the asking session.

Rust adapters use [`ConversationLog::ask_member`](../crates/core/harness/src/conversation/questions.rs)
with the active request, nanocode `ToolContext`, trusted tool name, prompt
and byte limit. The caller authenticates the member before `question_control`
and rechecks authority before releasing a result. The hosted adapter bounds
each complete tool receipt by the configured response bytes and, conservatively,
one byte per tool output token. Oversized inputs fail before settlement.
[Portable checks](../checks/tool-question-contract.rs) cover two independent
tools. [Hosted checks](../apps/cloudflare/checks/questions.ts) exercise the
authenticated owner path and restart during a pending call. The [space
check](../apps/cloudflare/checks/host.ts) refuses another contributor, a
wrong choice and a stale reply before the sender's answer resumes the turn.

## One-shot event waits

Use this to **start** a recorded private task when its owner supplies an
exact signal. The [Rust transition](../crates/core/harness/src/tasks/mod.rs)
rejects `wait_for_event` after the task has started. For an active task,
use a durable question for a person, a timed follow-up to check a source or
an [explicit action wait](#verified-action-waits). A timer firing does not
establish that a reply arrived.

Arm the wait through the authenticated Team API. Use the current revision returned by `create`.
The task stays idle until the exact signal arrives or the owner cancels it.
An owner who arms a task authorizes its start on that signal, subject to the
existing worker limits and execution authorization.

```json
{"op":"tasks","command":{"command":"change","id":"watch","revision":1,"change":{"command":"wait_for_event","source":"tracker","event":"release-1"}}}
```

Pass the waiting revision to `notify` with the same two opaque identifiers.
This is an authenticated owner operation. A provider adapter must independently
verify its input before delivering a signal on behalf of that owner. Never give
a webhook caller the desk token. No public webhook receiver is installed.

```json
{"op":"tasks","command":{"command":"notify","id":"watch","revision":2,"source":"tracker","event":"release-1"}}
```

Rust persists the task transition and the event in one transaction.
Redelivery of the same notification returns the stable request ID with
`duplicate: true`. No additional turn is created. The signal contains no
message body. It cannot answer a question, override an instruction or grant
effect authority. The worker must verify current source evidence.

Upgrade all readers before arming a wait. Older readers cannot decode
`waiting_for_event` or `external_event`.

## Task event receipts

Use the **event revision** returned by `notify` (3 in this example), or the
revision on a task attempt. Read it without reissuing a signal or waking a
worker. The same command covers starts, answers, follow-ups, verified action
waits and reply watches.

```json
{"op":"tasks","command":{"command":"event_receipt","id":"watch","revision":3}}
```

Both `notify` and `event_receipt` return the stable request ID, event revision
and three independent observations. Only `notify` reports `duplicate`.

- `outbox_acknowledged` records handling of the outbox entry, including an
  obsolete event. It cannot prove that the agent ran.
- `worker` reports `persisted` before a reservation, `reserved` while the
  execution outcome is unresolved, and `finished` or `failed` on settlement.
  `superseded` means the task moved on and its current attempt no longer
  establishes the event outcome. Inspect canonical task state before acting.
- `model_input` records the strongest evidence for that exact event in the
  [native loop](PROMPTS.md#attached-tasks). A later task revision keeps its
  own receipt.

| `model_input` | What the host observed |
| --- | --- |
| `unconfirmed` | No matching evidence. This includes queued or superseded work, rejected or clipped requests, older records and lost receipts. |
| `http_success` | A provider request contained the complete event prompt as the current user input and returned HTTP 2xx. The response stream may still fail. |
| `model_responded` | After that request, nanocode reached a tool call or turn stop for the same root session and turn. The guard can still block the tool or stop. |

Manual admission can acknowledge an event without a worker attempt. A failed
worker can have a model response. No receipt proves comprehension, task
acceptance, approval or an external effect. Never resend work on the strength
of a missing receipt. Inspect task state, private history and action readback
before recovery. SQL binds the receipt to the private scope, session, task,
revision and request. It adds no prompt, message body or shared memory entry.

## Verified action waits

When a task needs a draft, leave the draft pending and record a reviewable
outcome. When a task explicitly depends on provider execution and its host
has a connected writer, use `wait_for_current_task_action` with the running
task’s `revision`, pending `action` ID and `action_revision`. The tool binds
the current member, session, task, account, writer connection revision and canonical payload digest.
Only the existing writer can review, dispatch or reconcile. No sender ships
with the desk. Ask for help if the required capability is missing.

The automatic local worker and the hosted task session accept a trusted
`TASK_WRITER_READBACK` setting. Leave it unset unless the host actually
has a writer that returns verified results. A sample declaration follows.

```json
{"scope":{"organization":"org","principal":"owner","project":"executive"},"account":"local-imports","connection_revision":"connection-v1"}
```

Use the bound task account and the connection revision from the writer,
rotating it on reconnection. The declaration installs an optional wait tool
and guidance for that private scope and account. It supplies no credential,
approval or dispatch capability. Manual `task-run` has no wait tool.
Rust integrations pass a `ReadbackRoute` to `TaskTools::with_readback` or
`ScopedTasks::wait_for_action` and must reserve and settle the originating turn.

1. A trusted adapter calls `Team::action_readback` with the current principal,
   action ID, **accepted** revision, observing connection revision, provider ID, message and time.
   The [Worker callback](CLOUDFLARE.md#verified-writer-results) is private.
   The [writer](../crates/core/harness/src/actions/writer.rs) validates the
   receipt and readback. An identical retry returns `duplicate: true`.
2. On a desk tick or Worker alarm, [Rust](../crates/core/harness/src/tasks/action.rs)
   checks the canonical verified action and its human review against the wait.
   Only a finished attempt with an unchanged catalog pin can resume.
   Missing, failed or reserved attempts need settlement or explicit recovery. Pending copy, endorsement, edits, dismissal, dispatch,
   uncertainty and provider acceptance alone cannot resume the task.
3. A match commits `action_verified` and a new task revision together. The
   original inbox uses the same request on redelivery. Check the
   [event receipt](#task-event-receipts) for that revision and review the
   resulting work separately. Readback grants no approval and proves
   neither a reply nor the business outcome.

Inspect the task and action together. If a draft was superseded, dismissed
or the original turn failed, use an explicit `followup` on the waiting
revision to reconsider the task, or `cancel` to stop it. Neither operation
recalls a dispatched effect. Reconcile uncertainty before any new write.
The historical [action relay](../crates/runtime/harness/src/continuation.rs)
is independent. Forwarding every intermediate revision would wake unrelated work.
Upgrade all readers before using `waiting_for_action` or `action_verified`.
A legacy wait without a connection revision stays idle. Inspect it before
issuing `followup` or `cancel`. A verified event already queued keeps its
original request ID. Callers of the initial Rust API must now pass the
route when arming a wait and the observing connection revision at readback.
Use the task store to construct a wait instead of creating a struct literal.

## Direct reply watches

Use this when a task needs to know whether a particular outgoing message
received a direct reply. The task stays private. An installed adapter must
authenticate and deliver the observation. The desk has no inbox poller.

1. Wait for the [verified action](#verified-action-waits) turn to finish.
   Read the task and the action. Use the current task revision, the same
   action and its **verified** revision. Choose a future deadline in Unix
   milliseconds. The task owner arms one watch using the Team API.

   ```json
   {"op":"tasks","command":{"command":"watch_reply","id":"release","revision":5,"action":"copy","verified_revision":5,"expires_at_ms":1893456000000}}
   ```

2. Read `waiting_for_reply` and give the adapter that watch revision and
   session. The [private callback](CLOUDFLARE.md#direct-reply-observations)
   matches the exact provider parent on the same account and connection.
   The task stores ID digests and timing. The callback takes no message
   body. The original verified action retains its own readback.
3. To withdraw the watch, use its current revision. Cancellation restores
   the prior summary without starting a turn. To stop the whole task use
   `cancel`. Both invalidate outstanding deliveries for that watch.

   ```json
   {"op":"tasks","command":{"command":"change","id":"release","revision":6,"change":{"command":"cancel_reply"}}}
   ```

The first matching observation during the window commits `reply_received`.
At or after the deadline the next sweep can commit `reply_expired`, even
if the host was offline. A delayed first observation loses eligibility at
the deadline. An identical retry of a committed observation recovers its
receipt. An earlier cancelled watch cannot consume a rearmed one.

Both events use the original task session, outbox and execution limits.
The model must seek authorized evidence to interpret a reply. Expiry says
only that the host recorded no match within the window. Neither event
authorizes a send, acceptance or memory publication. Upgrade all readers
before persisting the new task and event variants.

## Durability

Task records use independent format-1 SQL tables. Automatic execution has a separate
scoped attempt table; it retains the latest reserved/finished/failed event revision
per task. Existing desk and nanocode state
formats do not change. The native inbox uses the task's existing session ID.

Starts, answers, due check-ins, matching notifications and explicit follow-ups
atomically save their outbox event. Each event has a deterministic request ID.
The local relay flushes native admission before acknowledging a runnable event.
A restart between these steps reuses that admission. The hosted scheduler
acknowledges through the reserved revision before dispatch. A newer event
stays pending. Both paths track [input evidence](#task-event-receipts)
separately.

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

## Follow-ups from chat

On the hosted Worker, a Space or chat is a coordination layer that spins off
threads; people see tasks as threads, and the tools and API keep the `task`
names. A chat or space reply never runs shell work. It hands the work to a
thread. Each thread runs in its own session and works either in its own
[virtual filesystem](CLOUDFLARE.md#development-machine) or on a dedicated
[development machine](CLOUDFLARE.md#development-machine) it attaches. The
agent checks `list_tasks` first. A request to do the work is sufficient to
start it. The person need not say “start now”.

- Give each independent job its own `create_task` call with a distinct
  `request_id` and `start: true`. Keep dependent steps in one thread.
- Send related work to an already started, open thread with `follow_up_task`.
  A follow-up can resume work, so never use it just to save a note for later.
- For tracking only, later work or unclear timing, set `start: false`.
  An already recorded task still needs the member's Start action.

Dispatch every requested job before replying. Read each returned state and
tell the person which threads started, which were updated and which stayed
idle. A running state admits work to the queue. The [scheduler](#hosted-execution)
decides when a worker can take it.

`follow_up_task` acts like a person steering the task. A running, waiting or
reviewable task gets a `followup` change. A task waiting on a question gets
the message as its answer. The tool refuses unstarted, completed and cancelled
tasks. The change records the member who asked in `followed_by`, and the
task's next turn runs as that member. In a space, any contributor can follow
up a task another contributor started, through the agent or by commenting in
the thread itself (`space_task_change` with `followup`); viewers cannot.

A follow-up to a running task makes its current turn stop at the next model
request, because the task moved to a newer event. That attempt ends as failed,
and the task's next turn reads the follow-up in the same session. The host
runs independent [task turns in parallel](#hosted-execution). A follow-up never
runs beside an earlier turn of its own task. If the earlier turn still settles
when the follow-up is admitted, the session runs it next.

### A task's thread

The chat app opens each task as a thread. The hosted Worker's
`task_conversation` returns the task session's turns to a member whose
`activity` lists the task, and refuses everyone else with 404:

```json
{"op":"task_conversation","session":"<task session>"}
```

Each settled turn carries `steps`, the names of the tools it called, oldest
first and at most the last 32. A running turn has them in its state. The read
takes no process, so it never settles a running turn. Each turn's `prompt` is
what a person typed for it: the follow-up's message or the question's answer.
It is empty for a turn nobody wrote, such as the start or a scheduled
check-in. The host's event wrapper that the model reads never appears. The
thread's box sends a `followup` change, or the answer to the task's pending
question. A `followup` change to a task waiting on its question becomes that
answer, from any control, so a message from a stale view still answers.

A follow-up or answer can carry images, as a chat message can: add `images`,
data URLs within the same limits as `conversation_send`, next to the change.

```json
{"op":"space_task_change","space":"<space>","id":"<task>","revision":7,"change":{"command":"followup","message":"Match this"},"images":["data:image/png;base64,<base64>"]}
```

```json
{"op":"tasks","command":{"command":"change","id":"<task>","revision":7,"change":{"command":"answer","request":"<request>","answer":"option 2"}},"images":["data:image/jpeg;base64,<base64>"]}
```

The Worker stores them with the thread's session for the revision the change
makes, before the change, and drops them when the change is refused. The
thread's next turn reads them as image input. A message with images and no
text is sent as `Sent an image.` or `Sent N images.`, because task text cannot
be empty. `task_conversation` lists each turn's image IDs under `images`, and
`GET /images/thread/<task session>/<id>` serves each one to a member whose
`activity` lists the thread. Images on any other change get 400.

The thread opens as a chat at `?thread=<task ID>`, under the chat or space that
started it, and reads, answers, opens and closes as that chat does. The
numbered options of a pending question show as choices. A turn nobody wrote
shows only the agent's side, except the first, which shows the task's
description. Tool calls fold into one line per turn. Its box attaches images
as a chat's does and sends them as the change's `images`; a message of only
images shows just them, without the host's "Sent an image." text.

## Space task decisions

Use `activity` for the accessible task ID and revision. A current contributor
can answer an existing question through the authenticated local or hosted Team API.

```json
{"op":"space_task_change","space":"planning","id":"plan","revision":3,"change":{"command":"answer","request":"date","answer":"Tuesday"}}
```

Other changes are `start` for an unstarted task, `followup` with a `message`,
`accept` for a submitted result, `edit` with `details` for recorded work and `cancel` with a
`reason`. Each command must
match the current revision, space account and task state. The task records who
started, followed up, answered or accepted. The response contains the task summary and
`worker_admitted: false`. The [scheduler](#hosted-execution) handles an eligible
event later. The [portable contract](../checks/desk-contract.rs) checks
follow-up attribution and refuses viewers. These controls cannot submit a worker outcome, grant an account or
authorize a send.

## Boundaries

[Organization work](#organization-work) exposes summaries. The underlying
task, answers and controls remain in the bound member/project or space scope.
A contributor can start, follow up, answer, edit, accept or cancel a space task
with [`space_task_change`](#space-task-decisions). The [scheduler](../crates/runtime/desk/src/desk/team.rs)
walks events back to the latest attributed start, answer or follow-up. It
admits a space turn for that contributor and rechecks their authority at
dispatch. A member who left cannot continue the task. Task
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

[Scheduled attention](CLOUDFLARE.md#scheduled-attention) can create a
`recorded` task. Review its evidence and start the current revision explicitly.
A task using GitHub needs [task reads](CLOUDFLARE.md#github-issues) in its
pinned account. Every hosted dispatch rechecks the catalog before charging
quota. A catalog replacement during a turn also prevents a late success at
settlement, even if the same account reconnects before restart. Reconcile
any uncertain effect separately.

The [host Worker](CLOUDFLARE.md#host-worker) runs eligible member and space
tasks without an open client. An admitted start, delegation,
answer, matching one-shot notification or follow-up produces the event that can
authorize a new turn.

When `create_task` or `follow_up_task` succeeds with a running task, the
[Rust bridge](../apps/cloudflare/bridge/src/service.rs) tags the tool reply
with `task_ready`. The [session](../apps/cloudflare/host/SessionObject.ts)
wakes the directory after the write commits, while the parent conversation
can still be dispatching work. The end of the chat turn wakes it again in
case a notification was lost. Both wakes use the same reservation checks.

1. The directory arms a retry before calling `Team::task_pass_parallel` with
   the host's limit. Without a development machine pool, two independent
   tasks can run at once. With a pool, the limit is its `max_machines`.
   These slots are shared across private threads and spaces. Rust checks the
   configured owner and current membership. The local and hosted workers use
   the same revision check to select runnable work. The hosted pass commits the
   reservation, outbox acknowledgment and nanocode `WakeIndex` changes together
   in the organization's SQL transaction. Each organization owns a dedicated
   index. An idle pass indexes waiting sessions by follow-up time or reply deadline. Each
   reservation indexes the deadline for its request. While a slot is free, the
   pass reserves the next runnable task that has no reservation, and the
   directory runs another pass at once after each start.
2. Only a `start` reply permits a handoff. Rust builds the same stable request,
   event and prompt as the local inbox. The private session records the exact
   handoff, marks it sent before inference and drives the SDK inbox. The host
   accepts no manual inbox ticks or admissions. A successful pass replaces the
   retry alarm with the indexed deadline, preserving an earlier concurrent wake.
3. At the guard, tool and provider boundaries, Rust checks current membership,
   binding, nonterminal state, latest event and the exact reserved revision.
   The execution timeout starts at reservation. Reopening a session cannot
   grant another full timeout. Only a human follow-up or an answer can continue
   after an interrupted task conversation. Timers cannot acknowledge it.
4. `Team::task_finish` accepts an identical retry of the original reservation
   and outcome. The private session retains its settlement until confirmed and
   then acknowledges the exact request. A cancelled or late turn cannot count
   as successful. Human acceptance remains separate from a reviewable result.

If the directory loses the admission reply, the next pass sees the existing
reservation. It returns `waiting` until the saved deadline, then `settle` with
the original event from the outbox. Even a newer follow-up cannot replace that
event during recovery. The session fences delayed startup and retries only
settlement. Inspect drafts, native history and effect receipts before starting
a new follow-up on an uncertain attempt. Expiry never proves an effect failed.

The local workerd check runs the Codex path with synthetic provider responses
through delegation, a durable question, an authenticated answer, a timed
follow-up, a reviewable outcome and owner acceptance. A separate authenticated
notification resumes an armed task once and returns a reviewable result.
Another signed request cancels a running task after its tool read, during the
second provider dispatch. The late response leaves the task cancelled and
the attempt failed. No further request is charged.

The [portable schedule check](../checks/desk-contract.rs) advances time past
three simultaneous deadlines and reopens the hosted desk twice. A task cancelled
before admission stays cancelled. Cancellation after reservation allows only
settlement of that handoff. The surviving task runs once, and the wake index
returns to idle. This covers one-shot schedules in native and WASM fixtures.
The separate standing assignment below starts a fresh session for each run.
Recovery on a deployed host remains unverified.

### Standing assignments

In an ordinary private thread, ask for a recurring report by name, procedure,
local time and number of runs. The model can inspect the member's schedule
with `standing_list` and use `standing_propose` to prepare a revision-checked
preview. Listing defaults to the policy page size. A smaller `limit` and an
`after` cursor are optional. A proposal binds two revisions.

- `assignment` identifies the schedule. Use its current `revision` from
  `standing_list` or zero for a new assignment.
- `procedure` identifies a tool-free catalog entry. Copy that procedure's
  revision into `expected`. Describe the work in `instruction`.

Supply a five-field cron, a run count and any approved source accounts.
The host supplies the confirmed clock, catalog pin and per-run bounds.
A nonexistent local time is skipped and the earlier occurrence wins on a
repeated hour.

Read the pending assignment through the owner control below before confirming.
The model gets dates, budget and warnings. Only the authenticated member can
submit the approval proof. Pause active work before requesting a revision.
`standing_retire` checks the proposed target and revision and leaves the
assignment unchanged until the owner revokes it. No helper, task turn or
space can use these chat controls.

A member can schedule a private, read-only report from an approved catalog
procedure. Use authenticated `POST /api` with the same `assignment` name
throughout. The name belongs to the signed-in member and project. The host
supplies the identity, execution profile and source reader. Each run starts a
fresh nanocode session. It inherits no conversation, tools or permission to
propose, send, approve or change anything. Procedures requiring tools and
reserved organization procedures are refused.

1. Confirm the [member clock](PROMPTS.md#confirmed-member-time) with `member_clock`. Read the
   procedure with `catalog_read` and the current `catalog.pin` with
   `host_health`. Inspect the model, version and instructions.
2. Read the assignment with `{"op":"standing","assignment":"weekly","control":{"op":"read"}}`.
   A new assignment starts at revision zero. Submit a preview with the
   returned revision. The following JavaScript object uses `pin` from step 1
   and the confirmed zone and clock revision.

```js
{
  op: 'standing', assignment: 'weekly',
  control: {
    op: 'preview', revision: 0,
    assignment: {
      procedure: 'brief', expected: 'v1', pin,
      instruction: 'Summarize open commitments and flag missing evidence.',
      schedule: { revision: 1, zone: 'America/New_York', cron: '0 8 * * 1',
                  gap: 'skip', fold: 'earlier' },
      accounts: ['work'], memory: [{ id: 'reporting-rule', revision: 2 }],
      budget: { runs: 4, timeout_ms: 60000, request_bytes: 120000,
                max_tokens: 1024, pages: 2, page_items: 10 }
    }
  }
}
```

3. Review `review.local` and `review.dates` for the first three slots in
   local time and UTC milliseconds. The first interval triggers a
   `high_frequency` warning under four hours and `frequent` under one day.
   Preview spends no model requests. Approve only that preview using
   `control: { op: 'approve', revision: preview.revision, proof: preview.review.proof }`.
   A stale preview, including one whose first slot has passed, needs a new
   review.
4. Read `status`, `runs`, `alarm_ms` and the remaining grant with `read`.
   Use `control: { op: 'run', number: 1 }` for the first occurrence. A
   terminal receipt records the scheduled slot, admission and end times,
   isolated session, approval proof, input references, dispatch stage and
   result. Completed results include private text and any reported usage.
5. Use `control: { op: 'pause', revision }` to stop a scheduled or running
   grant. Recheck and approve a new preview to resume, change inputs or
   replenish an exhausted grant. `revoke` at the current revision retires
   that name permanently. Both stop further admission and reject late
   results. A request already in flight may still incur usage.

To discover assignments, call
`{"op":"standing_list","page":{"limit":5}}` and pass `next` as `page.after`
until it is null. Results contain only your assignment names, revisions,
statuses, run counts, next slots and last terminal state with its timestamp.
Inspect individual assignments or receipts separately to read instructions
or results.

The [calendar](../crates/core/harness/src/desk/store/clock/recurrence.rs)
takes five numeric cron fields, from minutes through weekdays. Use stars,
lists, ranges and steps on stars or ranges. Sunday is 0 or 7. Leave either
day of month or weekday unrestricted. Missing local times are skipped. For
a repeated minute choose `earlier` or `later` once. The current minute can
qualify on first approval. After downtime the alarm admits only the latest
due occurrence. Runs never overlap. A completed run advances past its end
time. If slots fell during execution, the completed receipt's `overlap`
holds their first and last times. A duplicate wake cannot readmit an occurrence.

Sort account IDs and memory pins by ID and omit duplicates. Accounts require
the [generic reader](CLOUDFLARE.md#connected-account-reader). The run first
[checks the current catalog](CLOUDFLARE.md#unattended-account-checks). A
refusal consumes the admitted occurrence, blocks this grant and records
`result.status: "declined"` and `result.catalog` without a page or model
request. Inspect the receipt, resolve the cause and review a new preview.
A successful check lets the run read fresh pages within the page allowance. Set `pages` to
zero with `accounts: []`. Only the selected, reviewed organization notes at
the specified revisions enter the prompt. Use `memory: []` to omit them.
The request byte limit covers each model request, including its envelope.
Each admitted run consumes one run from this assignment's budget and permits
one model request with the configured output limit. This budget is separate
from the organization task quota.

The [Rust scheduler](../crates/runtime/desk/src/desk/team/standing.rs)
rechecks the catalog, selected inputs, member clock and authority at admission,
dispatch and result acceptance. A changed membership directory requires
renewed approval for a non-owner. A failed check, expired deadline or
uncertain dispatch blocks automatic continuation. Inspect the receipt before
issuing a new grant. No uncertain request is replayed. A failed check before
admission has no occurrence receipt. The
[portable contract](../checks/standing-contract.rs) covers calendar changes,
missed slots, duplicate wakes, source and memory drift and interrupted
dispatch. The [host check](../apps/cloudflare/checks/standing.ts) exercises
the authenticated alarm, native inference with a scripted provider, restart
and private receipt lookup.

#### Generated run retention

Each member can keep the newest completed reports in view independently for
each assignment. The default shows all closed runs. The [Rust history
query](../crates/runtime/desk/src/desk/team/standing/retention.rs) separates
older reports into a reversible archive. It never deletes receipts or
reduces stored bytes. It leaves the schedule, grant and budget untouched.

Use the authenticated `standing` operation with a retention control.

```json
{"op":"standing","assignment":"weekly","control":{"op":"retention","command":{"op":"history","archived":false,"limit":5}}}
```

Send each of the following objects as `control.command`.

1. Use `{"op":"preview","policy":{"mode":"latest","keep":3}}` to inspect
   how many closed runs would remain visible, become archived and stay
   protected. The protected count is included in the visible count.
   Choose a positive count. Use `{"mode":"all"}` to restore all reports.
2. Approve with `{"op":"apply","policy":{"mode":"latest","keep":3},"proof":"<proof>"}`.
   Any change to the assignment, directory, policy or pins invalidates the
   preview. Read and review again if the proof has gone stale.
3. Use `{"op":"pin","number":7,"pinned":true,"revision":1}` with the
   retention revision from `history` to protect or restore a completed run.
   Set `pinned` to false to release it. Pinned, stopped and interrupted
   receipts stay visible without consuming a slot. Active work remains
   under `read` until it closes.
4. Set `archived` to true to page through older headings. Pass `next`
   as `before` on the next page. If either `assignment_revision` or the
   retention `revision` changes, restart from the first page. Fetch the
   unchanged report with the usual `run` control and its number.

The archive updates as new runs close. Newer occurrence numbers sort first
even if the clock moves backwards. Other assignments and the shared
organization attention feed stay outside this rule. The
[portable checks](../checks/standing-contract.rs) exercise pinning between
preview and approval, automatic rollover, recovery and restoration.

### Hosted task quota

Set the Worker's `TASK_QUOTA` binding to a JSON string such as
`{"window_ms":3600000,"turns":4,"requests":12}`. Each field must be a positive
32-bit unsigned integer. Pick limits for the workload. The first reservation
starts a fixed window shared by eligible member and space tasks. The
[reservation and dispatch checks](../crates/runtime/desk/src/desk/team.rs)
both charge the host policy scope. The owner sees limits, charges and `reset_at_ms` in
`snapshot.task_worker.quota`. An expired window stays visible until the next
charge. Foreground chat and memory review keep their independent limits.

A reservation consumes one turn. Each provider dispatch requires another check
of the current event, original start time and reservation. A request charge
survives a lost reply or withdrawal before transport. It measures admission,
not billed usage. Exhaustion before admission leaves the task queued until the
reset alarm. Exhaustion during a turn stops inference and settles the attempt
without retrying it. Cancellation or a newer event before settlement prevents a
late success from completing the old attempt. A request already sent cannot
be recalled.

An unset binding retains per-turn limits alone for a previously unmetered
caller. After metering begins, removal fails closed. Change the limits at a
window boundary. Invalid or changed policy blocks new charges while settlement
and acknowledgment recovery continue.

Each session's [shared alarm](CLOUDFLARE.md#one-alarm-per-private-session)
keeps task retries due when review pauses and restores the review deadline after
a task acknowledgment drains. Task prompts remain ineligible as human evidence.
[Space task decisions](#space-task-decisions) require space admission
and space-owned grants.

### Atomic quick delegation

On both the local and [hosted Team API](CLOUDFLARE.md#worker-and-adapter-coverage),
`tasks` with `delegate` takes the same `id`, `role` and `details` as `create`
and explicitly starts the task. The [hosted scheduler](#hosted-execution)
reserves eligible member and space work under the configured owner. `ScopedTasks::delegate`
commits the original `TaskDelegation`, running task and start outbox event in one
SQL transaction. Use a stable ID across ambiguous responses. `delegated` verifies
the original intent and reads current state; a retry never restarts terminal work
or replaces the originally pinned session. This intake deduplication does not
permit replaying dispatched model or external-effect work.
