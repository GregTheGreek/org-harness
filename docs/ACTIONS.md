# Drafts, approval and external effects

The [local server](LOCAL.md) and [host Worker](CLOUDFLARE.md#worker-and-adapter-coverage)
let people inspect, edit, endorse and dismiss message drafts. Neither ships
a general message sender. A host with a writer can use the Rust contract below.
The optional [CRM writer](CRM.md#recovery) has its own plan and receipt.

## Review the right object

Use [Review draft](CLIENT.md#drafts-and-schedules) in the conversation.
Private endorsements and Space authorizations are separate decisions. The
client submits the revision it displayed and never dispatches the message.

| Decision | What to inspect | What changes |
| --- | --- | --- |
| Approve wording in Team | `{"op":"copy_preview","id":"draft","revision":1}` returns the exact account, destination, text, origin and task. | `endorse` records a copy endorsement. `send_authorized` remains false. A revision requires new review. |
| Approve a writer operation | [`writer_preview`](../crates/core/harness/src/actions/writer.rs) under current authority and the exact account connection | `approve_preview` records a time-limited approval for that payload. Dispatch checks authority again. |
| Accept task work | [Task revision and supporting evidence](TASKS.md#lifecycle) | The task becomes completed. No message leaves the system. |
| Publish a lesson | [Audience, text, evidence and uncertainty](ORGANIZATION-MEMORY.md#review-and-retention) | A separate reviewed memory changes. Draft and task state stay independent. |

A [space writer](SPACES.md#space-writers) needs a host grant for that
space account. Both Team APIs record the contributor. Neither exposes a
space send route. For private work, [discover drafts](PROMPTS.md#draft-awareness)
by metadata, then read the current ID before revising. Keep its destination.

[Connected attention](ATTENTION.md#connected-account-reader) can prepare
pending replies across threads. A single check saves the decisions,
drafts and outbox events atomically. Every draft needs its own review.
Only the counts and outcome appear in [organization work](TASKS.md#organization-work).
The owner can edit just the wording
through `{"op":"revise_reply","id":"draft","revision":1,"body":"New wording"}`.
The account, conversation and parent stay fixed. A reply on the exact
parent, a linked closure or a change in [supporting evidence](ATTENTION.md#connected-account-reader)
can expire an untouched suggestion on a later complete check. An
owner edit or copy endorsement preserves it for review. A prior action
against the same account, thread and parent suppresses duplicate outreach.

## Addressed replies

A [trusted reader](ATTENTION.md#connected-account-reader) can add
`participants` to a message entry. The reader parses provider headers and
resolves identities before returning one token per participant. Resolve
the owner's aliases to the account's exact `self_identity` in `event.author`.
List additional owner addresses in `aliases`. Enable `fold_ascii` only when
the provider treats these identifiers as case-insensitive.

```json
{
  "id":"m1","revision":"r1","reference":"inbox:m1","at_ms":1760000000000,
  "event":{"kind":"message","thread":"review","author":"peer"},
  "summary":"When is the review?",
  "participants":{"to":["me","ops"],"cc":["OPS","finance"],"reply_to":["coordinator"],"aliases":["me-alt"],"fold_ascii":true}
}
```

Keep raw bodies out of the reader response. Rust adapters can call
[`authored_text`](../crates/core/harness/src/actions/envelope/quote.rs)
before summarizing. The feed also checks summaries with `participants`
before saving a page. The first dated reply header, forwarded header,
original-message marker or underscore divider separates earlier text.
Check the source if the preview shows `source.omitted`. A divider can also
separate two new paragraphs. These heuristics leave unrecognized formats
intact and never shorten the outgoing body.

With drafts enabled, an attention suggestion for this entry starts as a
private `addressed_reply`. Check `copy_preview` for the exact body and
destination. The primary recipients are in `destination.envelope.source.to`.
A reply uses the reply-to identities when present, otherwise the author.
A follow-up to the owner's own message uses the original external primary
recipients. The reader must supply a usable external target. A message
without participant metadata keeps the original thread-only behavior.

The owner can change the copy list and attachments on a pending draft.
Supply the entire selection each time.

```json
{"op":"revise_envelope","id":"draft","revision":1,"reply_all":true,"cc":["lead","me-alt"],"attachments":[]}
```

In this example the recipient is `coordinator`. The copy list becomes
`lead`, `ops`, `finance`. Explicit copies come first. Reply-all adds eligible
original recipients in order. Both paths remove duplicates, owner identities,
the sender, reply-to addresses and primary recipients. Only `envelope.cc`
is selected for copy. `source.available_cc` lists choices. The default has
reply-all off and no copies. A body edit uses `revise_reply` and preserves
this selection.

For each attachment, inspect a private [artifact revision](WORKBENCH.md#private-artifact-revisions)
with `artifact_inspect`. Include its `filename` and the `account`, `id`,
`revision` and `body_digest` from `info`. The server reads that exact revision
and rejects mismatches. The action stores the reference only. Private action
discovery returns thread metadata. Open the current draft to see recipients
and attachment references.

Review the new revision after every edit. A copy endorsement cannot dispatch.
For an installed writer the [Rust contract](../crates/core/harness/src/actions/writer.rs)
requires a `reply.v2` preview on the source account configuration and
`approve_preview` with the exact payload. Approval by ID alone fails. The
host must recheck the provider parent and current grant, resolve the pinned
attachment bytes and verify actual recipients and content on readback.
A provider that silently adds participants cannot honor this contract.
The host Worker supplies no general sender.

## Find earlier work

The model can [search metadata](PROMPTS.md#draft-awareness) across its
sessions on the bound account. Check the exact draft with `actions_read`
before revising it. Include historical statuses when a recipient may have
already received a reply. A rejected or uncertain attempt still needs
inspection. The recipient filter matches an addressed reply by thread,
primary recipient or selected copy. Removing a copy removes that match
on the next search. Returned headings omit the envelope, including
unselected participants and attachment references. Discovery grants
no writer authority.

## Writer lifecycle

These are the stored [action states](../crates/core/harness/src/actions.rs).
Only a host holding the dispatch ticket can attempt the external write.
The return path from uncertainty uses evidence about the original attempt.

```mermaid
stateDiagram-v2
    [*] --> pending_review
    pending_review --> dismissed : dismiss
    pending_review --> expired : superseded suggestion
    pending_review --> approved : exact writer approval
    approved --> pending_review : edit
    approved --> dismissed : dismiss
    approved --> expired : claim after expiry
    expired --> pending_review : edit
    expired --> dismissed : dismiss
    approved --> executing : claim ticket
    executing --> outcome_unknown : response lost
    executing --> rejected : confirmed rejection
    executing --> accepted : provider receipt
    outcome_unknown --> rejected : reconcile rejection
    outcome_unknown --> accepted : reconcile receipt
    accepted --> verified : exact object readback
```

The canonical action belongs to an organization/principal/project and retains its
originating session and task. It survives a change of session within that scope.

- The model may prepare, read, list, and revise a proposal. It cannot approve or dispatch.
- The [Rust writer contract](../crates/core/harness/src/actions/writer.rs) maps
  action format 1 to `message.v1` and format 2 to [`reply.v2`](#addressed-replies). A host uses `writer_preview` with current
  account authority and `approve_preview` with the exact reviewed value.
  The dispatch ticket and verified action expose that same preview. The
  preview itself grants no authority. A disconnected copy cannot be used
  as an effect preview.
- Review binds the exact payload digest, revision, account connection revision,
  reviewer, and expiry. Editing invalidates approval. Model revisions preserve the destination.
- The host must supply current account authority again at dispatch. Revoked,
  expired, rebound, stale, and dismissed work cannot receive a dispatch ticket.
- A durable compare-and-swap yields one non-cloneable dispatch ticket. Concurrent
  claimants cannot both acquire it, even when they use the same attempt ID.
- Record `outcome_unknown` after a timeout or lost provider response.
  Executing and unknown work cannot acquire another ticket after restart.
- Provider acceptance, exact readback, and a successful business outcome are distinct.
  Receipts correlate attempt, account, and payload. Readback must match the provider
  object and reviewed message. Neither proves the recipient read it.
- Each transition and its minimal outbox event commit atomically. Failed event
  persistence rolls back the action. Events contain references only.

## Private action updates

A private workspace chat receives a bounded `resolved_events` block. Paging
selects verified results first, followed by [reply or expiry](#private-conversation-reply-watches)
and then dismissals. A dismissal
stays quiet until the next turn. In the Worker, the trusted readback
adapter also signals the [originating session](CLOUDFLARE.md#automatic-status-updates)
after verification. An idle completed conversation can resume on that signal.
Busy conversations wait for settlement and give queued human input priority.
Scope, session, task key and account must match. The block names revisions
and states. It leaves out message text, destinations, reasons and reviewer
identity. A dismissal can come from a member or an authorized tool.

A verified send establishes that the exact payload passed a separate writer
approval and matched provider readback. A previous request to prepare copy
did not grant that authority. The automatic update can explain this sequence
without attributing the approval to a person. Use `actions_read` in a
foreground turn to inspect the current record before any further work.

The [SQL page](../crates/core/harness/src/actions/resolutions.rs) uses the
host's memory page size and result byte limit. `more` indicates outstanding
events. A first item too large for the limit fails explicitly. Each batch
has a fresh ID. The [provider check](../crates/runtime/harness/src/prompt/resolutions.rs)
requires the full block in the expected input role and wrapper plus HTTP
2xx. Only then does SQL record the request for each action revision in
`org_action_input` and each terminal watch in `org_private_reply`. A verified
action and its reply can share one batch and have independent receipts.
A failed, clipped or unconfirmed batch remains eligible. After a crash a
status may appear again. Prior context may also remain in native history.
A receipt cannot prove that the model understood or answered the update.

Recording input leaves the separate delivery outbox untouched.
[Task waits](TASKS.md#verified-action-waits) require separate enrollment.
A readback proves no reply, business outcome or permission for another write.

## Private conversation reply watches

The hosted owner's private thread can wait for a direct reply without an
attached task. Configure the
[trusted writer route](CLOUDFLARE.md#direct-reply-observations) first.

Set `PRIVATE_REPLY_WINDOW_MS` on the trusted host to opt in for eligible
verified owner sends. Use a positive integer in milliseconds up to 30 days.
Without it, enrollment stays manual. Preparing copy, approving it or receiving
a provider acceptance cannot arm a watch. Readback must match the exact
session, action, account and connection revision.

Inspect `watch.status` on the readback receipt. `waiting` includes a deadline.
`not_applicable` means there is no eligible private thread. `degraded`
means verification succeeded but enrollment is unconfirmed. Read the watch
before intervening. Redeliver the identical readback to repair alarm delivery.
Duplicates read the existing watch and cannot rearm a cancellation or extend
a deadline. Never resend the message to repair a missing watch. The model
receives confirmed deadlines in `resolved_events.watch_until_ms` by action ID.

Use authenticated `POST /api` on the originating session. Each request
contains one command.

```json
{"op":"conversation_watch","session":"brief","command":{"op":"read","action":"copy"}}
```

```json
{"op":"conversation_watch","session":"brief","command":{"op":"arm","action":"copy","revision":0,"verified_revision":5,"expires_at_ms":1893456000000}}
```

```json
{"op":"conversation_watch","session":"brief","command":{"op":"cancel","action":"copy","revision":1}}
```

Use the current watch `revision` (zero when absent) and the action's exact
`verified_revision`. Set a future deadline in Unix milliseconds. Cancellation
before the deadline is silent. Re-arm a cancelled or withdrawn watch with
its new revision. The earlier watch cannot settle it. A received reply or
expiry closes the watch permanently for that action.

A trusted adapter calls [`Host.conversationReply(env, observation)`](../apps/cloudflare/host/Host.ts)
after verifying the provider event, inbound direction, account, connection
and direct parent. Supply the active watch revision and canonical provider
IDs. Observations have no public endpoint. The adapter supplies the
session ID. The host derives its private task key.

```json
{"session":"brief","action":"copy","revision":1,"verified_revision":5,"account":"local-imports","connection_revision":"connection-v1","in_reply_to":"sent-id","provider_id":"incoming-id","received_at_ms":1893455000000}
```

[Portable Rust](../crates/core/harness/src/actions/reply_watch.rs) rechecks
membership through the server, the session binding, catalog, writer route,
approved action and the [same reply evidence](../crates/core/harness/src/tasks/reply.rs)
used for tasks. The provider timestamp must fall inside the armed window and
the first observation must arrive before expiry. Retry an uncertain callback
with identical fields. An accepted duplicate returns `duplicate: true`.
The watch stores provider ID digests and times. The model receives the
usual private action references, revision and status. `reply_received`
carries no message content. `reply_expired` means no match was recorded
in time. An absent or changed writer route at expiry withdraws the watch silently.

The session schedules a recovery check **before** writing across objects.
Its existing nanocode alarm recovers a lost notification and tracks the
nearest deadline. If Rust refuses a scheduled check, the session stops
retrying and flags the continuation for review. An idle completed chat can
resume once with tools disabled.
A queued human message takes priority when a busy turn settles. Stopping
a turn leaves pending evidence for human recovery. None of these signals
authorizes sending, accepting a result or changing memory.

## Recovery and continuation

After a timeout, read the canonical state and correlate the original attempt,
provider object and digest. Leave unresolved execution visible. Use
[verified readback](CLOUDFLARE.md#verified-writer-results) to release an eligible
[waiting task](TASKS.md#verified-action-waits). A [reply watch](TASKS.md#direct-reply-watches)
needs a separate decision and its own observation. No further write follows
automatically.

`relay_action_event` verifies the persisted event and originating binding, submits
a stable request ID to nanocode's durable SQL `SessionLog`, flushes, and only then
acknowledges the application outbox. `enqueue_action_event` exposes the pre-ack
step for recovery-aware hosts. Repeated delivery reuses the admitted native turn.
Admission alone cannot establish provider input. For a verified action wait or
reply watch, inspect the [task event receipt](TASKS.md#task-event-receipts)
for the resulting task revision. The generic action outbox has no such proof.
The host owns pumping `TurnInbox`, surfacing failed/cancelled turns, and reconnecting
the hand. It must not replace this receiver with an in-memory notification and
retain the same acknowledgment rule.

The action-event demo relays every revision to expose recovery behavior. It does
not wire provider reply watchers, production action-event wake coalescing or an
external sender. The local worker and [hosted task executor](SCHEDULING.md#hosted-execution)
support durable questions and one-shot timers. Set [`TASK_QUOTA`](SCHEDULING.md#hosted-task-quota)
to bound automatic turns and provider requests across eligible member and space tasks.
Each private hosted session uses one alarm for chat continuation, reply
deadlines, task recovery and [memory review](REVIEW.md#private-scheduled-memory-review).
Recurring external actions still require separate scheduling and approval.

## Verify

Use [action contracts](../crates/remorse/tests/actions.rs) for the writer,
[Team checks](../checks/team-contract.rs) for copy endorsement and
[wait checks](../checks/action-wait-contract.rs) for verified task resumption.
[Private watch checks](../checks/action-resolution-contract.rs) exercise
native and WASM SQLite. The [hosted fixture](../apps/cloudflare/checks/resumption.ts)
drives authenticated controls, duplicate receipts, interrupted turns, lost
notifications and real alarm expiry across a worker restart.
The [operator demo](SDK.md#native-demonstrations) loses a synthetic provider
response, reconciles it and restarts at the outbox boundary. The
[release exercise](CLOUDFLARE.md#release-decision-check) keeps both message drafts pending in a scripted scenario.
