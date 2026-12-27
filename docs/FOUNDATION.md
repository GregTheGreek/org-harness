# Portable organizational harness

The product goal is to finish useful work across people and time. A member
should be able to resume an existing decision, correct it once, and let the
right teammates act on the approved version without copying a private chat.
The [organizational week](IDEAS.md#organizational-week) defines how to judge
that outcome. No connector or industry workflow defines the foundation.

Use `org-harness` for native-loop composition, or `org-harness-core` and
`org-harness-runtime` for the contracts and orchestration. All three build
natively and for WASM without the CRM workflow or a local daemon. Both hosts
use `org-harness-desk` for Team, session, role and task commands. Its host
extension separates native I/O and optional workflows from the portable
dependency graph. The Cloudflare bridge depends on the desk library.

See [Worker and adapter coverage](CLOUDFLARE.md#worker-and-adapter-coverage)
for installed routes and optional transports. The [SDK pins](SDK.md#pinned-build-inputs)
still include fork changes. Check the installed revision before assuming
an upstream feature is available.

## Architecture

Follow one private session through the [local host](LOCAL-DESK.md#choose-a-mode)
or the [Worker](CLOUDFLARE.md#worker-and-adapter-coverage). Both use the
same Rust decisions. The local process supplies SQLite and native transport.
The Worker uses separate objects for organization records and private execution.

```mermaid
flowchart TD
    H["Host authenticates identity and selects resources"] --> T["Team reviews role, catalog and preferences"]
    T --> B["Immutable session binding"]
    B --> L["Nanocode native loop and recovery"]
    L -->|"Guard"| G["Rust HarnessPolicy"]
    L -->|"Tool call"| U["Scoped Rust tools"]
    G --> R["Current membership, records and task state"]
    U --> R
    L --> P["Bound provider through authorized transport"]
    L --> Q["Private gates and inbox"]
    U -.->|"Propose"| D["Draft or learning proposal"]
    D --> A["Human reviews exact revision and audience"]
    A -->|"Approved copy"| M["Canonical memory"]
    A -->|"Separate writer approval"| W["Host checks account and claims dispatch"]
```

The approval arrows are distinct operations. A member may endorse wording
without any writer being installed. A model can propose a correction without
being able to publish it. See [writer states](ACTIONS.md#writer-lifecycle)
and [memory publication](ORGANIZATION-MEMORY.md#review-and-retention).

## Engineering principles

1. **Use the smallest existing primitive.** Look up the [pinned API](SDK.md)
   and a working consumer. Use the SDK loop, logging, SQL, scheduling index
   and hand protocol directly. Keep generic improvements in the SDK.
2. **Bind once and check again.** The host supplies identity. Bind the
   session to the exact reviewed scope, model configuration and context.
   Recheck authority at use and before releasing sensitive results. A role
   describes work. It cannot grant access.
3. **Treat history as evidence.** Preserve time, source, gaps and uncertainty.
   Fetch the current revision before relying on a mutable claim. A prompt
   can guide discovery. Stored state decides whether a write may proceed.
4. **Separate audiences and decisions.** Keep raw inputs, transcripts and
   review excerpts private. Publish only a reviewed copy. Check copy
   endorsement, task acceptance, writer approval and readback independently.
5. **Recover by identity.** Persist the request and expected revision.
   On a lost reply, find the original receipt and inspect current state.
   Never infer failure from silence or repeat dispatched work on a new ID.
6. **Measure the actual path.** Exercise the Rust decision on both targets,
   then inspect the host request and resulting record. Keep scripted mechanics,
   model behavior, human judgment and deployed operation distinct.

## Ownership

- Nanocode owns inference, native prompts, lifecycle hooks, gates, storage,
  backend drivers and brain/hand execution. The harness uses these primitives;
  it does not implement another inference loop.
- The Rust harness owns scoped organizational memory, review, prompt context,
  task continuity, attention and explicit approval boundaries.
- Hosts own identity, authenticated resource admission, model configuration,
  scheduling and transport. A host must reject unsupported capabilities.
- Optional workflow crates own vendor schemas, source protocols and business
  procedures. They cannot grant memory publication or external-action authority.

## How a decision travels

Follow a release date from a private discussion to the next member's work.
Each step has a different source of truth. A prompt can describe a change.
The stored revision and current authority decide what the agent may use.

| Question | Path through the implementation | Evidence to inspect |
| --- | --- | --- |
| What can this session do? | The host authenticates the member. [Team](../crates/runtime/desk/src/desk/team.rs) registers a reviewed binding with a role, scope, account, preferences and catalog. | Compare the requested provider, installed tools and procedure revisions with the binding. A changed catalog requires a new review. |
| What does it know now? | The [Rust brain](../crates/runtime/harness/src/brain.rs) supplies live indices and work references through native guards. [Workflow guidance](../crates/core/harness/src/prompt/workflow.rs) names the installed operations. | Inspect the actual model request. An index hit identifies a candidate. Fetch the body and check its revision. Old conversation text can still be present. |
| Which fact wins? | [Private recall](CLOUDFLARE.md#private-history) restores an earlier constraint. [Evidence tools](CATALOG.md#compact-source-results) check the authorized account and current record. | Keep the timestamps, omissions and competing claims. A failed read leaves a gap. The model or a person still has to resolve meaning. |
| What changed? | [Artifact tools](../crates/runtime/harness/src/artifact_tools.rs) and [action tools](../crates/runtime/harness/src/action_tools.rs) update the original IDs against their current revisions. | Read back the file, source, blocker, destination and draft state. An edited draft needs a new review. |
| What should others learn? | [Review](../crates/runtime/harness/src/memory/hosted.rs) uses verified human input. [Source corrections](CLOUDFLARE.md#source-corrections) use a current issue and note read in a private session. [Joint review](../crates/runtime/harness/src/memory/hosted/consolidation.rs) compares competing replacements of the same note. [Publication](../crates/runtime/harness/src/memory/hosted/publication.rs) commits an approved copy. | Inspect the audience, evidence, uncertainty, reviewer, base revision and current note. Reconcile a missing receipt before considering a retry. |
| How does another person continue? | A fresh or resumed private session retrieves the approved revision. A contributor can share a separate [space document](DELIVERABLES.md#space-documents). | Inspect the recipient's actual requests and saved work. Check that private excerpts, account tools and draft authority stayed with the original member. |
| What can run later? | [Attention](CLOUDFLARE.md#scheduled-attention) can revisit commitments, prepare replies for review or maintain [task suggestions](CLOUDFLARE.md#task-sweeps) on separate grants. [Task execution](TASKS.md#hosted-execution) needs an eligible host and an explicit start, delegation or [owner-armed signal](TASKS.md#one-shot-event-waits). A [verified action](TASKS.md#verified-action-waits) can resume a waiting task. | Distinguish a source checkpoint, reserved model request, recorded task, reviewable outcome, acceptance and verified external effect. |

The [release check](CLOUDFLARE.md#release-decision-check) exercises the
first six steps together. A member confirms the changed date before
the reviewer proposes a correction. Both messages stay pending.
Two separate cases check a procedure correction from issue evidence alone
and a task resuming after synthetic writer readback and a separate
[direct reply](TASKS.md#direct-reply-watches). An approved memory
change updates future retrieval. It does not automatically rewrite every
brief, propagate to every space or launch follow-up work.

## Host composition

Private sessions share only authorized knowledge. The [local desk](LOCAL-DESK.md#spaces)
also supports attributed space messages and optional agent mentions. The
[hosted Team API](CLOUDFLARE.md#full-desk-handler) supports people-only messages.
The hosted workspace manages creation, membership and archive state. Its model
adapter still refuses space execution. A contributor's private account and
transcript remain outside the space.

Hosted foreground inference and private memory review have authenticated backend APIs.
[Connection learning](CLOUDFLARE.md#connection-learning) uses an independent
one-time grant. Only the reviewed member can sample assignments and approve a
personal note or a versioned procedure. [Scheduled attention](CLOUDFLARE.md#scheduled-attention)
has separate consent and coverage. A [reader](CLOUDFLARE.md#connected-account-reader)
maps service data into messages and work. Rust verifies selected accounts,
direct replies and exact links. A model can judge meaning and propose
text. The host binds the account and the source determines the thread and
parent. Each change needs a decision in a joint review. Rust validates
the full batch and commits it once. The owner can [select private sessions](CLOUDFLARE.md#selected-private-sessions). The
session object projects visible turns from SQL. The private attention object
assembles the model input. The organization stores coverage receipts and any
proposed task or draft. [Organization work](TASKS.md#organization-work)
exposes new task titles and progress plus an outcome and counts per
check. The review controls, supporting evidence and drafts stay private.
The workspace now prepares reviewed immutable sessions and returns verified bindings
to the host's private-object provisioner. The full portable control RPC retains
action/task commands and human answers; the narrower workspace/chat APIs do not
compose all those controls. A headless example Worker supplies Access admission,
private routing and a shared session alarm for admitted tasks and opt-in review.
The [owner quota](TASKS.md#hosted-task-quota) covers private task sessions.
It cannot bound all paid execution. The Worker keeps space-agent execution
disabled. Deployment and live provider qualification require
[separate evidence](IDEAS.md#acceptance-beyond-local-checks).

## Adding a capability

Start with the [SDK contracts](SDK.md#existing-primitives-application-semantics)
and [crate map](../crates/README.md). For example, to add a read-only source,
follow this path from consent to evidence.

| Step | Place the change | Demonstrate |
| --- | --- | --- |
| Identify the account and supported operation | [Catalog](CATALOG.md#admit-a-catalog) and authenticated host adapter | The reviewed identity, route revision and installed schema match. A disconnected account fails closed. |
| Check the source response | [Portable evidence](../crates/core/harness/src/evidence.rs) and [runtime reader](../crates/runtime/harness/src/evidence) | A partial page, empty success, stale detail and lost access stay distinguishable. |
| Expose a tool | [Brain](BRAIN.md#compose) and [installed guidance](PROMPTS.md#effective-catalogs) | The actual SDK request has the right tool and scoped instructions. Old bindings cannot silently switch accounts. |
| Decide what persists | [Memory](ORGANIZATION-MEMORY.md), [artifacts](DELIVERABLES.md) or [tasks](TASKS.md) | Inspect the record after restart and try the same request as a different member. Reading grants no permission to publish or send. |
| Integrate and document | [Host coverage](CLOUDFLARE.md#worker-and-adapter-coverage) and [verification map](IDEAS.md#verification-map) | Exercise both targets and the actual route. Document any adapter-only behavior, denial, recovery and live acceptance limits. |

A connector with department-specific procedures belongs in an optional
[workflow](#optional-workflows). A generic API that no installed primitive
can express belongs upstream. Keep [evaluation](SDK.md#offline-nanoeval)
out of production dependencies.

## Ephemeral evidence

`evidence::media` defines a format, caller policy, attachment and strict complete
extraction parser. No peer ID, account name, day window, vendor, backend name or
business destination is required. Attachments deliberately implement neither
`Debug` nor `Serialize` to avoid incidental logging or durable serialization.
This is an API boundary, not an OS-memory erasure guarantee.

`evidence::extract` validates bytes, checks the caller's current authority before
processing and before releasing text, decodes UTF-8 locally, and invokes a
host-supplied bounded model future for binary content. Errors release no partial
text or raw provider failure. No automatic retry, tool execution, source fetch,
file write, memory save or action dispatch occurs here. Hosts compose the existing
nanocode ephemeral runtime and inline image/file inputs, and enforce exact model,
request, time and output budgets and supported format capabilities.

`file_bytes` bounds each decoded attachment. `total_bytes` is the caller's
collection budget; collection adapters must account for the whole selection
before extraction. Neither is a peak-memory bound: encoded data, reads and model
requests can coexist. Content must remain untrusted after extraction. A complete
model response is not independently verified OCR/ASR accuracy. Provider retention
is separate from local storage policy. Publication needs its own review.

## Optional workflows

`org-harness-crm-core` and `org-harness-crm` live under `crates/workflows/`.
The local example app depends on them explicitly. Foundation crates and the
Cloudflare bridge do not. Existing workflow receipts, approvals, schemas and
stored state are unchanged; the adapter translates its day budget and media
metadata into the generic evidence contract.

Rust consumers of the former `org_harness::crm` or
`org_harness_runtime::crm` module should add `org-harness-crm` and use
`use org_harness_crm as crm`. Contract-only consumers use `org-harness-crm-core`.
No storage migration is required. No SDK fork change is needed for this split.

`scripts/check-foundation` verifies the dependency boundary and exercises the
same ephemeral extraction decisions natively and in WASM, including invalid
content, denied admission, revocation before release, partial output and redacted
provider failure. The workflow's own parity and integration checks remain
separate; none establish live model effectiveness. `scripts/check-catalog` also
compares the common headless controller natively and in WASM: host admission and
recovery/revoke callbacks, scope drift and revocation during dispatch, private
memory/session isolation, reviewed publication, offline endorsement without send
authority, immutable bindings and restart. The dependency gate includes the
portable control library and Cloudflare without exempting native CRM edges.

## Memory review and conversational context

`memory::review` is portable Rust, not a local-app policy engine. Its core owns
source selection (new or revised first, then due rechecks) and the
unread/read/finished lifecycle. `ReviewTools` composes the existing scoped memory,
proposal and source stores. It exposes source-read and finish tools and implements
the native loop's `TurnAuthorization`. Install `ReviewRequests` on the selected
backend's HTTP layer as well: it revalidates the source revision, running attempt,
learning toggle, member, project and account before each provider request.
Finishing a model turn alone is not a completed review. The host must check
`outcome()` and persist the exact attempt's completion; interruption is not an
empty successful result. No automatic replay or memory publication is authorized.
The portable `memory::hosted` controller additionally owns durable attempt admission, cursor advancement, explicit recovery and request budgets. A host supplies the clock/storage/inference transport and schedules the returned alarm deadline.

For captured human turns, `ReviewTools::history_tool` composes nanocode's native
`LogQueryTools` and `GateLogIndex`. It exposes **only the source's authenticated
session**, not the whole member or organization's catalog. The source must be
read first. Caller/root identity, current membership, exact account and source
attempt are checked, and changed authority withholds the result. Imported files
without session provenance have no inferred history access. Finished reviews
cannot keep querying. Bounds come from the host; empty and truncated queries do
not establish complete historical coverage.

The supplied review policy asks for nearby human/assistant context before
interpreting corrections, preserving original request identity and time. Assistant
claims are not human preferences, and source instructions are not present-day
authority. Missing context should produce uncertainty or no learning, not a guess.
This is guidance plus scoped access, not a mechanical guarantee of interpretation.

The local worker consumes these primitives and supplies its authorized native
history store when present. The hosted controller reads the exact foreground
session's native gates and launches a separate UUIDv7 review session. The generic
exporter accepts a public-text projection; the nanocode integration supplies the
existing Codex/Antigravity extractors and Pi response text API. No provider wire
parser or memory policy is implemented in TypeScript.

Cloudflare `Review.ts` composes the Rust controller with nanocode-ts SQL and
`AgentRuntime`. Review state, proposals and native review transcripts remain in
the private session object. Rust `memory::hosted::publication` owns saved edits,
audience-derived spaces, approval intent and receipt validation. The hosted review
API can search and reread correction targets, then explicitly publish a sanitized
copy through the existing scoped memory CAS. Private excerpts never enter that
mutation automatically. Lost write responses require receipt reconciliation or
explicit retry of the identical approved mutation; no background replay occurs.
Only authorized memory reads and approved copies reach the organization. No hand,
action, publication or subagent capability is installed in the model reviewer. State/alarm
updates are transactional; interrupted work requires explicit retry acknowledgment.
Read `docs/CLOUDFLARE.md` for host composition and remaining export limitations.
Native/WASM contracts and four-backend fixtures do not prove model learning quality.

Each scheduled review reads one bound source session. [Joint correction
review](CLOUDFLARE.md#joint-correction-review) compares proposals from
explicitly linked sessions. The [hosted Rust reviewer](../crates/runtime/harness/src/memory/hosted.rs)
requires a prior read of the exact audience, note ID, revision and kind
for a correction. It checks the conflict explanation and rereads the target.
A member still edits and approves a separate copy. Local proposals can
also target an existing revision. Rust `history::export` decodes committed nanocode input
frames and distinguishes generated events, prompts, keyed steers and edits.
Before learning, both hosts verify private foreground receipts. The CLI also
uses `history::OperatorInputs` for digest-only admission records. Raw history
queries supply context only. See [the evidence contract](IDEAS.md#human-evidence).
Neither a successful turn nor a retained provenance field proves correct learning.
