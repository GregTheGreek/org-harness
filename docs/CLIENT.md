# Threads and Spaces in the client

The [Worker](CLOUDFLARE.md#host-worker) serves [apps/ui](../apps/ui).
For a UI change start with [the browser tests](#test-the-ui-without-rust).
For a host change trace the command through [Worker.ts](../apps/cloudflare/host/Worker.ts)
and [the Rust operation enum](../crates/runtime/team/src/api/backend.rs).
See [client coverage limits](UI-GAPS.md) before adding a control.

## Preview the chat UI

Start the [local API](LOCAL.md#connect-without-a-ui) first. Use the same
state directory with `node apps/ui/serve.mjs STATE_DIR [PORT]`. The preview
serves the static client on loopback and forwards `POST /api` to the local API.
Keep the printed URL private. Stop both processes when done.

| Surface | Implementation | Authoritative state |
| --- | --- | --- |
| Private Threads and Spaces | [app.js](../apps/ui/app.js) | [Conversations](LOCAL.md#foreground-conversation-api), [space messages](SPACES.md#spaces) |
| [Branches](#branch-from-an-answer) and [clean continuations](#recover-an-oversized-request) | [continuations.js](../apps/ui/continuations.js) | [Text history](CLOUDFLARE.md#branch-at-an-earlier-answer) and [reviewed excerpts](LOCAL.md#clean-continuation-after-an-oversized-request) |
| [Drafts and schedules](#drafts-and-schedules) | [decisions.js](../apps/ui/decisions.js) | [Approval](ACTIONS.md#review-the-right-object) and [recurring work](SCHEDULING.md#standing-assignments) |
| Tracked Threads | [threads.js](../apps/ui/threads.js) | [Thread reads, answers and follow-ups](TASKS.md#a-tasks-thread) |
| Activity and side panel | [activity.js](../apps/ui/activity.js) | [Task origin and state](#activity) |
| [Heartbeat](#heartbeat) | [heartbeat.js](../apps/ui/heartbeat.js) | [Organization results](TASKS.md#organization-work) and [owner briefing](ATTENTION.md#owner-briefing) |
| Scheduled work | [workflows.js](../apps/ui/workflows.js) | [Workflows](#workflows) |
| Knowledge | [memories.js](../apps/ui/memories.js) | [Memories](#memories) |

Use the [module index](../crates/README.md#module-index) for supporting files.
Check owner, member and viewer states when changing visible actions.
Only the authenticated host can authorize an operation.

## Writing and replying

Switch between Threads and Spaces without moving a
draft. Text and image previews stay in the tab with the conversation where
you started them. A typed answer to a live agent question has its own draft.
Leaving the conversation ends dictation. Reloading clears the text and
images in the box. [Saved drafts](#queue-a-follow-up) survive a reload.

Choosing a suggested reply sends it in the conversation that offered it.
In a Space the choice mentions `@Agent` and identifies the original message.
If someone has since asked the agent another question, review the newer
exchange before replying. An ordinary post still goes to everyone.

**Retry** uses the original request or tracked Thread revision. If the
Thread has changed, check what it received before sending more.
**Dismiss** closes the unconfirmed entry. It cannot undo a send.

### Answer a question

**Need you** lists Threads and Spaces waiting for your input. Open the
conversation and choose an option, type an answer to an open question or
select **Skip**. In a Space, only the contributor who asked the agent can
answer. If the Thread cannot load, reload it before replying.

If the connection drops, **Check delivery** reads the [question receipt](TASKS.md#tool-questions)
in a private Thread. In a Space it checks whether the question is still
open. A closed Space question alone cannot confirm which answer arrived.
Neither check resends anything. If the question is still open, review the
answer retained in this tab before sending it again.

### Correct a live reply

While the agent is replying in a hosted private Thread, type a correction.
When **Correct reply** appears, select it or press Enter to update that
reply. **Stop** cancels the reply. If the agent is asking you a question,
answer it first. A Space post, a background task and an automatic update
have their own handling. Images require a separate message.

The correction appears with your original message. **Accepted** means the
harness took it. **Included in model input** confirms it reached the model.
Check the answer to see how the agent used it. A correction saved privately
missed this reply. If the connection drops before confirmation, use
**Check delivery** to read the conversation again without sending
another instruction.
See [correction receipts](CLOUDFLARE.md#correct-a-running-conversation).

### Queue a follow-up

While an ordinary private Thread is replying, type in the message box.
In a hosted Thread you can also attach images.

| Action | What happens |
| --- | --- |
| **Correct reply** or Enter when that button is visible | Offers text to the running reply. |
| **Send next** | Starts a separate turn when the reply finishes successfully. Follow-ups run in order. |
| **Save draft** | Keeps the message in this Thread’s private queue until you use or remove it. The model cannot see the draft. |

The queue sits above the message box. **Use as correction** offers the exact
saved text to the original running reply. Images need their own turn. Once
the reply finishes, use **Send now** to submit a draft. **Remove** deletes
a pending message. If the reply changes while you type, review the draft
before using it with the new reply or keeping it as a new message.

**Stop** leaves follow-ups on hold. Review any work already done and choose
**Continue**. **Resume queue** sends the first held message and lets the
rest of that sequence follow in order. Remove any you no longer want first.
Reopening an archived Thread also leaves pending messages in place.

If a response goes missing, **Check delivery** rereads the queue and
conversation without submitting the message again. The [local preview](LOCAL.md#queued-private-messages)
supports saving text, removing it and sending it after the reply settles.

### Branch from an answer

1. Wait for the private Thread to finish replying. Hover over an answer or
   focus its branch icon and choose **Branch from here**. On touch screens
   the icon stays visible.
2. Review the text through that answer and expand **New Thread settings**
   to check the current role, preferences, account and catalog. New Threads
   use the current chat model, which can differ from the original. In a
   Heartbeat discussion the first message includes the attached check.
3. Choose **Create branch**. Write your next message in the new Thread.
   **View original reply** takes you back to the selected answer.

The [branch](CLOUDFLARE.md#branch-at-an-earlier-answer) includes corrections
confirmed in model input. Later messages, pending work, approvals, files and
tool results stay in the original. Only settled text through the selected
answer qualifies. Images, generated turns, unresolved corrections and
interrupted or waiting replies in that history prevent branching. Pi, Spaces,
tracked tasks, archived Threads and clean continuations are ineligible.

### Recover an oversized request

When the latest private request exceeds the model’s size limit, choose
**Review clean continuation** under the interrupted reply. Inspect the
excerpts and omission counts. Optional references start unchecked. Select
up to 20 pinned documents and saved file revisions in total, then choose
**Review selection**. Check the settings and choose **Create clean Thread**.

Only the first new instruction carries the [reviewed excerpts and references](LOCAL.md#clean-continuation-after-an-oversized-request).
Check what already happened before asking for more work. The original
keeps its interruption and offers **Open clean continuation** once the new
Thread exists. The separate **Continue** action stays in the original.

Neither action that creates a new Thread sends a message. If confirmation
goes missing, use **Check creation** to look up the same destination.
**Retry same creation** uses the same reviewed request. If the original
changed, choose **Reload source** and review again.

## Drafts and schedules

Select **Review draft** in the Thread or Space where it was drafted. Inspect the exact
account, recipients, body and revision. **Edit** saves a fresh revision.
**Approve wording** records a private endorsement and leaves sending off.
**Dismiss draft** ends review. Settings → **Drafts and schedules** includes
pending private drafts even when the original Thread is unavailable.

Contributors to an open Space can review its drafts in that Space. Only a
current writer grant offers **Authorize message**. Check the connection and
expiry. This records permission for one payload. Delivery is separate.
After a reload, open **Authorized message** in the Space to check the exact
copy and **Withdraw authorization** before a writer claims it. If the writer
claims it during withdrawal, the dialog shows the current delivery status.
An unknown outcome means delivery has yet to be confirmed.

In a hosted private Thread ask for a recurring report. **Review schedule**
appears in the originating Thread. It shows the procedure, accounts, model,
time zone, upcoming dates and limits. Older previews without an origin stay
available from Settings.
**Approve schedule** grants those runs. Decline to retire a preview. In
Settings → **Drafts and schedules**, pause active schedules or retire them.
Refresh a paused or stale preview and check the new dates before approving.
The browser supplies its zone on first use. Settings → **Time zone** changes
it. Existing choices and deliberate clears survive a new sign-in.

## Heartbeat

Select the owl in All threads or open `?view=heartbeat`. The owl marks a running
check, unread results or discussion replies, and a paused schedule. **History**
groups checks by day. A check number is its recorded revision. Every member can
read outcomes, draft counts and waiting follow-ups. The client pages backward
through `organization_work` with `next_before`.

When the owl shows **Needs your answer**, **History** marks the waiting
private discussion. **Open waiting discussion** returns to the question
for the selected check even if another discussion started more recently.

Before the first result, the composer offers questions about setup and
priorities. Each includes the visible Heartbeat status. If a check arrives
while you are writing, **Latest check** opens it and **General draft** in
History returns to your question. A discussion started without context in an
older client offers a link back to Heartbeat.

**Review recent Threads** starts a one-time private discussion. Choose the
Threads to include, edit the question, inspect **Preview context** and select
**Start private review**. This includes each title and the last message and
reply, including corrections confirmed in model input. The picker requires
a completed text exchange without images. It excludes automatic updates,
Spaces, archived Threads, background tasks and Heartbeat discussions.
This uses an ordinary private turn and leaves the
scheduled checks and their sources alone.

### Schedule checks

The hosted owner can open **Schedule and sources** to see the configured
connection, review model, renewal mode and coverage. A missing source needs
an [account reader](ATTENTION.md#connected-account-reader) or
[GitHub Issues](CLOUDFLARE.md#github-issues) installed on the host.

1. With no active series, open **Set up checks**. Select available accounts
   from the saved catalog. The server checks the catalog revision and source
   when it processes the request. A saved account does not prove live access.
2. Choose **Run one check** or set the number of checks and minutes after each
   completion. The client limits a series to the host’s default check count.
   The first check is due immediately.
3. For an account reader, **Review type** defaults to **Briefing**.
   **Include private Threads** optionally grants access
   to [recent excerpts and new replies](ATTENTION.md#selected-private-sessions)
   during this series. Each Thread requires selection. **Use a reviewed rule**
   shows the document and limits of a reviewed organization note.
   The check uses that exact revision. For **Suggest tasks**, set the maximum
   number of task changes per check. This mode reads the selected accounts
   and excludes private Threads, interruption rules and draft creation.
   **Everyone in the organization can see the task titles.**
4. Review the scope before starting. An explicit schedule or **Pause checks**
   replaces [automatic renewal](CLOUDFLARE.md#reads-that-can-start-work).
   Pausing ends the current series. Starting again requires a new selection.
   Changing sources can reset findings. Refresh reads status and never
   resubmits a schedule.

### Review suggested tasks

The hosted owner sees **Suggested tasks** below the latest result. A
[task sweep](ATTENTION.md#task-sweeps) can add, revise or dismiss suggestions.
Pending suggestions remain here even when a newer check covers other work.

1. Choose **Review task** to see the reason, instructions, labels and any
   future checks. These checks need another authorized sweep of the same
   sources at or after the listed time.
2. To ask about the task, choose **Discuss privately**. Edit the question,
   inspect **Preview context** and select **Start private review**. This
   includes the task details, any references in that text and proposed checks.
   History links the discussion to the latest check if that check cites
   this exact revision. Otherwise the discussion
   appears under **General**. The suggestion stays pending.
3. **Keep task** checks the suggestion and Heartbeat revisions. It stops
   automatic edits and removes the proposed checks. If confirmation is lost,
   refresh to see whether the task was kept. Refresh never repeats the change.
4. **Open thread** shows the recorded instructions. Use **Start** there
   when you want execution to begin. Private tasks without a parent Thread
   appear under **Tracked tasks** and in sidebar search once kept.

### Discuss a result

The hosted owner also sees the [latest briefing](ATTENTION.md#owner-briefing),
source decisions, outstanding items, schedule and coverage through the Worker's
`attention` read. A running check shows a deadline. **Last proposed work** links
to tracked Threads and shows draft statuses from the most recent handoff.
**Review draft** opens the current pending revision from the briefing or
handoff. Opening the [draft review](#drafts-and-schedules) sends nothing.
Older checks retain only the shared result. **Mute** hides a reminder from
future checks until **Restore**.
**Dismiss** retires a finding until its evidence changes. These actions require
the current revision. Refresh after an unconfirmed change. The Worker's existing
[default schedule](CLOUDFLARE.md#reads-that-can-start-work) still applies.

**Explain this check** requires a briefing. **Explain the outcome** uses the
available result when the briefing is absent. Both name the check.
For private reminders raised by the current check, the summary includes
the reasons only. **Review Thread** on a reminder previews that Thread’s
latest exchange before you decide whether to include it.
Use **Discuss** to select one item or **Preview context** to inspect the check
summary before sending. A full briefing includes decision counts and read
coverage. Selecting an item limits the briefing and reasons to that item.
Neither includes the source links. If the selected item or briefing disappears
while you write, the client keeps your question and blocks sending. **Use
outcome only** attaches the check outcome and counts, even if the briefing
returns later. **View applied rule** reads the exact memory revision
used by the check when it is still available. **Discuss a revision** adds the rule
and its limits to an editable draft. Sending starts a private Thread. The first
request ID ties it to the check, so **Continue private discussion** and History
can reopen it after a reload. Open **Heartbeat context** in the Thread to see the
original attachment. The Thread uses [private conversation memory](ORGANIZATION-MEMORY.md#remember-requests).
Suggestions leave the schedule and pinned rules unchanged.

Use `?thread=<session ID>` for any Thread, `?space=<space ID>` for a Space
and `?view=threads` for the private list. `activity` supplies the task's
session, origin and scope. Cards in replies link only to accessible
Threads started there. Actions use the task ID inside that scope and the
current revision. Losing the task on refresh clears the cached Thread.

## Test the UI without Rust

`scripts/check-ui` checks `apps/ui` against a mock API,
with no Rust toolchain or Worker build. It installs Playwright, Chromium and
WebKit once. Tests tagged `@touch` also run on an emulated iPhone in WebKit.
To click through by hand, run `node apps/ui/test/mock.mjs [PORT]` and open the
URL it prints. `#token=owner` signs in as the owner. `maya` is a member,
`sam` is a viewer in the Launch space and `newcomer` has no chats or spaces yet.

The mock serves the same top-level files as the Worker and simulates
`POST /api`. Chat is on, and `@agent` mentions in
spaces get replies; a message that says "table" gets a reply in rich Markdown. Its fixtures cover private threads, spaces with members and
`@agent` replies, a viewer and an archived space, workflows, activity, memories,
teammates, display names, and failed, refused and empty states. The browser tests in
`apps/ui/test/ui.spec.mjs` save one screenshot per main state to
`output/ui-test/screens`.

The mock checks each request against a
variant and its fields in the Rust `Operation` enum, which the mock reads from
source. A request outside that contract fails the test.
`apps/ui/test/record.mjs` drives the real local server as an owner and a member
and records the shape of each reply, field paths and types only, in
`recorded-shapes.json`. The contract test requires every mock reply to fit that
shape, every turn state to match the Rust `TurnState`, and each field only the
hosted Worker adds to still appear in `Worker.ts`. `scripts/check` reruns the
recording and fails when the server's replies change shape.

Use the fast check for changes inside `apps/ui`. Run the full checks as well when
a change touches Rust, the Worker or the bridge, or makes the UI send a new op or
read a new field. After a reply changes shape, rerun
`node apps/ui/test/record.mjs` with a fresh `cargo build -p remorse-local`
and update `apps/ui/test/fixtures.mjs`. The recording runs without model
credentials, so agent reply text, `memory_review` and `connection_learning`
are not recorded. The mock refuses those two ops as a host without them does.

## Workflows

The Workflows page (`apps/ui/workflows.js`) lists every trigger the server runs for
the signed-in member: what starts it, what it does, its status and recent runs.
Learning and follow-ups from imported sources run by default, so the page has
no switch. `workflow_set` stays in the API. The list comes from `crates/runtime/team/src/workflows.rs`,
which reads each trigger's own store and schedules nothing itself.

| Operation | Who | Result |
| --- | --- | --- |
| `{"op":"workflows"}` | any member | `workflows` for this member, and `now_ms` |
| `{"op":"workflow_set","id":"source-learning","enabled":false,"revision":1}` | any member, own scope | the `change` reply; `revision` is the toggle's `control.revision` |

Each workflow has a `status` of `on`, `paused` (switched off), `off` (the server
started without it), `failing` or `template`, and a `control`. The page labels
both `paused` and `off` as Off; the details say why. Only `toggle` controls persist a change: learning
and follow-ups from imported sources, stored as the member's settings. A
stale revision is refused. The task worker and periodic memory review show
`launch`: the server's start command decides them. Runs come from task attempts
(retained) and the latest source pass (latest only); the periodic reviewer keeps
no run history.

Ticket fixes, dependency advisories and CRM or BD intake are `template` entries.
No integration exists for them, so they have no control, never run and refuse
`workflow_set`.

The [hosted attention series](ATTENTION.md#scheduled-attention) also checks
`source-attention` before each source read and model dispatch. Turning it
off invalidates the series. Enabling it again leaves the previous grant
invalid. The hosted [one-time sample](REVIEW.md#connection-learning)
uses `source-learning` as a stop switch. Pausing invalidates outstanding
samples and proposals. Enabling the switch cannot authorize a generic
account sample. An eligible connection starts [its own sample](REVIEW.md#connection-learning).
When a reader requires permission to retain its private session, use
**Settings → Account access** and choose the specific account. Each
configuration needs separate permission.
The local server has no connected-source alarm or sampling transport.

## Memories

The Memories page (`apps/ui/memories.js`) lists saved notes by audience,
including [automatic conversation memory](ORGANIZATION-MEMORY.md#remember-requests).
Members can write a note or inspect suggestions when a separate review is pending.
It uses only existing operations, so the server applies its usual access, review and
revision checks. The hosted Worker's `POST /api` runs the same operations, so the
page works unchanged behind Cloudflare Access.

| Action | Operation |
| --- | --- |
| Suggestions from imported documents | `snapshot`: current `records.candidates` that are proposed, saving or blocked |
| Save one privately, shared or as an update | `change` with `accept_learning`, `accept_shared_learning` or `accept_correction` at `records.revision` |
| Dismiss one | `change` with `dismiss_learning` |
| Explicit reviews of hosted threads | `memory_review` `read` for each private session from `sessions` |
| Save one | `memory_review` `edit` with the reviewed copy, then a separate `approve` |
| Dismiss one, or check and retry an unconfirmed save | `memory_review` `dismiss`, `reconcile` or `retry_publication` |
| Selected Space posts | `space_learning` `read` for each open space where the member contributes |
| Save one to the space or organization, or dismiss it | `space_learning` `review` with `accept_shared_learning`, `accept_correction` or `dismiss_learning` |
| Suggestion from connected work | `connection_learning` `read`: the review's `observation` |
| Save it | `connection_learning` `edit_memory`, then `approve_memory` |
| List saved memories | `memory_search` with an empty query for each readable audience, and `space_learning` `notes` for every open Space the member belongs to, including as a viewer. `note` reads the selected details |
| Show, edit or forget one | `memory_read`, `memory_write` with `expected`, `memory_forget` |
| Write a memory | `memory_write` with a new ID; shared notes include `review` |
| Procedure upgrades, owner only | `guidance_preview` for each [starter procedure](ORGANIZATION-MEMORY.md#starter-procedures); Save sends `guidance_approve` with the owner's evidence and uncertainty. Not now hides that offer on this device |
| Follow-ups from imported documents | `snapshot`: `visible_attention` items from a source; Done and Dismiss send `change` with `attention` `resolve` or `dismiss` |

Hosted private review starts on the first message. Ordinary changes apply
automatically within the same audience. [Connection learning](REVIEW.md#connection-learning)
starts on eligible account changes. The page can inspect a separate manual
sample. An owner snapshot can arm [attention](CLOUDFLARE.md#reads-that-can-start-work).
The page sends no explicit enable or pause.

For a new note the form selects **Organization** and **Reference** when
the member can publish there. Otherwise it starts on **Only me**.
Explicit thread reviews start with a private audience. The picker offers
only audiences the member can write. A hosted member added from `MEMBERS`
can read organization memory. Space contributors can save Space notes. For direct API
calls see [audience defaults](ORGANIZATION-MEMORY.md#what-crosses-a-boundary).
Edit and Forget appear only on audiences the member can write. Preferences stay
personal.

When sharing a suggestion, choose **Visible to** and inspect **Review shared copy**.
Check the title, summary, details, evidence and uncertainty for that audience.
The source quote appears separately for your review. The client keeps a separate
draft for each audience and leaves private quotes out of shared evidence.
Review the proposed wording for sensitive details before saving.

If someone changes a note during an edit, **Review current memory** shows the
saved text alongside your draft. A correction from a private Thread also asks
you to compare the two. **Replace revision** names the exact revision you
reviewed. A newer revision requires another comparison and cancels a pending
Forget confirmation. Refreshing a starter procedure or connection sample
shows the wording for the current offer.

A connected-work observation stays private. The service records the sampled
items as evidence. Its guide suggestion is managed separately.
When access expires, the client clears unsaved drafts and cached review pages.

The page has no manual button to request another pass. On the Worker,
[loading the page can start sampling](CLOUDFLARE.md#reads-that-can-start-work).
The local server shows only document suggestions. Forgetting removes the memory itself, not the documents, chats or samples
it came from.

## Activity

The [organization listing](TASKS.md#organization-work) is a separate API.
Activity and the side panel show a member's own tasks and those in their
Spaces. Open a tracked Thread to answer, follow up or review the outcome.

The Activity view (`activity.js`) shows the work agents started. It reads the
`activity` operation, which returns the caller's private tasks and the tasks of
each space they belong to now, grouped by place. Membership is rechecked on every
read, so a member removed from a space stops seeing its tasks and a revoked member
gets nothing. Each entry has the task's details, lifecycle state, latest run
receipt and `origin`: the session that recorded it with `create_task`, or null for
tasks recorded by hand, delegated by a host or recorded before origins were kept.
The view nests a task under its originating Thread, or under the task whose own session
recorded it, and draws no other parent. It shows no transcripts or model reasoning.
Open Activity from the rail. A private Thread also has a shortcut to
the work it started. A Space task's origin opens its Space. The side panel
groups work under Running, Waiting, Done, Cancelled and Archived. A cancelled
task appears only under Cancelled, with the reason in its details. Cancelled
and Archived start collapsed.

The client refreshes Activity when a chat reply settles and checks more often
while chats or tasks are active. Queued work already has a start event and
waits for a worker. Only recorded work needs Start. The panel reads receipts
and never starts tasks by polling.

A task Thread shows the panel of its parent Thread or Space, so its work stays with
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
lists under Running and the hosted scheduler runs it as that member. In [chat and spaces](TASKS.md#follow-ups-from-chat), a request to do work
can launch several independent threads without a click. A request to track
work for later leaves the threads idle.
