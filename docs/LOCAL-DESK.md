# Local harness API

`org-harness-local desk STATE_DIR` serves member-bound JSON commands on one loopback-only service.
`scripts/desk [STATE_DIR]` builds and starts it without model/provider calls unless
foreground chat is separately authorized. Explicit subscription Settings controls
can inspect SDK-owned credentials without inference. `scripts/desk-auto [STATE_DIR]`
is a separate, explicitly authorized mode that runs a bounded periodic model reviewer.
`scripts/desk-tasks` runs a bounded task worker without stopping the desk;
`scripts/desk-auto-tasks` combines both with separate authorizations and budgets.
No mode offers a host shell, an arbitrary host filesystem reader, or a send endpoint.
Operator and task execution offer an offline virtual [workbench](WORKBENCH.md).
The periodic memory reviewer does not receive that tool.
Source imports are explicit UTF-8 command payloads. No data is preloaded.
No browser UI or static assets are shipped; `desk` remains the CLI/API name for compatibility.

## Connect without a UI

Run `scripts/desk /path/to/state`, then send JSON to the loopback `/api` endpoint.
The private `desk-url.txt` connection descriptor contains the origin and a
`token` fragment. The fragment is not sent over HTTP; pass its value as a bearer.
This example keeps it out of command-line arguments and logs:

```python
import http.client, json, urllib.parse
from pathlib import Path
url = urllib.parse.urlsplit(Path('/path/to/state/desk-url.txt').read_text().strip())
token = urllib.parse.parse_qs(url.fragment)['token'][0]
connection = http.client.HTTPConnection(url.netloc)
connection.request('POST', '/api', json.dumps({'op': 'snapshot'}), {
    'Authorization': 'Bearer ' + token, 'Content-Type': 'application/json',
})
response = connection.getresponse()
print(response.status, response.read().decode())
connection.close()
```

The response can contain private workspace data; do not publish it. All GET routes,
including former `/`, `/next`, script and style paths, return 404. Restart rotates
credentials. Member credentials are issued through owner-only `team_invite`;
there is no clickable invitation or sign-in page.

## Preview the chat UI

`apps/ui` holds a static chat client for this API. The desk does not serve it.
`node apps/ui/serve.mjs STATE_DIR [PORT]` serves its static files on loopback and
forwards `POST /api` to the running desk. It prints a private URL with the token.

Turns carry only reply text, so when a completed reply ends with a question and a
numbered list of two to six options, the client shows them as a dismissible card
above the box. In a private chat its owner answers; in a space any contributor
can, never a viewer, and the card looks past people's chatter to the latest agent
exchange. A pick is sent as an ordinary reply in that chat, starting with @Agent in
a space's main chat; it never approves anything.

Replies stay condensed. A running reply shows one "Working…" line instead of its
thinking, tool steps or streamed text. A pick shows as one ✓ line. A completed reply
that only acknowledges, such as "Got it" or "Sure, thanks", is not shown. A stopped
reply shows why it stopped, with its partial text folded behind a toggle. Stored
history keeps every turn in full.

