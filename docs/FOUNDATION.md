# Portable organizational harness

The foundation is an organizational overlay on nanocode, not a connector or a
particular business workflow. Use `org-harness` for native-loop composition, or
`org-harness-core` and `org-harness-runtime` for the contracts and orchestration.
All three build natively and for WASM without the CRM workflow or a local daemon.
The optional `org-harness-desk` control library composes them for member-bound JSON
commands; both hosts share its Rust Team/session/role/task implementation. Its
explicit host extension isolates native I/O and optional workflows from the
portable control dependency graph. Cloudflare depends on this library, not the
native application. Existing local `hosted` exports remain compatible.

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

## Host composition

The local desk provides member-private conversations and shared organizational
knowledge, not shared-space conversations. Shared-space membership, sender and
review contracts exist in Rust. The hosted workspace adds space creation,
membership management and archive/reopen controls, but the service rejects space scopes until
authenticated host admission, space-owned account grants and history routing exist.
No contributor's private account or transcript becomes a space resource implicitly.

Hosted foreground inference and private memory review have authenticated backend APIs.
No browser UI is bundled; presentation is deferred to a separate project.
The workspace now prepares reviewed immutable sessions and returns verified bindings
to the host's private-object provisioner. The full portable control RPC retains
action/task commands and human answers; the narrower workspace/chat APIs do not
compose all those controls. A headless example Worker supplies Access admission,
private routing and a shared session alarm for admitted tasks and opt-in review.
Deployment, live provider qualification, aggregate paid-execution budgets and
shared-space execution remain open. See the [capability ledger](IDEAS.md#implementation-order) for the
remaining composition and acceptance gates. These gaps do not imply a new inference
loop, memory database or RBAC engine.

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

The hosted schedule currently reviews one bound source session, not an authorized
cross-session catalog. Local proposals can target an existing memory revision;
hosted model drafts have no typed kind/target fields, so the human editor selects
the correction target. Supported human prompts retain their identity; native
steers/edits currently produce explicit omissions and prevent a complete review.
Neither a successful turn nor a retained provenance field proves correct learning.
