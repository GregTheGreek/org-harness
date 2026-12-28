# Source-to-CRM notes

This workflow is optional. [Organizational evaluations](SDK.md#live-codex-comparison)
exercise local draft records only. No CRM credentials, connected chat sources,
media, designated writers or remote readbacks enter that comparison.
A pending message draft provides no evidence of a successful CRM write.

The first workflow appends source-grounded relationship notes to one existing company list entry.
It preserves existing notes and requires exact human review before dispatch.
It never changes stages, priorities, tasks, identities or membership.
It cannot create records, send messages, merge or delete.

Rust owns context selection, evidence checks, Attio request shapes, pagination, review, persistence and readback.
Nanocode owns the native inference loop and lifecycle hooks.
The local HTTP adapter exposes canonical state and authenticated commands.
No new SDK primitive is required.

## Choose an evidence path

The [optional workflow](FOUNDATION.md#optional-workflows) is available to
a configured native host. The Worker has no CRM transport. A host can
reuse the [evidence primitives](FOUNDATION.md#ephemeral-evidence) without
installing this connector or its writer.

| Input | What can persist | What the receipt permits |
| --- | --- | --- |
| [Explicit import](#private-context) | The approved document itself | Prepare a note against a snapshot. Only import material intended for retention. |
| [Live metadata](#live-source-attachment) | IDs, timestamps and direction | Cite the observed activity with its limitations. No inference about message content. |
| [Observed text](#ephemeral-observed-text-summaries) | Screened summary, evidence IDs and coverage limits | Prepare an explicitly incomplete addition for separate review. |
| [Confirmed day](#confirmed-complete-day-summaries-and-writer-handoff) | Summary and coverage evidence after two matching traversals | Fill the exact pending summary in an existing plan. A separate designated writer owns application. |

The [authenticated local API](LOCAL-DESK.md#connect-without-a-ui) wraps each
[CRM command](../apps/local/src/crm.rs) inside `{"op":"crm","command":{"op":"context"}}`.
Replace the inner object for other operations. A model tool name and a
host command have different authority. Review all [host settings](#host-configuration)
before connecting an account.

## Private context

Import selected procedures, historical memory and source exports into a dedicated desk.
Existing sources and memories remain private to the member.
Historical memory does not override the selected current procedure or grant write authority.
Do not import an entire private archive into shared organizational memory.

Start the ordinary desk once to initialize its state directory, then stop it.
Create a local manifest outside Git:

```json
{
  "sources": [
    {"id":"crm-procedure","title":"Current CRM procedure","path":"/absolute/path/procedure.md"},
    {"id":"source-export","title":"Reviewed source snapshot","path":"/absolute/path/source.txt"}
  ],
  "memories": [
    {"id":"crm-context","title":"Historical operational correction","path":"/absolute/path/memory.md"}
  ]
}
```

```sh
target/debug/org-harness-local crm-import /path/to/desk owner /path/to/manifest.json
```

Import makes no network calls and publishes nothing to shared memory.
It preserves memory text verbatim with dated-reference provenance.
A repeated identical import is idempotent; conflicting IDs require explicit review in the desk.
An interrupted import can be partial. Reuse the same manifest to reconcile it.

The selected procedure should contain the actual applicable account, scope and workflow restrictions.
The model must read `crm_context`, rather than assume that a file exists in its context.
`crm_context` returns the procedure, selected current memory revisions and a digest.
Changed or forgotten memory invalidates an unexecuted proposal.

## Host configuration

No connector activates automatically. A host operator must review the route and configure its exact scope.
Deploy this adapter only on the designated writer or an explicitly approved writer gateway.
Existing CLI-first procedures and fallback conditions remain applicable.
Configuring this adapter is not permission to bypass the existing writer or install another writer.

Create a private `crm.json`, using actual provider IDs and caller-selected limits:

```json
{
  "scope":{"organization":"personal","principal":"owner","project":"executive"},
  "policy":{
    "account":"business-crm",
    "connection_revision":"reviewed-connection-1",
    "workspace":"WORKSPACE_UUID",
    "list":"LIST_UUID",
    "attribute":"NOTES_ATTRIBUTE_UUID",
    "writer":"owner",
    "procedure":"crm-procedure",
    "memories":[{"space":{"visibility":"personal","organization":"personal","principal":"owner"},"id":"crm-context"}],
    "page_items":100,
    "max_pages":20,
    "review_ttl_ms":300000
  },
  "endpoint":"https://api.attio.com",
  "expires_at_ms":0,
  "timeout_ms":15000,
  "response_bytes":2097152,
  "route":"reviewed_rest_adapter"
}
```

Replace zero with an explicit future Unix expiry in milliseconds before loading the file.
The other numbers illustrate caller policies, not built-in allowances.
An approved gateway may replace the endpoint and preserve the same Attio paths and response shapes.
HTTPS is mandatory; redirects and embedded credentials are rejected.

```sh
export CRM_CONFIG=/private/path/crm.json
export CRM_AUTHORIZE=selected-workspace-data-to-reviewed-crm-adapter
# Supply CRM_TOKEN through the approved host credential mechanism, never this file.
scripts/desk /path/to/desk
```

Read/prepare access does not enable writes.
Only the designated writer host may additionally set:

```sh
export CRM_WRITE_AUTHORIZE=designated-writer-exact-reviewed-notes
```

Every write still requires an authenticated human command approving the exact saved digest.
Connection settings stay pinned within the running host. Restart after revocation or policy changes; expiry applies at each request boundary.
Do not change the writer route while an outcome remains uncertain.

## Desk workflow

1. Read the selected procedure and memory through the optional CRM API.
2. Supply the canonical company ID, exact source excerpt, proposed addition and uncertainty.
3. The adapter checks the company, writable `notes` schema and all list pages within the caller budget.
4. Inspect the existing notes, exact proposed result, source revisions and private context.
5. Approve only on the designated writer. The adapter checks current state again, records its claim, then dispatches once.
6. Inspect intended-field readback. HTTP success alone never marks completion.

The native operator exposes `crm_context`, `crm_prepare`, `crm_read` and `crm_list` when configured for its exact scope.
No approval or execution tool is exposed to the model.
Existing memory tools can propose a subsequent learning correction through their separate review boundary.
CRM completion never publishes memory automatically.

Imported exports are snapshots, not live source coverage. The optional reader attachment below collects a separate metadata-only receipt. Neither establishes complete account coverage.
They cannot establish current silence, replies owed or delivery.
Evidence matching checks exact excerpts and revisions, not whether the proposed interpretation is correct.
Human review remains responsible for semantic fit and confidential content.

## Recovery

An uncertain dispatch retains a durable per-target claim, including after restart.
A different request ID cannot write around that claim.
Use `{"op":"crm","command":{"op":"reconcile","id":"RUN_ID"}}` with the
saved ID to inspect the intended field without another PATCH.
A matching result verifies observed state, not which actor caused it or broader business success.
A mismatch remains uncertain and blocks further writes until an authorized operational reconciliation.
There is intentionally no automatic unlock, lease-expiry retry or emergency overwrite.

Attio field updates do not provide a conditional compare-and-swap in this adapter.
The adapter checks notes before dispatch and reads them back afterward.
The designated-writer requirement reduces competing writes but cannot make concurrent external UI edits atomic.
Do not claim conflict-free updates against independent writers.

## Verification

`scripts/check` includes credential-free Rust checks and the real local desk's existing checks.
`scripts/check-crm-parity` compares identical Rust preparation, review, request shaping and readback commands natively and in WASM.
The CRM checks cover real loopback HTTP and a scripted provider inside nanocode's native Rust inference loop.
They include incomplete pagination, duplicate membership, stale evidence, changed memory, lost acknowledgment and blocked replay. Source checks additionally exercise the real Unix socket protocol, session-generation changes, admission denial, discarded message bodies, metadata-to-reviewed-write flow, page limits and native/WASM collection parity.

No live CRM account, source account or model credentials are needed by these checks.
Scripted results do not establish model effectiveness, live provider acceptance or cloud deployment.

The [portable service](../crates/workflows/crm/src) accepts a host transport.
Test the [local binding](../apps/local/src/desk/team.rs) separately from
the [contract and store](../crates/workflows/crm-core/src). Neither the
foundation nor the Cloudflare bridge acquires this dependency.

## Live source attachment

The local host can attach an **already-running authenticated Tellatio front socket**.
It never opens another Telegram client, unlocks credentials, changes the launcher's integrity baseline,
starts/restarts the daemon, bypasses its application-owner admission check, or falls back to another reader.
The existing daemon owns session serialization and the shared lock. A denied or changed session stops collection.
Use the desk from the same approved application run as that reader.

The first collection mode deliberately retains **message metadata only**: message ID, UTC timestamp and inbound/outbound direction.
Message text, sender names, phones and other response fields are discarded before tools return or any receipt is stored.
Receipts are member/project-private SQL records, not imported learning sources or shared memory.
This is not an implementation of conversation summarization or the existing routine's full write plan.
Do not replace that routine or its designated writer with this adapter without a separate route review.

Add an optional `sources` object to the private CRM host configuration:

```json
{
  "policy": {
    "account": "reviewed-message-account",
    "connection_revision": "reviewed-reader-1",
    "targets": [
      {"id":"selected-room","peer":"supergroup","entity_id":"123456","company":"EXISTING_COMPANY_UUID","folder":"Approved sales folder"}
    ],
    "page_items": 100,
    "max_pages": 20,
    "max_age_ms": 300000
  },
  "socket": "/absolute/private/reader/daemon.sock",
  "protocol": "local_daemon",
  "daemon_pid": 0,
  "since": "EXACT_STATUS_GENERATION",
  "owner": "EXACT_STATUS_OWNER",
  "expires_at_ms": 0,
  "timeout_ms": 60000,
  "response_bytes": 2097152
}
```

This is the value of `sources`, not a standalone replacement CRM configuration.
Use the existing reviewed reader's status for `pid` → `daemon_pid`, `since` and `owner`.
Replace the zero placeholders and expiry before starting the desk. Review the reader's account independently:
the socket protocol identifies its owning application/session generation, not the Telegram account itself.
The account label and connection revision record the host's reviewed binding, not independently discovered identity.
The socket and immediate parent must be owner-only and not symlinks.
The host checks the exact generation and current admission before and after every read.
An unsupported host, changed session, expired attachment or read failure must be resolved explicitly; no automatic rebind occurs.

`local_daemon` attaches the in-process Tellatio daemon: no `child_pid`, fixed
`--format json`, explicit `--peer`/`--folder` selectors (including negative IDs), successful exit code and exactly one JSON stdout value. Rust
checks admission and the exact PID/generation/owner again before releasing data.
The older MCP-child front remains supported as `protocol: "mcp_child"` (the
backward-compatible default); it additionally requires the reviewed nonzero
`child_pid`, its `json` response field and timeout range 1000..600000 ms. The
protocol is host-selected, never auto-detected, downgraded or retried. Mixed
bindings are refused. Changing protocol/build requires review and reattachment;
no launcher installation, integrity re-baselining or daemon restart is automatic.

Targets are an explicit allowlist of reviewed peer-to-company mappings, not an identity-discovery engine.
`entity_id` is the positive raw peer ID returned by the reader; `peer` is `user`, `chat`, `supergroup` or `channel`.
Rust builds the appropriate marked Telegram ID and verifies exact ID/type membership in the selected folder before and after collection.
A title match, historical association or another folder does not authorize access.
Exclude protected/private threads when selecting targets; never infer inclusion from old memory.
No folder names, account details or customer mappings are baked into the code.

Explicitly opt in on the host:

```sh
export CRM_SOURCE_AUTHORIZE=existing-session-selected-peer-metadata-only
```

All limits above are examples of host policy. The reader protocol accepts timeouts from 1000 through 600000 milliseconds.
The same total deadline covers status, read and status verification. Response and aggregate receipt budgets fail explicitly.
Connection settings stay pinned for the running host; restart with a reviewed configuration to change or revoke them.
Reader-side admission revocation is checked on each request. There is no new per-tool RBAC engine.

### Collect, inspect, prepare

1. Read the actual selected procedure and canonical memory through the optional CRM API.
2. Choose an approved target and completed UTC day interval (first day inclusive, end day exclusive).
3. Inspect the saved private receipt. The receipt list survives restart and supports pagination.
4. Prepare notes from the exact receipt through `crm_prepare`. The company mapping is fixed; cite exact observed metadata and retain its uncertainty.
5. Use the existing exact human review, designated-writer dispatch and readback workflow. Collection grants no write authority.

The model gets `crm_source_targets`, `crm_collect`, `crm_source_list` and `crm_source` only when this attachment is configured.
These run through the existing nanocode Rust function-tool API. No TypeScript loop or SDK fork extension is needed.
The collection request carries the current `crm_context` digest. Changed procedures, canonical memories, mapping or attachment invalidate evidence.
Receipts expire under `max_age_ms`; reusing an ID retrieves the original receipt and never refreshes its collection time.
After a lost response, inspect the receipt list or reuse the same ID. A failed/incomplete scan saves no receipt and advances no cursor.
Concurrent requests using one ID cannot overwrite the first saved receipt; inspect it on conflict.

### Coverage limitations

Ordinary reads filter banned messages and do not expose raw page counts or a reliable exhausted marker. The opt-in complete-day mode below requires the separate versioned coverage-page contract.
The collector therefore does **not** treat a short page as exhaustion. It follows strictly descending message IDs until it observes a message older than the requested start.
Repeated IDs, reversed ordering, malformed/empty pages or a page budget reached before that boundary fail without publishing partial evidence.
Time filtering happens in Rust; the reader's date flags can filter a page before reporting its size and are not used.

Even reaching the boundary establishes only the returned **visible metadata**, not complete unfiltered day or account coverage.
Receipt text and prompts preserve that limitation. An empty selected interval cannot prove silence.
Metadata collection does not supply semantic summaries. No Calendar, member-DM expansion, delivery status or replies-owed inference is implemented.
Changed/deleted source messages are not continuously watched; the receipt is an observation at its stated time, not a perpetual live view.
Do not use it to supply a routine that requires complete chat-day semantic evidence.
Observed-only semantic collection below retains these limits. Complete-day collection uses a stricter reader contract and does not upgrade old receipts.

The local Unix adapter is host-specific; its policy, pagination, receipts and CRM evidence checks are portable Rust.
Cloudflare source transport is not installed; presentation is a separate project. The existing hand architecture remains the place for a future remote host transport.


## Ephemeral observed-text summaries

The `collect_semantic` command reads one completed UTC day from the
same reviewed peer/reader. It sends only selected message IDs/text plus the exact
current procedure, canonical memories and observation metadata to a separate
nanocode Rust run. It does not pass raw messages to the foreground agent.

This is **review-only observed evidence**, not the complete chat-day evidence
required by a scheduled sync plan. Never use it to fill missing/capped routine
summaries, infer silence, or expand a peer/company mapping. The existing approved
writer remains authoritative; enabling this helper grants no CRM write authority.
Historical memory never authorizes reinstating an old transcript-sync design.

### Semantic model configuration

Keep the existing `sources` attachment and its metadata authorization. Add a
`semantic` object to the private `CRM_CONFIG`:

```json
{
  "policy": {
    "revision": "summary-policy-1",
    "backend": "codex",
    "model": "YOUR_ENABLED_MODEL",
    "input_bytes": 1048576,
    "output_bytes": 262144,
    "verbatim_words": 4,
    "summary_chars": 400,
    "excluded_terms": ["YOUR_PRIVATE_EXCLUDED_TOPIC"]
  },
  "timeout_ms": 30000,
  "output_tokens": 1024,
  "expires_at_ms": 1800000000000
}
```

These are example caller budgets/expiry, not defaults. `output_bytes` bounds the
whole provider response stream (including framing) as well as the parsed reply. Select actual excluded
subjects from your current procedure; never publish the private configuration.
The policy's backend must equal `OPERATOR_BACKEND`; its explicit model may be a
different, cheaper model on that backend. Authentication uses the existing Rust
backend configuration described in the operator documentation; no credential
fallback or second source client is introduced.

Separately authorize disclosure:

```sh
export CRM_SEMANTIC_AUTHORIZE=selected-message-bodies-to-configured-model-ephemeral
```

Confirm the configured model and the target before enabling this route.
The host grant makes model tools available within that scope. Unsupported/mismatched backend,
expired attachment/model grant, source read failure or input budget overflow
fails closed; there is no truncation, fallback or automatic retry.

### Storage and validation

- Reuses nanocode's existing Rust `MemoryStore`, lifecycle guard and native
  backend adapters. No new SDK primitive, fork change or TypeScript loop.
- One model request per helper invocation, no hand or tools. Attachment mode adds
  one extraction invocation per binary attachment plus the final summary invocation. Raw prompts, temporary checkpoints and
  provider replies exist only in the helper's in-process memory. The runtime is
  shut down on success/error/timeout, with no file/gate-log history attached.
  If the caller disconnects, the dispatched helper finishes its bounded cleanup;
  it cannot publish a receipt or execute a tool on its own.
- Explicit prompt-cache markers are removed; Responses requests use `store:false`
  without conversation/previous-response linkage. This is **not** a guarantee of
  provider-side zero retention, secure erasure of RAM, OS swap or crash dumps.
  Review those independently before enabling raw-message disclosure.
- The Rust contract accepts only `{text,message_ids}`: nonempty paraphrase, at
  most the configured limit (never above 400 characters), unique observed IDs,
  no extra fields. Prompts request one to three sentences describing observed
  asks, commitments and next steps. Observed-only collection withholds media and
  service evidence; complete-day collection uses the explicit content rules below.
- Rejects numbers, contact/link/quote markers, configured exclusions, selected
  sensitive-topic markers, whole-message copying and normalized shared word runs
  of the caller-selected `verbatim_words` length. Malformed/unsafe/empty output
  and provider errors return fixed diagnostics, never raw content.
- This is conservative screening, **not** proof of semantic accuracy or complete
  confidential-content detection. Human review is mandatory. An accurate summary
  can still be sensitive; do not approve it merely because it passed validation.
- Only a validated short summary, supporting IDs, observation metadata, exact
  policy and context digest are stored privately. No raw-body hashes, source
  imports, learning candidates or shared organizational memory are created.

Inspect receipts after restart via the desk or `semantic_source`. The combined
source list uses its returned opaque `next` cursor and distinguishes `metadata`
from `semantic` receipts. Metadata and semantic requests have separate ID spaces.
A repeated semantic ID returns its original receipt, not a refresh or model rerun.
Changed source grants, mapping, procedure, memory, semantic policy or expiry block
reuse and CRM dispatch. The added semantic-policy context field also invalidates
reviews/receipts made with the older context shape: inspect them and collect/prepare
a new review rather than reusing an old approval. A failure before validation/commit saves no receipt. A lost acknowledgement after
commit may leave a validated receipt: inspect the list or retry the same ID first.
A user may deliberately start another collection, which is a new disclosure, not
an automatic retry.

The model receives `crm_collect_semantic` and `crm_semantic_source` in addition to
the metadata tools. Desk API commands are `collect_semantic` with the existing
collection request and `semantic_source` with its ID. Cite `semantic:<id>`, revision
1, with the **exact summary text** as excerpt and the returned **addition** as notes.
The addition prefixes the UTC day and incomplete-coverage label, so that limitation
travels into CRM rather than existing only in a private review. Include the
entire returned coverage warning in `uncertainty`; the Rust evidence check enforces
this. Pass the saved summary and labelled addition unchanged. A distinct proposed change needs
separate evidence rather than rewriting a validated summary.

The existing review digest, designated writer, dispatch claim and intended-field
readback remain mandatory. No sends, stage/priority changes, tasks, new records or
memory publication are enabled. The Worker has no semantic transport. For a complete-day receipt, use the
[separate plan handoff](#confirmed-complete-day-summaries-and-writer-handoff).


## Confirmed complete-day summaries and writer handoff

The complete-day collection API uses the same Rust backend, current
procedure, canonical memory, private receipts and explicit disclosure grant as
observed-only collection. It does not grant the helper or desk new write authority.

### Reader requirement

The attached Tellatio build must include `7d52b49` or a compatible reviewed build implementing `msg read --coverage`: a version-one
`messages.getHistory` response header with the resolved marked peer, requested
limit/offset, raw/filtered/unavailable row counts and explicit raw-empty exhaustion.
The call still goes through the authenticated existing front socket and its
serialization. The ordinary read path remains unchanged. Older readers fail
closed; there is no fallback to guessing completeness from a short page.

Review/install that reader build using the existing launcher integrity procedure,
then review the new attachment generation and configuration. This feature neither
installs a reader, updates an integrity baseline nor restarts a live session.
Use `page_items` in 1..100. `max_pages` bounds **each of two full passes**; all
response, aggregate proof, input and age limits still apply. A larger required
scan is an explicit policy decision, not automatic budget expansion.

The portable Rust collector:

1. Traverses from the newest page with exact peer and exclusive offset binding.
   Strict descending IDs and nonincreasing dates are required; numeric ID gaps
   alone are not evidence of missing messages.
2. Refuses any filtered/unavailable rows, unsupported response, failed read or
   budget exhaustion. Short pages continue. It terminates only at an observed
   message strictly older than the inclusive day start or a raw empty response.
3. Repeats the traversal and compares the complete metadata chain and selected
   text and supported media fields in memory. A changed read (including preview,
   poll or content type) fails **before model disclosure**. Every selected row must
   have an explicit content classification; unsupported rows block the entire day.
4. Sends the confirmed selected text to the existing ephemeral helper. Only the
   screened paraphrase, supporting IDs and body-free coverage proof persist;
   neither source bodies nor their hashes are saved. Receipts without media extraction are format three
   with a body-free message-ID/content-kind manifest, visible in the desk. Old
   format-two text-only receipts retain their old coverage contract; format-one
   observed summaries remain readable but cannot fill a plan. Current policy and
   context checks still block stale handoffs.

### Supported content and withheld days

The reader serializes Telegram fields and, only with the separate opt-in below, streams selected attachments into bounded memory. Rust owns interpretation, completeness, backend admission, extraction, privacy screening, citations and summary eligibility. No URL fetch or new source client is enabled.

- **Text:** nonempty visible message text.
- **Link previews:** message text plus an explicit empty preview or the ready
  preview's title, description, URL, site and author. All stay in memory. Pending,
  not-modified and richer attributed previews are withheld. Linked pages, preview
  images, embeds and cached articles are **not read**; summaries cannot claim they
  were. This is preview evidence, not analysis of the linked document.
- **Regular polls:** question, options and full non-minimal aggregate results,
  including state and deadlines. Missing totals, invalid option/count mappings
  and quizzes are withheld. Recent-voter identities are excluded by the reader;
  aggregates cannot establish who committed to anything.
- **Membership events:** add/remove member and joins by link/request are recorded
  by kind, without participant IDs or service payload. They remain in traversal
  counts for exact writer-plan matching, but never enter model message evidence
  or support summary citations. They are not verified business activity.
- **Opt-in attachments:** photos, Ogg/Opus voice notes, PDF and UTF-8 plain-text files through the explicit extraction path below. Without it, all attachments remain withheld.
- **Still withheld:** video, stickers, contacts, locations,
  payments, pinned-message references, migrations, history clears, title changes
  and unknown service/media kinds. A caption does not prove attachment contents.
  No placeholder summary for empty or membership-only days. These need a separate
  reviewed interpretation path, not a weakened coverage gate.

The selected-message disclosure consent also covers preview and poll text. Each
textual field is screened separately for verbatim reuse (including short poll
options), in addition to the existing exclusions. Unsupported content and changed
reads are rejected before model disclosure. Model output citing only a service
row is rejected before saving. The foreground loop, durable logs, shared memory
and exported plan receive no raw text, poll options, preview URLs or voter IDs.

This establishes traversal of **available selected-chat history**, not recovery
of deleted/hidden messages or a transactional snapshot. Two matching reads cannot
rule out changes between/after reads. It is not whole-account, cross-chat,
Calendar/member-DM, silence or replies-owed evidence. Human accuracy and
confidentiality judgment remains necessary. The model provider's retention policy
is still separate from this application's in-memory handling.

### Opt-in ephemeral attachment extraction

Add `media` inside `semantic` in the private `CRM_CONFIG`, for example:

```json
{
  "revision": "media-policy-1",
  "formats": ["image/jpeg", "image/png", "audio/ogg", "application/pdf", "text/plain"],
  "file_bytes": 4194304,
  "day_bytes": 8388608,
  "text_bytes": 131072
}
```

These are caller-selected limits, not defaults. The complete example format set
requires the Antigravity **Gemini API** route. With another enabled backend,
remove unsupported formats explicitly; encountering one still withholds the day.
There is no fallback model, caption-only answer or implicit credential switch.

| Attachment | Pinned Rust adapter support |
| --- | --- |
| Telegram full still photo (JPEG); JPEG/PNG document | Claude, Codex, Antigravity, Pi |
| Ogg/Opus voice note | Antigravity Gemini API, using nanocode inline `UserInput::File` |
| PDF document | Claude and Antigravity Gemini API |
| UTF-8 plain-text document | Locally decoded in Rust; all four summary backends |

These are verified adapter paths, not an assurance that an arbitrary model on
that backend understands the format. Setup rejects unsupported backend/format
combinations before loading credentials. Actual provider/model acceptance and
accuracy still require separate authorized live verification.

Authorize both boundaries explicitly:

```sh
# In the reviewed existing Tellatio daemon's environment:
export TELLATIO_EPHEMERAL_MEDIA_AUTHORIZE=selected-day-media-in-memory-no-files
# In the desk's environment, in addition to the existing grants:
export CRM_MEDIA_AUTHORIZE=selected-day-media-to-configured-model-ephemeral
```

Use Tellatio `60709a9` or a compatible reviewed build with `msg read --coverage --ephemeralMedia <JSON>`
and the explicit `local_daemon` attachment. The legacy MCP attachment does not
support this mode. Review/install through the owner-controlled integrity process;
this code never installs, re-baselines or restarts a reader. Existing disk-media
transfer/write guards remain unchanged; the new permission admits only this
bounded, read-only, in-memory path. Keep `TELLATIO_WRITE_GUARD=enforce` and ordinary
writes denied. The new flag does not admit commands outside the served read list.

- Only selected-day rows from unfiltered coverage pages are fetched. The reader
  uses the existing client and a bounded memory writer, never an output filename,
  file upload service, shell converter, external link or durable cache. Photo
  selection uses the full largest available still image, not a thumbnail.
  Filenames, file references and access hashes are not returned. Protected,
  self-destructing, spoiler, animated, unknown or unsupported media are withheld.
- Both passes compare selected bytes, attachment identity, captions and content
  kind before any extraction model request. File and whole-day byte ceilings
  fail closed; no truncation. `day_bytes` bounds decoded selected bytes **per
  pass**, not peak process memory: base64, response copies and two passes consume
  more RAM. Configure source response, harness state and semantic wire budgets
  accordingly; extraction output also obeys `text_bytes`, `output_bytes` and
  `output_tokens`. Excess output withholds the day rather than losing pages.
- Rust validates the strict envelope, canonical base64, exact size, format and
  basic format signatures. This is not a full codec validator. A fresh nanocode
  memory-only run extracts each binary attachment with zero tools and one model
  request; a wire gate refuses omitted media. Plain UTF-8 files are decoded
  without an extraction call. No source instructions are executed.
- Only strict `{status:"complete",text:...}` extraction is eligible. Partial,
  unreadable, empty, malformed, failed or over-budget extraction withholds the
  day. Model-reported completeness is not independently verified OCR, ASR or
  document accuracy. The final separate summary helper receives extracted text
  and the exact current procedure/memory, not raw binary data.
- Captions and intermediate text participate in verbatim-copy screening. All raw
  data is discarded after use; no bytes, bodies, intermediate transcripts,
  filenames or content hashes enter SQL, foreground history, imports or shared
  organizational memory. In-process ephemerality does not guarantee provider
  zero retention or secure erasure from swap/crash dumps.
- Format-four receipts retain only the screened summary, existing metadata,
  content kinds and extraction policy. Formats one through three keep their old
  meaning. Policy/instruction changes affect the current context digest and
  invalidate old handoffs; recollect and review rather than reusing approval.
  Review the configured formats, budgets, disclosure consent and coverage limits.

### Supply the existing approved writer, do not replace it

1. Inspect the exact complete-day receipt with `semantic_source`.
2. Use `summary_plan_digest` on the existing version-one dry-run JSON. Review the
   summary and confirm confidentiality/accuracy. Rust requires a fresh plan
   (not future or older than three hours), no read errors, supported write
   classes and valid interaction identities. This is structural validation,
   **not approval of those actions**.
3. The selected pending `interaction.upsert` must match the exact external ID,
   UTC day, peer type, reviewed folder, approved company association, count,
   newest ID/timestamp and cursor range. Only company-linked interactions are
   supported; person-linked destinations and incomplete incremental-day plans
   are refused rather than guessed. Direction and participant classification
   stay owned by the existing writer, not inferred from `out` flags.
4. Save the plan returned by `fill_summary_plan`. Rust changes only that interaction's `summary`, preserving
   every other value and its original generation time. Input/output digests bind
   the handoff; no refreshed timestamp, cursor update, CRM request, apply command
   or approval record is created. Already-filled summaries are not overwritten.
   Continue from the exact saved file for other pending summaries.
5. Run the existing writer's `sync --validate-plan <exact-file>`, review the
   **whole** exact plan and use its existing isolated, approved apply path.
   Validation and export grant no apply authority. Stop on apply errors;
   reconcile previous effects before retrying, and verify intended fields.

Desk API operations are `collect_day`, `semantic_source`, `summary_plan_digest`
and `fill_summary_plan`. The last accepts `{id,plan,digest}` and returns the
summary-enriched plan, digests, coverage, external ID and remaining summary count.
The model gets `crm_collect_day`, but no plan-export approval or apply tool.
Every reuse/export rechecks current source/model grants, procedure/memory context,
folder binding and receipt age. A stale receipt requires a new collection ID;
export does not refresh evidence. No live credentials are needed for the native,
WASM, mock socket, model-isolation or current-writer-contract checks.

Hosted source attachment and live reader/provider/writer acceptance remain open.
The generic reviewed-notes adapter is separate from this plan handoff: do not use
it to bypass the established sole-writer route.
