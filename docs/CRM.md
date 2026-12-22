# Source-to-CRM notes

The first workflow appends source-grounded relationship notes to one existing company list entry.
It preserves existing notes and requires exact human review before dispatch.
It never changes stages, priorities, tasks, identities or membership.
It cannot create records, send messages, merge or delete.

Rust owns context selection, evidence checks, Attio request shapes, pagination, review, persistence and readback.
Nanocode owns the native inference loop and lifecycle hooks.
The browser only presents canonical state and authenticated commands.
No new SDK primitive is required.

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

1. Open **CRM**, then **Prepare from source**. Read the selected procedure and memory.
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
Use **Read back only** to inspect the intended field without another PATCH.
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

Metadata-only live source collection is described below. Semantic source collection, account onboarding, hosted CRM controls and broader CRM mutations remain separate work.
The portable Rust service accepts a host transport; the Cloudflare desk does not install that transport yet.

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
  "daemon_pid": 0,
  "child_pid": 0,
  "since": "EXACT_STATUS_GENERATION",
  "owner": "EXACT_STATUS_OWNER",
  "expires_at_ms": 0,
  "timeout_ms": 60000,
  "response_bytes": 2097152
}
```

This is the value of `sources`, not a standalone replacement CRM configuration.
Use the existing reviewed reader's status for `pid` → `daemon_pid`, `childPid` → `child_pid`, `since` and `owner`.
Replace the zero placeholders and expiry before starting the desk. Review the reader's account independently:
the socket protocol identifies its owning application/session generation, not the Telegram account itself.
The account label and connection revision record the host's reviewed binding, not independently discovered identity.
The socket and immediate parent must be owner-only and not symlinks.
The host checks the exact generation and current admission before and after every read.
An unsupported host, changed session, expired attachment or read failure must be resolved explicitly; no automatic rebind occurs.

Targets are an explicit allowlist of reviewed peer-to-company mappings, not an identity-discovery engine.
`entity_id` is the positive raw peer ID returned by the reader; `peer` is `user`, `chat`, `supergroup` or `channel`.
Rust builds the appropriate marked Telegram ID and verifies exact ID/type membership in the selected folder before and after collection.
A title match, historical association or another folder does not authorize access.
Exclude protected/private conversations when selecting targets; never infer inclusion from old memory.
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

1. Open **CRM → Collect live metadata**. Read the actual selected procedure and canonical memory.
2. Choose an approved target and completed UTC day interval (first day inclusive, end day exclusive).
3. Inspect the saved private receipt. The receipt list survives restart and supports pagination.
4. Choose **Prepare notes from this receipt**. The company mapping is fixed; cite exact observed metadata and retain its uncertainty.
5. Use the existing exact human review, designated-writer dispatch and readback workflow. Collection grants no write authority.

The model gets `crm_source_targets`, `crm_collect`, `crm_source_list` and `crm_source` only when this attachment is configured.
These run through the existing nanocode Rust function-tool API. No TypeScript loop or SDK fork extension is needed.
The collection request carries the current `crm_context` digest. Changed procedures, canonical memories, mapping or attachment invalidate evidence.
Receipts expire under `max_age_ms`; reusing an ID retrieves the original receipt and never refreshes its collection time.
After a lost response, inspect the receipt list or reuse the same ID. A failed/incomplete scan saves no receipt and advances no cursor.
Concurrent requests using one ID cannot overwrite the first saved receipt; inspect it on conflict.

### Coverage limitations

The current reader filters banned messages and does not expose unfiltered page counts or a reliable exhausted marker.
The collector therefore does **not** treat a short page as exhaustion. It follows strictly descending message IDs until it observes a message older than the requested start.
Repeated IDs, reversed ordering, malformed/empty pages or a page budget reached before that boundary fail without publishing partial evidence.
Time filtering happens in Rust; the reader's date flags can filter a page before reporting its size and are not used.

Even reaching the boundary establishes only the returned **visible metadata**, not complete unfiltered day or account coverage.
Receipt text and prompts preserve that limitation. An empty selected interval cannot prove silence.
No Calendar, member-DM expansion, semantic summary, delivery status or replies-owed inference is implemented here.
Changed/deleted source messages are not continuously watched; the receipt is an observation at its stated time, not a perpetual live view.
Do not use it to supply a routine that requires complete chat-day semantic evidence.
A future semantic collector must process bodies ephemerally without persisting them in model transcripts, tool outputs, logs or shared memory.

The local Unix adapter is host-specific; its policy, pagination, receipts and CRM evidence checks are portable Rust.
Cloudflare source transport and UI attachment are not installed. The existing hand architecture remains the place for a future remote host transport.
