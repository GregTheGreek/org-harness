# Membership and shared learning

The organizational harness sits above nanocode. `org-harness::organization` is
portable Rust (native and WASM); `apps/local` owns HTTP credentials and the browser
UI. Neither layer depends on Cloudflare Durable Objects. The host supplies `Sql`.

## Use it

1. Start `scripts/desk`, open the printed owner URL, then open **Team**.
2. Add a member with a stable ID, project ID, and separate read/write grants for
   project and organization memory. All active members can read organization
   memory. A member currently belongs to one project. The bootstrap owner cannot
   be edited or revoked through the API.
3. Issue a member link; open it in a separate browser profile or isolated session.
   It acts as that member, not as the owner. There is no impersonation selector.
4. In **Memory**, switch between **Personal**, **Project**, and **Organization**.
   Readers can inspect shared notes; contributors can create, correct and forget
   them. Shared edits use the current revision, not last-writer-wins.
5. Review a learning proposal and choose its audience. Organization is the default
   for a member with organization write access; otherwise choose an authorized
   project or personal memory. To publish, review and redact the exact text, then
   supply shareable evidence and uncertainty. You can also use **Share reviewed
   copy** on a personal note. A personal preference cannot be published as a shared
   preference. A separately authored team procedure is a different concept.

Membership changes invalidate that member's access links. Reissuing a link
invalidates the previous one. Restart invalidates every link, while membership,
shared notes, personal desks and pause settings survive. Revoked members cannot
get another link until restored. A project reassignment removes access to the old
project; it does not move or publish old desk data. Personal memory follows the
member within the organization; imports/attention/actions remain project-scoped.

## Distinct knowledge lifetimes

| Surface | Scope and behavior |
| --- | --- |
| Imports, learning candidates, attention, drafts | Private to member/project; never shared by membership alone |
| Personal notes and preferences | Member/organization; other members cannot read them through the API |
| Project memory | Reviewed knowledge visible to active members of that project |
| Organization memory | Reviewed knowledge visible to every active organization member |
| Native session context/history | Separately scoped; no history pooling or retroactive prompt rewrite |
| Action state | Canonical proposal/execution state, not inferred from notes or attention |
| Shared space sessions, notes, proposals, drafts, tasks and documents | Owned by the space, readable by its members; never personal memory |

Shared memory is discoverable reference material, not a new system prompt or
permission grant. Search the index, read relevant notes, inspect age/provenance,
then check mutable facts against current sources. Updating a note updates its
index in the same transaction. Unknown Markdown remains intact. The existing
context assembler checks the selected revisions and byte budget before binding a
fresh task. It does not silently replace an older session's context snapshot.
The local foreground operator defaults its memory tools to organization memory;
their descriptions also identify the authorized project and personal spaces.
Searching one audience does not automatically search the others.

`MemoryTools::with_membership(directory)` checks the live organization directory
on **every actual tool call**, including exact correction grants. It rejects
revoked or project-reassigned bindings and reflects grant downgrades. Current
membership is intersected with the tool’s original task grant: it can narrow
access but cannot broaden a deliberately personal-only task. Expanded task access
requires an explicit new host binding. Shared
reads consult the current canonical note, not a copied team cache. Hosts must
use this membership-aware path for member-facing sessions; the lower-level
`MemoryAccess` constructor remains a trusted-host API, not authentication.
Authorization checks cannot recall information already delivered to a session.
Concurrent hosts must serialize membership changes with dispatched work if they
need stronger cancellation semantics. The local desk already has one owning
command worker; it does not run model tasks.

## Shared spaces

A space is a shared place for a team to work with the model on one idea, like a
chat channel: it has a name, a goal, its own members and its own notes, and it
belongs to the organization, not to any member or project. Any active member can
create one and becomes its owner. When the work is done, archive it or delete it.
Private sessions keep working next to spaces.

