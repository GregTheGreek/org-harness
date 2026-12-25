# Deliverables

The operator and task worker can produce saved text, Markdown, CSV and JSON files.
The desk's **Deliverables** page previews, edits and downloads their exact stored bytes.
Saving a task summary alone does not create a file.

## Workflow

1. Ask an authorized operator or task worker to prepare a concrete report, plan or data file.
2. The model discovers existing files with `artifacts_list` and reads relevant versions with `artifacts_read`.
3. `artifacts_write` saves full content, evidence references and explicit uncertainty.
4. The write returns metadata only after reading back the persisted revision.
5. Open **Deliverables**, inspect the content and download the selected revision.

The model should include the artifact ID and revision in its final handoff or task outcome.
A digest confirms the stored bytes, not factual correctness or business success.
Evidence and uncertainty fields are author-supplied claims, not independently verified citations.

The desk also supports manual creation and exact-revision editing without model calls.
Downloads remain private local files unless someone explicitly shares them outside the harness.

## Boundaries

Each file belongs to one organization, member, project and bound account.
Other sessions in that exact scope can discover and revise it.
Organization-memory access does not grant access to another member's files.
Model tools recheck membership before access and before returning results.
Already admitted writes and previously disclosed data cannot be recalled by later revocation.

Files are neither sources nor shared memory.
Saving one does not trigger learning, publish a note, approve a message, send content or accept a task.
The periodic memory reviewer receives no artifact tools.
Its source coverage does not silently expand to generated material.

Previews render plain text, not executable HTML or Markdown.
Downloads preserve content, including potentially unsafe spreadsheet formulas.
Inspect untrusted content before opening it in another application.
No arbitrary filesystem paths, remote URLs, shell commands or binary attachments are accepted.

## Revisions

`expected: null` creates a new ID.
A positive `expected` replaces that exact current revision on the same ID.
Every saved version retains its content, evidence, uncertainty, session, task and timestamp.
Older versions remain readable and downloadable.

Concurrent edits have one winner.
Stale edits fail instead of overwriting newer work.
After an uncertain response, read the known ID before deciding what remains necessary.
The store does not retry a write or create a duplicate automatically.

Current metadata and immutable versions share a nanocode SQL transaction.
Native SQLite and Cloudflare SQL use the same Rust implementation.
This adds separate tables without changing existing memory, action or session formats.

## Host integration

`ScopedArtifacts` lives in `org_harness::artifacts`.
`Brain::tools` installs `ArtifactTools` through nanocode's existing tool host.
`HarnessPolicy` selects deliverable guidance only when all three tools are available.
No separate inference loop or TypeScript policy implementation exists.

Callers supply record, result and page budgets.
A file exceeding its byte budget returns an error rather than silently truncating content.
Listing respects both item and byte budgets, returning metadata pages with an explicit `next` cursor.
Read and write operations use complete UTF-8 documents, not streaming uploads.

The local API accepts `artifact_list`, `artifact_read` and `artifact_write` operations.
The existing authenticated member endpoint owns scope selection.
Clients cannot supply an alternate member or account through these operations.

```json
{"op":"artifact_write","write":{"id":"renewal-plan","expected":null,"document":{"title":"Renewal plan","summary":"Evidence and next steps","kind":"markdown","body":"# Plan\nReview the evidence before outreach.","evidence":"Imported meeting note, revision 1","uncertainty":"Dates and recipients need confirmation."}}}
```

```json
{"op":"artifact_read","id":"renewal-plan","revision":1}
```

The Cloudflare session manifest exposes the same model tools.
It does not expose a public download gateway or deploy hosted user authentication.
Local workspace export includes current versions only.
Stop the desk and back up its complete state directory to preserve every revision.
Deletion and revision pruning are not implemented.
Binary upload/download, native conversation attachment continuity and exact-revision
hand staging are also not installed. Model artifact tools in a hosted session do
not imply a hosted artifact browser or download gateway. See the
[S2/S3 gates](IDEAS.md#implementation-order); text storage alone does not close them.

## Verification

Credential-free checks cover revision conflicts, concurrent writers, lost acknowledgments, restart recovery, pagination, byte limits and private scope isolation.
Portable tool checks cover membership revocation and separation from actions and memory.
The local desk API checks manual revision and readback.

The Cloudflare suite drives write, read and post-restart revision through all four compiled native backend loops.
These providers are scripted.
The checks establish persistence and policy mechanics, not live-model document quality or production deployment.
