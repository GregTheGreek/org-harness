# Local harness API

`org-harness-local desk STATE_DIR` serves member-bound JSON commands on one loopback-only service.
`scripts/desk [STATE_DIR]` builds and starts it without model/provider calls unless
foreground chat is separately authorized. Explicit subscription Settings controls
can inspect SDK-owned credentials without inference. `scripts/desk-auto [STATE_DIR]`
is a separate, explicitly authorized mode that runs a bounded periodic model reviewer.
`scripts/desk-tasks` runs a bounded task worker without stopping the desk;
`scripts/desk-auto-tasks` combines both with separate authorizations and budgets.
No mode offers a host shell, an arbitrary host filesystem reader, or a send endpoint.
Operator and task execution offer an offline virtual [workbench](WORKBENCH.md).
The periodic memory reviewer does not receive that tool.
Source imports are explicit UTF-8 command payloads. No data is preloaded.
The desk serves JSON only. The optional preview has its own loopback process.
The [live evaluation](SDK.md#live-codex-comparison) uses isolated temporary
objects. It never needs a desk bearer or an existing state directory.

## Terminology

- **Thread**: one conversation with the agent: your prompts, its replies, every tool call it made, and the files it changed. Threads are the unit of work. You start one per task, come back to it from any device, hand it to a teammate, or point a later thread at it. A thread is backed by a session (`session` in the API). A thread doing tracked work is also backed by a [task record](TASKS.md).
- **Space**: where a team plans and directs work, usually in a project. You chat with the agent in the space, and the agent can start threads that do the work in parallel. Each thread appears in the space as a live card so everyone can see who is on what; the card is [planned, not yet implemented](UI-GAPS.md). Threads are also listed in the right-hand panel. A space is backed by a shared space record (`space_create`, `space_send`, `space_messages`).

API names such as `space_send`, `create_task`, `session_create` and `conversation_send` keep their names. Code, crate and storage names are unchanged.

## Choose a mode

Start in a dedicated directory you can keep private. Reuse it after a restart.
Only one process can own that directory at a time. Stop it and back up the
entire directory before changing versions. The [local trust boundary](#local-privacy-and-security)
includes the OS user and any process that can read the bearer or database.

| Launcher | What it enables |
| --- | --- |
| `env -u DESK_CHAT_AUTHORIZE scripts/desk STATE_DIR` | [JSON commands](#connect-without-a-ui), source indexing, review by people, reminders and queue admission. No model worker. |
| `scripts/desk-chat STATE_DIR` | [Foreground chat](#foreground-conversation-api) for one member, including authorized space mentions |
| `scripts/desk-auto STATE_DIR` | [Periodic review](#optional-periodic-reviewer) for one member |
| `scripts/desk-tasks STATE_DIR` | [Automatic task execution](TASKS.md#local-task-api) for one member |
| `scripts/desk-auto-tasks STATE_DIR` | Both workers, each with its own consent and limits |

All desk launchers check `DESK_CHAT_AUTHORIZE`. Setting it opts into chat
even with `scripts/desk` or a worker mode. Missing settings can then prevent
startup. A credential alone never opts in. See [per-run consent](BACKENDS.md#per-run-consent).

[Roles](#roles), [private documents](#select-private-documents), [spaces](#spaces),
[planning](#planning-and-durable-delegation), [tasks](#task-controls) and
[deliverables](#deliverables) are API operations. The [preview](#preview-the-chat-ui)
is a separate client. For one-off CLI work, see the [standalone operator](#standalone-operator)
and [retained history](#retained-foreground-history).

## Connect without a UI

Run `env -u DESK_CHAT_AUTHORIZE scripts/desk "$HOME/org-harness-desk"`.
The private `desk-url.txt` descriptor contains the origin and a `token` fragment.
Use the fragment value as a bearer. In a second terminal, run this read-only
request. It checks the response without printing workspace data or credentials.

```sh
python3 - <<'PYTHON'
import http.client, json, urllib.parse
from pathlib import Path
descriptor = Path.home() / "org-harness-desk" / "desk-url.txt"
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
if "desk" not in snapshot:
    raise SystemExit("Unexpected response")
print("Snapshot received")
PYTHON
```

All GET routes return 404. Restart rotates credentials. The owner issues
member credentials through `team_invite`. See [membership](ORGANIZATION-MEMORY.md#use-it).

## Foreground conversation API

Configure the backend, model, operator limits, chat member and turn budget
through [setup](BACKENDS.md#local-setup-and-checks). For Codex with an
existing login and `.env` settings, start the desk in place of the first command.

```sh
OPERATOR_AUTHORIZE=workspace-data-to-openai \
DESK_CHAT_AUTHORIZE=workspace-data-to-openai \
DESK_CHAT_MEMBER=owner DESK_CHAT_MAX_TURNS_PER_PROCESS=20 \
  scripts/desk-chat "$HOME/org-harness-desk"
```

The example allows 20 turns for this process.
With these variables set, `scripts/desk`, `scripts/desk-tasks`, and the automatic
review desks can also enable chat. Task execution and memory review still need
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

Desk receipts include only messages submitted here and their public assistant text.
Native history still owns the full thread and tool record, including CLI turns.
The thread receipt alone grants no learning, publication, draft approval or
remote hand attachment authority. Explicitly enabled history review remains a separate workflow.
The configured workspace byte budget bounds each conversation receipt log; overflow
fails explicitly. Use `conversation_page` for bounded reads. A `waiting` receipt
keeps the question private while the model is idle. The desk shows both human
and browser questions in the conversation and previews them in the chat list.
Reply with a fresh request
and `after` set to the waiting request ID. See [receipt paging and waits](CLOUDFLARE.md#private-receipts-and-waits).
For a single question about a file, use [`inspect-attachment`](PROMPTS.md#disposable-attachment-inspection)
in an isolated local turn. Durable conversations still require approved retained
documents. The hosted Worker has no disposable attachment endpoint.

### Session identity and recovery

`session_new` generates a UUIDv7. Review the role, preferences, account and
catalog before confirming the session ID and digest with `session_create`.
Use `session_review` for an explicit canonical UUID. The separate hosted
[Workspace adapter](CLOUDFLARE.md#hosted-workspace-api) requires UUIDv7.
See [session operations](../crates/runtime/desk/src/desk/sessions.rs).

Creation makes no model request. A stale digest requires fresh review. For
a lost creation response, use the same ID and digest. The first start is
claimed once. If the native state is missing, inspect the existing work
before opening a replacement. An ordinary new session can see current authorized
memory. Its binding carries no old transcript, task identity, approval,
hand or credential. [Catalog refresh](CATALOG.md#compose-and-refresh)
and [memory drift](PROMPTS.md#pinned-memory-drift) have different rules.

Use [request receipts](CLOUDFLARE.md#private-receipts-and-waits) for private
foreground turns. The local desk uses the same nanocode turn and pre-tool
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
   desk and authenticated Worker accept the same fields.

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
the local desk captured from the thread's messages, with their unsaved memory
suggestions and attention items; a source with a memory write in progress
refuses the delete until that write finishes. It returns the session ID. The
hosted Worker then erases that session's object: its transcript, memory
review and pending proposals, hand grant and lease, and alarm. An attached
hand can no longer act, because each use rechecks the deleted binding. A
repeat returns the same ID, so a failed erase finishes on retry. Memories
already saved, tasks and drafts the chat started and documents it saved
stay, each in its own view. A deleted recovery chat still counts as its
source turn's one [clean continuation](#clean-continuation-after-an-oversized-request).
The local desk keeps its native gate files under `operator-runtime`.

## Standalone operator

1. Initialize the desk, import approved documents and stop the desk.
2. Use [backend setup](BACKENDS.md#local-setup) to choose a provider, model
   and limits. Only authorize transmission of data this member may disclose.
3. With a configured Codex route, start one private session.

```sh
printf '%s\n' 'Review the imported notes and prepare a draft. Do not send.' |
  OPERATOR_AUTHORIZE=workspace-data-to-openai \
  scripts/operator "$HOME/org-harness-desk" owner new executive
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
authenticated member's `snapshot` to inspect `desk.sources`. Only select
imported UTF-8 documents. The existing `change` operation with an `import`
command stores a document in this member's workspace. Use it only for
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
is running. The [hosted desk](CLOUDFLARE.md#hosted-conversation-api)
uses the same commands. First list the queue to get its revision.

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"list"}}
```

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"enqueue","revision":0,"request":"follow-up","after":"running-id","prompt":"Check the revised delivery date."}}
```

The local development host supports saved drafts and explicit promotion.
The [hosted desk](CLOUDFLARE.md#correct-a-running-conversation) also supports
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

## Preview the chat UI

`apps/ui` holds a static chat client for this API. The
[host Worker](CLOUDFLARE.md#host-worker) serves it in production. The desk does not.
`node apps/ui/serve.mjs STATE_DIR [PORT]` serves its static files on loopback and
forwards `POST /api` to the running desk. It prints a private URL with the token.
On screens up to 640px wide the rail and sidebar become one drawer over the open
page, with the views at its foot; choosing a chat, page or the dimmed edge closes it.
A swipe right from the left edge opens it and a swipe left closes it; it follows the
finger and settles by speed, else by distance, and leaves sideways-scrolling content alone.
The app fills the visible viewport and never scrolls or widens as a page.
A click or tap outside a dialog closes it the same way Escape does.
Both hosts serve these files uncached, so an open page rereads `index.html` and the
scripts and styles it lists as it opens, then every five minutes while visible and
when it becomes visible again after a minute or more. If any file differs, a "New version" notice
with an Update button that reloads the page appears at the bottom left, clear of
the composer. A failed read, such as an expired Access session, shows nothing.
Typing @ in the box lists whom the message can mention, filtered as you type:
the agent, and in a space's main chat its other members from `snapshot`.
Arrow keys move, Enter or Tab inserts, Escape closes, and a click or tap inserts.
A press picks on release without waiting for a click, which phones synthesize
late and iOS drops when focus moves mid-tap.
Viewers and archived spaces get no list.

The address follows the open chat: `?chat=ID` for a private thread or thread and
`?space=ID` for a space's chat, with no token, title or text. Copying, reloading,
opening in a new tab, back and forward all reopen it, and on the hosted Worker the
link survives Access sign-in, which keeps the query but not a `#fragment`. A link
grants nothing. The client opens it only when the chat or space is already in the
member's own `sessions` or `snapshot` lists, without asking the desk about other
IDs. Otherwise it says the chat is not available, the same way for a deleted chat
and someone else's, and opens no other chat. Losing access to an open space shows
the same message in place. Locally, the token stays per tab, so a new tab needs
the private URL first.

Each breadcrumb above the current page is a real link: a thread's main chat,
Spaces (`?view=spaces`) or Private (`?view=chats`). The two list pages show those
chats as link cards. A plain click navigates in place; a modified or middle click
opens a new tab.

The header's More menu archives or deletes the open private thread, and the open
space for its owner or the organization owner. Archive acts at once; archived
items leave the sidebar and list under an Archived heading on their list page. That heading is closed by default; click it to open the list, and the choice is kept in this browser. Archived items open read-only with an Unarchive option. Hovering or focusing a private thread in the sidebar also shows an archive button at the row's top right; spaces and threads do not get one. Delete asks first in a dialog with a
red Delete button. See [archive and delete a chat](#archive-and-delete-a-chat)
and [archive and reopen](#archive-and-reopen).

Turns carry only reply text, so when a completed reply ends with a question and a
numbered list of two to six options, the client shows them as a dismissible card
above the box. In a private thread its owner answers; in a space any contributor
can, never a viewer, and the card looks past people's chatter to the latest agent
exchange. A pick is sent as an ordinary reply in that chat, starting with @Agent in
a space's main chat; it never approves anything.

A running reply can stop to ask one question ([tool questions](TASKS.md#tool-questions)):
in a private thread its owner, in a space the contributor whose message started the
reply. The client shows the question inside the reply to every reader. Only that
member sees its choices as the same plain buttons, or answers an open question
with the next message from the box, or skips it. Stop still stops the reply.

A running reply shows the stage the desk records (Thinking…, Using a tool…,
Compacting the conversation…, or Working… before the first step) and the text it
has streamed so far, with the names of the tools it called (the last eight,
repeats folded as ×n). The local desk and the hosted Worker record the stage, text
and up to 32 tool names on the running turn; tool arguments, results and model
reasoning are never recorded there. Space members see these for space replies. The composer's mic button dictates into the
message box with the browser's speech recognition, which may run on the browser
vendor's servers; browsers without it hide the button. The composer is one row: a round + on the left opens the image picker, the message is a rounded pill, and the mic sits on the right, swapping to Send once there is text; Stop replaces it while a reply runs. The format bar shows under the pill only while the box has text. A pick shows as one ✓ line. A completed reply
that only acknowledges, such as "Got it" or "Sure, thanks", is not shown. A stopped
reply shows why it stopped, with its partial text folded behind a toggle. Stored
history keeps every turn in full.

Replies and people's messages, in private threads and spaces, render GitHub-flavoured
Markdown: headings, emphasis, strikethrough, nested and task lists, links, inline
code, fenced code with a copy button, quotes, rules and tables, including a table
inside a quote. The client builds DOM nodes, so raw HTML shows as text, links open
only http(s) and mailto addresses, and images show as links instead of loading. A
table wider than the message scrolls sideways. Mentions keep their colour, and a
plain message renders as plain text with its line breaks.
Buttons under the box write Markdown into it for bold, italic, code, bulleted and
numbered lists and links. Each acts on the selection and removes its own mark when
applied again. Multi-line code becomes a fenced block, and a selected address
becomes a link waiting for its text.

The client uses `snapshot`, `sessions`, `conversation`, `session_new`,
`session_create`, `conversation_send` and `conversation_stop` for private threads,
and the space operations below for shared spaces.
For the owner, the model button in the chat header shows the configured plan and
uses `settings`, `settings_sign_in` and `settings_sign_out` to connect, reconnect
and disconnect it. The provider's redirect returns to this desk's computer, so
sign-in must finish in a browser there; from another computer use
`org-harness-local login`. A desk configured with an API key shows that setup owns
the key. The hosted Worker's device code and Claude code paste use the same
dialog; see [Configure a plan](CLOUDFLARE.md#configure-a-plan).

### Test the UI without Rust

`scripts/check-ui` checks `apps/ui` against a mock desk in about ten seconds,
with no Rust toolchain or Worker build. It installs Playwright, Chromium and
WebKit once. Tests tagged `@touch` also run on an emulated iPhone in WebKit.
To click through by hand, run `node apps/ui/test/mock.mjs [PORT]` and open the
URL it prints. `#token=owner` signs in as the owner. `maya` is a member,
`sam` is a viewer in the Launch space and `newcomer` has no chats or spaces yet.

The mock serves the same top-level files the host Worker bundles and answers
`POST /api` as the hosted Worker does. Chat is on, and `@agent` mentions in
spaces get replies; a message that says "table" gets a reply in rich Markdown. Its fixtures cover private threads, spaces with members and
`@agent` replies, a viewer and an archived space, workflows, activity, memories,
teammates, display names, and failed, refused and empty states. The browser tests in
`apps/ui/test/ui.spec.mjs` save one screenshot per main state to
`output/ui-test/screens`.

The mock cannot drift silently from the desk. Every request must match a
variant and its fields in the Rust `Operation` enum, which the mock reads from
source. The desk's own `400` answers anything else, and the test fails.
`apps/ui/test/record.mjs` drives the real local desk as an owner and a member
and records the shape of each reply, field paths and types only, in
`recorded-shapes.json`. The contract test requires every mock reply to fit that
shape, every turn state to match the Rust `TurnState`, and each field only the
hosted Worker adds to still appear in `Worker.ts`. `scripts/check` reruns the
recording and fails when the desk's replies change shape.

Use the fast check for changes inside `apps/ui`. Run the full checks as well when
a change touches Rust, the Worker or the bridge, or makes the UI send a new op or
read a new field. After a reply changes shape, rerun
`node apps/ui/test/record.mjs` with a fresh `cargo build -p org-harness-local`
and update `apps/ui/test/fixtures.mjs`. The recording runs without model
credentials, so agent reply text, `memory_review` and `connection_learning`
are not recorded. The mock refuses those two ops as a host without them does.

## Spaces

A space is a shared chat for colleagues, like a channel. Any active member creates
one with `space_create {name, goal}`; its owner or the organization owner adds or
removes people with `space_member {space, principal, role}`, where `role` is
`contributor`, `viewer` or `null`. Contributors post with `space_send {space,
request, text}`; every member reads with `space_messages {space, after}`, which
pages oldest first by `seq`. `snapshot` lists only the caller's spaces under `spaces`.
Spaces are invite-only: nobody discovers a space they are not in. For each open space
the caller manages, `candidates` lists the active members not in it yet, and the
space's members dialog offers them with an Add button. Adding someone who is not an
active member answers 409 with that reason.

An ordinary post starts no agent turn on the local desk. On the Worker an
eligible post can start a [first pass](#the-agent-in-a-space) and then a reply.
Each post records its sender and rechecks current space and organization
membership, so removed or revoked members lose the history at once. A retry with
the same `request` and text returns the recorded message. A refused space operation
answers 409 without saying whether the space exists; only lost sign-in answers 401.
Private threads, memory and drafts stay in each member's own scope. The client follows
the open space every second and other spaces every few seconds by polling.

To try it with two people, the owner adds a member with `team_set` and issues
their link with `team_invite`, then each person opens the preview URL with their
own `#token=`.

### Display names

Each active member sets their own display name with `profile_set {name}`; an
empty name clears it. The organization directory stores names with members, so
the local desk and the hosted Worker behave the same. Whitespace collapses to
single spaces and a name holds at most 64 characters. `snapshot` returns the
caller's `member.name` and `people`, the names of active members by principal.
A revoked member's name stays stored but is no longer shown. The chat client
shows these names for space members, senders, mentions and teammates, and falls
back to the principal ID. Principals stay the identity for mentions, roles and
grants. Settings also lets each member show their own messages on the left like
everyone else's, the default, or on the right. That choice is display state kept
per member in the browser's local storage; the desk never sees it.

### Archive and reopen

The space owner or organization owner can archive an open space with the
directory revision shown on its `snapshot.spaces` entry. Use the revision
returned by the service and `archived: false` to reopen it. Refresh the
snapshot on a stale revision.

```json
{"op":"archive_space","id":"planning","revision":4,"archived":true}
```

Members can still read messages, session IDs and documents. Contributors
retain read access to the draft list. Membership changes, new messages,
task decisions, edits and approvals are blocked while archived.

The same managers delete a space with `delete_space` at the current
revision. A tombstone clears the name, goal and members, so the ID is never
reused, and `spaces::purge` then removes the space's sessions, senders,
messages, drafts, tasks, documents, imports, learning queue and notes in one
transaction, retiring its session IDs first. The reply lists those IDs, and
the hosted Worker erases each one's session object. A repeat on the
tombstone skips the revision check and returns the same IDs from
`SessionRegistry::retired_space_sessions`, so a lost reply or failed erase
finishes on retry. Members other than the managers are refused, and revoked
members stay refused.

```json
{"op":"delete_space","id":"planning","revision":5}
```

### Space learning

Only contributors in an open space can use `space_learning` on the local or
hosted Team API. Use the **queue revision** from `read` for each change.
The directory and note revisions are separate.

1. Select a human post from `space_messages` by sequence and request ID.
   Rust loads the text and sender from that space. Posting alone runs no
   review. Selection retains the text in the space and creates a candidate
   for each nonempty Markdown section.

   ```json
   {"op":"space_learning","space":"planning","command":{"op":"read"}}
   ```
   ```json
   {"op":"space_learning","space":"planning","command":{"op":"propose","revision":0,"seq":3,"request":"release-date"}}
   ```

   On the hosted Worker, the space's agent also files a proposal when a
   contributor asks it to [remember](ORGANIZATION-MEMORY.md#remember-requests)
   something. Its source is the turn's message.

2. Read the queue again. Inspect the excerpt, source post and current
   evidence. Repeating the selection at the current revision returns
   `duplicate: true` and preserves prior decisions. A stale revision fails.
   The queue is a bounded snapshot. New proposals must fit the desk state
   budget. No other proposal is dropped to make room.

3. Any contributor may dismiss or accept a pending proposal. Supply an edited
   copy, including evidence and uncertainty suitable for the chosen audience.
   Use `project` for the space’s own notes or `organization` with the
   reviewer’s organization write grant. The server records the authenticated
   reviewer. A refused audience leaves the proposal pending.

   ```json
   {"op":"space_learning","space":"planning","command":{"op":"review","revision":1,"decision":{"op":"accept_shared_learning","id":"candidate-id","audience":"project","title":"Release dependency","summary":"Legal review pending","document":"Wait for legal sign-off before confirming the release.","evidence":"Launch planning discussion","uncertainty":"Check the latest sign-off"}}}
   ```

   To decline instead, supply `{"op":"dismiss_learning","id":"candidate-id","reason":"Temporary status"}`
   as the decision. An existing correction with a pinned target takes
   `accept_correction` and the reviewed copy fields without `audience`.
   A newly selected post never chooses an existing note to overwrite.

4. Inspect `read` after a decision or lost response. For `saved`, use
   the candidate ID to read the receipt and current note. A later correction
   or forgotten note invalidates this readback.

   ```json
   {"op":"space_learning","space":"planning","command":{"op":"saved","id":"candidate-id"}}
   ```

   List the space's notes one page at a time with `{"op":"notes","after":null}`,
   passing `next` as `after` until it is null.

   For `writing`, inspect the recorded intent. Only the original reviewer
   with current write access may explicitly reconcile that unchanged intent.
   Rust looks up the receipt before committing a missing write. A conflict
   blocks the candidate and preserves the existing note.

   ```json
   {"op":"space_learning","space":"planning","command":{"op":"reconcile","revision":2,"id":"candidate-id"}}
   ```

### Space writers

Only contributors can use `space_writer`. Archived spaces allow list access only. The Team handler
derives the account and reviewer. The caller cannot supply a connection,
grant, impersonated principal or send command.

1. Create a draft with the example below. Use `{"op":"list"}` as the inner
   command to inspect existing space drafts and their states.
2. Use `{"op":"preview","id":"notice","revision":1}` to see the connected
   writer, exact destination, account, body, digest and grant expiry.
3. After human review, use the inner command `approve` with the unchanged
   `preview` and an `expires_at_ms` no later than the grant’s expiry.
   The stored decision identifies the contributor. The response reports
   `dispatched: false`. The desk has no space delivery endpoint.
4. To edit, use `revise` with `id`, `revision`, `destination` and `body`.
   Any edit cancels approval. Use `dismiss` with `id`, `revision` and `reason`
   to withdraw an undispatched draft.

```json
{"op":"space_writer","space":"planning","command":{"op":"draft","id":"notice","destination":{"kind":"new_message","recipient":"team@example.test"},"body":"Please review the proposed date."}}
```

Drafting works without a grant. To enable connected previews and approvals,
the host sets `SPACE_WRITERS` to a JSON array of grants from its connection
registry. Each entry has `organization`, `space`, `account`, `connection_revision`,
`expires_at_ms` and `send_enabled`. Use a space-owned account, a distinct
connection revision for every rebind and an absolute Unix millisecond expiry.
Include no credential or message. Missing, ambiguous, expired, disabled and
wrong-account grants fail closed. Remove a grant and restart the desk to revoke
it, or replace the Worker binding. The host must keep this configuration
current. It is an assertion by the host and makes no live provider check.
A future dispatcher must recheck the account, connection, current contributor
and approval before claiming any effect.

### Space history

Call `{"op":"space_history","space":"planning","limit":10}` through the Team
API. A page contains foreground session IDs under `sessions`. Pass `next`
unchanged as `after` until it is null. A directory revision change requires a
fresh first page. If the service reports `incomplete: "indexing"`, repeat the
same request while it indexes old bindings. An incomplete page cannot establish
that the space has no sessions.

The catalog checks membership before lookup and before returning IDs. It
includes archived spaces the member can still read. It excludes other accounts
and background sessions. Match the ID to `reply_session` on a mention in
`space_messages` to find its visible answer. The catalog never returns the
agent's prompt, transcript or private memory.

### The agent in a space

A contributor's message that names `@agent` as a word asks the space's agent.
`space_messages` marks it `mention: true` and adds `reply`, shaped like a
conversation turn's `state`: `starting` while the host opens the reply,
`running` with `stage` and `partial`, `completed` with `answer`, `interrupted`
with `reason`, `queued` while it waits for the reply before it, or `unavailable`
when no agent took it. Readers keep reading a `starting`, `queued` or `running`
reply until it ends. An `unavailable` reply carries the
`reason` the host recorded: `no_model`
(no model is signed in), `model_unconfirmed` (the host could not confirm the
sign-in), `too_long` (the conversation since
the last reply exceeds one request), `turn_limit` (the host's reply budget is
spent) or `failed` (the turn could not start; the host logged why). A mention
that no host opened or refused within a minute also reads as `failed`. Any
contributor can stop a running
reply with `space_stop {space, request}`.

The agent runs in the space’s own session, created for its first admitted reply, with
the space's account, organization memory and the space's notes, never a member's
private memory, preferences, transcripts or connectors. Its prompt holds the
colleagues' messages since its last reply, each labeled with the sender's
[display name](#display-names) and principal, or the principal alone. The
harness records the sender of each turn and rechecks, before every provider
request and tool call, that the sender is still an active member and a contributor of the open space; removing or
revoking them stops the reply. The desk runs one model turn at a time, so a
mention during another reply reads as `queued`, with no error. Once no reply
runs, the host Worker answers the newest queued mention at the next read of the
space; that reply's prompt holds every message since the last reply, so the
earlier queued mentions then read as `completed` without an answer of their
own. The local desk does not start it by itself: the next mention covers it. The [host Worker](CLOUDFLARE.md#hosted-workspace-api)
runs the same turn in the space session's own object, and opens it after
`space_send` returns, so a post never waits on the agent and readers see
`starting` until the reply opens. An
interrupted reply stays visible and the next mention continues without replaying it.

The local desk needs foreground chat enabled (`DESK_CHAT_AUTHORIZE` and a model)
and shares that process's turn budget. A picked suggestion sends `after` with the `seq` of the
message it answers; the post is refused only when a newer message has asked the
agent since, not when colleagues have kept talking.

On the [host Worker](CLOUDFLARE.md#hosted-workspace-api), a message without an
agent mention can get a first pass, including one that names a person with `@`. The
pass reads the space's last twelve messages on the owner's decision model, with
no tools, and returns one act: `quiet`, `reply`, `remember` (propose a memory
for a member to approve) or `task` (record work for a member to start). The prompt asks it to act
on clear questions, requests and decisions and stay out of chatter and
questions put to a person. For any act except `quiet`, the Worker tries to
start an ordinary space turn on the chat model. Admission can still fail. A message stays eligible for a
minute, or for 30 minutes while it is the space's newest. No pass runs while a
reply is running. Once idle, a [space read](CLOUDFLARE.md#reads-that-can-start-work)
can pick up the newest pending message.
`space_messages` shows `reply` `{status: "pending"}` on a message still waiting
for its pass, `{status: "considering"}` while the pass or the reply it chose
starts, and `{status: "considered"}` once the agent stayed quiet; the UI marks
considered messages as seen by the agent. A failed proactive reply stays hidden.
Each space runs at most 200 passes and 40 acts per UTC day. The Worker log
records why a message got no pass, or which act its pass chose, without its
text.

## Workflows

The Workflows page (`apps/ui/workflows.js`) lists every trigger the desk runs for
the signed-in member: what starts it, what it does, its status and recent runs.
Learning and follow-ups from imported sources run by default, so the page has
no switch. `workflow_set` stays in the API. The list comes from `crates/runtime/desk/src/workflows.rs`,
which reads each trigger's own store and schedules nothing itself.

| Operation | Who | Result |
| --- | --- | --- |
| `{"op":"workflows"}` | any member | `workflows` for this member, and `now_ms` |
| `{"op":"workflow_set","id":"source-learning","enabled":false,"revision":1}` | any member, own desk | the `change` reply; `revision` is the toggle's `control.revision` |

Each workflow has a `status` of `on`, `paused` (switched off), `off` (the desk
started without it), `failing` or `template`, and a `control`. The page labels
both `paused` and `off` as Off; the details say why. Only `toggle` controls persist a change: learning
and follow-ups from imported sources, stored as the member's desk settings. A
stale revision is refused. The task worker and periodic memory review show
`launch`: the desk's start command decides them. Runs come from task attempts
(retained) and the latest source pass (latest only); the periodic reviewer keeps
no run history.

Ticket fixes, dependency advisories and CRM or BD intake are `template` entries.
No integration exists for them, so they have no control, never run and refuse
`workflow_set`.

The [hosted attention series](CLOUDFLARE.md#scheduled-attention) also checks
`source-attention` before each source read and model dispatch. Turning it
off invalidates the series. Enabling it again leaves the previous grant
invalid. The hosted [one-time sample](CLOUDFLARE.md#connection-learning)
uses `source-learning` as a stop switch. Pausing invalidates outstanding
samples and proposals. Enabling the switch cannot authorize a generic
account sample. An eligible [assignment read](CLOUDFLARE.md#connection-learning)
can start the one-time default.
The local desk has no connected-source alarm or sampling transport.

## Memories

The Memories page (`apps/ui/memories.js`) shows the signed-in member's suggested
memories, what is saved in each audience they can read, and a form to write one.
It uses only existing operations, so the desk applies its usual access, review and
revision checks. The hosted Worker's `POST /api` runs the same operations, so the
page works unchanged behind Cloudflare Access.

| Action | Operation |
| --- | --- |
| Suggestions from imported documents | `snapshot`: current `desk.candidates` that are proposed, saving or blocked |
| Save one privately, shared or as an update | `change` with `accept_learning`, `accept_shared_learning` or `accept_correction` at `desk.revision` |
| Dismiss one | `change` with `dismiss_learning` |
| Suggestions from hosted threads | `memory_review` `read` for each private session from `sessions` |
| Save one | `memory_review` `edit` with the reviewed copy, then a separate `approve` |
| Dismiss one, or check and retry an unconfirmed save | `memory_review` `dismiss`, `reconcile` or `retry_publication` |
| Suggestions from spaces | `space_learning` `read` for each open space where the member contributes |
| Save one to the space or organization, or dismiss it | `space_learning` `review` with `accept_shared_learning`, `accept_correction` or `dismiss_learning` |
| Suggestion from connected work | `connection_learning` `read`: the review's `observation` |
| Save it | `connection_learning` `edit_memory`, then `approve_memory` |
| List saved memories | `memory_search` with an empty query for each readable audience, and `space_learning` `notes` for each of those spaces |
| Show, edit or forget one | `memory_read`, `memory_write` with `expected`, `memory_forget` |
| Write a memory | `memory_write` with a new ID; shared notes include `review` |
| Procedure upgrades, owner only | `guidance_preview` for each [starter procedure](ORGANIZATION-MEMORY.md#starter-procedures); Save sends `guidance_approve` with the owner's evidence and uncertainty. Not now hides that offer on this device |
| Follow-ups from imported documents | `snapshot`: `visible_attention` items from a source; Done and Dismiss send `change` with `attention` `resolve` or `dismiss` |

Hosted private thread review starts on the first message. Loading Memories
also requests [connection learning](CLOUDFLARE.md#connection-learning).
That read can trigger the first assignment sample. An owner snapshot can
arm [attention](CLOUDFLARE.md#reads-that-can-start-work). The page sends
no explicit enable or pause.

For a new note the form selects **Organization** and **Reference** when
the member can publish there. Otherwise it starts on **Only me**.
Chat suggestions keep their private starting audience. The picker offers
only audiences the member can write. A hosted member added from `MEMBERS`
can share to their project and read organization memory. For direct API
calls see [audience defaults](ORGANIZATION-MEMORY.md#what-crosses-a-boundary).
Edit and Forget appear only on audiences the member can write. Preferences stay
personal. Shared saves and edits ask for the member's own evidence and what could
be wrong. A private save from a chat starts from the chat excerpt and the agent's
uncertainty, which the member can change under **Edit before saving**; a shared
copy never starts from the excerpt. A connected-work observation stays private, and
the desk records the sampled items as its evidence. Its guide suggestion is a
procedure, not a memory, so this page neither shows it nor discards the sample.

The page has no manual button to request another pass. On the Worker,
[loading the page can start sampling](CLOUDFLARE.md#reads-that-can-start-work).
The local desk shows only document suggestions. Forgetting removes the memory itself, not the documents, chats or samples
it came from.

## Activity

Use [`organization_work`](TASKS.md#organization-work) for the organization
listing of task titles, progress and attention receipts.

The Activity view (`activity.js`) shows the work agents started. It reads the
`activity` operation, which returns the caller's private tasks and the tasks of
each space they belong to now, grouped by place. Membership is rechecked on every
read, so a member removed from a space stops seeing its tasks and a revoked member
gets nothing. Each entry has the task's details, lifecycle state, latest run
receipt and `origin`: the session that recorded it with `create_task`, or null for
tasks recorded by hand, delegated by a host or recorded before origins were kept.
The view nests a task under its origin chat, or under the task whose own session
recorded it, and draws no other parent. It shows no transcripts or model reasoning.
Open it from the rail, or from a chat or space header, which filters it to that
chat or space. The panel beside a chat groups its work as Running, Waiting, Done,
Cancelled and Archived; a cancelled task (its reason shown in the detail view) is
listed only under Cancelled, never Done. Cancelled and Archived start collapsed. A space task's origin opens the space's chat.

The client refreshes Activity when a chat reply settles and checks more often
while chats or tasks are active. Queued work already has a start event and
waits for a worker. Only recorded work needs Start. The panel reads receipts
and never starts tasks by polling.

A thread shows the panel of its root chat or space, so its work stays with
that conversation. The panel toggle remembers the member's choice. Below
1100px the rail and sidebar drawer take its place.

`archive_task` moves a task out of the lists, or back: one of the caller's own
private tasks, or, with `space`, a task of an open space they contribute to.
Viewers and archived spaces are refused. Each `activity` entry reports
`archived`. The mark changes nothing else: the task keeps its lifecycle, runs
and sub-tasks, and an agent can still advance it. The client drops an archived
task and everything under it from Running, Waiting, Done, Cancelled and the counts, and
lists it under Archived in Activity and the panel beside the chat, where it
unarchives. In Activity, each place's Archived group is a heading that opens and closes it; it starts closed, and the choice is kept in this browser. Tasks have no delete: their events, runs and sub-task links have no
erasure path, and a space's tasks go only when the space is deleted.

```json
{"op":"archive_task","space":"planning","id":"plan","archived":true}
```

A not-started task shows Start beside archive, in the panel and in its Activity
details, wherever archive shows: the member's private tasks and the tasks of an
open space they contribute to. Start sends the task change `start` (in a space,
`space_task_change`), which records the member as `started_by`; the task then
lists under Running and the hosted scheduler runs it as that member. Tasks the
agent records when someone asks start on their own.

## Where the pieces live

The public `org-harness` facade re-exports the core domain, generic runtime and
nanocode integration and Claude compatibility layers described in [the crate layout](../crates/README.md).
Scoped tool implementations live in the generic runtime, not the backend or host.

- `org-harness::desk`: portable source records, incremental section extraction,
  learning proposals, attention/suppression lifecycle, pause settings, and scoped
  SQLite-compatible `Sql` persistence. Native and WASM compile from the same code.
- `desk::source_tools`: account/scope/session-bound, read-only search/read tools for
  native nanocode sessions. Source reads require the current revision. Search is
  literal and paginated. Bounds fail explicitly, never silently cut an excerpt.
- `organization`: persisted membership and project/organization grants, checked
  per operation. See [the sharing contract](ORGANIZATION-MEMORY.md).
- `memory`: canonical curated notes and idempotent mutation receipts. Learning
  promotes through this existing store, not a separate memory implementation.
- `actions`: canonical message drafts and action lifecycle. Local copy endorsements
  are separate from provider-bound send approvals. The desk cannot claim dispatch.
- `apps/local/src/desk`: native HTTP service, single owning command worker,
  recovery, timer polling, privacy policy, and filesystem bootstrap.
- `org-harness-desk` (`crates/runtime/desk`) owns the common `Team`, `Operation`,
  `Policy`, role/session binding and task commands. Native and WASM use this one
  implementation; it has no CRM, credential or network-hand dependency.
- `apps/local` is a library with a thin binary. Its compatibility
  `hosted::{Team, Operation, Policy}` exports remain available. The native `Team`
  adds a host adapter for CRM, hand transport and local reviewer recovery. Common
  Rust admission precedes host dispatch and rechecks exact scope before releasing
  results; membership changes revoke host attachments. A hostless controller
  refuses native effects. Conversation and provider settings remain host controls.


The desk's domain scheduler is not a replacement for nanocode's agent loop or
`TurnInbox`. Ordinary desk mode makes no model calls unless foreground chat is
separately authorized; `desk-auto` explicitly enables the narrow periodic reviewer.
The opt-in task worker uses native inbox admission, not a second inference loop,
and shares the desk's SQL owner. Foreground chat is a
separate opt-in using the same native operator inside the running desk. The
standalone opt-in local operator composes the same source tools with member-scoped
memory and actions. It uses an isolated code-mode
hand with bounded scratch computation, no host shell and no provider-send tools. It holds the same workspace lock;
the desk and operator cannot run concurrently. The operator can search authorized native history. The [optional CRM adapter](CRM.md#host-configuration) requires separate configuration. Optional capture records new explicit user prompts. A
separately authorized importer can copy retained foreground operator user prompts;
assistant replies and sessions from other applications are not imported.

The operator may propose a memory inference grounded in an exact excerpt
of a current imported document or explicitly captured user prompt. The API returns the excerpt and the model's
uncertainty separately; an authorized member must review and accept it. A member
with organization write access sees organization as the default audience, and can
select an authorized project or personal audience instead. Shared acceptance
requires separately written shareable evidence, uncertainty, and explicit review
of the exact text. The original import and private source identifiers are not
automatically copied. Personal inferences keep inference provenance; shared
inferences carry member-review attribution and an explicit model-inference label,
even if the reviewed document is identical to the evidence. They never silently replace an existing memory or become shared. An authorized member
may instead review a complete replacement targeting an existing memory revision; a
stale, forgotten or unauthorized target cannot be overwritten.
Repeated identical proposals keep the prior review state. Changing the source
invalidates the proposal until it is explicitly grounded against the new revision.
Pausing learning prevents model proposals as well as automatic excerpt indexing.

The first model inference or shared-learning acceptance upgrades that member's desk record from format 1 to 2. Captured user turns, periodic-review records and targeted updates use format 3. Retained-history import and per-session checkpoints use format 4. This version reads all four; older builds reject unsupported formats. Stop the process and back up the whole state directory before upgrading.

### Subscription diagnostics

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

A role is a name and operating instructions, stored per organization. A new desk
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
take any stored role ID. Bindings from earlier builds (`desk-v1`, `desk-v2`,
`desk-v3`, `task-v1`) still resolve against the compiled packs. Catalogs, selected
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
native turn-start guard to load fresh workspace status and paginated memory-index
metadata. This includes the first configured page of each accessible memory
audience, even before the model chooses a memory search. Note bodies still require
tool reads. Snapshots remain in the native runtime history and are not imported as
user-authored learning sources. See [the prompt contract](PROMPTS.md).

Use `desk-auto` or `desk-auto-tasks` with [model settings](BACKENDS.md#local-setup)
and an explicit provider choice. This Codex example permits recurring paid
calls while the process runs. Adjust the interval, recheck delay and attempt
count before launch. The operator limits apply separately to each review.

```sh
OPERATOR_AUTHORIZE=workspace-data-to-openai \
AUTOREVIEW_AUTHORIZE=periodic-workspace-data-to-openai \
AUTOREVIEW_MEMBER=owner AUTOREVIEW_INTERVAL_MS=300000 \
AUTOREVIEW_RECHECK_MS=86400000 AUTOREVIEW_MAX_REVIEWS_PER_PROCESS=20 \
  scripts/desk-auto "$HOME/org-harness-desk"
```

The reviewer scans one member's current local sources. Captured and imported
prompts are eligible. Neither includes assistant replies. Ordinary source
and task extraction skips captured turns. For optional history import, set
`AUTOREVIEW_IMPORT_HISTORY=retained-member-operator-prompts` on this process.
Omit it on restart to stop further imports.

The CLI records a private `org_operator_inputs` receipt before submitting a
foreground prompt, even when capture is off. Its digest binds the exact text
to the session binding and request. It contains no second prompt body and
does not enable learning. Desk chat uses its private thread log.
The importer reads nanocode gates directly and checks those receipts.
For supported queued edits it checks the final text against the parent.
A bound steer requires its own thread receipt. Generated events contribute no
source. Unverified older CLI turns, unknown inputs and changes separated
from their parent stop that page without moving the local checkpoint.

The reviewer can read one bound source revision and authorized memory, and can
propose inferred additions or revision-bound full replacements. It cannot commit a
memory, act externally, or see another member's private desk. Source text is
untrusted. For captured turns with authenticated session provenance, the worker
can query nearby human and assistant context through nanocode's native history
interface. Only that exact source session/account is exposed, with current
membership and review checks before and after the query. The model is instructed
not to interpret assistant claims as human preferences. Unknown, missing or
truncated history remains a limitation; it is not an empty successful review.
This lookup does not copy assistant replies into new review sources or shared
memory. All memory changes require member approval and shared changes require
sanitized evidence. The Rust controller and request guard live in the foundation;
the local app supplies scheduling and transports, not a separate learning policy.

A running checkpoint is persisted before any model call. Completion is recorded only
when the source was read, the model explicitly reports whether it made proposal
calls, the turn finishes, and the source and learning state remain current. Zero
proposal calls are a model report, not proof of no useful signal. Errors, timeouts,
failed proposal tools, changed sources and pauses leave an incomplete or unconfirmed
checkpoint; they are not automatically replayed. The next desk startup marks a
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

Stop the desk and back up the full directory. List session IDs first.
Choose a returned ID to copy one page. Repeat the second command only
while `more_available` is true and further copying is intended.

```sh
HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review \
  scripts/history "$HOME/org-harness-desk" owner
HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review \
  scripts/history "$HOME/org-harness-desk" owner SESSION_ID
```

With `HISTORY_IMPORT_AUTHORIZE`, `scripts/history` lists recognized foreground
sessions for one active member, then copies one bounded page for a selected session
without model calls. With the separately enabled `AUTOREVIEW_IMPORT_HISTORY` option,
`desk-auto` cycles through those sessions, copying at most one page per review
interval before considering the next model review. This option also authorizes the
copied text to become eligible for the already authorized model reviewer. It stops
with the reviewer process or when its per-process review limit is exhausted.

The importer checks the registered foreground binding and member scope.
It reads a bounded range of committed nanocode gates from `operator-runtime`.
[Input checks](IDEAS.md#human-evidence) require a matching private receipt
and use the final text for supported edits. The importer skips known
generated events. It stops without saving the page on missing proof,
unsupported content, corrupt chunks, policy overflow or a changed log.
Older CLI sessions without receipts may therefore stop at the first prompt.

The importer verifies hashes and lengths for plain chunks in the same gate.
Legacy compressed chunks and external references remain unsupported.
If compaction retired earlier gates, the checkpoint retains a visible gap.
The request timeout and page limits bound each scan. Membership is checked
again before saving. That check and the local write are separate operations.

The desk saves the copied sources and per-session checkpoint together.
After a lost acknowledgment, inspect that checkpoint. A later scan resumes
at the saved position. The checkpoint records copying only. It says nothing
about model review or the completeness of earlier history. Already captured
prompts deduplicate by session, request and text. Removing a source leaves
the checkpoint and native history intact. A later authorized import can copy
a removed prompt if its gate has yet to be scanned. Pausing learning stops
new captures.

## Durable behavior

The workspace record has a scope and optimistic revision. A stale edit fails
rather than overwriting another edit. Read current state before resubmitting;
clients must retain unresolved intent rather than guessing that a failed response
means no mutation occurred. The service serializes host commands through
an owning task. SQLite runs blocking work on its SDK worker; an exclusive
connection protects the database, and a nonblocking OS file lock rejects a second
desk process promptly. The OS releases ownership on process exit/crash; the lock
file is not a stale PID lease and must not be deleted while the desk runs.

An import is durable before its automatic source pass. If extraction or recovery
fails, the import remains and the API reports the background error; a later pass can
retry. Failed passes do not advance the completed source-revision anchor. Paused
phases are recorded as paused, not successfully checked. Startup exposes a
recoverable pass failure instead of preventing API access.

### Private captures

Use the authenticated desk API for a short note submitted outside chat.
The caller supplies an immutable ID, text and intent. The desk supplies
member, project, account and time. A capture never becomes a user turn,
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

The local desk tick, an explicit `{"op":"sweep"}` or a due authorized
[hosted attention pass](CLOUDFLARE.md#scheduled-attention) processes pending
items when attention is enabled. A hosted member without a schedule can
use the explicit command. Pausing attention preserves pending work and
allows explicit dismissal. The SQL revision reserves space for handling
before accepting new data. The recent window limits reads only. Captures
remain in the member's durable desk, including after dismissal.

### Import coverage

`snapshot.desk.last_sweep.coverage` stores the last completed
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
shows currently due work once, not one duplicate per missed poll. The desk must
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
`desk-url.txt` is a convenience for the local owner. Keep both private. Restart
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

The first run writes `desk-config.json`. Stop the service before editing it.
It contains the trusted local scope and these explicit default host policies:

| Setting | Default | Meaning |
| --- | ---: | --- |
| `port` | 0 | OS-selected loopback port; set a fixed port if preferred |
| `request_bytes` | 2097152 | Maximum JSON request bytes, including escaping/metadata |
| `workspace_bytes` | 16777216 | Maximum serialized desk/directory record and API result bytes |
| `memory_page_items` | 100 | Maximum entries per memory/search page |
| `request_timeout_ms` | 30000 | Header/body/response connection deadline |
| `sweep_interval_ms` | 15000 | Background recovery/source-pass polling interval |
| `connections` | 32 | Concurrent local connections and worker queue capacity |

These are configurable application policies, not protocol guarantees or benchmark
claims. Sources/candidates/attention are currently
one bounded scope record; the snapshot loads all actions in that scope. This is
for a local desk, not an unbounded organization-scale database. Remove obsolete
imports or deliberately raise policy when a bound is reached; nothing is silently
dropped. Memory search is paginated. Workspace JSON export reads sequentially and
is labelled non-atomic; it is not a transactional backup or migration importer.

## Verification

`scripts/check` runs the Rust checks, native/WASM compile,
real localhost API/restart acceptance (`scripts/check-desk`, `scripts/check-team`), and the existing
scripted native-runtime integration scenarios. `check-desk` uses isolated local
state and no credentials. These checks do not prove model quality or end-to-end
effectiveness; presentation acceptance belongs to a separate UI project.

## Task controls

The task API records work, answers durable questions, edits timed follow-ups,
accepts [one-shot event signals](TASKS.md#one-shot-event-waits), reads
[task event receipts](TASKS.md#task-event-receipts) and reviews outcomes. Task data remains private to the authenticated member.
The ordinary server's sweep admits due work but never invokes a task model.
An explicitly authorized task-worker mode executes queued work for one selected
member, while the HTTP desk stays usable. Questions and outcomes remain human
decisions; no sender or model acceptance tool is added.

`tasks` API operations wrap the same typed command interface as `scripts/task`.
They derive identity from the authenticated member. The selected automatic worker
exclusively owns its member's native inbox: manual `tick`/`admit` calls reject while
it is enabled. Other task changes remain available. Snapshots include scoped
`task_attempts` and member-filtered `task_worker` status and process budgets.
Stop the desk before the optional standalone `scripts/task-run` command.

See [Attached tasks](TASKS.md) for lifecycle and recovery boundaries.

## Conversation recall

The foreground operator can query retained native conversation history through
`log_query`. Private recall stays within the member, project and bound account.
[Member history](BRAIN.md#history-composition) also includes sessions of
spaces the caller currently belongs to, under each space's own account.
A space cannot query a member's private thread.

Recalled text can reach the model under the existing workspace-data authorization.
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
organization and person across projects, bounded by host storage policy; older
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
current decisions and reasons. Decisions apply only to that person's current
project and exact revision. A changed question or revised draft is eligible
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
