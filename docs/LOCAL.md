# Local API and command line

Use this server for development. It serves JSON on loopback. The
[Worker](CLOUDFLARE.md#host-worker) hosts the product. The [client](CLIENT.md)
can also run as a separate local preview. Start with a private state directory.
Existing installations should keep using their current directory.
Local modes offer no host shell, arbitrary host file reads or send endpoint.
The [virtual workspace](WORKBENCH.md) is available to operator and task
turns. The periodic reviewer has no access to that tool.

## Local state

`scripts/serve` builds and runs `remorse-local serve`. The other launchers
select the matching subcommand. Local state defaults to `output/local`.
It holds `local.json`, `remorse.sqlite` and the process lock. Keep the entire
directory together, including any SQLite journal files.

Use the same directory for the server and preview. Read `local-url.txt` on
each start. Keep the directory if `local.json` has `state_bytes` and its `scope` contains
only `organization` and `principal`.
The [Rust schema upgrade](ADAPTERS.md#storage-upgrades) runs on open.

For an older policy or file layout, stop the server, back up its state and
run [`scripts/migrate-local SOURCE NEW_DIRECTORY`](../scripts/migrate-local).
It removes the obsolete scope field from the copied policy and preserves
its byte limit as `state_bytes`. The first start upgrades the database. Use the new directory
for every launcher. The no-argument form copies the original default location
to `output/local`.
The destination must be new. The copy includes committed SQLite changes,
runtime files and settings. Sign in through the new server URL. Keep the
original offline so the two copies cannot act on the same pending work.

Regenerate launch commands with `scripts/setup`. Review the provider and
the data in scope before setting `scope-data-to-…` or `periodic-scope-data-to-…`
for each process. The migration does not grant permission to send data.

The launcher reads `REMORSE_ENV_FILE` or `.env`. Recheck `REMORSE_CHAT_MEMBER`
and `REMORSE_CHAT_MAX_TURNS_PER_PROCESS` with [setup](BACKENDS.md#interactive-setup-and-checks).
Supply `REMORSE_CHAT_AUTHORIZE` separately for each authorized run.

## Choose a mode

Start in a dedicated directory you can keep private. Reuse it after a restart.
Only one process can own that directory at a time. Stop it and back up the
entire directory before changing versions. The [local trust boundary](#local-privacy-and-security)
includes the OS user and any process that can read the bearer or database.

| Launcher | What it enables |
| --- | --- |
| `env -u REMORSE_CHAT_AUTHORIZE scripts/serve STATE_DIR` | [JSON commands](#connect-without-a-ui), source indexing, review by people, reminders and queue admission. No model worker. |
| `scripts/serve-chat STATE_DIR` | [Foreground chat](#foreground-conversation-api) for one member, including authorized space mentions |
| `scripts/serve-review STATE_DIR` | [Periodic review](#optional-periodic-reviewer) for one member |
| `scripts/serve-tasks STATE_DIR` | [Automatic task execution](TASKS.md#local-task-api) for one member |
| `scripts/serve-workers STATE_DIR` | Both workers, each with its own consent and limits |

All local launchers check `REMORSE_CHAT_AUTHORIZE`. Setting it opts into chat
even with `scripts/serve` or a worker mode. Missing settings can then prevent
startup. A credential alone never opts in. See [per-run consent](BACKENDS.md#per-run-consent).

[Roles](#roles), [private documents](#select-private-documents), [spaces](SPACES.md#spaces),
[planning](#planning-and-durable-delegation), [tasks](#task-controls) and
[deliverables](#deliverables) are API operations. The [preview](CLIENT.md#preview-the-chat-ui)
is a separate client. For one-off CLI work, see the [standalone operator](#standalone-operator)
and [retained history](#retained-foreground-history).

## Connect without a UI

Run `env -u REMORSE_CHAT_AUTHORIZE scripts/serve "$HOME/remorse-local"`.
The private `local-url.txt` descriptor contains the origin and a `token` fragment.
Use the fragment value as a bearer. In a second terminal, run this read-only
request. It checks the response without printing member data or credentials.

```sh
python3 - <<'PYTHON'
import http.client, json, urllib.parse
from pathlib import Path
descriptor = Path.home() / "remorse-local" / "local-url.txt"
url = urllib.parse.urlsplit(descriptor.read_text().strip())
token = urllib.parse.parse_qs(url.fragment)["token"][0]
connection = http.client.HTTPConnection(url.netloc, timeout=10)
connection.request("POST", "/api", json.dumps({"op": "snapshot"}), {
    "Authorization": "Bearer " + token, "Content-Type": "application/json",
})
response = connection.getresponse()
if response.status != 200:
    raise SystemExit(f"Snapshot failed with HTTP {response.status}")
snapshot = json.load(response)
connection.close()
if "records" not in snapshot:
    raise SystemExit("Unexpected response")
print("Snapshot received")
PYTHON
```

Both hosts accept `{"op":"snapshot"}`. Read the caller's scoped sources,
learning candidates, attention and endorsements from `snapshot.records`.

All GET routes return 404. Restart rotates credentials. The owner issues
member credentials through `team_invite`. See [membership](ORGANIZATION-MEMORY.md#use-it).

## Foreground conversation API

Configure the backend, model, operator limits, chat member and turn budget
through [setup](BACKENDS.md#interactive-setup-and-checks). For Codex with an
existing login and `.env` settings, start the server in place of the first command.

```sh
OPERATOR_AUTHORIZE=scope-data-to-openai \
REMORSE_CHAT_AUTHORIZE=scope-data-to-openai \
REMORSE_CHAT_MEMBER=owner REMORSE_CHAT_MAX_TURNS_PER_PROCESS=20 \
  scripts/serve-chat "$HOME/remorse-local"
```

The example allows 20 turns for this process.
With these variables set, `scripts/serve`, `scripts/serve-tasks`, and the automatic
review servers can also enable chat. Task execution and memory review still need
their own authorization. The host keeps provider credentials private.

Review the binding with `{"op":"session_new","role":"executive"}`. Once
you have checked its contents, pass the returned session, role and digest
to `session_create`. For a private thread use `conversation_send` with a
fresh `request` ID, `session` and `prompt`. Read `conversation` to inspect
the result or use `conversation_stop` for the running request. Progress
exposes public assistant text, tool and compaction status and completion
receipts from the SDK loop.
Each input and request ID are persisted privately before dispatch. Retrying that
ID cannot execute another turn. Concurrent foreground submissions are rejected.

A stopped, failed or interrupted turn never retries automatically. Review existing
work and explicitly acknowledge the interruption before sending a new message.
Stopping cannot undo tool effects. A host restart preserves receipts and marks
unfinished work uncertain when opened. Missing native state requires a new session.

API receipts include only messages submitted here and their public assistant text.
Native history still owns the full thread and tool record, including CLI turns.
The thread receipt alone grants no learning, publication, draft approval or
remote hand attachment authority. Explicitly enabled history review remains a separate workflow.
The `state_bytes` budget bounds each conversation receipt log; overflow
fails explicitly. Use `conversation_page` for bounded reads. A `waiting` receipt
keeps the question private while the model is idle. The server shows both human
and browser questions in the conversation and previews them in the chat list.
Reply with a fresh request
and `after` set to the waiting request ID. See [receipt paging and waits](CLOUDFLARE.md#private-receipts-and-waits).
For a single question about a file, use [`inspect-attachment`](PROMPTS.md#disposable-attachment-inspection)
in an isolated local turn. Durable conversations still require approved retained
documents. The Worker accepts [retained images](CLOUDFLARE.md#host-worker) separately.
It has no disposable attachment endpoint.

### Session identity and recovery

`session_new` generates a UUIDv7. Review the role, preferences, account and
catalog before confirming the session ID and digest with `session_create`.
Use `session_review` for an explicit canonical UUID. The separate hosted
[Directory adapter](ADAPTERS.md#hosted-directory-api) requires UUIDv7.
See [session operations](../crates/runtime/team/src/api/sessions.rs).

Creation makes no model request. A stale digest requires fresh review. For
a lost creation response, use the same ID and digest. The first start is
claimed once. If the native state is missing, inspect the existing work
before opening a replacement. An ordinary new session can see current authorized
memory. Its binding carries no old transcript, task identity, approval,
hand or credential. [Catalog refresh](CATALOG.md#compose-and-refresh)
and [memory drift](PROMPTS.md#pinned-memory-drift) have different rules.

Use [request receipts](CLOUDFLARE.md#private-receipts-and-waits) for private
foreground turns. The local server uses the same nanocode turn and pre-tool
guards as the Worker to reserve the last provider request for an answer.
It blocks a tool if no further request could review the result. Inspect
earlier work before acknowledging `budget_exhausted`. The local host
drains buffered events from the native turn before recording its answer.
Once a stop is accepted, later output cannot turn it into a success. Once
settlement begins, a new stop is refused. Read the durable receipt.

### Clean continuation after an oversized request

A private foreground turn can end with `request_too_large` after the host
rejects the encoded request size or the provider returns HTTP 413. Read the
latest `conversation_receipt` and inspect effects of any earlier tool calls.
Keep the original session for its records. A regular new session starts
without any recovery excerpts.

1. For a reviewed handoff, get a fresh destination UUIDv7 from `session_new`.
   Leave that ID uncreated. Preview the following operation using the old
   session, its interrupted request ID and its receipt revision. The local
   server and authenticated Worker accept the same fields.

   ```json
   {
     "op": "conversation_recovery",
     "session": "01938a21-7200-7100-8100-000000000001",
     "command": {
       "destination": "01938a21-7200-7100-8100-000000000002",
       "request": "review",
       "revision": 8,
       "attachments": ["renewal-terms"],
       "artifacts": [{"id":"draft","revision":2}]
     }
   }
   ```

2. Choose up to 20 stored references in total. Use sorted, unique IDs
   from the old session’s pinned documents and exact current revisions of
   artifacts written in that session. Use empty lists to omit all files.
   Review the new preferences, role, account, catalog, pins and
   `recovery.evidence.recent`. Up to three submitted prompts appear in
   chronological order. Within each excerpt, received corrections appear
   newest first, ahead of the original request. Pending or declined changes
   stay out. Each excerpt normalizes whitespace and fits 500 Unicode
   characters. Counts show omitted turns, characters and pins.
   Treat pasted text as private data when deciding whether to proceed.
3. Repeat that operation with the preview digest in `command.digest`.
   Confirmation rechecks the evidence and selected files and creates one
   destination per failed request. An identical confirmation with unchanged
   inputs is safe to repeat. Concurrent work can advance the source after
   the Worker reads its receipt. The handoff is a snapshot, so recheck the
   source before resuming.
4. Send a fresh instruction with `conversation_send` in the new session.
   Only its first turn receives the reviewed history. No request is replayed
   and no attachment body, tool record, queued message, task binding,
   approval, hand or credential is copied. Hand grants and status views
   omit the private handoff. Document reads recheck the pin.
   Artifact references identify historical versions. Check the current
   version separately before relying on one. Both use ordinary authorized
   reads. Task sessions, spaces and another recovery from this destination
   are ineligible.

### Archive and delete a chat

A member archives or deletes only their own private thread; task sessions
belong to their task and are refused. `archive_session` marks the chat
archived, or not, and `sessions` reports `archived` on each entry. It keeps
the chat whole and still writable through the API; the client shows it
read-only until it is unarchived. The Worker also [holds automatic
continuations](CLOUDFLARE.md#automatic-status-updates) while archived.
In-flight work can settle. Reopen and explicitly promote queued messages
before continuing.

```json
{"op":"archive_session","session":"01900000-0000-7000-8000-000000000001","archived":true}
```

```json
{"op":"delete_session","session":"01900000-0000-7000-8000-000000000001"}
```

`delete_session` removes, in one transaction, the thread's binding, start,
recall entry, archive mark and any conversation log in organization SQL, and
retires the ID so it can never be bound again. First it removes the sources
the local server captured from the thread's messages, with their unsaved memory
suggestions and attention items; a source with a memory write in progress
refuses the delete until that write finishes. It returns the session ID. The
hosted Worker then erases that session's object: its transcript, memory
review and pending proposals, hand grant and lease, and alarm. An attached
hand can no longer act, because each use rechecks the deleted binding. A
repeat returns the same ID, so a failed erase finishes on retry. Memories
already saved, tasks and drafts the chat started and documents it saved
stay, each in its own view. A deleted recovery chat still counts as its
source turn's one [clean continuation](#clean-continuation-after-an-oversized-request).
The local server keeps its native gate files under `operator-runtime`.

## Standalone operator

1. Initialize the server, import approved documents and stop the server.
2. Use [backend setup](BACKENDS.md#local-setup) to choose a provider, model
   and limits. Only authorize transmission of data this member may disclose.
3. With a configured Codex route, start one private session.

```sh
printf '%s\n' 'Review the imported notes and prepare a draft. Do not send.' |
  OPERATOR_AUTHORIZE=scope-data-to-openai \
  scripts/operator "$HOME/remorse-local" owner new executive
```

The CLI prints the session ID before dispatch. Replace `new` with that ID
to continue with the same member, role, backend and model. The local machine
operator can choose any active member. Check [what enters a turn](PROMPTS.md)
before giving the process access. Inspect existing [drafts](ACTIONS.md),
tasks and native history after an error. A failed response can leave work saved.

To capture explicit CLI prompts for private review, pass
`OPERATOR_RECORD_USER_TURNS=review-explicit-user-prompts` on that invocation.
Capture happens before dispatch, including on failed turns, unless learning
is paused. Each capture contains only the new prompt. A separately authorized
reviewer may later send this material to its provider. Removing a source
leaves native history and any approved memory in place.

## Select private documents

The local and hosted Team APIs share these document selection commands. Use the
authenticated member's `snapshot` to inspect `records.sources`. Only select
imported UTF-8 documents. The existing `change` operation with an `import`
command stores a document in this member's scope. Use it only for
material approved for retention, search and the configured learning workflow.
A session selection adds no further copy of the body.

1. Choose a fresh canonical session UUID and sorted, unique document IDs.
   Send this operation to review their exact revisions together with the
   current role, preferences and catalog.

   ```json
   {"op":"session_files","session":"01938a21-7200-7100-8100-000000000001","role":"executive","attachments":["renewal-terms"]}
   ```

2. Inspect the returned `attachments` against your private documents. Repeat
   the same operation with the returned `digest` field to create the session.
   A changed selection requires a new review. A retry with the same IDs and
   digest acknowledges the existing binding.
3. Use `conversation_send` on the created session. [Attachment checks](PROMPTS.md#selected-documents)
   run each turn. To use another version, review a new session.

Selection does not restrict other sessions that already have access to a
member's imports. Do not use this route for one-time or binary inputs.

### Queued private messages

Use `conversation_queue` for text you want to keep while a private turn
is running. The [Worker](CLOUDFLARE.md#hosted-conversation-api)
uses the same commands. First list the queue to get its revision.

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"list"}}
```

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"enqueue","revision":0,"request":"follow-up","after":"running-id","prompt":"Check the revised delivery date."}}
```

The local development host supports saved drafts and explicit promotion.
The [Worker](CLOUDFLARE.md#correct-a-running-conversation) also supports
sending next, staging images and steering the active turn with exact
saved text.

A saved draft does not steer the running model or enter conversation
history. To remove it, send `{"op":"delete","revision":1,"request":"follow-up"}`
as the command. To submit it after the current turn settles, use `promote`
with the latest turn as `after`. Include the same turn ID as `acknowledge`
if it was interrupted. Re-read the queue if another edit changed the revision.

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"promote","revision":1,"request":"follow-up","after":"running-id"}}
```

Promotion uses normal foreground admission, identity and budget checks.
A saved `enqueue` draft waits for explicit promotion. Use the private
conversation receipt to check admission if the response is lost.

## Where the pieces live

[Team](../crates/runtime/team/src/api/team.rs) owns shared commands and
admission. The [local host](../apps/local/src/service) owns loopback HTTP,
credentials, timers and file locks. See the [module index](../crates/README.md#module-index)
for command handlers. A standalone operator cannot use the state directory
while this server holds its lock.

## Subscription diagnostics

Provider sign-in and status are usable independently of model startup; they do not
authorize inference, task execution or learning. ChatGPT Settings reports a missing
file as signed out, and malformed/unreadable storage as unavailable with
`account.signed_in: null` and a redacted `account.error` code/message. Clients must
not interpret an unavailable status as proof that no credential exists. Status reads never alter
storage, start login, refresh a token or enable inference. Inspect the configured
file before explicitly choosing recovery. Credential-free checks cover absent,
malformed, invalid-token, unreadable and synthetic valid storage; general connector
recovery remains [B12/B19](IDEAS.md#credential-diagnostic-boundary).

## Roles

A role is a name and operating instructions, stored per organization. A new organization
starts with `executive` and `business-development`, seeded from `packs/`. Every
role runs the same harness: tools, memory rules, review gates and task worker.

Only the owner adds or edits roles. Each save creates an immutable revision.
New sessions and independently created tasks use `role2.<revision>.<id>`.
Treat pins as opaque. Use [`parse_pin`](../crates/core/harness/src/roles.rs)
to recover the role ID and revision.
A role edit affects new selections. A [task created from a conversation](TASKS.md#attached-tasks)
can inherit an older pin. The host checks each pinned binding against its
stored revision and refuses any mismatch.

| Operation | Who | Result |
| --- | --- | --- |
| `{"op":"roles"}` | any member | latest revision of each role, and `editable` |
| `{"op":"role_read","id":"executive","revision":null}` | any member | one revision, latest when `null` |
| `{"op":"role_save","role":{"id":"research","expected":null,"name":"Research","instructions":"Cite the evidence for each finding."}}` | owner | new revision; `expected` is `null` to create |

`session_new`, `session_review`, `session_create` and the task `create` command
take any stored role ID. The [role resolver](../crates/runtime/team/src/roles.rs)
loads the original compiled pack for older bindings. Catalogs, selected
procedures and preference pins retain their existing checks. Built-in roles are
seeded individually, so interrupted initialization never overwrites an edited role.

The prefix selects the shared instructions. `role.` uses the original memory
and imports policy. `role2.` uses [scoped knowledge](../packs/executive/memory.md)
and leaves tool availability to the installed manifest. Both verify the entire
policy against the exact stored role. Swapping prefixes fails.

Upgrade all readers before creating new bindings. Earlier builds cannot
reopen `role2.` sessions. Reopening an existing session keeps its policy.
For different instructions, use a newly reviewed session. New seeds never
replace stored roles, even when the stored instructions match an old default.
Owners can review the current [executive](../packs/executive/operating.md)
and [business development](../packs/business_development/operating.md)
seeds and explicitly save a new role revision.

The [hosted Team API](CLOUDFLARE.md#worker-and-adapter-coverage) routes `roles`
and `role_read` for members and `role_save` for the owner.

## Optional periodic reviewer

The operator and reviewer preserve the native SDK prompt and use its
native turn-start guard to load fresh record counts and controls and paginated memory-index
metadata. This includes the first configured page of each accessible memory
audience, even before the model chooses a memory search. Note bodies still require
tool reads. Snapshots remain in the native runtime history and are not imported as
user-authored learning sources. See [the prompt contract](PROMPTS.md).

Use `serve-review` or `serve-workers` with [model settings](BACKENDS.md#local-setup)
and an explicit provider choice. This Codex example permits recurring paid
calls while the process runs. Adjust the interval, recheck delay and attempt
count before launch. The operator limits apply separately to each review.

```sh
OPERATOR_AUTHORIZE=scope-data-to-openai \
AUTOREVIEW_AUTHORIZE=periodic-scope-data-to-openai \
AUTOREVIEW_MEMBER=owner AUTOREVIEW_INTERVAL_MS=300000 \
AUTOREVIEW_RECHECK_MS=86400000 AUTOREVIEW_MAX_REVIEWS_PER_PROCESS=20 \
  scripts/serve-review "$HOME/remorse-local"
```

The reviewer scans one member's current local sources. Captured and imported
prompts are eligible. Neither includes assistant replies. Ordinary source
and task extraction skips captured turns. For optional history import, set
`AUTOREVIEW_IMPORT_HISTORY=retained-member-operator-prompts` on this process.
Omit it on restart to stop further imports.

The CLI records a private `org_operator_inputs` receipt before submitting a
foreground prompt, even when capture is off. Its digest binds the exact text
to the session binding and request. It contains no second prompt body and
does not enable learning. Chat uses its private thread log.
The importer reads nanocode gates directly and checks those receipts.
For supported queued edits it checks the final text against the parent.
A bound steer requires its own thread receipt. Generated events contribute no
source. Unverified older CLI turns, unknown inputs and changes separated
from their parent stop that page without moving the local checkpoint.

The reviewer can read one bound source revision and authorized memory, and can
propose inferred additions or revision-bound full replacements. It cannot commit a
memory, act externally, or see another member's records. Source text is
untrusted. For captured turns with authenticated session provenance, the worker
can query nearby human and assistant context through nanocode's native history
interface. Only that exact source session/account is exposed, with current
membership and review checks before and after the query. The model is instructed
not to interpret assistant claims as human preferences. Unknown, missing or
truncated history remains a limitation; it is not an empty successful review.
This lookup does not copy assistant replies into new review sources or shared
memory. This optional reviewer needs approval for its proposals and shared changes require
sanitized evidence. The Rust controller and request guard live in the foundation;
the local app supplies scheduling and transports, not a separate learning policy.

A running checkpoint is persisted before any model call. Completion is recorded only
when the source was read, the model explicitly reports whether it made proposal
calls, the turn finishes, and the source and learning state remain current. Zero
proposal calls are a model report, not proof of no useful signal. Errors, timeouts,
failed proposal tools, changed sources and pauses leave an incomplete or unconfirmed
checkpoint; they are not automatically replayed. The next server startup marks a
leftover running checkpoint incomplete. The member can inspect proposals and
explicitly allow another attempt. Source revisions and user settings use optimistic
concurrency; a conflict cannot overwrite a newer edit. Running paid work may have
already completed or incurred cost even if a receipt could not be saved.

The worker requires a running process and has a configured maximum number of
attempts per process; its per-review request/token/byte/time limits are not a cost
cap. Pausing stops new reviews, source reads, proposals and completion, but an
already-running review may continue model and authorized memory calls within its
limits. Stop the process to halt it; already disclosed data cannot be recalled. It does not
scan connected apps, other applications' chats, or all organization members
automatically; it is not a Cloudflare deployment or a live-model quality evaluation.

## Retained foreground history

Stop the server and back up the full directory. List session IDs first.
Choose a returned ID to copy one page. Repeat the second command only
while `more_available` is true and further copying is intended.

```sh
HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review \
  scripts/history "$HOME/remorse-local" owner
HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review \
  scripts/history "$HOME/remorse-local" owner SESSION_ID
```

With `HISTORY_IMPORT_AUTHORIZE`, `scripts/history` lists recognized foreground
sessions for one active member, then copies one bounded page for a selected session
without model calls. With the separately enabled `AUTOREVIEW_IMPORT_HISTORY` option,
`serve-review` cycles through those sessions, copying at most one page per review
interval before considering the next model review. This option also authorizes the
copied text to become eligible for the already authorized model reviewer. It stops
with the reviewer process or when its per-process review limit is exhausted.

The importer checks the registered foreground binding and member scope.
It reads a bounded range of committed nanocode gates from `operator-runtime`.
[Input checks](REVIEW.md#human-evidence) require a matching private receipt
and use the final text for supported edits. The importer skips known
generated events. It stops without saving the page on missing proof,
unsupported content, corrupt chunks, policy overflow or a changed log.
Older CLI sessions without receipts may therefore stop at the first prompt.

The importer verifies hashes and lengths for plain chunks in the same gate.
Legacy compressed chunks and external references remain unsupported.
If compaction retired earlier gates, the checkpoint retains a visible gap.
The request timeout and page limits bound each scan. Membership is checked
again before saving. That check and the local write are separate operations.

The database transactions the copied sources and per-session checkpoint together.
After a lost acknowledgment, inspect that checkpoint. A later scan resumes
at the saved position. The checkpoint records copying only. It says nothing
about model review or the completeness of earlier history. Already captured
prompts deduplicate by session, request and text. Removing a source leaves
the checkpoint and native history intact. A later authorized import can copy
a removed prompt if its gate has yet to be scanned. Pausing learning stops
new captures.

## Durable behavior

The record has a scope and optimistic revision. A stale edit fails
rather than overwriting another edit. Read current state before resubmitting;
clients must retain unresolved intent rather than guessing that a failed response
means no mutation occurred. The service serializes host commands through
an owning task. SQLite runs blocking work on its SDK worker; an exclusive
connection protects the database, and a nonblocking OS file lock rejects a second
local server process promptly. The OS releases ownership on process exit/crash; the lock
file is not a stale PID lease and must not be deleted while the server runs.

An import is durable before its automatic source pass. If extraction or recovery
fails, the import remains and the API reports the background error; a later pass can
retry. Failed passes do not advance the completed source-revision anchor. Paused
phases are recorded as paused, not successfully checked. Startup exposes a
recoverable pass failure instead of preventing API access.

### Private captures

Use the authenticated Team API for a short note submitted outside chat.
The caller supplies an immutable ID, text and intent. The server supplies
member, account and time. A capture never becomes a user turn,
an imported document, a memory candidate or an approved action.

```json
{"op":"captures","command":{"op":"submit","id":"note-31","kind":"follow_up","entry":"Check the handoff date."}}
```

Use the same outer `op` for each command below.

| Command | Result |
| --- | --- |
| `{"op":"pending","limit":10}` | Unhandled entries, oldest first. Check `total` and `more`. |
| `{"op":"recent","within_hours":24,"limit":10}` | Newest first, including handled notes. The model can use only this capture operation through `org_captures_recent`. |
| `{"op":"handle","ids":["note-31"],"disposition":"process"}` | Process the named pending entries in one revision. A `follow_up` opens a private attention item. A `context` note stays available for recall. |
| `{"op":"handle","ids":["note-31"],"disposition":"dismiss"}` | Record dismissal without creating work. Previously handled IDs return zero new changes. |

The default lookback is 24 hours, up to 168. Lists default to 50 and
allow 1–100 entries. Model reads also honor the installed page and byte
limits. Handle 1–100 IDs at a time. An unknown ID rejects the whole batch.
Retry a lost submission with the same ID and content. A changed payload
conflicts. Reading, reopening and import refresh leave pending items alone.

The local server tick, an explicit `{"op":"sweep"}` or a due authorized
[hosted attention pass](ATTENTION.md#scheduled-attention) processes pending
items when attention is enabled. A hosted member without a schedule can
use the explicit command. Pausing attention preserves pending work and
allows explicit dismissal. The SQL revision reserves space for handling
before accepting new data. The recent window limits reads only. Captures
remain in the member's stored records, including after dismissal.

### Import coverage

`snapshot.records.last_sweep.coverage` stores the last completed
`learning_revision` and `attention_revision` for each imported source.
A null or missing checkpoint means there is no verified pass for that phase.
Pausing one phase keeps its last checkpoint while the other processes edits.
A failed save leaves both previous checkpoints in place. Removing an import
clears its checkpoints. Older receipts without phase coverage trigger a new
pass when an eligible phase is enabled.

`source_revisions` lists only imports processed on the latest pass.
`imported_sources` counts available imports. Captured conversation turns
belong to private review and never count as scanned imports. A completed
import pass says nothing about a live account, a model answer or delivery.

Learning candidate identities include source ID, heading and exact section text.
Unchanged candidates retain their accepted/dismissed state. Changed content gets
a new proposal; superseded proposals remain inspectable, but cannot be accepted.
Acceptance first stores the exact pending memory mutation, then commits it with a
stable request ID, then records its receipt. Restart can finish either side of
that handoff. A lost acknowledgment does not repeat or resurrect the mutation.
A memory conflict is blocked for review; a targeted correction only replaces the explicitly reviewed current revision.
Personally accepted references use `SourceObservation`; human-edited excerpts use
`Inference` with explicit uncertainty. Private edits are user statements; shared
acceptances and edits record the reviewing member, shareable evidence, and uncertainty.
No model proposal automatically changes preferences or publishes to shared memory.

Open-task identities include source and exact task text. Unrelated edits do not
resurface a dismissed task. A task removed/checked in a newer source is withdrawn;
if explicitly unchecked again, it resurfaces. A changed task text is a new item.
The task grammar accepts `- [ ] `, `* [ ] ` and `+ [ ] ` with up to three
leading spaces, outside backtick/tilde fences. It is not a full Markdown parser.
There is no semantic task equivalence claim, deadline inference, or cross-source
entity merge. Repeated identical task lines in one source collapse to one item.

Reminders and snooze deadlines are absolute instants supplied by the caller.
No timezone/recurrence inference
or OS notification is involved. While paused, no proactive items appear; resuming
shows currently due work once, not one duplicate per missed poll. The server must
be running; it cannot wake the computer. There is no Cloudflare deployment here.

Draft preparation and edits use canonical actions. Preparing a draft from an
attention item uses one stable action ID and links its canonical task; subsequent
passes show the existing draft, not another proposal. Reviewing the copy does not
resolve the open loop: completion remains an explicit user decision. A copy endorsement binds the
action revision and payload digest. It does not change `PendingReview` to
provider-authorized `Approved`. The stored copy endorsement remains distinct from send approval.
Connecting a real provider later requires current account authority and fresh
send review; local copy endorsements must never be converted implicitly.

## Local privacy and security

The service binds `127.0.0.1`, validates Host/Origin/Fetch Metadata, and requires a
fresh per-process bearer token for every data/API request. The connection descriptor carries
the token in its fragment; clients extract it and send a bearer header.
`local-url.txt` is a convenience for the local owner. Keep both private. Restart
rotates the token; reread the descriptor. No CORS access is granted.

No static assets are served and API paths do not map to files.
All mutations are JSON POSTs with authentication. Edits use expected
revisions; no unauthenticated GET can write. Response caching is disabled.
Request bodies, result bytes, connections and request time are bounded by host
policy. If a client disconnects after submitting a write, the worker can still
commit it: reload canonical state before retrying, do not assume failure means
no effect. The API exposes an error rather than silently truncating large state.

This is a local multi-member preview, not remote authentication or a sandbox
against the host operator or other processes running as your OS user. SQLite/imports are unencrypted at rest. Use local disk protection
and restrict the state directory. Exported JSON contains private local data. Never publish the state directory, access URL or exports.

Forgetting removes the canonical memory body; it does **not** erase source
imports, learning excerpts, native session snapshots/history, exports or backups.
Removing a source removes its proposals and attention items, not already accepted
memories. Delete each retained surface
you intend to remove. An already accepted-and-forgotten candidate is not promoted
again by an unchanged import.

## Host policy and limits

The first run writes `local.json`. Stop the service before editing it.
It contains the trusted local scope and these explicit default host policies:

| Setting | Default | Meaning |
| --- | ---: | --- |
| `port` | 0 | OS-selected loopback port; set a fixed port if preferred |
| `request_bytes` | 2097152 | Maximum JSON request bytes, including escaping/metadata |
| `state_bytes` | 16777216 | Maximum serialized scope or directory record and API result bytes |
| `memory_page_items` | 100 | Maximum entries per memory/search page |
| `request_timeout_ms` | 30000 | Header/body/response connection deadline |
| `sweep_interval_ms` | 15000 | Background recovery/source-pass polling interval |
| `connections` | 32 | Concurrent local connections and worker queue capacity |

These are configurable application policies, not protocol guarantees or benchmark
claims. Sources/candidates/attention are currently
one bounded scope record; the snapshot loads all actions in that scope. This is
for a local server, not an unbounded organization-scale database. Remove obsolete
imports or deliberately raise policy when a bound is reached; nothing is silently
dropped. Memory search is paginated. The JSON export reads sequentially and
is labelled non-atomic; it is not a transactional backup or migration importer.

## Verification

`scripts/check` runs the Rust checks, native/WASM compile,
real localhost API/restart acceptance (`scripts/check-server`, `scripts/check-team`), and the existing
scripted native-runtime integration scenarios. `check-server` uses isolated local
state and no credentials. These checks do not prove model quality or end-to-end
effectiveness; the client has separate acceptance checks.

## Task controls

The task API records work, answers durable questions, edits timed follow-ups,
accepts [one-shot event signals](TASKS.md#one-shot-event-waits), reads
[task event receipts](TASKS.md#task-event-receipts) and reviews outcomes. The [organization listing](TASKS.md#organization-work)
exposes member task IDs, titles, status and revisions. Descriptions and
answers stay private. [Space tasks](TASKS.md#space-task-decisions) use Space membership.
The ordinary server's sweep admits due work but never invokes a task model.
An explicitly authorized task-worker mode executes queued work for one selected
member, while the HTTP server stays usable. Questions and outcomes remain human
decisions; no sender or model acceptance tool is added.

`tasks` API operations wrap the same typed command interface as `scripts/task`.
They derive identity from the authenticated member. The selected automatic worker
exclusively owns its member's native inbox: manual `tick`/`admit` calls reject while
it is enabled. Other task changes remain available. Snapshots include scoped
`task_attempts` and member-filtered `task_worker` status and process budgets.
Stop the server before the optional standalone `scripts/task-run` command.

See [Attached tasks](TASKS.md) for lifecycle and recovery boundaries.

## Conversation recall

The foreground operator can query retained native conversation history through
`log_query`. Private recall stays within the member and bound account.
[Member history](BRAIN.md#history-composition) also includes sessions of
spaces the caller currently belongs to, under each space's own account.
A space cannot query a member's private thread.

Recalled text can reach the model under the existing scope-data authorization.
Recall neither enables automatic review nor stores a shared memory. Result limits
and native retention can leave incomplete history. Treat earlier requests and
assistant statements as historical evidence, not renewed approval or current truth.

## Deliverables

The artifact API stores private text, Markdown, CSV and JSON files.
It supports exact-revision reads and edits of current or older versions.
The operator and task worker use the same Rust store through native tools.

File creation does not grant approval, publish memory or trigger learning.
See [deliverables](DELIVERABLES.md) for authorization, storage and recovery behavior.

## Planning and durable delegation

The `morning` and `tasks` API commands retain personal planning and durable intake.
They do not enable a model, task worker, connected account, send or publication.

The morning flow records personal goals and local-date plans. Rust ranks current
scoped tasks, drafts and attention; these are current-status suggestions, not an
overnight activity report. Typed text is checked for required content and a
500-byte text limit, not English wording, semantic quality or feasibility. Plans
use revision checks. Changed suggestion revisions require a fresh read. Planning
does not approve the suggested actions or start tasks. Records are scoped to the
organization and person, bounded by host storage policy; older
plans are not silently removed. No automatic retention job is installed.

### Quiet unchanged work

Use `{"op":"morning","command":{"command":"today","date":"2026-12-23"}}`.
Recorded work, pending questions, reviewable results and drafts carry the
canonical ID and revision in each suggestion ID. Pass the returned ID and
planning revision to `morning` with one of these commands. Use one object per request.

```json
{"command":"suppress","revision":5,"id":"draft:brief:2","decision":{"status":"snoozed","until_ms":1800000000000,"reason":"Waiting for an update"}}
```

```json
{"command":"suppress","revision":6,"id":"task:launch:3","decision":{"status":"dismissed","reason":"Tracked elsewhere"}}
```

```json
{"command":"restore","revision":7,"id":"task:launch:3"}
```

Use a future absolute millisecond time for a snooze. Read `suppressed` for
current decisions and reasons. Each decision applies to this member and the exact item revision. A changed question or revised draft is eligible
again. Suppressed suggestions cannot be committed as priorities. Canonical
tasks, approval state, deadlines and existing plans stay intact. Notes and
reminders use their own `attention` decision so an unrelated import edit
does not undo a dismissal.

Quick delegation explicitly queues an Executive task. Rust atomically records its
original intent, pinned session and one start event. Identical retries read the
canonical task, even after completion or cancellation; changed payloads under the
same ID are rejected. A configured, separately authorized worker may then execute
it through nanocode. External effects and memory publication still require review.

A caller must retain unresolved delegation IDs. After a lost response, read the
same task ID; never silently create replacement work or replay uncertain tool
execution. An explicit same-ID retry recovers the original intake receipt.
Unavailable execution and unknown outcomes remain distinguishable in canonical
state. The host Worker routes private `morning` commands through Team.
Full hosted planning still needs HTTP verification. Shared-space planning
is unavailable.
