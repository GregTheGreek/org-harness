# Deliverables

The operator and task worker can produce saved text, Markdown, CSV and JSON files.
The authenticated artifact API reads and edits their exact stored bytes.
Saving a task summary alone does not create a file.

## Download a saved revision

Open the Thread that produced the file. **Download** shows the title,
format, revision and size. Each revision keeps its original bytes after
a later edit. The file stays within the same account and audience.

For private Threads, request `artifact_files` with the session ID. For a
Space, use the `files` command of `space_artifact` with its agent or task
session. Pass the returned `next` as `after` until null. Pages include
metadata only. Download a positive revision by ID with `artifact_download`
or the Space's `download` command. Every request checks current access.

## Choose the destination

| Need | Operation | What survives |
| --- | --- | --- |
| Resume a private report | [`artifact_write`](#host-integration) for a member or `artifacts_write` for an installed model tool | Immutable revisions under the member, project and account. The current head can change. |
| Work with teammates | [`space_artifact`](#space-documents) with a reviewed copy | A separate space record with contributor attribution. Updating the private original leaves this copy unchanged. |
| Transform an existing file | [`workbench_run`](WORKBENCH.md#private-artifact-revisions) with an exact input revision | Scratch expires after the call. A successful explicit save creates a checked private revision. |
| Record a reusable fact or request action | [Review a note](ORGANIZATION-MEMORY.md#review-and-retention) or [prepare a draft](ACTIONS.md) | A separate record with its own audience, evidence and approval state. |

After a restart, use [session work references](PROMPTS.md#session-continuity)
as a starting point. Read the latest head before editing the same ID.
For a handoff, give the reader the exact saved revision, what changed and
what still needs checking. A file ID alone grants no access.

## Evidence boundary

Session artifacts are scoped work products. [Nanoeval](EVALUATION.md#offline-nanoeval)
stores observations and check receipts under the host's ignored output directory.
They do not enter the artifact store, shared memory or publication queue.
A generated answer or an evaluation pass cannot replace artifact revision
and readback checks.

## Workflow

1. Ask an authorized operator or task worker to prepare a concrete report, plan or data file.
2. The model discovers existing files with `artifacts_list` and reads relevant versions with `artifacts_read`.
3. `artifacts_write` saves full content, evidence references and explicit uncertainty.
4. The write returns metadata only after reading back the persisted revision.
5. Read the exact saved ID/revision through the artifact API and inspect its content.

The model should include the artifact ID and revision in its final handoff or task outcome.
A digest confirms the stored bytes, not factual correctness or business success.
Evidence and uncertainty fields are author-supplied claims, not independently verified citations.

The server also supports manual creation and exact-revision editing without model calls.
Exports remain private unless explicitly shared outside the harness.

## Boundaries

Each private file belongs to one organization, member, project and bound account.
Other sessions in that exact scope can discover and revise it.
Organization-memory access does not grant access to another member's files.
Model tools recheck membership before access and before returning results.
Already admitted writes and previously disclosed data cannot be recalled by later revocation.

Files are neither sources nor shared memory.
Saving one does not trigger learning, publish a note, approve a message, send content or accept a task.
The periodic memory reviewer receives no artifact tools.
Its source coverage does not silently expand to generated material.

The API returns the original bytes, including potentially unsafe spreadsheet formulas.
Inspect untrusted content before opening it in another application.
The authenticated Team API also accepts opaque binary revisions. It never
executes or renders the contents, opens arbitrary paths or fetches links.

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

`ScopedArtifacts` lives in `remorse::artifacts`.
`Brain::tools` installs `ArtifactTools` through nanocode's existing tool host.
`HarnessPolicy` selects deliverable guidance only when all three tools are available.
No separate inference loop or TypeScript policy implementation exists.

Callers supply record, result and page budgets.
A file exceeding its byte budget returns an error rather than silently truncating content.
Listing respects both item and byte budgets, returning metadata pages with an explicit `next` cursor.
Read and write operations use whole JSON records. The encoded envelope must
fit the host limits, including base64 overhead.

The local and [hosted Team APIs](CLOUDFLARE.md#worker-and-adapter-coverage)
accept `artifact_list`, `artifact_read` and `artifact_write` operations.
The existing authenticated member endpoint owns scope selection.
Clients cannot supply an alternate member or account through these operations.

```json
{"op":"artifact_write","write":{"id":"renewal-plan","expected":null,"document":{"title":"Renewal plan","summary":"Evidence and next steps","kind":"markdown","body":"# Plan\nReview the evidence before outreach.","evidence":"Imported meeting note, revision 1","uncertainty":"Dates and recipients need confirmation."}}}
```

```json
{"op":"artifact_read","id":"renewal-plan","revision":1}
```

The Cloudflare session manifest exposes the same model tools. The example
Worker authenticates Team commands with Access. There is no public download
gateway.
Local export includes current versions only.
Stop the server and back up its complete state directory to preserve every revision.
Deletion and revision pruning are not implemented.
[Selected imports](PROMPTS.md#selected-documents) and saved text artifacts
survive restart as references. The [workbench](WORKBENCH.md#private-artifact-revisions)
can read an exact private input and save a verified output by revision.
Use [disposable inspection](PROMPTS.md#disposable-attachment-inspection) locally
for a one-time file question. The Worker accepts explicitly retained imports.

## Private research rows

Use `artifacts_merge_rows` for incremental research over several sessions.
Choose a stable source-qualified ID for each row. Each field carries its
own evidence and uncertainty. Names and candidate addresses alone cannot
establish identity.

```json
{"id":"research","expected":null,"rows":[{"id":"directory.17","fields":[{"name":"region","value":"west","evidence":"directory.17.r3","uncertainty":"awaiting confirmation"}]}]}
```

Create with `expected:null`. Patch the same artifact with its current
positive revision. Omitted rows and fields stay intact. A receipt gives
added, updated, unchanged and total row counts. An identical patch against
the current version keeps that revision. A stale patch conflicts.

Read `artifacts_read_rows` with `id`, then pass `next` as `after` together
with the returned `revision`. This keeps later pages on the same version.
The host bounds page size, input and response bytes. Reuse is private to
the same member, project and read account. External synchronization, memory
publication and sending require their own separate controls.

## Opaque binary delivery

Upload through the authenticated Team endpoint. The body must be nonempty,
canonical standard base64 with padding where required. Example for four bytes:

```json
{"op":"artifact_write","write":{"id":"attachment","expected":null,"document":{"kind":"binary","body":"AP+AQQ==","title":"Original","summary":"Opaque bytes","evidence":"Member upload","uncertainty":"Format unverified"}}}
```

Inspect the identity and digest first. Download the chosen immutable version
with a separate command. Both operations require a positive revision.

```json
{"op":"artifact_inspect","id":"attachment","revision":1}
```
```json
{"op":"artifact_download","id":"attachment","revision":1}
```

Inspection verifies the record and reports its metadata, filename, byte count
and BLAKE3 digest over decoded bytes. Download adds `base64`. Decode once,
compare the digest and save as untrusted data. The API uses
`application/octet-stream` as the suggested file type. It never infers
safety from a file name, evidence string or successful decode. Neither
operation performs a conversion. Links are `not_checked` even if the author
claims a URL was verified.

Use `kind: "link"` and a single HTTPS URL as the body for a remote
deliverable. Nanocode parses the URL locally. Omit credentials, query
strings and fragments. Inspection returns `link.url` with `fetched: false`
and `verified: false`. Download returns the URL as text. Access to a saved
link conveys no access to its target.

[Workbench binary staging](WORKBENCH.md#binary-files) operates on the
decoded bytes of exact revisions. Explicit binary saves require a
successful bounded computation and a checked output.

The member's `artifact_read` retains the complete document contract.
The agent's `artifacts_read` returns metadata only for binary files.
Its `artifacts_write` accepts text formats and link references. No new approval, fetch,
sharing or publication route exists. Existing text records retain format 1. Binary
and link records use format 2. Upgrade readers before enabling them.

## Space documents

Use the authenticated Team API on the local server or Worker. For example, create
a document in a space where you are a contributor, then inspect the exact revision.

```json
{"op":"space_artifact","space":"planning","command":{"op":"write","write":{"id":"plan","expected":null,"document":{"title":"Plan","summary":"Proposed dates","kind":"text","body":"Meet Tuesday","evidence":"Team discussion","uncertainty":"Awaiting confirmation"}}}}
```

```json
{"op":"space_artifact","space":"planning","command":{"op":"read","id":"plan","revision":1}}
```

Use `{"op":"list","after":null}` as the inner command for the first page.
Omit `revision` to read the head. Set `expected` to the current revision on edit.
A conflict requires a fresh read. An edit preserves the original task ID.
The space and its account determine storage even if a member owns a private
file with the same ID. Current members can read archived documents. Only
contributors in an open space can write. Removal also blocks historical reads.

The service stores the authenticated contributor with the revision. The
`contributor` beside `artifact` on read is null for older or agent writes
without recorded attribution. Upgrade readers before enabling edits because
older readers reject the added field. No edit publishes memory, approves a
draft or accepts a task.

## Verification

Credential-free checks cover revision conflicts, concurrent writers, lost acknowledgments, restart recovery, pagination, byte limits and private scope isolation.
Portable tool checks cover membership revocation and separation from actions and memory.
The local server API checks manual revision and readback.

The Cloudflare suite drives write, read and post-restart revision through all four compiled native backend loops.
These providers are scripted.
The checks establish persistence and policy mechanics, not live-model document quality or production deployment.
