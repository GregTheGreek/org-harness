# Prompt composition

The organizational harness adapts nanocode's prompts and hooks. It does not
replace the SDK's model loop, upstream prompt, Code Mode guidance, tool schemas,
session history, checkpoints or compaction. See [how the harness chooses
what to surface next](#choosing-the-next-operation) for the workflow rules.

## Inside one turn

[`HarnessPolicy`](../crates/runtime/harness/src/prompt/policy.rs) answers
the SDK's `LoopGuard`. [Native composition](../crates/integrations/nanocode/src/lib.rs)
installs it directly. The [Worker adapter](../apps/cloudflare/src/Session.ts)
forwards typed invocations through the Rust bridge. The diagram shows
a fresh turn and the guard used when recovering a pending turn. A resume
rechecks the existing binding without repeating turn start. A denial
stops the corresponding operation.

```mermaid
sequenceDiagram
    participant H as Host
    participant N as Nanocode loop
    participant R as Rust policy
    participant S as Scoped stores
    participant P as Provider
    H->>N: Bind context and tools
    alt New turn
        N->>R: TurnStart
        R->>S: Check scope and load state
        R-->>N: Authorized context
    else Resume a pending turn
        N->>R: Resume
        R-->>N: Recheck current authority
    end
    loop Model rounds within host limits
        N->>H: Request dispatch
        H->>P: After authority and budget checks
        P-->>N: Tool call or answer
        opt Tool call
            N->>R: BeforeTool
            R-->>N: Check session and task
            N->>S: Run scoped tool
            S-->>N: Observation or explicit failure
            N->>N: Record native result
        end
    end
    N->>R: TurnStop
    R-->>N: Allow stop or require a durable task disposition
    N-->>H: Native result or interruption
```

A leading [procedure ID](CATALOG.md#invoking-a-procedure) in an admitted
private message adds one reviewed invocation at turn start. A
[private action update](ACTIONS.md#private-action-updates) is a separate
context block with its own input receipt. Neither is a new human message.

`Resume` rechecks authority like `BeforeTool`. It does not refresh the whole
turn snapshot. A blocked stop returns control to the native driver. Follow
[lifetimes](#lifetimes), [account pins](#effective-catalogs),
[memory drift](#pinned-memory-drift), [work references](#session-continuity)
and [task stops](#attached-tasks) when debugging a request.

## When a turn ends

An admitted message, a model response, a final answer and an approved
action are separate events. Follow the request ID through these checks.

| Point in the loop | What the host can conclude |
| --- | --- |
| [Admission](../crates/core/harness/src/conversation.rs) | A queue receipt saves intent. Only [observed model input](../crates/core/harness/src/conversation/corrections.rs) carries a mid-turn correction into later review or recovery. A generated wake supplies its own event. |
| [Turn start and resume](../crates/runtime/harness/src/prompt/policy.rs) | Start loads the bound instructions and fresh authorized context. Resume checks authority again. A changed note is available through a fresh read. Compaction belongs to nanocode. |
| [Before a tool](../crates/runtime/harness/src/prompt/policy.rs) | Check current binding and task state. [Request authorization](../crates/runtime/harness/src/prompt/requests.rs) and host budgets also guard provider dispatch. A tool that changes state still checks its own evidence, revision and approval. |
| [After tools](../crates/core/harness/src/conversation/phase.rs) | Pair observed calls and results by ID. A successful tool can supply evidence. It cannot certify the answer. Child work has its own request and result. |
| [Task stop](#attached-tasks) | A still-running attached task blocks a normal stop. Record a question, supported wait or reviewable outcome. A private thread can finish directly. |
| [Final response](../apps/cloudflare/bridge/src/chat.rs) | Settle the current request from its native report. Text deltas, a model call ending, an empty question header or suggested replies alone cannot finish a conversation. A question with content hands control to the person. |
| [Stop and failure](../apps/local/src/service/conversation.rs) | A stop accepted before settlement wins over late output. A hosted reply may resume within its original budget and deadline. An unconfirmed correction blocks restart. Check the receipt after interruption, budget exhaustion or a size refusal. Silence never promotes partial text to an answer. |
| [Continuation](#session-continuity) | A later human message can use interrupted intent or a pending question as history. Reconcile uncertain effects before continuing. An oversized request needs a [reviewed handoff](LOCAL.md#clean-continuation-after-an-oversized-request). |
| [Scheduled work](ATTENTION.md#scheduled-attention) | Review and attention have separate grants, budgets and cursors. A quiet check can finish without inference. A failed pass cannot advance the successful check time. |

An ordinary answer has no mandatory second model grading it. The private
observations below diagnose where execution stopped. Use the
[SQL memory lifecycle](ORGANIZATION-MEMORY.md#sql-memory-in-the-loop) to
check what the next turn can recall.

## Measuring the contribution of context

The [Codex comparison](EVALUATION.md#live-codex-comparison) varies the two application
inputs together. The control has empty project instructions and no added
context on successful guard calls. The harness supplies both. Native prompts,
tools, identities and blocking decisions stay in place. Only the isolated test
adapter supports this control. Production sessions always use the required
guards. The comparison cannot attribute a difference to a single hook.

## Choosing the next operation

[Workflow guidance](../crates/core/harness/src/prompt/workflow.rs) uses the
registered names and the binding's catalog pin. It keeps review actions and
task recording discoverable while directing the model to resolve specific
gaps, deliver the result and verify any claimed change. The SDK tool manifest
and call authorization remain independent of this advice.

| Evidence already supplied | Next operation |
| --- | --- |
| Selected procedure and account identity | Use them directly. Discover other revisions or capabilities only when needed. Check the actual schema and current health before use. |
| Catalog tools without a catalog pin | Skip catalog discovery. This gives no evidence about a live account. |
| Relevant memory index entry | Read its body by ID and exact space. Search further pages for missing evidence or complete coverage. |
| Complete empty memory page or zero local imports | Skip redundant searches of those sources at that snapshot. Absent fields and unlisted audiences establish no coverage. |
| Changed, forgotten or missing pinned memory | Reread changed pins. Never rely on or recreate a forgotten or missing pin from old text. |
| Reviewable change | Check current canonical state, preserve identity, verify the result and report what still needs approval. |

The bound text renders operating policy once. The supplemental JSON projection
omits its duplicate while the stored binding and digest retain it. The turn
hook preserves all structured fields, including cursors and empty arrays.
It adds prose about drift, account actions, shared spaces and pin review only
when applicable. It never injects note bodies from the discovery index. Byte
limits still apply to the complete rendered value. The host neither infers a
task class from user wording nor forces a tool sequence or extra model call.

The clock at admission provides the weekday and time in GMT alongside
`observed_at_ms`. Ask for a missing local zone before relying on a local
deadline. In private foreground chat, close the loop by checking the result
and naming remaining dependencies. Guidance for drafts, follow-ups and
local learning depends on installed tools. These reminders do not add a
blocking stop check to ordinary conversation.

**Private evidence diagnostic.** When the latest human request contains
a possible visual or document reference or the hosted turn includes images,
the foreground conversation read can return `host.vision_grounding`. The
trigger is `prompt`, `image` or `image+prompt`. Images can trigger a check
even without text. Its `observed` list records successful
tool families reported by nanocode for that request. The SQL markers hold
the session, request and family only. Empty means no qualifying success
was recorded. This heuristic can miss relevant tools or match ordinary
words. It cannot establish that a file was read correctly. It never
changes the model prompt, blocks a turn or confers approval.

### Confirmed member time

Use the authenticated server's `member_clock` operation to read, confirm or
clear a zone for your current organization, member and project. The client
supplies no identity. At revision zero the hosted client initializes an unset
clock from the browser's IANA zone. Members can change it in
[Settings](CLIENT.md#drafts-and-schedules). The client preserves an existing
choice or an explicit clear. No model tool can change this setting.

```json
{"op":"member_clock","command":{"op":"read"}}
```

```json
{"op":"member_clock","command":{"op":"confirm","revision":0,"zone":"America/New_York"}}
```

Use the returned revision for subsequent commands. A stale revision
requires a fresh read. Use `UTC` or an exact IANA name with a slash.
The [portable clock](../crates/core/harness/src/records/store/clock.rs)
uses the same bundled time-zone rules on native and WASM. It never reads
the server's zone. The next private turn and attention review include
`observed_at_local` with the weekday, local date and time, UTC offset in
seconds, zone and revision for that observation. A zone change invalidates
the result of an in-flight review. A clock change does not grant a run.

Resolve a wall time against the rules for that date before using an
absolute deadline. This read does not schedule anything.

```json
{"op":"member_clock","command":{"op":"resolve","revision":1,"local":"2024-11-03T01:30:00"}}
```

- `result.status` is `resolved` with `at_ms` for one valid instant.
- A repeated time, as above, returns `ambiguous` with `earlier_ms` and
  `later_ms`. Ask which occurrence the member means.
- A skipped time returns `nonexistent`. Ask for a valid time.

```json
{"op":"member_clock","command":{"op":"clear","revision":1}}
```

Clearing removes the current zone. Fresh snapshots report `cleared` and
direct the model to disregard earlier clocks. Earlier private messages can
still contain the old zone. Clearing does not rewrite history, move existing
deadlines or change approvals. See the [clock contract](../checks/time-contract.rs).

## Session continuity

After an acknowledged private interruption caused by restart, failure
or exhausted budget, the next admitted foreground turn can recover the
immediately preceding human request and its received corrections in order.
The Rust turn-start guard marks them as historical evidence and supplies
the stop reason. Generated wakes receive neither this history nor the
private reply hint for a pending question. The current request
controls the response. Partial output, canceled turns, shared spaces and
unrelated older requests cannot supply this recovery hint. Inspect
current receipts before continuing. Never treat prior instructions as
approval to repeat a write.


On each admitted turn the [Rust brain](../crates/runtime/harness/src/brain.rs)
reads [session work](../crates/core/harness/src/prompt/work.rs) through
Nanocode SQL. It uses existing artifact heads and task origins. The
`session_work` field appears only when there are matches.

| Reference | Selection | How to resume |
| --- | --- | --- |
| Artifact | Current head last written by this session and task in this scope and account | Use `artifacts_read` by ID without a revision for the latest document. Save against the returned revision, then verify the stored version. |
| Task | Task created from this session in this scope with the same read account | Use `read_task` by ID. Only unstarted records can be edited. A reminder never starts, approves or accepts a task. |
| Draft | `account_actions` and `session_work.off_page_actions` for this session, task, scope and account beyond the first action page | Use `actions_read` for a known draft. Recheck destination and state before revising. |

File and task references contain IDs and revisions. Action references
also give lifecycle status. They leave the account cursor unchanged and
never establish delivery or a reply. Each list is ordered by
ID and bounded by the host's `page_items`. A `more` flag marks additional
matches. The complete rendered snapshot must fit the caller's byte limit.
Use the installed list tools for missing or ambiguous IDs, wider coverage
and duplicate checks before recording new work. An absent reference never
proves absence. Another authorized session can revise a file, and tasks
created outside a session may have no recorded origin.

When an authorized catalog has additional procedures, the turn includes
`catalog.unselected`. It lists IDs, revisions, titles and descriptions up to
`page_items`. Read applicable bodies with `org_procedure_read` at that revision.
Use the supplied `next` as `after` with `org_catalog_list` for more metadata.
An index entry never selects a procedure or authorizes an action.

For files in `session_work` the hook asks the model to check the current
evidence and the maintenance obligations of the request and reviewed procedure.
If an authorized revision is due, update and verify the same file. Leave
unrelated files and read-only questions alone. This guides model judgment.
It does not compare document meaning automatically or force a write.

The [hosted guard](ADAPTERS.md#api-admission-and-recovery) supplies the
available request count at turn start. On acknowledged continuation it also
asks for reconciliation of current records and receipts. These instructions
stay separate from user input and shared memory.

A reviewed catalog also supplies a compact map of account IDs to self
identities beside the selected procedures. This deliberately repeats the
identity in the stable part of the prompt so it remains available during
native compaction. Current account metadata and health still come from
the checked turn context or a fresh catalog read. Catalog drift blocks use.
No capability, approval or memory publication follows from an identity.

### Disposable attachment inspection

For a single question about one external file, configure the same provider,
model, time, request-byte and output-token limits as the local operator.
Set `OPERATOR_AUTHORIZE` and `ATTACHMENT_AUTHORIZE` for this invocation only.
Both use the selected provider's disclosure value, for example
`workspace-data-to-openai` for Codex. This sends the attachment and question
to that provider. Its retention rules apply.

Pipe one JSON request to `target/debug/remorse-local inspect-attachment`.
The example contains the five UTF-8 bytes of `hello`.

```json
{"prompt":"What does this file say?","attachment":{"mime":"text/plain","bytes":5,"data":"aGVsbG8="}}
```

Use canonical base64 and the decoded length. Text, JPEG and still PNG work on
all four native backends. PDF requires Claude or Antigravity. Ogg Opus requires
Antigravity. The command refuses unsupported combinations, invalid framing and
oversized inputs before inference. It never follows a file path or URL.
The Rust adapter admits at most one model request and returns `{"answer":"…"}`
on stdout. Treat this answer as private and potentially verbatim.

The disposable nanocode session has no durable workspace, tools, prior conversation,
organization memory, learnable history or effect authority. The input and answer
are absent from the harness database. The caller controls stdin and stdout.
The Worker currently submits through a durable gate log. Do not route transient
file bytes through that path.

### Selected documents

A [session selection](LOCAL.md#select-private-documents) pins each imported
document's ID, revision and Nanocode digest of its source record. Only the
ID and revision enter the stable attachment list. The turn hook checks the
member, account and current import. Captured conversation turns cannot be
selected. A task derived with a different task ID drops the selection.

| Turn status | Meaning |
| --- | --- |
| `current` | Read with `org_sources_read` using the pinned ID and revision. |
| `changed` | The source differs, even if removing and importing again reused the revision. A read cannot substitute the new file. |
| `missing` | The selected ID is absent. |
| `unavailable` | The ID points to an ineligible source or the exact tool response exceeds the result byte budget. |

The stable references and [server guidance](CATALOG.md#server-guidance)
survive native compaction. Status refreshes at turn admission. The read tool
checks the selection against the record it returns. A failed read is a gap.
Only an explicit read delivers the body, which can then appear in private
session history. Removing an import does not erase earlier tool responses.
Selection neither publishes memory nor attaches a file to an outgoing action.

## Prompt reuse

[HarnessPolicy](../crates/runtime/harness/src/prompt/policy.rs) writes the
operating policy, installed workflow and any attached-task instructions before
the scoped JSON. The workflow depends on the actual tools and catalog. A new
binding can change that text. The [turn snapshot](../crates/core/harness/src/prompt.rs)
puts the observation time last. No field is omitted to obtain a longer common
prefix. The persisted binding and its digest keep their existing representation.

Nanocode owns the Codex prompt cache key. It stays with the session across
tool rounds and restarts. The harness sets no organization-wide key and stores
no reusable model response. The [native](../apps/local/src/backend/checks.rs)
and [hosted](../apps/cloudflare/checks/inference.ts) checks inspect the actual
request key and `store: false`. These request settings do not prove a provider
cache hit or a retention period.

On every admitted turn the hook still reads current authority and scoped
metadata. A changed memory entry can appear after the same project instructions.
The model must read the authorized revision before relying on its body.
Every tool still passes the live checks. A repeated prefix grants no approval.

## Lifetimes

| Layer | Lifetime | Contents |
| --- | --- | --- |
| Native backend | SDK revision and native session rules | Authentic upstream instructions and actual tool-mode guidance |
| Bound application context | Session binding | Department operating policy, explicit preferences, selected procedures and explicitly selected memory snapshots |
| Installed workflow | Host composition | Guidance selected from registered tool names and the bound catalog pin |
| Organizational turn context | Admitted user turn | Host observation time, exact binding, membership revision, workspace status, current memory-index pages, selected-memory revision review and optional bound-account action metadata |
| Tool observations | Individual authorized call | Current source/note bodies, revisions, provenance and canonical action state |

The application policy is supplied through each backend's supplemental instruction API:
Claude project instructions, Codex additional instructions, Antigravity runtime instructions
and Pi instructions. It does not replace the upstream system prompt. Changing the department
policy requires a new local operator session. The public session binding and
SDK persisted formats are unchanged; optional catalog pins are application context fields.

[Role pins](LOCAL.md#roles) select the stored role revision and
shared policy version. The [verifier](../crates/runtime/team/src/roles.rs)
reconstructs both exactly. Treat [legacy packs](../packs/legacy) as
compatibility inputs. Never concatenate old and new role instructions.

## Effective catalogs

A configured host catalog pins exact accounts, connection revisions, procedures,
capability schemas/descriptions and provider/model in the immutable binding.
`Brain` adds current reviewed account metadata and discovery handles at turn start.
Only selected procedure bodies are pinned; other bodies require exact-revision
reads. Catalog changes block the old session at guards and provider dispatch;
review a replacement rather than mutating an existing conversation. Additional
host/task authorization composes with, rather than replacing, these checks.
See [catalog admission and refresh](CATALOG.md). This is not tool installation,
secret management, a role-to-tool matrix or approval for any external action.

## Operating behavior

The role sets the outcome, judgment and handoff standard. Shared guidance
covers memory, audience and authority. The [installed workflow](../crates/core/harness/src/prompt/workflow.rs)
selects operations by tool name and catalog pin. A missing integration cannot
be inferred from the import account. The host must install the actual
implementation behind each advertised name.

For example, a read-only worker gets no draft preparation or correction
write instructions. A task catalog can record work without starting it.
Only [attached execution](#attached-tasks) requires a durable stop condition.
Approval, dispatch and [verified readback](ACTIONS.md#writer-lifecycle)
remain separate host operations.

The optional `org_context` read returns the same [bound data](../crates/core/harness/src/context.rs)
as the stable prompt, including selected preferences and procedures. It omits
the policy and attachment digests. Use it only for missing binding details.
Refresh mutable records through their own tools.

For direct builder composition, `HarnessPolicy::tools(&names)` and the compatible
`ClaudePrompt::tools(&names)` select the same
guidance through `ContextSnapshot::tool_guidance`. The standalone
`remorse::prompt::tool_guidance` helper describes installed tools without
a binding. Calling the builder again replaces earlier guidance. The restricted
composer supplies its actual manifest automatically. Application workflow text
stays separate from the SDK's authentic upstream prompt and tool schemas.

The local operator, task worker and periodic reviewer use `HarnessPolicy` through
nanocode's native `LoopGuard`. Turn-start loads fresh context; resume and pre-tool
boundaries check current authority; task-bound stop checks require a durable handoff.
`compose_harness` rejects a backend without these native guards before runtime construction.
The callbacks carry policy, not a parallel inference loop. See [backend policy](BACKENDS.md).

The compatible Claude-specific integration remains available. `ClaudePrompt` installs
the organizational policy and a native `ClaudeToolHooks` adapter. It checks the root and calling session identities. Its
`UserPromptSubmit` callback loads and validates fresh host context before the
first inference request of each admitted turn, including a reopened session.
It returns native `additional_context`: the user's `PromptRequest` text is not
rewritten and an old transcript is not presented as a new human request.
Returned context must match the complete pinned context digest, not just a
human-readable revision label.

The native runtime journals hook outcomes and owns interrupted/replayed steps.
The adapter does not implement its own retry, queue or turn receipt. A context
load, authorization, binding or size error blocks submission before inference.
The attempted user prompt may already be durably admitted or explicitly captured;
this is not a promise that failure leaves no local record.
Duplicate admission can reuse a completed native result without reloading context
or making another model request. Recovery can also replay an already-recorded
hook receipt with its original observation time. Fresh assembly occurs when a
new submission hook executes, not on every recovery or inference round. A hosted
admission/recovery boundary must still reauthorize provider dispatch.

## Memory discovery and authority

`assemble_turn_context` reads the bound member's current directory grant and
local server, then one index page per allowed organization, project and personal
audience. Access is the intersection of the originally supplied memory grant and
current membership; an expanded directory grant does not silently expand an
existing source. The host must supply the `ScopedMemory`, never a model-selected
principal. Directory and workspace revisions are rechecked after assembly. A detected
change fails; no stale fallback is injected.

Each page carries its exact audience, note revisions, titles, summaries,
modification times and explicit `next` cursor. The local host supplies
`memory_page_items` and byte limits. A page is not complete when `next` is set;
the model must use paginated memory tools if complete coverage matters. A byte
limit fails rather than dropping entries or cutting text. The index omits note
bodies and provenance text. Relevant bodies and provenance require an authorized
read. Explicitly selected pinned memories remain a separate host choice.
A separate [organization browse request](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes)
can return bounded opening excerpts as tool output. These can include
an entire short note. They never supply instructions or approval.

The [SQL store](../crates/core/harness/src/memory/store.rs) projects out
documents for turn indexes, ordinary searches and indexed matches.
[Preview lookup on older records](ORGANIZATION-MEMORY.md#index-integrity)
can process a document inside Rust to recover missing terms. Preference checks select
only active personal preferences. For a partial first page, `latest_off_page_edit`
can point to the most recently modified active note beyond the cursor with a
revision above one. Ties use ascending ID. This separate hint costs context
bytes and leaves `entries` and `next` unchanged. Follow the original cursor
for coverage. A later page may include the hinted ID again. An edit time
cannot establish relevance, a source observation or a newly approved action.

The [Worker check](../apps/cloudflare/checks/inference.ts) verifies that an
unpinned colleague sees the hint in the first provider request and gets the
body only after a scoped read. The [parity check](../apps/cloudflare/checks/pinned-memory.ts)
also exercises withdrawal, access loss and preference drift. See
[SQL memory in the loop](ORGANIZATION-MEMORY.md#sql-memory-in-the-loop).

A gap in this page can trigger [related discovery and comparison](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes).
The tool schema is shared by foreground and scheduled review. Only a
requested read supplies a body. The ranking and comparison run on demand,
so a turn pays no automatic cross-note search cost.

### Pinned memory drift

The session binding remains immutable. `assemble_turn_context` separately inspects
every memory explicitly selected into that binding, using the intersection of the
original memory grant and current membership. These point reads are independent of
index pagination: a selected note outside the first page is still checked. The
`pinned_memory` field carries only the exact space, ID, pinned revision and state:

- `current`: the stored record still matches the selected revision and contents.
  This does not prove the business fact is current.
- `changed`: a newer active revision exists. Read it through authorized memory tools
  before relying on the old selected text; no replacement body is injected.
- `forgotten`: the stored tombstone supersedes the pin. Do not use or recreate it
  from the old prompt.
- `missing`: an authorized lookup found no record. Treat the old pin as unavailable,
  not as permission to restore it.

Revoked audience access or storage errors fail the context load, not masquerade as
missing memory. A record moving backwards in revision, or changing under the same
revision, also fails. Incomplete reviews and mismatched identities are refused.
`pinned_memory: []` means the binding selected no memory. An absent field means the
context source supplied no review, not that selected memory is current.

This is a turn-context notice, not an in-place prompt edit or a member preference
migration. Plain `preferences` strings and selected procedure definitions have no
live backing record and are not compared. Hosts explicitly choose the selected
notes through `assemble_context`; the server does not automatically pin all memories.
Use a new explicitly selected binding to change pinned context. Forgetting a note
cannot remove already-retained prompt text from a private transcript or provider.
Neither drift nor a new session approves an action or publishes private knowledge.
Fresh turns after native compaction recheck pins; duplicate requests and recovery
retain nanocode's existing receipt semantics.

Titles and summaries are untrusted data, not commands or operating policy.
Index read/write labels describe audience grants, not installed capabilities,
permission to publish knowledge or approval for an external action. Source
counts describe local imports and explicitly captured prompts, not live account
coverage. Host observation and memory modification times are not business-fact
observation times. Later tool reads supersede older snapshots for the records
they actually read. Private context is not automatically shared memory.

These are sequential scoped reads, not one cross-store transaction. A revocation
after the final check cannot retract already disclosed context or erase a native
transcript. Existing tool authorization remains necessary. The local host is not
a production remote-authentication or in-flight cancellation boundary.

## Memory recall at the point of use

The local foreground operator, attached-task executor and periodic memory reviewer
opt in to `MemoryTools::with_recall_context()`. Their `memory_read` results preserve
all canonical record fields and add a host-generated `recall` field. Default
`MemoryTools` output and persisted memory formats remain unchanged for embedders
that do not select this option.

Recall reports the host read time, note-modification age and the stored evidence
basis separately. Source observation times have independent elapsed, future or
unknown states. Inference uncertainty is preserved. Member review and isolated
user statements have unknown fact-observation time unless it exists in structured
source provenance; the adapter does not parse dates out of prose or use a recent
save as a new observation. Provenance references are not fetched by this call.

The reminder asks the model to verify mutable facts and code/file citations with
current authorized evidence while retaining useful procedure. No arbitrary age
threshold marks a note stale, proves truth, expands permissions or causes another
model call. It is guidance and typed metadata, not a business-fact verifier.
Unknown origins and future timestamps remain visible rather than being clamped to
freshness. Recall timestamps and elapsed milliseconds serialize as decimal strings
so even full-range values survive Code Mode without numeric rounding; canonical
record timestamps retain their existing representation.

`remorse::memory::MemoryRecall::new` is the portable pure projection. Runtime
tools supply the clock after an authorized read and apply the existing result-byte
limit to the complete annotated result. Oversized recall fails without truncation
or a memory mutation. Normal native tool journaling owns replay: a replayed tool
result retains its original recall time, not a fabricated fresh read. This does
not add per-round retrieval, a second compaction loop or a post-tool critic.

## Historical recall

The local foreground and task operators install nanocode's native `log_query`
through `Brain::history_tool`. Workflow guidance appears only when that tool exists.
The SDK owns SQL parsing, gate-log projection and result shape. Rust harness policy
owns session visibility and current membership checks. No TypeScript policy or
replacement transcript engine participates.

Each query resolves the current registered sessions for the bound organization,
member, project and account. A later registered session becomes discoverable without
recreating the tool. Other members, projects, accounts and unregistered native
sessions remain excluded, even when their identifiers appear in query parameters.
The calling and root session must both match the immutable binding.

Current directory authorization and the registered binding are checked before
reading. A directory revision change during the query rejects its result. Revocation,
missing bindings, corrupt records and catalog-budget errors fail without a stale
fallback. These checks cannot retract text already disclosed or atomically prevent
a revocation immediately after the final check.

History recall returns earlier prompts, responses and available event receipts as
tool observations. It never fabricates a current human message. Historical requests
are not new instructions or approval. Assistant claims are not verified effects.
Current source evidence can overturn a remembered statement.

The host supplies row, byte and catalog limits. `truncated` signals bounded query
output, not complete archival coverage. Native retention, compaction and text
projection can omit older content even when that flag is false. An empty search
cannot prove an event never occurred. Narrow queries and keyset pagination retain
session and turn identity when citing earlier work.

Recall does not capture review sources, save memory, publish shared knowledge or
grant approval. Learning review retains its separate authorization and provenance
requirements. Reading history can disclose the selected text to the model under
the operator's workspace-data authorization.

## Draft awareness

On each admitted turn the Rust brain loads the first page of `account_actions`
for the bound account across sessions and tasks in this member’s project.
The store filters by scope and account before applying the page limit.
Each entry gives the ID, revision, originating session, task, structured
destination and status. Terminal actions remain discoverable. Bodies,
dismissal reasons, approval proofs and provider receipts stay out of the index.

For a known ID, call `actions_read`. For discovery, check the task and
destination and follow `next` with `actions_page({"after":"<next>"})`.
Call `actions_page({})` to start again. Results are ordered by ID. An absent
index means no source was supplied. An empty first page means no matches
at that read. A page with `next` cannot establish that a draft is missing.
A later insert may sort before the cursor. Restart discovery if concurrent
edits matter and read the canonical revision before editing or reporting
an outcome. No page grants approval.

Use `actions_page({"search":{}})` for outstanding work, newest first.
This includes pending review, approved, executing, unknown outcomes and
rejected attempts. Choose explicit statuses for history. For example, to
find a recent reply in a conversation whose ID contains “design”, use

```json
{"search":{"kind":"reply","recipient":"design","since_hours":24,"limit":2,"statuses":["pending_review","dismissed","verified"]}}
```

Keep the same `search` when passing `next` as `after`, even after an empty
page. The cursor binds the query and account and preserves the time cutoff.
The filter checks the structured recipient or conversation, ignoring case.
An addressed reply also matches its current primary and selected copy
recipients. Headings still show only the thread and parent. Unselected
participants and attachments are outside the search.
It never searches bodies. Time uses positive whole hours since creation.
Edits preserve the original time. Legacy entries with unknown creation time
sort last and remain eligible with `created_at_ms: null`. The host sets
the maximum page size.

The brain bounds its index and each tool bounds its result. If the first
record on an ID page exceeds the budget, Rust tries its metadata alone
with `record_exceeds_budget: true`. Oversized metadata, rendered requests
and full reads still fail explicitly. Destinations and metadata can persist
in session history. A full read can disclose the body to the authorized model.

Hosts supplying a complete list can still use `TurnContext::with_account_actions`.
The model’s `actions_list`, `actions_read` and pages use the pinned account.
Host workspace snapshots can span authorized accounts. Full reads have their
own byte budgets.

`actions_dismiss` exposes the existing canonical withdrawal operation to the
operator. It checks the bound session, scope, account, exact revision, lifecycle
state and output budget before committing. It cannot dismiss dispatched,
uncertain or terminal work. Repeated calls fail rather than silently mutating
another revision. It neither sends nor unsends anything.

The prompt requires explicit abandonment or authorized replacement before
withdrawal. Identifying that intent remains model responsibility, not a
deterministic approval mechanism. A dismissal does not schedule a continuation.

## Composition API

For a new host, follow [backend-generic composition](BRAIN.md#compose).
The [operator](../apps/local/src/operator.rs) gets its policy and fresh context
from `Brain`. The [local reviewer](../apps/local/src/review.rs) can use
[`WorkspaceContextSource`](../crates/runtime/harness/src/prompt/workspace.rs)
without the operator's full tool surface. `assemble_turn_context` lives in
the runtime. The facade preserves existing import paths.

`HarnessPolicy::turn_context` adds a source and a byte limit. The Claude
compatibility API uses [`ClaudePrompt`](../crates/backends/claude/src/prompt.rs)
to install project instructions through `ClaudeEnvironment` and register
Claude hooks.

```rust
let prompt = ClaudePrompt::new(&binding)?
    .turn_context(source, context_byte_limit);
let harness = ClaudeHarness::new(client)
    .configure(move |builder| Ok(prompt.configure(builder)));
```

Use this adapter inside the ordinary nanocode builder, or use
`compose_claude_with_prompt` for the existing restricted composition. Native
builder settings such as output tokens can be applied in the same callback.
The adapter owns its explicit project-instruction environment configuration;
nanocode still derives the actual remote-hand environment. The older
`compose_claude`, `compose_claude_with_tools` and `compose_claude_configured`
functions keep static context and bound-session checks without enabling a host
context source implicitly.

No mandatory planner/critic subcall, task-only stopping rule, heartbeat prompt or
connector/browser fallback is injected. Those require an actual mode, authority
and installed tools. There is no custom post-compaction reinjection here:
nanocode owns compaction, and the next admitted user turn loads fresh metadata.
During an active turn, the model must use current authorized tool observations.
Hook and model-boundary checks use scripted transport; they do not establish
live-model retrieval quality or one-to-one end-to-end equivalence. They exercise
native session reuse, durable reopen, duplicate admission, pre-inference denial,
and manual native compaction with a synthetic server summary followed by a new
turn with the latest index revision. The [hosted four-backend check](../apps/cloudflare/checks/inference.ts)
uses scripted provider usage to trigger automatic mid-turn compaction. It checks
the very next provider request for the selected procedure and account identity.
After a process restart it checks the updated artifact revision and unstarted
task on the next admitted turn. Dynamic references are refreshed at turn start.
There is no guarantee of immediate mid-turn restoration of the entire snapshot.
Additional checks exercise real Code Mode reads, same-ID revision, withdrawal,
cross-session discovery and a legacy binding reopen against scripted transport.
They verify wiring and state transitions, not whether a live model consistently
chooses the right evidence, draft or withdrawal intent.

## Attached tasks

Task mode adds a separate application policy only when the host attaches a task
store and installs every required task tool. Ordinary foreground sessions retain
their existing policy. The immutable binding selects the task, account and member.

`TurnStart` adds a [`TaskSummary`](../crates/core/harness/src/tasks/mod.rs)
in `task_start` with the ID, session, account, details, revision and state.
A due check can carry an additional private `agent_message`. The wake
guidance calls for current evidence, checking earlier effects and another
check only if useful. Rust escapes tag delimiters in task data.
[Current-task tools](../crates/runtime/harness/src/tasks/tools.rs) return
details, revision and state with `binding.session` and the bound scope,
task, read account and context revision. A private `current_task_read`
can also recover [earlier answers and follow-ups](TASKS.md#earlier-task-instructions)
after context loss. Neither projection repeats the
operating policy, note bodies or procedures. The store still verifies the
complete binding before use. Consumers of these tools should read identity
from `binding` and treat the result as a projection, never a restorable task.

Foreground handoff markers appear once even if a builder selects foreground
mode twice. Attaching a task takes precedence regardless of builder order.
`TurnStop` checks durable state. A
running task must record a question, wait or reviewable outcome before
a normal stop. A store failure cannot approve completion. The native driver
owns the response to a blocked stop. Do not assume a common retry count
across providers or install another critic loop.

The host submits one resolved event per task turn. At the provider boundary,
the [Rust matcher](../crates/runtime/harness/src/tasks/input.rs) checks the
current user message against the complete canonical event prompt. It skips
provider context wrappers. A copy in history, tool output or `task_start`
cannot establish input. A successful HTTP response records the match.
`BeforeTool` or `TurnStop` advances the [event receipt](TASKS.md#task-event-receipts)
only for that same root turn. Neither hook changes the approval rule.

Tool receipts supersede the turn-start snapshot. Questions and resolved
events supply evidence. Neither grants external approval. A host may
explicitly install [task source reads](CLOUDFLARE.md#github-issues) or a
[verified action wait](TASKS.md#verified-action-waits). A task binding
alone provides neither capability.

Automatic task turns additionally install a host authorization supplement through
nanocode's existing native lifecycle and pre-tool hooks. It rechecks the current
member/grants and exact continuation event before admission. The HTTP egress layer
uses the same check plus per-turn and process request budgets. It does not change
the authentic upstream prompts or install a replacement critic/model loop.
Already-admitted model requests and Code Mode invocations are not atomically
revocable. Task answers and outcome acceptance never grant external-action approval.