The client uses `snapshot`, `sessions`, `conversation`, `session_new`,
`session_create`, `conversation_send` and `conversation_stop` for private chats,
and the space operations below for shared spaces.
For the owner, the model button in the chat header shows the configured plan and
uses `settings`, `settings_sign_in` and `settings_sign_out` to connect, reconnect
and disconnect it. The provider's redirect returns to this desk's computer, so
sign-in must finish in a browser there; from another computer use
`org-harness-local login`. A desk configured with an API key shows that setup owns
the key. The hosted Worker's device code and Claude code paste use the same
dialog; see [Configure a plan](CLOUDFLARE.md#configure-a-plan).

## Spaces

A space is a shared chat for colleagues, like a channel. Any active member creates
one with `space_create {name, goal}`; its owner or the organization owner adds or
removes people with `space_member {space, principal, role}`, where `role` is
`contributor`, `viewer` or `null`. Contributors post with `space_send {space,
request, text}`; every member reads with `space_messages {space, after}`, which
pages oldest first by `seq`. `snapshot` lists only the caller's spaces under `spaces`.

Messages are people talking to each other: an ordinary post runs no model and
starts no turn. Each post records its sender and rechecks current space and organization
membership, so removed or revoked members lose the history at once. A retry with
the same `request` and text returns the recorded message. A refused space operation
answers 409 without saying whether the space exists; only lost sign-in answers 401.
Private chats, memory and drafts stay in each member's own scope. The client follows
the open space every second and other spaces every few seconds by polling.

To try it with two people, the owner adds a member with `team_set` and issues
their link with `team_invite`, then each person opens the preview URL with their
own `#token=`.

### The agent in a space

A contributor's message that names `@agent` as a word asks the space's agent.
`space_messages` marks it `mention: true` and adds `reply`, shaped like a
conversation turn's `state`: `running` with `stage` and `partial`, `completed`
with `answer`, `interrupted` with `reason`, or `unavailable` when no agent took
it. Any contributor can stop a running reply with `space_stop {space, request}`.

The agent runs in the space's own session, created on the first mention, with
the space's account, organization memory and the space's notes, never a member's
private memory, preferences, transcripts or connectors. Its prompt holds the
colleagues' messages since its last reply. The harness records the sender of each
turn and rechecks, before every provider request and tool call, that the sender
is still an active member and a contributor of the open space; removing or
revoking them stops the reply. The desk runs one model turn at a time, so a
mention during another reply posts as `unavailable`; mention again to retry. An
interrupted reply stays visible and the next mention continues without replaying it.

It needs foreground chat enabled (`DESK_CHAT_AUTHORIZE` and a model) and shares
that process's turn budget. A picked suggestion sends `after` with the `seq` of the
message it answers; the post is refused only when a newer message has asked the
agent since, not when colleagues have kept talking.

## Workflows

The Workflows page (`apps/ui/workflows.js`) lists every trigger the desk runs for
the signed-in member: what starts it, what it does, its status, recent runs and
the controls it supports. The list comes from `crates/runtime/desk/src/workflows.rs`,
which reads each trigger's own store and schedules nothing itself.

| Operation | Who | Result |
| --- | --- | --- |
| `{"op":"workflows"}` | any member | `workflows` for this member, and `now_ms` |
| `{"op":"workflow_set","id","enabled","revision"}` | any member, own desk | the `change` reply; `revision` is the toggle's `control.revision` |

Each workflow has a `status` of `on`, `paused`, `off` (not started), `failing` or
`template`, and a `control`. Only `toggle` controls persist a change: learning
and follow-ups from imported sources, stored as the member's desk settings. A
stale revision is refused. The task worker and periodic memory review show
`launch`: the desk's start command decides them. Runs come from task attempts
(retained) and the latest source pass (latest only); the periodic reviewer keeps
no run history.

Ticket fixes, dependency advisories and CRM or BD intake are `template` entries.
No integration exists for them, so they have no control, never run and refuse
`workflow_set`.

## Activity

The Activity view (`activity.js`) shows the work agents started. It reads the
`activity` operation, which returns the caller's private tasks and the tasks of
each space they belong to now, grouped by place. Membership is rechecked on every
read, so a member removed from a space stops seeing its tasks and a revoked member
gets nothing. Each entry has the task's details, lifecycle state, latest run
receipt and `origin`: the session that recorded it with `create_task`, or null for
tasks recorded by hand, delegated by a host or recorded before origins were kept.
The view nests a task under its origin chat, or under the task whose own session
recorded it, and draws no other parent. It shows no transcripts or model reasoning
and is read-only. Open it from the rail, or from a chat or space header, which
filters it to that chat or space. A space task's origin opens the space's chat.

## Where the pieces live

The public `org-harness` facade re-exports the core domain, generic runtime and
nanocode integration and Claude compatibility layers described in [the crate layout](../crates/README.md).
Scoped tool implementations live in the generic runtime, not the backend or host.

- `org-harness::desk`: portable source records, incremental section extraction,
  learning proposals, attention/suppression lifecycle, pause settings, and scoped
  SQLite-compatible `Sql` persistence. Native and WASM compile from the same code.
- `desk::source_tools`: account/scope/session-bound, read-only search/read tools for
  native nanocode sessions. Source reads require the current revision. Search is
  literal and paginated. Bounds fail explicitly, never silently cut an excerpt.
- `organization`: persisted membership and project/organization grants, checked
  per operation. See [the sharing contract](ORGANIZATION-MEMORY.md).
- `memory`: canonical curated notes and idempotent mutation receipts. Learning
  promotes through this existing store, not a separate memory implementation.
- `actions`: canonical message drafts and action lifecycle. Local copy endorsements
  are separate from provider-bound send approvals. The desk cannot claim dispatch.
- `apps/local/src/desk`: native HTTP service, single owning command worker,
  recovery, timer polling, privacy policy, and filesystem bootstrap.
- `org-harness-desk` (`crates/runtime/desk`) owns the common `Team`, `Operation`,
  `Policy`, role/session binding and task commands. Native and WASM use this one
  implementation; it has no CRM, credential or network-hand dependency.
- `apps/local` is a library with a thin binary. Its compatibility
  `hosted::{Team, Operation, Policy}` exports remain available. The native `Team`
  adds a host adapter for CRM, hand transport and local reviewer recovery. Common
  Rust admission precedes host dispatch and rechecks exact scope before releasing
  results; membership changes revoke host attachments. A hostless controller
  refuses native effects. Conversation and provider settings remain host controls.


The desk's domain scheduler is not a replacement for nanocode's agent loop or
`TurnInbox`. Ordinary desk mode makes no model calls unless foreground chat is
separately authorized; `desk-auto` explicitly enables the narrow periodic reviewer.
The opt-in task worker uses native inbox admission, not a second inference loop,
and shares the desk's SQL owner. Foreground chat is a
separate opt-in using the same native operator inside the running desk. The
standalone opt-in local operator composes the same source tools with member-scoped
memory and actions. It uses an isolated code-mode
hand with bounded scratch computation, no host shell and no provider-send tools. It holds the same workspace lock;
the desk and operator cannot run concurrently. The operator can search authorized native history, but has no connected providers or hosted identity boundary. Optional capture records new explicit user prompts. A
separately authorized importer can copy retained foreground operator user prompts;
assistant replies and sessions from other applications are not imported.

The operator may propose a memory inference grounded in an exact excerpt
of a current imported document or explicitly captured user prompt. The API returns the excerpt and the model's
uncertainty separately; an authorized member must review and accept it. A member
with organization write access sees organization as the default audience, and can
select an authorized project or personal audience instead. Shared acceptance
requires separately written shareable evidence, uncertainty, and explicit review
of the exact text. The original import and private source identifiers are not
automatically copied. Personal inferences keep inference provenance; shared
inferences carry member-review attribution and an explicit model-inference label,
even if the reviewed document is identical to the evidence. They never silently replace an existing memory or become shared. An authorized member
may instead review a complete replacement targeting an existing memory revision; a
stale, forgotten or unauthorized target cannot be overwritten.
Repeated identical proposals keep the prior review state. Changing the source
invalidates the proposal until it is explicitly grounded against the new revision.
Pausing learning prevents model proposals as well as automatic excerpt indexing.

The first model inference or shared-learning acceptance upgrades that member's desk record from format 1 to 2. Captured user turns, periodic-review records and targeted updates use format 3. Retained-history import and per-session checkpoints use format 4. This version reads all four; older builds reject unsupported formats. Stop the process and back up the whole state directory before upgrading.

### Subscription diagnostics

Provider sign-in and status are usable independently of model startup; they do not
authorize inference, task execution or learning. ChatGPT Settings reports a missing
file as signed out, and malformed/unreadable storage as unavailable with
`account.signed_in: null` and a redacted `account.error` code/message. Clients must
not interpret an unavailable status as proof that no credential exists. Status reads never alter
storage, start login, refresh a token or enable inference. Inspect the configured
file before explicitly choosing recovery. Credential-free checks cover absent,
malformed, invalid-token, unreadable and synthetic valid storage; general connector
recovery remains [B12/B19](IDEAS.md#credential-diagnostic-boundary).

## Roles

A role is a name and operating instructions, stored per organization. A new desk
starts with `executive` and `business-development`, seeded from `packs/`. Every
role runs the same harness: tools, memory rules, review gates and task worker.

Only the owner adds or edits roles. Each save creates an immutable revision.
Sessions and tasks pin one revision in their context revision, `role.<revision>.<id>`.
An edit changes only new sessions and tasks. The host checks each pinned
binding against its stored revision and refuses any mismatch.

| Operation | Who | Result |
| --- | --- | --- |
| `{"op":"roles"}` | any member | latest revision of each role, and `editable` |
| `{"op":"role_read","id":"executive","revision":null}` | any member | one revision, latest when `null` |
| `{"op":"role_save","role":{"id","expected","name","instructions"}}` | owner | new revision; `expected` is `null` to create |

`session_new`, `session_review`, `session_create` and the task `create` command
take any stored role ID. Bindings from earlier builds (`desk-v1`, `desk-v2`,
`desk-v3`, `task-v1`) still resolve against the compiled packs. Catalogs, selected
procedures and preference pins retain their existing checks. Built-in roles are
seeded individually, so interrupted initialization never overwrites an edited role.

Role revisions store the role instructions, not the shared harness frame. Changing
that frame requires a new pin format and a verifier for the old format; editing
the compiled legacy packs would invalidate their old bindings. Hosted role
management is not exposed by the Cloudflare desk.

## Optional periodic reviewer

The operator and reviewer preserve the native SDK prompt and use its
native turn-start guard to load fresh workspace status and paginated memory-index
metadata. This includes the first configured page of each accessible memory
audience, even before the model chooses a memory search. Note bodies still require
tool reads. Snapshots remain in the native runtime history and are not imported as
user-authored learning sources. See [the prompt contract](PROMPTS.md).

The reviewer runs only when `desk-auto` is explicitly started with the provider,
member, request, per-process attempt, cadence, and authorization settings documented
in the README. It scans one member's current local sources, including new user prompts
captured with `OPERATOR_RECORD_USER_TURNS` and retained prompts copied by the separately
authorized history importer. New prompt capture occurs before dispatch even if the
foreground turn fails. Neither path includes assistant replies. Normal source/task
extraction skips captured turns. Removing a captured source is separate from deleting
retained runtime history.

The reviewer can read one bound source revision and authorized memory, and can
propose inferred additions or revision-bound full replacements. It cannot commit a
memory, act externally, or see another member's private desk. Source text is
untrusted. For captured turns with authenticated session provenance, the worker
can query nearby human and assistant context through nanocode's native history
interface. Only that exact source session/account is exposed, with current
membership and review checks before and after the query. The model is instructed
not to interpret assistant claims as human preferences. Unknown, missing or
truncated history remains a limitation; it is not an empty successful review.
This lookup does not copy assistant replies into new review sources or shared
memory. All memory changes require member approval and shared changes require
sanitized evidence. The Rust controller and request guard live in the foundation;
the local app supplies scheduling and transports, not a separate learning policy.

A running checkpoint is persisted before any model call. Completion is recorded only
when the source was read, the model explicitly reports whether it made proposal
calls, the turn finishes, and the source and learning state remain current. Zero
proposal calls are a model report, not proof of no useful signal. Errors, timeouts,
failed proposal tools, changed sources and pauses leave an incomplete or unconfirmed
checkpoint; they are not automatically replayed. The next desk startup marks a
leftover running checkpoint incomplete. The member can inspect proposals and
explicitly allow another attempt. Source revisions and user settings use optimistic
concurrency; a conflict cannot overwrite a newer edit. Running paid work may have
already completed or incurred cost even if a receipt could not be saved.

The worker requires a running process and has a configured maximum number of
attempts per process; its per-review request/token/byte/time limits are not a cost
cap. Pausing stops new reviews, source reads, proposals and completion, but an
already-running review may continue model and authorized memory calls within its
limits. Stop the process to halt it; already disclosed data cannot be recalled. It does not
scan connected apps, other applications' chats, or all organization members
automatically; it is not a Cloudflare deployment or a live-model quality evaluation.

## Retained foreground history

With `HISTORY_IMPORT_AUTHORIZE`, `scripts/history` lists recognized foreground
sessions for one active member, then copies one bounded page for a selected session
without model calls. With the separately enabled `AUTOREVIEW_IMPORT_HISTORY` option,
`desk-auto` cycles through those sessions, copying at most one page per review
interval before considering the next model review. This option also authorizes the
copied text to become eligible for the already authorized model reviewer. It stops
with the reviewer process or when its per-process review limit is exhausted.

The importer checks the session registry, the member's current exact scope and the
recognized foreground role/binding, reads only `operator-runtime`, and verifies each
page against the committed gate sequence. Only `prompt` inputs with the plain text
shape produced by the local operator become private sources. Incomplete projections
trigger bounded single-gate recovery: it checks the prompt identity and supported
same-gate chunk hashes and lengths before copying the full prompt. Unsupported or
unavailable content, corrupt chunks, configured-limit failures, unavailable gates,
and changed logs stop the page; no unread message is skipped. The atomic desk save
includes the copied sources and per-session gate checkpoint. On a lost save acknowledgment, inspect
the checkpoint; a later scan resumes from the persisted value. Already captured
prompts deduplicate by session, request ID and content. Deleting a source after its
checkpoint has passed does not rewind that checkpoint or delete the native log. If a
prompt is removed before its first history scan, a later authorized import can copy it.

If compaction retired gates that may precede the cursor, the checkpoint permanently
marks a possible gap. A caught-up checkpoint means only that currently available gates
were copied as of the displayed scan, not that all prior dialogue was retained or that
model review succeeded. The importer does not recover assistant replies or other
applications' history. The pinned SDK projection limits payload size. Direct recovery
can read supported inline content and plain chunks stored in the same gate, within the
configured page limits; older compressed chunks, references outside that gate and
missing content may still block later messages rather than being silently skipped.
Paused learning stops new captures. Membership is rechecked before
saving, but that check and the desk write are separate local operations; this is not a
hosted, transactional revocation guarantee. Page/response limits bound copied data,
not total SDK index I/O; the read is also subject to the configured request timeout.

## Durable behavior

The workspace record has a scope and optimistic revision. A stale edit fails
rather than overwriting another edit. Read current state before resubmitting;
clients must retain unresolved intent rather than guessing that a failed response
means no mutation occurred. The service serializes host commands through
an owning task. SQLite runs blocking work on its SDK worker; an exclusive
connection protects the database, and a nonblocking OS file lock rejects a second
desk process promptly. The OS releases ownership on process exit/crash; the lock
file is not a stale PID lease and must not be deleted while the desk runs.

An import is durable before its automatic source pass. If extraction or recovery
fails, the import remains and the API reports the background error; a later pass can
retry. Failed passes do not advance the completed source-revision anchor. Paused
phases are recorded as paused, not successfully checked. Startup exposes a
recoverable pass failure instead of preventing API access.

Learning candidate identities include source ID, heading and exact section text.
Unchanged candidates retain their accepted/dismissed state. Changed content gets
a new proposal; superseded proposals remain inspectable, but cannot be accepted.
Acceptance first stores the exact pending memory mutation, then commits it with a
stable request ID, then records its receipt. Restart can finish either side of
that handoff. A lost acknowledgment does not repeat or resurrect the mutation.
A memory conflict is blocked for review; a targeted correction only replaces the explicitly reviewed current revision.
Personally accepted references use `SourceObservation`; human-edited excerpts use
`Inference` with explicit uncertainty. Private edits are user statements; shared
acceptances and edits record the reviewing member, shareable evidence, and uncertainty.
No model proposal automatically changes preferences or publishes to shared memory.

Open-task identities include source and exact task text. Unrelated edits do not
resurface a dismissed task. A task removed/checked in a newer source is withdrawn;
if explicitly unchecked again, it resurfaces. A changed task text is a new item.
The task grammar accepts `- [ ] `, `* [ ] ` and `+ [ ] ` with up to three
leading spaces, outside backtick/tilde fences. It is not a full Markdown parser.
There is no semantic task equivalence claim, deadline inference, or cross-source
entity merge. Repeated identical task lines in one source collapse to one item.

Reminders and snooze deadlines are absolute instants supplied by the caller.
No timezone/recurrence inference
or OS notification is involved. While paused, no proactive items appear; resuming
shows currently due work once, not one duplicate per missed poll. The desk must
be running; it cannot wake the computer. There is no Cloudflare deployment here.

Draft preparation and edits use canonical actions. Preparing a draft from an
attention item uses one stable action ID and links its canonical task; subsequent
passes show the existing draft, not another proposal. Reviewing the copy does not
resolve the open loop: completion remains an explicit user decision. A copy endorsement binds the
action revision and payload digest. It does not change `PendingReview` to
provider-authorized `Approved`. The stored copy endorsement remains distinct from send approval.
Connecting a real provider later requires current account authority and fresh
send review; local copy endorsements must never be converted implicitly.

## Local privacy and security

The service binds `127.0.0.1`, validates Host/Origin/Fetch Metadata, and requires a
fresh per-process bearer token for every data/API request. The connection descriptor carries
the token in its fragment; clients extract it and send a bearer header.
`desk-url.txt` is a convenience for the local owner. Keep both private. Restart
rotates the token; reread the descriptor. No CORS access is granted.

No static assets are served and API paths do not map to files.
All mutations are JSON POSTs with authentication. Edits use expected
revisions; no unauthenticated GET can write. Response caching is disabled.
Request bodies, result bytes, connections and request time are bounded by host
policy. If a client disconnects after submitting a write, the worker can still
commit it: reload canonical state before retrying, do not assume failure means
no effect. The API exposes an error rather than silently truncating large state.

This is a local multi-member preview, not remote authentication or a sandbox
against the host operator or other processes running as your OS user. SQLite/imports are unencrypted at rest. Use local disk protection
and restrict the state directory. Exported JSON contains private local data. Never publish the state directory, access URL or exports.

Forgetting removes the canonical memory body; it does **not** erase source
imports, learning excerpts, native session snapshots/history, exports or backups.
Removing a source removes its proposals and attention items, not already accepted
memories. Delete each retained surface
you intend to remove. An already accepted-and-forgotten candidate is not promoted
again by an unchanged import.

## Host policy and limits

The first run writes `desk-config.json`. Stop the service before editing it.
It contains the trusted local scope and these explicit default host policies:

| Setting | Default | Meaning |
| --- | ---: | --- |
| `port` | 0 | OS-selected loopback port; set a fixed port if preferred |
| `request_bytes` | 2097152 | Maximum JSON request bytes, including escaping/metadata |
| `workspace_bytes` | 16777216 | Maximum serialized desk/directory record and API result bytes |
| `memory_page_items` | 100 | Maximum entries per memory/search page |
| `request_timeout_ms` | 30000 | Header/body/response connection deadline |
| `sweep_interval_ms` | 15000 | Background recovery/source-pass polling interval |
| `connections` | 32 | Concurrent local connections and worker queue capacity |

These are configurable application policies, not protocol guarantees or benchmark
claims. Sources/candidates/attention are currently
one bounded scope record; the snapshot loads all actions in that scope. This is
for a local desk, not an unbounded organization-scale database. Remove obsolete
imports or deliberately raise policy when a bound is reached; nothing is silently
dropped. Memory search is paginated. Workspace JSON export reads sequentially and
is labelled non-atomic; it is not a transactional backup or migration importer.

## Verification

`scripts/check` runs the Rust checks, native/WASM compile,
real localhost API/restart acceptance (`scripts/check-desk`, `scripts/check-team`), and the existing
scripted native-runtime integration scenarios. `check-desk` uses isolated local
state and no credentials. These checks do not prove model quality or end-to-end
effectiveness; presentation acceptance belongs to a separate UI project.

## Task controls

The task API records work, answers durable questions, edits one-shot external
waits and reviews outcomes. Task data remains private to the authenticated member.
The ordinary server's sweep admits due work but never invokes a task model.
An explicitly authorized task-worker mode executes queued work for one selected
member, while the HTTP desk stays usable. Questions and outcomes remain human
decisions; no sender or model acceptance tool is added.

`tasks` API operations wrap the same typed command interface as `scripts/task`.
They derive identity from the authenticated member. The selected automatic worker
exclusively owns its member's native inbox: manual `tick`/`admit` calls reject while
it is enabled. Other task changes remain available. Snapshots include scoped
`task_attempts` and member-filtered `task_worker` status and process budgets.
Stop the desk before the optional standalone `scripts/task-run` command.

See [Attached tasks](TASKS.md) for lifecycle and recovery boundaries.

## Conversation recall

The foreground operator can query retained native conversation history through
`log_query`. Visibility stays within its member, project and bound account.
It can recall an earlier decision in a new session without pooling colleagues'
private conversations. The operator prints this disclosure before dispatch.

Recalled text can reach the model under the existing workspace-data authorization.
Recall neither enables automatic review nor stores a shared memory. Result limits
and native retention can leave incomplete history. Treat earlier requests and
assistant statements as historical evidence, not renewed approval or current truth.

## Deliverables

The artifact API stores private text, Markdown, CSV and JSON files.
It supports exact-revision reads and edits of current or older versions.
The operator and task worker use the same Rust store through native tools.

File creation does not grant approval, publish memory or trigger learning.
See [deliverables](DELIVERABLES.md) for authorization, storage and recovery behavior.

## Planning and durable delegation

The `morning` and `tasks` API commands retain personal planning and durable intake.
They do not enable a model, task worker, connected account, send or publication.

The morning flow records personal goals and local-date plans. Rust ranks current
scoped tasks, drafts and attention; these are current-status suggestions, not an
overnight activity report. Typed text is checked for required content and a
500-byte text limit, not English wording, semantic quality or feasibility. Plans
use revision checks. Changed suggestion revisions require a fresh read. Planning
does not approve the suggested actions or start tasks. Records are scoped to the
organization and person across projects, bounded by host storage policy; older
plans are not silently removed. No automatic retention job is installed.

Quick delegation explicitly queues an Executive task. Rust atomically records its
original intent, pinned session and one start event. Identical retries read the
canonical task, even after completion or cancellation; changed payloads under the
same ID are rejected. A configured, separately authorized worker may then execute
it through nanocode. External effects and memory publication still require review.

A caller must retain unresolved delegation IDs. After a lost response, read the
same task ID; never silently create replacement work or replay uncertain tool
execution. An explicit same-ID retry recovers the original intake receipt.
Unavailable execution and unknown outcomes remain distinguishable in canonical
state. Shared-space planning and hosted planning transport are not installed.
