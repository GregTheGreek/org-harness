# Shared spaces

Use the [access rules](ACCESS.md#member-scopes-and-spaces) for membership
and [task decisions](TASKS.md#space-task-decisions) for work in a space.
The examples are commands to `POST /api` unless marked otherwise.

## Spaces

A [Space](../README.md#terminology) is shared by colleagues. An active member creates
one with `space_create {name, goal}`; its owner or the organization owner adds or
removes people with `space_member {space, principal, role}`, where `role` is
`contributor`, `viewer` or `null`. Contributors post with `space_send {space,
request, text}`; every member reads with `space_messages {space, after}`, which
pages oldest first by `seq`. `snapshot` lists only the caller's spaces under `spaces`.
Spaces are invite-only: nobody discovers a space they are not in. For each open space
the caller manages, `candidates` lists the active members not in it yet, and the
space's members dialog offers them with an Add button. Adding someone who is not an
active member answers 409 with that reason.

An ordinary post starts no agent turn on the local server. On the Worker an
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
the local server and the hosted Worker behave the same. Whitespace collapses to
single spaces and a name holds at most 64 characters. `snapshot` returns the
caller's `member.name` and `people`, the names of active members by principal.
A revoked member's name stays stored but is no longer shown. The chat client
shows these names for space members, senders, mentions and teammates, and falls
back to the principal ID. Principals stay the identity for mentions, roles and
grants. Settings also lets each member show their own messages on the left like
everyone else's, the default, or on the right. That choice is display state kept
per member in the browser's local storage; the server never sees it.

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

Every member of an open Space can list saved notes with `space_learning`
and read one with `{"op":"note","id":"note-id"}`. Only contributors can
read or act on the review queue. Use the **queue revision** from `read` for each change.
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

   This queue is for explicit selections. The Space agent
   [maintains its notes](ORGANIZATION-MEMORY.md#remember-requests)
   separately, without asking contributors to review them.

2. Read the queue again. Inspect the excerpt, source post and current
   evidence. Repeating the selection at the current revision returns
   `duplicate: true` and preserves prior decisions. A stale revision fails.
   The queue is a bounded snapshot. New proposals must fit the scoped state
   budget. No other proposal is dropped to make room.

3. Any contributor may dismiss or accept a pending proposal. Supply an edited
   copy, including evidence and uncertainty suitable for the chosen audience.
   Use `space` for the space’s own notes or `organization` with the
   reviewer’s organization write grant. The server records the authenticated
   reviewer. A refused audience leaves the proposal pending.

   ```json
   {"op":"space_learning","space":"planning","command":{"op":"review","revision":1,"decision":{"op":"accept_shared_learning","id":"candidate-id","audience":"space","title":"Release dependency","summary":"Legal review pending","document":"Wait for legal sign-off before confirming the release.","evidence":"Launch planning discussion","uncertainty":"Check the latest sign-off"}}}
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
   `dispatched: false`. The local server has no Space delivery endpoint.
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
wrong-account grants fail closed. Remove a grant and restart the server to revoke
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
revoking them stops the reply. A Space has one active foreground reply at a time. A
mention during a reply reads as `queued`. [Independent tasks](SCHEDULING.md#hosted-execution)
run in separate sessions and can overlap. Once no reply
runs, the Worker drains the Space queue in message order. The session
signals completion and a durable alarm covers restarts and missed signals. The local server does not start it by itself: the next mention covers it. The [host Worker](ADAPTERS.md#hosted-directory-api)
runs the same turn in the space session's own object, and opens it after
`space_send` returns, so a post never waits on the agent and readers see
`starting` until the reply opens. An
interrupted reply stays visible and the next mention continues without replaying it.

The local server needs foreground chat enabled (`REMORSE_CHAT_AUTHORIZE` and a model)
and shares that process's turn budget. A picked suggestion sends `after` with the `seq` of the
message it answers; the post is refused only when a newer message has asked the
agent since, not when colleagues have kept talking.

On the [host Worker](ADAPTERS.md#hosted-directory-api), a message without an
agent mention can get a first pass, including one that names a person with `@`. The
pass reads the space's last twelve messages on the owner's decision model, with
no tools, and returns `quiet`, `reply`, `remember` (silently add, update or
forget a Space note) or `task` (record work for a member to start). The prompt asks it to act
on clear questions, requests and decisions and stay out of chatter and
questions put to a person. For any act except `quiet`, the Worker tries to
start an ordinary space turn on the chat model. Admission can still fail. Each post stays eligible for 30 minutes.
The queue keeps undispatched posts while the decision model is unavailable.
It retries on a wake within that window. A failed or malformed decision and
an interrupted memory turn are incomplete and get no seen indicator.
No pass runs during a reply. The next pass needs no reader, and a later
post cannot displace an earlier correction.
`space_messages` shows `reply` `{status: "pending"}` on a message still waiting
for its pass, `{status: "considering"}` while the pass or the reply it chose
starts, and `{status: "considered"}` once the agent stayed quiet; the UI marks
considered messages as seen by the agent. A `remember` turn uses the same
indicator through completion. It can search, read and maintain notes. The
Worker disables built-in web search and workspace tools for this turn. It
never posts a reply. In that turn, search and read default to the current Space’s
notes. The agent looks up the current note and targets its exact revision
when a decision changes. It can recover that reference after a restart.
A failed proactive reply stays hidden.
Each space runs at most 200 passes and 40 acts per UTC day. The Worker log
records why a message got no pass, or which act its pass chose, without its
text.
