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

Imported exports are snapshots, not a live Telegram connector or proof of complete account coverage.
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
They include incomplete pagination, duplicate membership, stale evidence, changed memory, lost acknowledgment and blocked replay.

No live CRM account, source account or model credentials are needed by these checks.
Scripted results do not establish model effectiveness, live provider acceptance or cloud deployment.

Live source collection, account onboarding, hosted CRM controls and broader CRM mutations remain separate work.
The portable Rust service accepts a host transport; the Cloudflare desk does not install that transport yet.
