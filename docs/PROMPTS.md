# Prompt composition

The organizational harness adapts nanocode's prompts and hooks. It does not
replace the SDK's model loop, upstream prompt, Code Mode guidance, tool schemas,
session history, checkpoints or compaction.

## Lifetimes

| Layer | Lifetime | Contents |
| --- | --- | --- |
| Native backend | SDK revision and native session rules | Authentic upstream instructions and actual tool-mode guidance |
| Bound application context | Session binding | Department operating policy, explicit preferences, selected procedures and explicitly selected memory snapshots |
| Installed workflow | Host composition | Organizational tool guidance selected from the actual registered tool names |
| Organizational turn context | Admitted user turn | Host observation time, exact binding, membership revision, workspace status, current memory-index pages, selected-memory revision review and optional bound-account action metadata |
| Tool observations | Individual authorized call | Current source/note bodies, revisions, provenance and canonical action state |

The application policy is supplied through each backend's supplemental instruction API:
Claude project instructions, Codex additional instructions, Antigravity runtime instructions
and Pi instructions. It does not replace the upstream system prompt. Changing the department
policy requires a new local operator session. The public session binding and
SDK persisted formats are unchanged; optional catalog pins are application context fields.

New local operator sessions pin a stored role revision (`role.<revision>.<id>`) and a
preference profile. Existing `desk-v1`, `desk-v2` and `desk-v3` sessions retain their original policy and remain eligible for authorized history
import. The live compatibility templates reside in `packs/legacy/`. Neither
resuming a session nor importing its history rewrites its pinned policy.
Unknown versions and same-version policy drift fail validation.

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

Department policy asks the operator to advance the underlying job, investigate
dependencies before drafting, and finish safe tool-supported work rather than
delegating it back. It calls for recommendations with tradeoffs, brief progress
at meaningful phase changes, and a self-contained evidence-backed handoff.
These are model instructions, not a deterministic business-success verifier.

`compose_harness` and the compatible `compose_claude_with_prompt` derive workflow guidance from the actual registered
organizational tool names. A section appears only when its required tools exist.
Read-only workers receive no draft, dismissal or correction-write instructions
unless those tools are installed. Tool names identify host-provided contracts;
the embedder remains responsible for installing their authentic implementations.

The workflow also selects task-catalog guidance only when its actual tools are
installed: inspect existing tasks, record source-grounded work without starting
it, revise the same unstarted task, and withdraw only on explicit abandonment or
authorized supersession. A stable create request ID prevents retry duplication,
not semantic duplicates across unrelated requests. Task descriptions remain
historical data, not new human instructions or approval. The catalog does not
advertise model start, scheduling, acceptance or browser capability.

The workflow covers scoped memory retrieval, structured local source reads,
canonical draft discovery, real reply identities, same-ID revision, explicit
withdrawal, uncertain-outcome reconciliation, and source-grounded learning review.
It distinguishes a learning proposal from a saved memory revision. Outside explicitly attached task mode, it advertises no browser, external sender,
scheduler or automatic continuation.

For direct builder composition, `HarnessPolicy::tools(&names)` and the compatible
`ClaudePrompt::tools(&names)` select the same
guidance through `org_harness::prompt::tool_guidance`. Calling it again replaces
the selected guidance instead of accumulating stale sections. The restricted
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
local desk, then one index page per allowed organization, project and personal
audience. Access is the intersection of the originally supplied memory grant and
current membership; an expanded directory grant does not silently expand an
existing source. The host must supply the `ScopedMemory`, never a model-selected
principal. Directory and desk revisions are rechecked after assembly. A detected
change fails; no stale fallback is injected.

Each page carries its exact audience, note revisions, titles, summaries,
modification times and explicit `next` cursor. The local host supplies
`memory_page_items` and byte limits. A page is not complete when `next` is set;
the model must use paginated memory tools if complete coverage matters. A byte
limit fails rather than dropping entries or cutting text. The index omits note
bodies and provenance text. Relevant bodies and provenance require an authorized
read. Explicitly selected pinned memories remain a separate host choice.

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

