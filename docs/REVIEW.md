# Hosted learning and review

Check [which reads can start work](CLOUDFLARE.md#reads-that-can-start-work)
before calling a live Worker. [Memory audiences](ORGANIZATION-MEMORY.md#what-crosses-a-boundary)
determine who sees an approved copy. A proposal stays with its owner.

## Private scheduled memory review

Every private thread is reviewed by default. A member's first message in a
private foreground session enables review with the host's
[`reviewPolicy`](../apps/cloudflare/host/Host.ts): a pass at most every 15
minutes, only after new human messages and once the reply has finished, up to
6 model requests a pass and 20 passes (120 requests) per five-hour window.
Each default pass can stage up to 10 changes. After a successful pass the
host applies supported additions, corrections and withdrawals to personal
memory. A read or the next alarm can finish outstanding changes. Edited
copies, joint review and publication to another audience remain separate.
The next message can resume an incomplete review. After budget exhaustion
an alarm waits for the next window. Attempt IDs and cursors never reset.
The reviewer may compare the last verified window from other active private
chats on default review for the same member, project and account. It looks
through one page of chats and allocates one share of the pass request
budget to whole excerpts. Missing coverage is marked. These statements can
show a pattern. Only current human evidence can support a change. An explicit `enable`, `retry` or `pause`
replaces the default for that thread. Explicit review produces suggestions
for the member to inspect and publish.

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

### Human evidence

[M14](IDEAS.md#memory-and-learning) applies here and to the [local history
importer](LOCAL.md#retained-foreground-history). Rust checks each nanocode
gate against the input identity, metadata and private receipt. A queued
edit qualifies only in the form submitted to the model. A correction during
execution needs its own receipt. Exclude pending corrections, replaced text
and generated task, timer, action or subagent messages.

The [native and WASM check](../checks/intent-contract.rs) distinguishes a
generated-only page, which spends no review attempt, from missing or
mismatched evidence, which leaves the cursor unchanged. Publication requires
a separate human decision.

The agent can cite separate facts with overlapping quotes from the same
message. It cannot replay a withdrawn or superseded citation. While a Thread
question is open, additional member messages keep their author, time and
exact text. The answer can trigger learning from those messages in the
same audience. A tool-generated follow-up supplies no human evidence.

### Context at review boundaries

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

### One alarm per private session

[`SessionObject.alarm()`](../apps/cloudflare/host/SessionObject.ts) calls
[Rust alarm selection](../crates/runtime/team/src/alarm.rs). Nanocode's
`WakeIndex` stores three independent deadlines in the session's SQL.

| Key | Work when due |
| --- | --- |
| `private/task` | Resume pending session work, settle an admitted attempt or finish an acknowledgment. |
| `private/review` | Advance a [private review](#private-scheduled-memory-review) under its own cursor and policy. |
| `private/watch` | Poll the [reply watch](ACTIONS.md#private-conversation-reply-watches) for a continuation or expiry. |

The host commits each schedule change and the earliest physical alarm
together. Rust selects one due source and arms its retry before dispatch.
Other deadlines survive even on a tie. Early delivery dispatches nothing.
Draining the last task acknowledgment clears
only the task deadline. A review read or pause also checks for pending task
records from before the index existed. Missing entries become due immediately.
Indexed retries keep their original deadlines.

The alarm grants no authority to dispatch. Task settlement still requires the
exact admitted request. The directory handles organization task reservations
separately. Rust `memory::hosted` owns review admission, completion, provenance,
private proposals, cursors and budgets. Nanocode owns inference and gates.

### Embedding the review adapter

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

Use `Api.create<Env, Principal, Review.Command>` to apply the existing bearer,
same-origin, no-cookie, bounded-body and no-store HTTP boundary to review commands.
Export can be a separately authenticated host route invoking `review.export`.
The host must route these calls to the correct organization-qualified private
object; exposing raw organization commands or fixture setup endpoints is unsafe.
Mount `Api.create<Env, Principal, Review.Command>` on a private review API route.
The host's `target` returns `{ control: command => privateSession.reviewControl(identity, command) }`;
that RPC delegates to `review.control`. Select the identity and organization-qualified
object from authenticated host state, never client-supplied scope.
The [review fixture](../apps/cloudflare/checks/review-worker.ts) shows how to
compose these objects. Never deploy its unauthenticated setup routes.

## Hosted proposal review API

1. Authenticate and read the private proposal's human excerpt, source session,
   request, timestamp or omission, interpretation and uncertainty.
2. Search/inspect the current authorized audience before choosing a correction
   target. A replacement carries its exact base revision and complete new text.
3. `edit` saves an audience-specific copy, evidence and uncertainty privately.
   Shared publication must not automatically copy private source text or identifiers.
   The source conversation must be settled. Editing stamps its SQL revision.
   A new turn before approval or an older unstamped copy requires a fresh
   edit. This check covers the originating thread only.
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
metadata, then matches the exact request and text against private thread admission.

| Export role | Eligible evidence |
| --- | --- |
| `human` | The admitted prompt. A direct correction in a later turn keeps its own request. |
| `edit` | The final keyed replacement of a prompt in this window, before output or steering. Its text must match the parent's final admission. |
| `steer` | A keyed correction bound to its parent in this turn with its own matching admission. |
| `assistant` or `omitted` | Never eligible. Task, timer, action and subagent events, pending steers and superseded text appear as omission reasons without their bodies. |

A proposal based on an edit or steer retains its request and `change` with
the parent request privately. A generated-only complete window can advance
without a model call. An unknown input, missing receipt, orphan change or
mismatch blocks progress. [Hosted steering](CLOUDFLARE.md#correct-a-running-conversation)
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
compacted prefix remains a gap. Each session has its own cursor and review settings.
Cross-session comparison requires a separate opt-in.

`scripts/check-review` compares a shared contract natively and in WASM. The
`check:review` workerd fixture exercises real alarms and native loops for Claude,
Codex, Antigravity and Pi, atomic alarm-write rollback, private storage inspection,
overlapping windows, independent restart, typed corrections, live-conversation
deferral, pause, persistent budgets, revocation and SIGKILL recovery.
It uses synthetic provider responses and no credentials or cloud deployment.

## Joint correction review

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

## Repeated corrections across private Threads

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

## Source corrections

With `source-learning` enabled, the foreground Worker can call
`org_propose_correction` after reading an existing note and current issue
detail in the same turn. A changed lookup procedure can be discovered
during ordinary work. Nobody has to retype the observation. The [conversation
reviewer](#human-evidence) still requires human evidence for human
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

## Recheck a private source correction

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

The Worker checks each available account on a catalog or grant change.
A snapshot can recover an existing connection. It verifies the member’s own
catalog, configuration and learning switch. A denied start does not consume
an attempt or block other accounts. A completed sample runs once per
member, account and configuration. Change the configuration on rebind.

The default uses up to ten recent assignments and one model request. A
generic [account reader](ATTENTION.md#connected-account-reader) also needs
consent to retain its private session. Use [Settings → Account access](CLIENT.md#drafts-and-schedules) for that configuration. An API client can send
`connection_learning` with control
`{"op":"sample","account":"one","configuration":"v1","command":{"op":"retain"}}`.
Use the same account and configuration with `command.op=read` to inspect
that sample. Supported observations save as personal inferences. Workflow
drafts still need a separate decision. Ambiguous outcomes stay stopped.

Reading manual sample status never starts a sample.
For an authorized manual sample, follow these steps.

1. Check `host_health.catalog.pin`, the account, configuration and
   `source-learning` switch in [workflows](CLIENT.md#workflows).
   Confirm consent for the eligible account and model before requesting
   `{"op":"connection_learning","control":{"op":"read"}}` at `POST /api`.
   If a sample already ran, inspect that result before requesting another.
2. For an explicit start use the current learning revision and reviewed pin. This example permits one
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
