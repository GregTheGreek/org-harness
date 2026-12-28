# Proactive attention

This is the Worker's owner-authorized background workflow. For a job a person
has asked the agent to do, follow [task execution](SCHEDULING.md#hosted-execution).
For recurring procedures see [standing assignments](SCHEDULING.md#standing-assignments).

## Scheduled attention

The [standing assignment](SCHEDULING.md#standing-assignments) control schedules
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
[issue listing](CLOUDFLARE.md#github-issues). Once either is configured, attention runs
by default. An [owner snapshot](CLOUDFLARE.md#reads-that-can-start-work) can install
the source catalog if missing and grant a series pinned to it. The limits
are one check every 4 hours, 6 checks
a grant, up to 4 pages of 25 items and one model request a check. An
account reader's series includes the [owner briefing](#owner-briefing). When a
default series finishes successfully, the next alarm continues at the same
cadence under the same pin and limits. The alarm rechecks authorization.
A changed grant or an uncertain outcome can stop monitoring. An
explicit `enable` or `pause` replaces the default. Each grant pins
the recorded catalog, host model and source route. It permits bounded
reads and a summary for the selected model. Reply drafting requires
per-account opt-in. The series grants no task starts, memory writes,
business actions or recurring delegation.

Use [Heartbeat setup](CLIENT.md#schedule-checks) to start a single check or
an interval series from a recorded connection. The hosted owner’s `attention`
responses include `setup` with the configured source kind, model, automatic
renewal flag and default limits. Reading this field makes no connection
test. For the full API, follow these steps.

1. Install and review the source for the owner. Check `host_health.catalog.pin`
   and the independent `source-attention` switch in [workflows](CLIENT.md#workflows).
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
zone, as for [standing assignments](SCHEDULING.md#standing-assignments).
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
can retain native gates. Private thread excerpts require separate selection.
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
{"priorities":{"organization":{"id":"interruptions","revision":2}}}
```

Select an exact revision of a member-reviewed organization note. Omit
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

The [Rust check](../crates/runtime/team/src/api/team/discovery.rs)
validates the returned scope and registry and matches each selected account
to its reviewed record, including identity, configuration and health. New
unselected accounts grant nothing. Each page still needs exact source proof.

Inspect `last.catalog` after `last.reason: "catalog_declined"` in attention,
or `result.catalog` in a [standing receipt](SCHEDULING.md#standing-assignments).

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

- `/catalog` receives a JSON object with a `scope` field. Return that exact scope and an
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
  "scope":{"organization":"example","principal":"owner"},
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
commitments, linked work, prior receipts and optional private threads.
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

The hosted owner can select **Suggest tasks** in [Heartbeat setup](CLIENT.md#schedule-checks)
and [review or keep each task](CLIENT.md#review-suggested-tasks). For label
vocabulary and retry options, use the owner API.

Within the owner's existing attention `enable` policy, use a connected
[account reader](#connected-account-reader) with a selection like this.

```json
{"feeds":{"accounts":[{"account":"inbox"},{"account":"chat"}],"mode":{"kind":"tasks","limit":2,"labels":[{"id":"ops","name":"Operations"}]},"retry_unavailable":true}}
```

1. Use read-only accounts. Omit `draft_limit`, `recent_sessions` and
   `review_sessions`. The [owner briefing](#owner-briefing) is on.
   `limit` counts task operations per review. `labels` accepts existing
   IDs or ID/name pairs. The owner supplies that vocabulary. The model
   cannot create a label, change scope, draft messages or execute work.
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

For automatic reader checks, a transient HTTP 502, 503 or 504 before
inference leaves the occurrence incomplete and schedules a fresh read at
the next normal interval. The next check revalidates the grant. Pausing
still stops the series.

For an explicitly configured feed, opt into `retry_unavailable` to use **one remaining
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

Choose up to ten distinct private threads you own under the reviewed catalog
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