This is a turn-context notice, not an in-place prompt edit or a desk preference
migration. Plain `preferences` strings and selected procedure definitions have no
live backing record and are not compared. Hosts explicitly choose the selected
notes through `assemble_context`; the desk does not automatically pin all memories.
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

`org_harness::memory::MemoryRecall::new` is the portable pure projection. Runtime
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

The local operator supplies canonical actions to its turn-context source.
`TurnContext::with_account_actions` validates their scope and selects the bound
account. The index contains every selected action's ID, revision, originating
session, task, structured destination and status, including terminal states.
It does not inject bodies, dismissal reasons, approval proofs or provider receipts.

This index spans sessions and tasks within the authorized principal/project
scope, not other members' drafts. It supplies discovery, not current user intent.
An absent index means no source was supplied; an empty supplied index means no
matching account actions at that snapshot. Other accounts remain outside this
injected index, even when authorized action tools can list them.

The host bounds source loading with `workspace_bytes`, then bounds the complete
rendered turn context with `request_bytes`. Oversized context fails before
inference rather than silently omitting drafts. Destinations and index metadata
remain in native session history. Action reads and edits can disclose full bodies
through their authorized tool results.

Each admitted user turn loads a new snapshot, not each inference round. Current
tool observations supersede that snapshot during the turn. There is no atomic
transaction across actions, membership, desk and memory stores. Tools recheck
record state and revision; an injected pending status never authorizes a write.

`actions_dismiss` exposes the existing canonical withdrawal operation to the
operator. It checks the bound session, scope, account, exact revision, lifecycle
state and output budget before committing. It cannot dismiss dispatched,
uncertain or terminal work. Repeated calls fail rather than silently mutating
another revision. It neither sends nor unsends anything.

The prompt requires explicit abandonment or authorized replacement before
withdrawal. Identifying that intent remains model responsibility, not a
deterministic approval mechanism. A dismissal does not schedule a continuation.

## Composition API

`org-harness` remains the compatibility facade. Core prompt values live in
`org_harness::prompt`; `TurnContextSource` and `assemble_turn_context` are generic
runtime contracts. `ClaudePrompt` belongs to the Claude adapter. The application
provides the clock and source implementation; the local operator and periodic
reviewer use `apps/local/src/context.rs`.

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
turn with the latest index revision. They do not saturate an automatic compaction
threshold or prove per-round reinjection.
Additional checks exercise real Code Mode reads, same-ID revision, withdrawal,
cross-session discovery and a legacy binding reopen against scripted transport.
They verify wiring and state transitions, not whether a live model consistently
chooses the right evidence, draft or withdrawal intent.

## Attached tasks

Task mode adds a separate application policy only when the host attaches a task
store and installs every required task tool. Ordinary foreground sessions retain
their existing policy. The immutable binding selects the task, account and member.

The native UserPromptSubmit hook adds fresh `task_start` data. It includes the
job, rationale, description, revision, stop condition and latest resolved input.
The native Stop hook requires a durable question, external wait or reviewable outcome.

Native Stop permits one corrective continuation. A second block fails explicitly
and retains completed assistant content. No application critic or inference loop
replaces this behavior. Store errors block rather than approve completion.

Tool receipts supersede the turn-start snapshot. Questions and resolved events
are historical data, not approval for external effects. Task mode advertises no
browser takeover or connected provider capability.


Automatic task turns additionally install a host authorization supplement through
nanocode's existing native lifecycle and pre-tool hooks. It rechecks the current
member/grants and exact continuation event before admission. The HTTP egress layer
uses the same check plus per-turn and process request budgets. It does not change
the authentic upstream prompts or install a replacement critic/model loop.
Already-admitted model requests and Code Mode invocations are not atomically
revocable. Task answers and outcome acceptance never grant external-action approval.