`Organization::create_space` returns the space's scope, `Scope::space(organization,
space)`. Reserved space-prefixed IDs fill its principal and project, so the existing
stores give the space its own drafts, tasks, documents, imports, learning queue and
notes (its project memory). Space IDs never reuse a member or project ID.

- **Members:** the space's owner, or the organization owner, adds members with
  `set_space_member` as a **contributor**, who sends turns and decides on the
  space's work, or a **viewer**, who reads its history. Members need not share a
  project. Losing organization membership removes someone from every space.
- **Memory:** a space session reads organization memory and the space's notes. It
  never reads anyone's personal memory, its own included, because every member can
  read its transcript. To use a personal note there, share a reviewed copy first.
- **Turns and steering:** before prompting a space session, the host authenticates
  the member and records them with `SpaceTurns::admit`. A session has one running
  turn. A later message joins it, as in Amp: record its sender with
  `SpaceTurns::steer`, then pass it to nanocode with `Turn::steer_with_id` under
  the same ID. Turn start, resume and every tool call recheck that the space is
  open and that the turn's sender and every steer's sender are still contributors.
  A turn with no recorded sender does not run. Call `finish` after the result.
- **Context:** each turn's context names the space, its goal and the turn's sender.
- **Review:** proposals from a space session wait in the space's queue.
  `SpaceMember` lets any contributor accept them into the space's notes, or into
  organization memory under their own grant, approve the space's drafts, and start,
  answer, follow up, accept or cancel its tasks. Each records that member: the
  note's `MemberReview` reviewer, the draft's approval actor, and the task's
  `answered_by` and `accepted_by`.
- **Accounts:** a space session must bind the space's own account. Draft approval
  needs a host authority granted to the space's scope, so a member's private
  connected account cannot approve or send space work. Grants stay with the host.
- **History:** a member's sessions find and read the sessions of every space they
  belong to, open or archived, through `member_history_tool`. A space session finds
  only that space's sessions, never a member's private ones.
- **Archive and delete:** `archive_space` stops the space's sessions and decisions
  and keeps its history readable to members; it can be reopened. `delete_space`
  leaves a tombstone without members, so the ID is never reused. Save the
  directory, then call `spaces::purge`, which removes the space's sessions,
  senders, drafts, tasks, documents, imports, learning queue and notes in one
  transaction and returns the session IDs whose native transcripts the host must
  delete from its session stores.

A space uses reserved `space:` principal/project identifiers. These could not name
legacy private scopes; new member/project assignments cannot claim that namespace.
Even a space named after a retired project cannot inherit that project's notes.

Removing a contributor blocks subsequent provider dispatch and tool admission for
turns they sent or steered. A host must construct a per-request
`Brain::for_space_turn(request)`, install its `HarnessPolicy`, and wrap every model
request with `prompt::authorize_requests(binding, brain)`. Record each authenticated
steer before passing it to nanocode. The authorization layer rechecks every recorded
sender before dispatch, including no-tool requests, rather than relying on the next
tool guard. The guard also matches the exact host request ID. A finished request
cannot borrow the next turn's sender. Catalog and additional host checks compose.
Already-dispatched work and already-disclosed text cannot be recalled.

A brain without explicit space request binding fails closed. The local desk cannot
admit space identities; the Cloudflare command adapter explicitly refuses space
scopes before accessing data. Neither offers space-session creation or steering yet.
The hosted history catalog still lists only same-scope sessions.

## Review and retention

A shared note records `MemberReview`: reviewer principal (from the authenticated
host binding, never request text), request ID, shareable evidence and uncertainty.
This attests a member review, not independent verification of the source claim.
The exact title, index summary, document, evidence and uncertainty are shared.
Private source IDs, private provenance and history are **not copied automatically**.
The reviewer must remove sensitive material from the text itself; there is no
claim of automatic secret detection.

Sharing creates an independent copy. Forgetting its private original does not
remove the shared copy; forgetting the shared copy does not remove private
originals or exports. Later edits do not silently propagate between copies.
Repeated publication to the same generated copy ID is refused: read/edit its
current shared revision instead. Different IDs may still describe the same
concept; semantic deduplication and consolidation are not implemented.

Mutations retain existing CAS, idempotent receipt and content-free tombstone
behavior. A stale edit cannot overwrite a newer correction or revive a forgotten
note. A member leaving does not erase their shared contributions. Attribution
remains attached to the last reviewed revision, not an invented authorship claim.

## Local trust boundary

This is not an internet-ready collaboration service. The server is loopback-only.
A link is a bearer credential, not proof of a person's identity. The owner can
issue links for members; the machine operator can read the database and private
desk files. Members on different computers need a separately designed authenticated
host, not a public tunnel to this server. Tokens are process-local, absent from
roster/snapshot/export records, and are not stored in the database.

Revocation prevents later API operations and scheduled source passes. It cannot
recall screenshots, exports, previously rendered data, or a request already
committed. An unauthorized browser response clears the displayed workspace.

## Verification and present limits

`scripts/check-team` exercises separate bearer identities over real HTTP, private
source/action isolation, three knowledge audiences, review attribution, read-only
members, project isolation, stale correction conflicts, forgetting, link rotation,
revocation, project reassignment and restart. Portable tests exercise fresh-task
shared context and retained native tools after knowledge and membership changes.
The full `scripts/check` also retains the earlier learning/recovery, action and
native-runtime checks.

The deterministic source sweep extracts exact Markdown sections and explicit tasks;
it is not a model-backed heartbeat. Optional native model review is a separate
path with private proposals and human publication, not proof of accurate semantic
learning or cross-session consolidation. Connected-app onboarding, contact
reconciliation and writing-style learning remain separate acceptance gaps.
Shared spaces are core organizational composition, but currently a harness API
without a desk or hosted UI. Cloudflare explicitly refuses space scopes pending
authenticated admission, space-owned grants and history routing. Member-private
desks with shared knowledge are not shared conversations. Hosted identity and live
provider acceptance are not implemented. These are distinct from the shared memory core;
no successful storage/UI check establishes autonomous executive quality.
