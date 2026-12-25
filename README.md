# Organizational harness

A Rust-first organizational harness above nanocode: shared memory, scoped private
history, learning, task continuity, attention and approval-aware native loops.
The foundation is portable across hosts and enabled backends. Business workflows
and connectors are optional adapters, not requirements of the core.

See [the foundation contract](docs/FOUNDATION.md) for crate boundaries and reusable
ephemeral evidence processing. The local multiplayer desk and hosted conversation
desk are example hosts. This is not yet a proven end-to-end replacement or a claim
of identical model effectiveness.

See the maintained [capability ledger](docs/IDEAS.md) for behavior,
ownership, checked behavior, remaining gaps and implementation order.
[Backend policy](docs/BACKENDS.md) describes the provider-neutral Rust layer and
supported credential routes, setup errors and verification limits.
[Catalog admission](docs/CATALOG.md) covers procedure discovery, exact account/tool
context and reviewed configuration refresh.

The operator, periodic reviewer and task worker support Claude, Codex, Antigravity and Pi through native Rust loops.
Setup rejects unsupported backend capabilities and credential routes rather than dropping policy hooks.
See [backend setup](docs/BACKENDS.md#local-setup), including existing ChatGPT subscription authentication.

## Use the local desk

After bootstrap (below), run:

```sh
scripts/desk
# Or choose a dedicated, persistent state directory:
scripts/desk /path/to/your/desk-state
```

Open the private localhost URL printed by the process. This is an interactive
application, not the synthetic operator demo. It starts empty and accepts your
own text/Markdown files or pasted notes. Use the same directory on later runs.
Do not use your repository or home directory as the state directory.

1. **Sources:** import notes or text exports. Read or update the exact stored
   document. Updates retain the source identity; importing again creates another
   source. Binary files, PDFs and connected accounts are not supported here.
2. **Learning:** each nonempty Markdown heading section (or a whole plain-text
   note) becomes a source-attributed reference proposal. Review/edit/accept it
   into authorized organization, project or personal memory, or dismiss it.
   Organization is the default when you can contribute there. Unchanged sections
   are not proposed again. A model proposal can instead target an existing note;
   you review the old and new text and the exact base revision before replacement.
3. **Memory:** teach preferences/corrections/procedures directly; search, read,
   edit, and forget canonical notes. A new reference never silently overwrites a preference.
   Personal, project and organization tabs have explicit read/write permissions.
   “Share reviewed copy” publishes only the text and evidence you approve; raw
   imports, private provenance and personal preferences are not automatically shared.
   These are the same scoped memory primitives available to nanocode sessions.
4. **Attention:** unchecked Markdown tasks become open loops. Add explicit due
   reminders; mark done, dismiss, snooze to a chosen time, or reopen. Snoozed and
   scheduled items become visible when due while the process is running. Code
   fences, quoted tasks and checked boxes are not treated as open tasks.
5. **Review:** prepare/edit drafts, approve their exact copy, dismiss, and export
   text. An edit invalidates the copy review. **Copy approval is not send authority.**
   Sending is intentionally unavailable; no mock provider is used by the desk.
6. **Controls:** pause learning and attention independently. Pauses survive
   imports and restarts. Export sources, current active memories and actions as
   JSON. For an exact backup, stop the process and copy its whole state directory.
7. **Team (owner):** add members with a project and separate project/organization
   read or write access. Issue a private member URL and open it in a separate browser
   profile. Each member has their own sources, learning, attention and drafts, plus
   the shared knowledge they can access. Revoke or change membership immediately;
   prior links stop working. Restart rotates all links; issue fresh member links.

This is a **local collaboration preview**, not hosted organization authentication.
Member URLs are bearer credentials usable on this machine. The owner can issue
member links; the host operator can read the database. Do not expose the loopback
server to a network. See [membership and sharing](docs/ORGANIZATION-MEMORY.md).

The normal desk performs **deterministic local extraction**, not model synthesis: no inferred
facts/deadlines, semantic consolidation, autonomous drafting, or claimed understanding.
Task detection surfaces explicit source tasks, not all business obligations. The
source pass reports only imported-document coverage, never live-account coverage.
The latest completed source pass is retained; idle polls are not new coverage.

An experimental **Today** dashboard is available at `/next` on the same private
loopback desk. It adds personal planning and explicit, recoverable task delegation;
the classic desk remains the approval and recovery interface.

See [the local desk contract](docs/LOCAL-DESK.md) for recovery, privacy and host policy.

## Source-to-CRM notes

The **CRM** page and native operator can prepare an evidence-backed addition to
an existing company's relationship notes. Rust reads the selected procedure and
memory, checks the provider schema and complete list membership, preserves existing
notes, and requires exact human approval through the designated writer.
Readback verifies the intended field; uncertain writes never replay.

This bounded workflow accepts imported snapshots and optional live visible-message
metadata from an existing authenticated Tellatio reader. The desk can collect and
inspect private receipts; no message bodies reach storage, model history or shared
memory. Optional ephemeral summaries and confirmed available-chat-day plan handoff are described below; complete account coverage and live acceptance remain open.
It is disabled until a host explicitly configures a reviewed connector route.
See [CRM setup, private context import and recovery](docs/CRM.md).

## Computation

The local operator and task worker can transform authorized data using `workbench_run`.
It assembles nanocode’s Rust virtual filesystem, bounded shell and authenticated hand transport.
Scratch files exist only for one call. Returned files can become private Deliverables through `artifacts_write`.
No host files, credentials, network access or external programs are available.
See [workbench](docs/WORKBENCH.md) for limits, supported tools and cloud boundaries.

## Deliverables

The **Deliverables** page holds private reports, plans, Markdown documents, CSVs and JSON files.
An enabled operator or task worker can save a concrete work product instead of leaving only prose in chat.
Open it to inspect evidence and uncertainty, edit the current revision, or download a saved version.

Files retain exact revisions and remain separate from shared memory, message approval and task acceptance.
Previews never execute HTML or Markdown.
See [deliverables](docs/DELIVERABLES.md) for scope, budgets and recovery boundaries.

## Attached tasks

The desk's **Tasks** page records work, durable questions, one-shot external waits
and reviewable outcomes. Recording alone starts no model. Answers resume the same
task and session through nanocode's durable inbox.

`scripts/desk-tasks` keeps the desk open while an explicitly authorized, bounded
worker executes queued tasks, resumes answers and runs due follow-ups through the
same native inbox/session. `scripts/desk-auto-tasks` also enables separately
authorized periodic memory review. Ordinary `scripts/desk` makes no model calls unless foreground chat is separately authorized.
The separate `scripts/task-run` command remains available for one foreground turn.

See [Attached tasks](docs/TASKS.md) for commands, privacy and recovery boundaries.

## Preferences and private sessions

Open **Sessions** in the desk to review your personal preference notes, see
which foreground sessions have drifted, and create a separate session. The Rust
host reviews exact note revisions and rejects a changed profile at confirmation.
A lost response can be reconciled by reloading Sessions or retrying the same
session ID and digest; it does not create a second session.

**Review replacement** preserves the old binding and starts a separate conversation.
It does not copy transcripts, task identity, approvals, connected hands or credentials.
Shared organizational memory remains available through authorized memory tools;
personal preferences are never published to the organization automatically.
Changed, forgotten and newly added preferences appear as drift. Existing sessions
retain their pinned text, while turn context warns about stale or forgotten notes.
This cannot erase text already retained in private history or at a model provider.
Legacy sessions without a complete preference snapshot are labeled explicitly.
Older builds cannot read the new profile-bearing bindings; retain a workspace
backup before upgrading if you need to return to an older application version.

Creation makes no model call. **Open conversation** starts or continues the session
inside the running desk through the existing Rust operator. New desk sessions use
host-issued UUIDv7 identifiers, including when the selected backend is Codex.
First launch is claimed once. Missing native state never authorizes replay.
Resume requires the original backend/model; mismatches fail before admission.
The standalone CLI remains available after stopping the desk.

## Hosted conversations

The Cloudflare adapter now provides a text chat UI backed by nanocode's Rust loop.
It supports authenticated private-session access, polled progress, stop, durable input
receipts and explicit continuation after interruption. Shared memory and approvals
retain their Rust boundaries; a conversation is not published as organizational memory.

Compose `Chat.create` in a private session Durable Object and mount `Desk.create`
behind the host's verified authenticator. See [host integration](docs/CLOUDFLARE.md#hosted-conversation-desk).
The repository supplies the adapter and UI, not a deployed login service. A separate
hosted memory-review page supports edits and approved corrections. Reviewed session
creation/rebinding, unified chat/task/action review, exact human answers, attachments
and pagination remain incomplete. Shared-space Rust contracts exist, but hosted
space admission remains explicitly disabled; member-private desks with shared
knowledge are not shared conversations. See the
[open foundation gates](docs/IDEAS.md#current-open-foundation-gates).

## Desk conversations

Configure the existing `OPERATOR_*` backend, authorization and per-turn limits
as described below. Then explicitly enable foreground access for one member:

```sh
export DESK_CHAT_AUTHORIZE=workspace-data-to-openai # Codex/Pi; anthropic for Claude, google for Antigravity
export DESK_CHAT_MEMBER=owner
export DESK_CHAT_MAX_TURNS_PER_PROCESS=20
scripts/desk-chat output/desk
```

The value `20` is an example caller budget, not a built-in allowance.
With these variables set, `scripts/desk`, `scripts/desk-tasks`, and the automatic
review desks can also enable chat. Task execution and memory review still need
their own authorization. Credentials stay in the host, never in the browser.

Open **Sessions**, review a new session, then **Open conversation**. The desk
shows assistant text, tool/compaction status, completion receipts and a stop button.
Progress uses authenticated polling, not a separate browser inference loop.
Each input and request ID are persisted privately before dispatch. Retrying that
ID cannot execute another turn. Concurrent foreground submissions are rejected.

A stopped, failed or interrupted turn never retries automatically. Review existing
work and explicitly acknowledge the interruption before sending a new message.
Stopping cannot undo tool effects. A host restart preserves receipts and marks
unfinished work uncertain when opened. Missing native state requires a new session.

Desk receipts include only messages submitted here and their public assistant text.
Native history still owns the full conversation and tool record, including CLI turns.
Chat does not capture prompts for learning review, publish transcripts, approve drafts,
or attach hands. Explicitly enabled history review remains a separate workflow.
The configured workspace byte budget bounds each conversation receipt log; overflow
fails explicitly. Conversation pagination, file attachments and unified hosted
session/task/action controls remain open; hosted text chat itself is available.

## Opt-in foreground operator

The local desk can also be used with a real foreground turn through any supported backend.
The operator reads the same member's imported documents and authorized memories,
and can prepare drafts and grounded memory proposals that appear in the desk.
It can also inspect canonical tasks across sessions, record a source-grounded
follow-up for explicit user start, and revise or withdraw the same unstarted task.
Recording never starts paid execution or approves an external action.
Model-proposed observations show their exact source excerpt and uncertainty;
they become memory only after member review. A contributor can explicitly publish
the reviewed text as organization-wide knowledge, or choose a narrower audience.
Raw sources and private source identifiers are not automatically shared. An existing
memory is replaced only after a member reviews the complete new text, has write access
to its audience, and the original revision remains current. An unchanged dismissed proposal is
not re-opened. The operator searches organization memory by default; it can also
search authorized project and personal memory explicitly. Reads show observation
age separately from note-save age and preserve unknown provenance and inference
uncertainty; a recent review does not make an old fact current.
Its tool-aware workflow directs investigation before drafting, same-ID draft
revision, explicit withdrawal, evidence-backed handoff and source-grounded
learning proposals. A proposal still requires human review before memory changes.
The operator is **not** a complete autonomous executive assistant: there are no connected accounts, provider sends, host shell, browser,
connected-app learning or full conversation-history review. A private Cloudflare
adapter exists and passes local workerd checks, but is not deployed. A separate opt-in importer can review retained foreground user prompts as described below; it does not import assistant replies or lost history. A bounded live Codex subscription check verified draft persistence, restart and a memory-driven revision. This does not establish general model quality.

1. Create the local desk first, import documents and review or teach memory.
   Stop the desk before starting the operator; both take the same workspace lock.
2. Configure a provider key locally, explicitly authorize disclosure of the
   prompt and accessed workspace information to that provider, and set every limit.
   This example selects Claude; see [backend setup](docs/BACKENDS.md#local-setup) for other routes:

   ```sh
   export OPERATOR_BACKEND=claude
   export ANTHROPIC_API_KEY='your-key'
   export OPERATOR_AUTHORIZE=workspace-data-to-anthropic
   export OPERATOR_MODEL='your-supported-claude-model'
   export OPERATOR_MAX_REQUESTS='your-positive-request-limit'
   export OPERATOR_MAX_OUTPUT_TOKENS='your-positive-per-request-token-limit'
   export OPERATOR_MAX_REQUEST_BYTES='your-positive-per-request-byte-limit'
   export OPERATOR_TIMEOUT_MS='your-positive-total-timeout-in-milliseconds'
   ```

   These limits are **not a dollar cap**. The model, exact output limit, endpoint,
   request bytes and request count are checked before each dispatch. Supply keys via
   the environment, not a workspace document. Provider requests can incur cost. Unset the
   authorization and key when finished.

   To avoid exporting these each time, run `scripts/setup`. It asks for the backend,
   key or subscription sign-in, and limits, then writes `.env` and runs preflight.
   Alternatively, run `cp .env.example .env` and edit `.env`.
   It is gitignored, so it can hold your key. `scripts/operator`, `task-run` and the
   `desk*` scripts load it; variables already in your shell take precedence. The file
   cannot set `*_AUTHORIZE`, `OPERATOR_RECORD_USER_TURNS` or `AUTOREVIEW_IMPORT_HISTORY`.
   Pass those per run, for example
   `OPERATOR_AUTHORIZE=workspace-data-to-anthropic scripts/operator ...`.
3. Start a new session. The member must already be active in the desk; the local
   machine's operator can choose any member, so this is **not hosted member
   authentication**. Roles are organization data: every desk starts with `executive` and
   `business-development`, and the owner can add or edit roles on the desk's **Roles** page:

   ```sh
   printf '%s' 'Review the imported notes and prepare a follow-up draft.' | \
     scripts/operator /path/to/your/desk-state owner new executive
   ```

   The session ID is printed before the first model request. To continue, replace
   `new` with that ID and keep the same role. Session history is retained; memory
   tools read current permitted notes, not a silently updated prompt snapshot.
   Every admitted turn also includes fresh workspace status, membership revision,
   host observation time, bound-account action metadata across the member's
   sessions and tasks, and the first configured page of each currently authorized
   organization/project/personal memory index. Titles and summaries are untrusted
   discovery hints, not note bodies or new instructions. Further pages and relevant
   bodies require tool reads. These snapshots and accessed tool results remain in
   runtime history. See [prompt lifetimes](docs/PROMPTS.md).
   Action metadata omits draft bodies and does not authorize an edit or send.
   Read the canonical record before revising or withdrawing it. New sessions pin the
   role's latest revision (`role.<revision>.<id>`) and a preference snapshot. Existing
   `desk-v1`, `desk-v2` and `desk-v3` sessions keep their original pinned policy.
   To additionally retain **new explicit user prompts** as private review sources,
   set `OPERATOR_RECORD_USER_TURNS=review-explicit-user-prompts` before the operator.
   Each prompt is captured before dispatch even if the turn later fails; paused
   learning skips capture. Captures contain neither prior history nor assistant replies,
   and an isolated prompt can lack crucial context. Unset this variable to stop capture.
   A separately enabled automatic reviewer may later transmit these sources to its explicitly authorized provider.
4. Reopen the desk to inspect and edit the prepared draft. An approval of local
   copy is not authority to send. No provider-send operation is available. If a
   request fails or times out, inspect drafts and the session before repeating;
   a failure does not prove no local draft was created.

Model inferences/shared-learning writes use desk format 2. Captured user prompts,
model-review checkpoints, and corrections targeting an existing memory use format 3.
Importing retained operator history upgrades the member's record to format 4.
Older builds reject newer records. Stop the desk and
back up the **whole state directory** before upgrading; do not open upgraded state
with an older binary. Source changes invalidate proposals until grounded again.

Only the explicit `operator`, `task-run`, `desk-auto`, `desk-tasks` and
`desk-auto-tasks` commands use model configuration.
`scripts/desk` and normal checks do not make model requests, even if a key is present. The normal integration checks use scripted transports; the bounded live Codex check
is described in [backend acceptance limits](docs/BACKENDS.md#acceptance-limits).
See [the desk contract](docs/LOCAL-DESK.md) for isolation and retention limits.

## Opt-in periodic memory review

`scripts/desk-auto /path/to/your/desk-state` starts the same interactive local
application **and**, for one explicitly selected member, a periodic nanocode
memory-review worker. The worker reads that member's imported documents and any
explicitly captured or imported user prompts; it can search memory that
member is currently authorized to read. For captured turns, it can retrieve nearby
human/assistant context from only that authenticated source session using native
history queries. It proposes evidence-linked additions or
complete replacements of existing notes, but cannot write canonical memory, prepare
actions, send messages, or access connected accounts. A member must inspect and
approve every proposal, including its audience, before it becomes memory.

Before starting it, configure the operator model variables above plus all of:

```sh
export AUTOREVIEW_AUTHORIZE=periodic-workspace-data-to-anthropic
export AUTOREVIEW_MEMBER='an-active-member-id'
export AUTOREVIEW_INTERVAL_MS='positive-milliseconds-between-attempts'
export AUTOREVIEW_RECHECK_MS='positive-milliseconds-before-revisiting-an-unchanged-source'
export AUTOREVIEW_MAX_REVIEWS_PER_PROCESS='positive-maximum-review-attempts'
scripts/desk-auto /path/to/your/desk-state
```

To also import that member's **retained foreground operator prompts** automatically,
set `AUTOREVIEW_IMPORT_HISTORY=retained-member-operator-prompts` before starting
`desk-auto`. This is a separate opt-in: old prompts that were not captured for learning
may be copied into the member's private desk and subsequently sent to the explicitly authorized provider. The
worker imports at most one bounded page per review interval and stops when the worker's
process review limit is reached. Unset the variable and restart the process to stop further history imports.

This explicitly authorizes paid recurring calls and disclosure of selected sources
and accessible memories to the selected provider. Use the matching authorization suffix
from [backend setup](docs/BACKENDS.md#local-setup). The operator request, output, byte and timeout
limits apply **per review**, and `AUTOREVIEW_MAX_REVIEWS_PER_PROCESS` limits review
attempts until the process stops. None of these is a dollar cap. Unset authorization
and the key when finished. Use plain `scripts/desk` to reopen without model requests.
The desk and foreground operator cannot hold the workspace lock at the same time.

Each attempt is durably marked running before dispatch. The worker reads one exact
source revision, checks authorized memory, and records completion only after the
source was read, the model explicitly finished, and the runtime completed cleanly.
A completed zero-proposal review means **the model reported no durable signal**,
not that none exists. A failed, interrupted, paused or stale-source review does not
advance coverage or repeat automatically. On restart, unfinished attempts become
incomplete; inspect any proposals in Learning and explicitly allow a retry. A retry
may cost money and the earlier attempt may already have created proposals. An enabled
worker may revisit unchanged sources after the configured recheck period, and always
prefers new/revised sources first. Pause learning to prevent new reviews and proposals.
A review already in progress may continue model and memory calls within its authorized
limits; stop the process to halt it. Already disclosed data cannot be recalled. The
worker does not wake the machine or run in Cloudflare.

Coverage is deliberately limited: local imports and opt-in single user messages,
including retained messages from recognized foreground operator sessions when history
import is enabled. It excludes assistant responses, other chat applications,
connected apps, and other members' private sources. Compacted-away or unreadable
history is not reconstructed. When projection is incomplete, the importer attempts
bounded recovery of supported same-gate prompt data; a prompt it cannot recover blocks
that session's next page rather than being silently skipped. Shared memory is the default search audience, but
personal messages and source identifiers never become shared automatically. The
local collaboration preview is not production identity isolation. The periodic reviewer has not been live-validated; its checks use scripted provider transports.

## Import retained operator history without model calls

The history importer is local and optional. It copies only plain user prompts from
recognized sessions created by this harness's foreground operator, under the selected
active member's current scope. It does not read a single-user design’s historical data, assistant
answers, other nanocode applications' sessions, or connected apps. The model reviewer
can later transmit the copied prompts if you separately run the authorized `desk-auto`
mode. A prompt may lack the conversation context needed to interpret it safely.

Stop the desk and foreground operator, back up the whole state directory, and run:

```sh
export HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review
scripts/history /path/to/your/desk-state your-member-id
# Choose a listed session, then import one bounded page:
scripts/history /path/to/your/desk-state your-member-id SESSION_ID
unset HISTORY_IMPORT_AUTHORIZE
```

The first command lists recognized session IDs, not conversation text. Repeat the
second while `more_available` is true. The returned checkpoint is a local read/copy
receipt, **not** a model review or proof that every historical event survived. The
Learning screen shows the retained-log checkpoint and any possible compaction gap.
Each page checks projected prompt rows against committed gates, or verifies complete
prompt data directly from one gate when projection is incomplete, and saves the messages
and cursor together. An unavailable, unsupported, corrupt, or oversized prompt stops
the page without silently advancing past it. Imported prompts that were
already captured are not duplicated; removing one after its checkpoint has passed does
not rewind the checkpoint. A prompt removed before its first history scan can be copied
by a later authorized import. Learning must be enabled, and member access is rechecked
before the local write; this is not transactional hosted revocation.

There is no hosted user authentication: the operator of this local machine can choose
any active member. History sources, logs, accepted memories, exports, and backups are
separate retained copies. Removing a source does not delete the original runtime log or
an accepted memory. Direct recovery handles supported inline prompts and plain chunk
rows found in the same gate, within the configured limits. Older compressed chunks,
references outside the gate, retired rows, and other unsupported shapes may still block
a page. Increasing a limit cannot restore unavailable data. These commands make no
model requests.

## Run

Install Rust 1.97.1 with rustfmt, clippy, and the `wasm32-unknown-unknown` target.
The check suite also uses Python 3 and Node.js; the built desk does not need them.
Then acquire the pinned SDK and locked dependencies separately from offline builds:

```sh
scripts/bootstrap /path/to/existing/nanocode
scripts/demo output/demo
scripts/memory-demo output/memory-demo
scripts/operator-demo output/operator-demo
```

Without an argument, bootstrap clones the SDK from its GitHub repository.
It then applies the nanocode patches carried in [`patches/nanocode`](patches/nanocode/README.md).
The demo directory must not exist. Use a new directory for another run.

The demo starts a real nanocode Claude runtime with scripted model responses.
It calls the organizational context tool through a loopback Code Mode hand.
The hand reads a fixed synthetic source fixture. A second process reopens the durable session.

It checks that the previous observations remain available and a different principal
cannot load the organizational binding. In-process duplicate requests reuse their
result. After restart, this pinned SDK rejects a completed request ID as already
finished rather than returning its old result. The demo checks that rejection
dispatches no model request or hand read; it does not retry with a new ID.
No provider credentials, model spending, messages, or provider writes are involved.

The final text is scripted. It is not evidence of model quality or autonomous decision-making.
`start.json` and `resume.json` contain measured request counts, hand reads, and verification flags.
SQLite files hold actual runtime state and organizational session bindings.

The memory demo starts from an old synthetic preference. An exact user-authorized
correction is persisted and read back through real nanocode tools. A second
process creates a new task under a business-development pack, selects revision 2,
and reads the current synthetic source. The transport asserts that the actual
model request contains the correction and selected procedure, not the old preference.
`memory-learn.json` and `memory-recall.json` record the observations. These are
scripted integration checks, not evidence that a live model chooses the right memory.

The operator demo runs eight separate child processes. It saves a correction,
starts a fresh task, reads two source pages, prepares a draft, and applies a
synthetic reviewer's edit. A mock provider accepts once, then loses its response.
The next process reconciles and checks the exact payload without resending.
Later processes queue action events into nanocode's SQL `SessionLog`, exit before
acknowledging the outbox, redeliver, and continue the originating session through
native `TurnInbox`. Another restart verifies terminal turns are not requeued.
Finally the demo queries the native historical correction and checks scope isolation.

`review.html` is a read-only preview, not a messaging application. The JSON reports
beside it hold the measured assertions. The reviewer, source, provider, and model
decisions are synthetic; the runtime, tools, SQL transactions, hand socket, queue,
and process restarts are real. Nothing is sent to an external account.

## Opt-in live-model memory check

`scripts/live-memory NEW_OUTPUT_DIRECTORY` runs the two memory phases against
Anthropic instead of scripted responses. It uses a new isolated store, synthetic
preferences and source records, and no provider-send or approval tool. It is not
included in `scripts/check` and has not been live-validated. Normal demos never
switch to live inference merely because an API key exists.

Configure `ANTHROPIC_API_KEY` locally, not in chat or source control. Every policy
below must be chosen explicitly; the live command has no spending defaults:

| Environment variable | Required policy |
|---|---|
| `LIVE_AUTHORIZE` | Exactly `synthetic-memory`, acknowledging paid requests and transmission of the synthetic scenario |
| `LIVE_MODEL` | A Claude model supported by the pinned SDK and your API account |
| `LIVE_MAX_REQUESTS_PER_PHASE` | Positive HTTP model-request dispatch limit, separately for each of the two processes |
| `LIVE_MAX_OUTPUT_TOKENS` | Positive per-request output-token limit |
| `LIVE_MAX_REQUEST_BYTES` | Positive per-request uncompressed JSON byte limit |
| `LIVE_TIMEOUT_MS` | Positive wall-clock limit for each phase |
| `LIVE_FRAME_BYTES` | Positive local tool-frame byte limit |

`target/debug/org-harness-local --live-preflight` validates configuration and
prints only non-secret policy, without making requests. The live transport checks
the fixed Anthropic Messages URL and the exact outgoing output-token setting,
and counts dispatched requests even when they fail. **These are resource limits,
not a dollar cap.** Confirm pricing/account limits separately before authorizing a run.

The live scenario requires a persisted correction and a single unsent proposal for
the actual synthetic source record. It records all attempted phases, including
failures; a failed phase stops the run rather than retrying until it passes. A new
run uses a new directory. Inspect the actual response and `action-prepared.json`
for usefulness, tone, grounding, and whether the model used memory appropriately.
Mechanical success is not a semantic quality score or a reference comparison.

`compose_claude_configured` exposes caller model, thinking, and optional output-token
limits while retaining the original composition APIs. The portable library makes
no credential or network-transport choices for its host.

## Memory contracts

- Personal memory is organization/principal scoped and can span that principal's projects.
- Project and organization memory require explicit host-issued read/write grants.
- Markdown is stored verbatim, including absent types, unknown frontmatter, and links.
- The searchable index is derived from the same canonical rows, so note/index writes cannot diverge.
- Every edit names its expected revision and stable request ID. Conflicts are visible.
- Retries return a durable receipt; reusing a request ID for another edit is rejected.
- Forgetting leaves a content-free tombstone. Stale writes and old retries cannot resurrect it.
- Receipts retain digests, not old note bodies. Existing session snapshots, transcripts,
  backups, and external exports have separate retention; forgetting is not retroactive erasure of those.
- Search is literal title/summary matching with explicit pagination. Oversized results
  fail rather than silently dropping entries. There is no semantic ranking yet.
- Provenance distinguishes unknown, user statements, observations, and inferences.
  Modification time never certifies source freshness.

`MemoryAccess` and `CorrectionGrant` are trusted-host inputs, not model-supplied authority.
The model can discover/read authorized memory and apply an exact host-approved correction;
it cannot arbitrarily rewrite preferences or promote private knowledge into a shared scope.
The library exposes host CRUD for other authorized editing surfaces.

`assemble_context` loads selected revisions, checks capability requirements on
procedures, and enforces the caller's byte budget. Existing session context remains
pinned; current tool reads and fresh-task snapshots have deliberately different lifetimes.
Procedure packs are selected by the host rather than inferred from task keywords.

## Historical recall and source evidence

`history_tool` composes nanocode's `GateLogIndex` and `LogQueryTools`. It verifies
the registered binding, enumerates only sessions in the exact organization,
principal, and project scope, and binds access to the calling session. Arbitrary
query predicates cannot add foreign sessions to that index. No second transcript
store is maintained. The visible-session set is a snapshot: rebuild the tool to
include later registrations or to apply a changed host authorization decision.
Registry enumeration currently scans registered bindings; it is not a measured
large-tenant implementation.

History is evidence of past observations, not current business truth. Native query
limits report `truncated`; consumers must paginate or narrow queries rather than
call partial results complete. Query bounds are supplied by the host.

`SourceReader` verifies the account, connection revision, requested pagination
cursor, and cursor progression on every page. Authentication, permission,
rate-limit, availability, and schema failures remain incomplete coverage. Records
already observed remain available with that caveat; failure is never an empty
successful read. The fixture hand exercises these contracts. Completion describes
the returned pages, not a provider-wide consistent snapshot or absence of late arrivals.
The observation timestamp belongs to the final page, not to every collected record.

## Reviewable actions and continuation

The canonical action belongs to an organization/principal/project and retains its
originating session and task. It survives a change of session within that scope.

- The model may prepare, read, list, and revise a proposal. It cannot approve or dispatch.
- Review binds the exact payload digest, revision, account connection revision,
  reviewer, and expiry. Editing invalidates approval. Model revisions preserve the destination.
- The host must supply current account authority again at dispatch; revoked,
  expired, rebound, stale, and dismissed work cannot receive a dispatch ticket.
- A durable compare-and-swap yields one non-cloneable dispatch ticket. Concurrent
  claimants cannot both acquire it, even when they use the same attempt ID.
- A provider timeout or lost response is `outcome_unknown`, not failure-with-safe-retry.
  Executing and unknown work cannot acquire another ticket after restart.
- Provider acceptance, exact readback, and a successful business outcome are distinct.
  Receipts correlate attempt, account, and payload. Readback must match the provider
  object and reviewed message; neither proves the recipient read it.
- Each transition and its minimal outbox event commit atomically. Failed event
  persistence rolls back the action. Events contain references, not copied messages.

`relay_action_event` verifies the persisted event and originating binding, submits
a stable request ID to nanocode's durable SQL `SessionLog`, flushes, and only then
acknowledges the application outbox. `enqueue_action_event` exposes the pre-ack
step for recovery-aware hosts. Repeated delivery reuses the admitted native turn;
it does not re-execute a provider operation. Queue admission is not turn completion.
The host owns pumping `TurnInbox`, surfacing failed/cancelled turns, and reconnecting
the hand. It must not replace this receiver with an in-memory notification and
retain the same acknowledgment rule.

The action-event demo relays every revision to expose recovery behavior. It does
not wire provider reply watchers, production action-event wake coalescing or an
external sender. The separate local task worker supports durable questions and
one-shot timers; hosted memory review has its own alarm adapter. Neither is a
hosted autonomous task executor or a recurring external-action scheduler.

## Ownership

- `crates/core/harness`: backend-independent domain primitives, scoped memory,
  context, procedures, actions, learning, and persistence through SDK contracts.
- `crates/runtime/harness`: backend-generic history policy and native-session
  continuation, scoped tool adapters and fresh turn-context assembly through
  nanocode's existing APIs.
- `crates/backends/claude`: Claude-specific composition; retains the pinned native
  upstream prompt and adds the organizational policy separately.
- `crates/integrations/nanocode`: portable guarded composition for any supported native backend.
- `crates/integrations/workbench`: bounded offline computation and file readback on a hand, using nanocode primitives.
- `crates/workflows`: optional business workflow contracts and adapters; no foundation dependency on these.
- `crates/org-harness`: compatibility facade re-exporting those crates.
- `packs/executive`: supplemental operating guidance. The library accepts other policy packs.
- `apps/local`: local review desk, bounded provider adapters, task/review workers, SQLite host and scripted checks.
- `.deps/nanocode`: isolated SDK checkout pinned by `nanocode.rev`, plus the patches in `patches/nanocode` that bootstrap applies. Do not edit it.

Nanocode owns inference, transcript, tool execution, and durable session recovery.
The organizational library owns scope and the effective context snapshot.
The application supplies authentication, stores, transports, and the machine-backed hand.

`compose_claude` accepts the model and thinking policy from the host. Its supplemental
context is applied through `ClaudeEnvironment`; it does not replace the upstream system prompt.
The local operator and reviewer use `HarnessPolicy::turn_context` through native
`LoopGuard` boundaries for fresh metadata. The existing Claude lifecycle adapter
and static composition functions remain available. No separate inference loop is introduced.
The host creates one runtime for a binding and opens only that binding's session,
after `SessionRegistry::load` has checked its trusted scope. The raw SDK runtime is
not an authenticated public API and must not be exposed directly to untrusted callers.

`Scope` must come from a trusted host. A session ID is not an authentication token.
This local demo does not implement a public login or organization membership service.
The fixture hand exposes no arbitrary file, shell, network, or mutation tools.
The operator hand adds an offline virtual [workbench](docs/WORKBENCH.md), never access to host files or programs.

## Verify

```sh
scripts/check
```

The check runs formatting, Clippy, contract and fault-injection tests, a
portable-library WASM check, and all three native demonstrations. Dependencies
must already be cached.
The demo uses a caller policy of 30 seconds and 1 MiB per remote frame.
Override those with `DEMO_TIMEOUT_MS` and `DEMO_FRAME_BYTES`.

Format only the owned packages:

```sh
cargo fmt -p org-harness -p org-harness-local
```

Do not use `cargo fmt --all`: it also traverses local path dependencies.

The dependency patches preserve nanocode's selected serde, TLS, and support implementations.
The compiler wrapper remains enabled. Remote build-cache acquisition is disabled.
Native SQLite uses the SDK's owning worker and full synchronization.
The macOS development profile preserves the SDK's unpacked/no-strip configuration.

## Current boundaries

The portable library composes nanocode's Rust APIs. A WASM compile check does not prove a Cloudflare deployment or JavaScript binding.
The native hand runs locally over authenticated loopback transport. A separate
[Cloudflare attachment adapter](docs/CLOUDFLARE.md#authenticated-computation-hand)
connects the bounded workbench using a one-use session grant and nanocode's existing
remote protocol. Its native Claude, Codex and Antigravity paths pass local workerd
checks; Pi attachment fails setup explicitly. No cloud service is deployed.
The operator demo restarts with a synthetic provider outcome unknown and between
durable queue admission and outbox acknowledgment. It does not prove real-provider
reconciliation or recovery during arbitrary mid-tool crashes and compaction.

Explicit corrections and reviewed reference learning persist across tasks. The local
review UI, incremental imported-source index, deterministic attention, and reminders
work without credentials. Live-model memory selection/quality, semantic learning and
consolidation, real source connectors, provider effects, conversational question/reply
routing, cloud wakeups, and compaction acceptance remain unverified or unimplemented.
Cloud hosts must provide a `Sql + Send + Sync` store/bridge for tool handlers.
The maintained Cloudflare adapter also has runtime checks in local workerd;
these are not proof of production identity, deployment or live-provider quality.

## Portable brain

The local operator uses the portable organizational `Brain` composition.
It accepts nanocode SQL hosts and keeps shared organization state separate from
native session intake and GateLog. See [Brain composition](docs/BRAIN.md) for
host responsibilities, remote-hand wiring and the current cloud boundary.

### Desk hand attachment

Open **Hands → Connect cloud controls**, authenticate to your host's session endpoint,
review its exact scope and limits, then **Issue & connect**. Inspect and revoke unused
or connected leases from the desk. Credentials remain in the Rust process, not the
browser or database; uncertain responses require refresh, not automatic retry.
Manual **Attach hand** still accepts a host-issued one-use grant. Both paths use the
same Rust client. The host supplies authentication and deployment; no production
login is bundled. See [cloud controls](docs/CLOUDFLARE.md#authenticated-desk-grant-controls)
and [why the SDK pins currently use forks](docs/SDK.md).

The local desk can collect [ephemeral observed-text CRM summaries](docs/CRM.md#ephemeral-observed-text-summaries) through the enabled Rust backend. Raw messages stay outside durable conversation and memory stores; validated drafts still require exact human CRM review. Observed-only receipts cannot fill a routine plan. The separate [complete-day mode](docs/CRM.md#confirmed-complete-day-summaries-and-writer-handoff) requires two matching raw-history traversals and can fill only an exact pending summary in an existing approved-workflow plan; it never applies that plan. Live reader/provider/writer acceptance remains open.
