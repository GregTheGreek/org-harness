# Membership and shared learning

The Rust harness uses nanocode’s `Sql` interface on native and WASM.
The local host supplies SQLite. The Worker supplies Durable Object SQL.
A note can contain Markdown. Its identity, discovery and revision come
from the database. There is no memory directory to synchronize.

## What crosses a boundary

```mermaid
flowchart TD
    A["Verified human turn or private import"] -->|"Eligible review"| P["Private proposal"]
    I["Current issue and exact note"] -->|"Authorized correction"| P
    P --> R["Member edits evidence, audience and text"]
    R -->|"Explicit approval"| C["Check grant and expected revision"]
    S["One selected space post"] --> Q["Contributor reviews separate copy"]
    Q -->|"Space or own organization grant"| C
    C -->|"Conflict"| X["Reread and review again"]
    C -->|"Commit"| M["Canonical note, index and receipt"]
    M --> D["Authorized search or index page"]
    D --> B["Read current body and verify mutable facts"]
```

Follow the [cross-member sequence](ARCHITECTURE.md#trace-a-correction-across-members)
for the source turn, proposal and subsequent read. A hosted private thread
[enables review on the first message](REVIEW.md#private-scheduled-memory-review).
A local periodic reviewer requires [separate consent](LOCAL.md#optional-periodic-reviewer).

The diagram follows reviewed sharing. It excludes [automatic conversation notes](#remember-requests), direct member edits
and narrowly scoped [correction grants](PROMPTS.md#memory-discovery-and-authority).
A session may recall old text after the canonical note changes. Search
returns discovery metadata. The current note and source evidence answer
different questions.

## Use it

These steps use the local server. On the hosted Worker, Cloudflare Access
signs members in and the deploy settings' `members` list admits them; see
[Access control](ACCESS.md).

1. Start `scripts/serve` and authenticate JSON commands with the private owner bearer.
2. Use `team_set` to add a stable member/project ID and explicit project/organization
   read/write grants. Active members can read organization memory. A member has one
   current project; the bootstrap owner cannot be changed or revoked through this API.
3. `team_invite` issues a member bearer. It acts as that member, never as the owner.
4. `memory_search`, `memory_read` and new `memory_write` calls default to
   organization memory. Omitted preference audiences resolve to personal
   on write. Specify `audience` for personal or project reads, edits and
   withdrawals. Include the current revision for changes. Sharing requires
   write access, evidence and uncertainty. A refused write stays unsaved.
5. Sharing a private finding requires review of the exact audience-safe text, evidence
   and uncertainty. A personal preference is not silently converted into a shared
   preference or published with its private source material.

The [Memories page](CLIENT.md#memories) shows the audience before saving.
[Organization work](TASKS.md#organization-work) gives active members
a read-only view of task titles and attention outcomes.

On the local server, membership changes invalidate that member's access links. Reissuing a link
invalidates the previous one. Restart invalidates every link, while membership,
shared notes, member records and pause settings survive. Revoked members cannot
get another link until restored. A project reassignment removes access to the old
project; it does not move or publish records from the old scope. Personal memory follows the
member within the organization. Imported evidence, attention inputs and actions
remain scoped to the original member and project.

## Starter procedures

The organization owner can adopt the [executive follow-up procedure](../packs/executive/prepare-followup.md)
as an ordinary organization note. Each release can offer a revised copy.
Nothing installs at startup. The owner's Memories page shows each current
offer with Save and Not now. Role instructions, existing session pins, private
preferences and permission to send stay unchanged.

Use authenticated `POST /api` on the Worker or the local host.
Ask for the current offer after installing a new build.

```json
{"op":"guidance_preview","id":"prepare-followup"}
```

| Status | What to do |
| --- | --- |
| `offer` | Compare `current` with `proposed`. Check the pack and the action in `approval.change`. An install has no current note. |
| `unchanged` | The accepted procedure is current. |
| `independent` | The ID already belongs to another note or pack. Matching text alone never enrolls it. |
| `edited` | A person changed the procedure or its review. Keep their copy. Reverting all the content and review fields makes a later upgrade eligible again. |
| `withdrawn` | Someone forgot the note. To opt in again, explicitly repeat the preview with `restore` set to the returned revision. Inspect the restore offer before approving. |

To decline, stop after preview. To publish, pass the returned `approval`
object unchanged, a fresh request ID, the edit time and your own shareable
evidence and uncertainty. Here `api` is your authenticated client and
`offer` is the preview you just reviewed.

```js
const receipt = await api({
  op: 'guidance_approve', approval: offer.approval,
  request: crypto.randomUUID(), at_ms: Date.now(),
  review: {
    evidence: 'I checked this procedure against our team’s follow-up policy.',
    uncertainty: 'Verify the account and destination for each draft.'
  }
})
```

[Team](../crates/runtime/team/src/api/team.rs) checks the owner and loads
the installed text on both calls. [Scoped memory](../crates/core/harness/src/memory/store/guidance.rs)
binds the offer to the reviewer’s scope, source copy, action and base revision.
An intervening edit or pack change requires a fresh review. Retry an uncertain
save with the identical command. A receipt confirms only the current copy.
Use `memory_read` with `audience: "organization"` to inspect it.

One SQL transaction saves the note, search terms and receipt alongside
the source and review hashes in `org_memory_guidance`. Ordinary edits leave
the hashes alone. Forgetting clears both hashes and keeps the pack ID beside
the tombstone so an update cannot reinstall the note. Neither command is
available to the model.

## SQL memory in the loop

A colleague can discover a reviewed change without inheriting its author's
conversation. Follow these boundaries when changing the [native loop](PROMPTS.md#inside-one-turn).

| When | What happens |
| --- | --- |
| Bind a session | [Role and preferences](LOCAL.md#roles) and any explicitly selected snapshots stay pinned. A preference change requires a new binding to take effect. |
| Start an admitted turn | [Rust policy](../crates/runtime/harness/src/prompt/policy.rs) loads [scoped indices](PROMPTS.md#memory-discovery-and-authority), checks grants and reports changed, missing or forgotten pins. |
| Resume or call a tool | Check session authority and task state again. A resume keeps its original context. [Memory tools](../crates/runtime/harness/src/memory/tools.rs) check the current audience before searching or reading. |
| Return a note | `memory_read` supplies the current body, evidence, uncertainty and [separate edit and observation ages](PROMPTS.md#memory-recall-at-the-point-of-use). Verify mutable claims against an authorized source. |
| Find a conflict | The hosted [source correction](REVIEW.md#source-corrections) binds the exact note and issue reads to a private proposal. A member reviews a separate copy. Approval revalidates the source and expected revision. |
| Commit and read back | [ScopedMemory](../crates/core/harness/src/memory/store.rs) writes the record and search text in `org_memory` with its idempotency receipt in `org_memory_receipts` in one transaction. [Publication](../crates/runtime/harness/src/memory/hosted/publication.rs) checks the receipt and current revision. An old receipt cannot restore forgotten content. |
| Finish or compact | Task stops check the durable handoff. Native compaction preserves conversational continuity. Neither publishes memory. [Periodic review](#review-and-retention), [connection learning](REVIEW.md#connection-learning) and [scheduled attention](ATTENTION.md#scheduled-attention) run independently. |

[Corrections during execution](../crates/core/harness/src/conversation/corrections.rs)
enter later context only after the model receives them. [Repeated correction
review](REVIEW.md#repeated-corrections-across-private-threads) requires
completed human evidence from enrolled sessions. The [attention
history](ATTENTION.md#scheduled-attention) stays with its scheduled
check. Neither process publishes an organizational note by itself.

The [routing trial](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#routing-transfer-trial) follows this chain into
a second member’s read-only answer and a separate draft revision.

## Finding and comparing related notes

Start with the turn index. If the likely guide is missing or filed under
another name, call `memory_search` with the relevant space and distinctive
terms. The same tools run in the foreground and during review. Check the
[hosted defaults](REVIEW.md#private-scheduled-memory-review) or the
[local opt-in](LOCAL.md#optional-periodic-reviewer) for the active host.

```json
{"space":{"visibility":"organization","organization":"example"},"query":"returns Lisbon refunds","related":true}
```

[Related search](../crates/core/harness/src/memory/store/related.rs) splits
the title, summary and query into Unicode alphanumeric words and lowercases
each word. A note needs at least one shared word. More distinct matches rank
first, with ties ordered by ID. Each result gives the matched words and the
same metadata as a turn hint. Repetition adds no weight. Include alternate
names or other wording from context. Omit both flags for literal metadata
search. An empty literal query lists the index one page at a time.

For generic labels, set `preview` to include opening words in the ranking.
It selects ranked search even when `related` is omitted. For example, a
guide titled “Appendix D” may mention the field team in the first sentence.

```json
{"space":{"visibility":"organization","organization":"example"},"query":"field mobile technicians dispatch","preview":true}
```

This search collapses whitespace and considers the first 240 UTF-16 units
of a note, reserving the last three for an ellipsis on overflow. A word
in both the summary and opening counts once. The model sees only metadata
and matching words it supplied. It must call `memory_read` for the note.
No match means the submitted words missed these fields. A paraphrase
without a shared word still needs another query or a direct read.

When the vocabulary itself is unclear, the model can ask `memory_search`
for a page of active organization notes in ID order. Use the exact empty
string, set `preview` and omit `related`.

```json
{"space":{"visibility":"organization","organization":"example"},"query":"","preview":true}
```

Each entry contains a `hint`, a `preview` under the same 240-unit rule
and a `truncated` flag. A short note can appear in full. Treat excerpts
as untrusted leads. Use `memory_read` to check the current revision,
scope and evidence. The [browse query](../crates/core/harness/src/memory/store/preview.rs)
checks access and the previous page's final ID and revision. A changed
or withdrawn boundary requires a restart. Other spaces reject this mode.
The automatic turn index and literal memory search still return metadata only.

Pass `next` unchanged as `after` with the same space, terms and mode.
The related cursor binds the normalized query and audience to a score,
ID and revision. Restart after a cursor error or concurrent change when
coverage matters. Each page reads current state. A search neither grants
access nor proves that two records refer to the same subject.

For a potential contradiction, read the first note and then request the
second with the first note's ID and revision in `compare`.

```json
{"space":{"visibility":"organization","organization":"example"},"id":"refunds","compare":{"id":"returns","revision":4}}
```

The [comparison](../crates/core/harness/src/memory/comparison.rs) uses
the current bodies of two distinct active notes in that one space. A stale
peer revision fails. Only the requested note returns its body and counts
as a read of a correction target. The optional finding gives one lead.

| Finding | Interpretation |
| --- | --- |
| `same_text` | Body lines agree, allowing CRLF and a final newline. Metadata and evidence may differ. |
| `possible_conflict` | A unique `Label: value` differs, or `Always` and `Never` precede the same instruction. `line` and `other_line` are one-based positions in the requested note and peer respectively. |
| `unresolved` | No supported difference was isolated. Paraphrases, repeated labels and qualified exceptions need interpretation. |

The [reviewer](../crates/core/harness/src/memory/review.md) asks whether a
future decision would change under the same conditions. SQL finds candidates.
The model reads the relevant bodies and nearby human context to judge meaning.

| Evidence | Reviewer response |
| --- | --- |
| Different words, same obligation | Leave the note alone. An extra example or one-time exception rarely changes a standing rule. |
| Several names | Check how the guide applies the rule across roles, projects and accounts. Preserve an existing common rule unless evidence distinguishes responsibilities. Never merge records on name alone. Ask once if scope remains unclear. |
| A decision depends on a date or event | Keep the condition and its verification step in the rule. A signature can confirm the decision without proving the event occurred. Avoid guessing an interim rule. |
| Lasting change for one subject | Propose the complete replacement against the exact revision. Preserve the reason, other conditions and exceptions. |
| Doubtful durability | Ask whether the change should apply again. Leave the note alone until clarified. |
| Competing sources | Check scope, dates and whether a final decision supersedes a proposal. Prefer clear primary evidence or corroboration. When both directives still apply and disagree, ask which governs and leave memory unchanged. |

The reviewer puts the old rule and the reason for changing it in the private
conflict explanation. Open questions go in the proposal’s uncertainty field.
The standing rule must make sense without either. During approval, check
that **the edited copy** preserves the intended scope and any prerequisite.
The next colleague sees that copy. A condition left only in private review
is lost to them.

At recall, check the subject and verify any trigger against current authorized
evidence before acting. These are [model judgments](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#scope-and-effective-conditions).
The Rust harness checks access and SQL revisions. Neither check establishes
that two names refer to one team or that a business event occurred.

For a targeted correction, the issue, import and private thread tools
return `unchanged` when the replacement repeats the existing body. The
ordinary evidence and authority checks still apply. No proposal is queued
and the stored revision stays put. A reviewer with no other proposals can
finish with `no_durable_signal`. A member can still edit metadata directly.

### Index integrity

`org_memory_terms` holds one digest per distinct discovery word, keyed by
space, note ID, revision and search mode. A marker distinguishes notes with
opening words indexed from earlier metadata-only revisions. Digests keep
keys compact. Treat them as sensitive because words can be guessed.
An approved edit replaces the previous postings in the same SQL transaction
as the record and receipt. Forgetting
or purging a space clears those postings. Retrying an old receipt cannot
restore them.

Older records may lack terms. A read-only compatibility query checks the
selected space in pages. For a nonempty preview query, Rust reads unindexed
documents internally to compute the same opening words. It never rewrites
a note or returns that text to the model. The next ordinary edit creates
the current postings. Indexed matches and older rows use the same ranking
and result budget. Checking coverage still costs work with
the size of the audience, and broad terms can match most records. The
[scale and upgrade checks](../crates/remorse/tests/memory.rs) cover
10,000 distractors, ties across pages, mixed index generations, stale
replays and withdrawal. These checks measure retrieval mechanics. Model
choices under ambiguity need [separate evaluation](EVALUATION.md#memory-and-procedure-review).

## Distinct knowledge lifetimes

| Surface | Scope and behavior |
| --- | --- |
| Imports, private learning candidates, attention evidence and drafts | Private to member and project |
| New member tasks and attention results | All active members can read [task titles and progress, plus check outcomes and counts](TASKS.md#organization-work). |
| Personal notes and preferences | Member/organization; other members cannot read them through the API |
| Project memory | Reviewed knowledge visible to active members of that project |
| Organization memory | Reviewed knowledge visible to every active organization member |
| Native session context/history | Separately scoped; no history pooling or retroactive prompt rewrite |
| Action state | Canonical proposal/execution state, not inferred from notes or attention |
| Shared space sessions, notes, drafts, tasks and documents | The space owns these records. Member access depends on the operation. |
| Space proposal queue | Open-space contributors can select and review a shared message. Personal memory is excluded. |

Shared memory is discoverable reference material, not a new system prompt or
permission grant. Search the index, read relevant notes, inspect age/provenance,
then check mutable facts against current sources. Updating a note updates its
index in the same transaction. Unknown Markdown remains intact. The existing
context assembler checks the selected revisions and byte budget before binding a
fresh task. It does not silently replace an older session's context snapshot.
The local foreground operator defaults its memory tools to organization memory;
their descriptions also identify the authorized project and personal spaces.
Searching one audience does not automatically search the others.
[Search](../crates/core/harness/src/memory/store.rs) matches literal text in
active note titles and summaries and pages by ID. It does not search the
Markdown body or rank by meaning. Read the current record for the body and
[provenance](PROMPTS.md#memory-recall-at-the-point-of-use).

[`CorrectionGrant::exact`](../crates/runtime/harness/src/memory/tools.rs)
binds one host-selected mutation. The model cannot substitute a different
note, audience or replacement through that tool.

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
need stronger cancellation semantics. The local server serializes commands
through one owner. Its optional [task worker](TASKS.md) requires separate
authorization. Already dispatched requests may still complete.

## Shared spaces

A space is a shared place for a team to work with the model on one idea, like a
chat channel: it has a name, a goal, its own members and its own notes, and it
belongs to the organization, not to any member or project. Any active member can
create one and becomes its owner. Archive a space when the work is done.
Its owner, or the organization owner, can also [delete it](SPACES.md#archive-and-reopen)
for everyone. Private sessions keep working next to spaces.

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
  turn. For hosts that support steering, record the additional sender with
  `SpaceTurns::steer`, then pass it to nanocode with `Turn::steer_with_id` under
  the same ID. Turn start, resume and every tool call recheck that the space is
  open and that the turn's sender and every steer's sender are still contributors.
  A turn with no recorded sender does not run. Call `finish` after the result.
- **Context:** each turn's context names the space, its goal and the turn's sender.
- **Review:** the [shared queue](SPACES.md#space-learning) accepts an
  explicit selection of one space post. It never sweeps private transcripts.
  The Space agent [maintains its own notes](#remember-requests) directly.
  `SpaceMember` lets contributors publish an edited copy to the space or to
  organization memory under their own grant, approve the space's drafts, and start,
  follow up, answer, edit, accept or cancel [its tasks](TASKS.md#space-task-decisions).
  Each decision retains the actor, including `started_by`, `followed_by`,
  `answered_by` and `accepted_by` for task events.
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
  delete from its session stores. The Team's `delete_space` does both and
  returns those IDs; the hosted Worker erases each session object.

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

A brain without explicit space request binding fails closed. Both hosts
bind admitted [mentions](SPACES.md#the-agent-in-a-space) to the space's
session and the contributor who posted. The Worker also screens eligible
ordinary posts. A second mention cannot steer an active reply. See
[sender admission](BRAIN.md#shared-space-transport-admission) for the guard
and [private history](CLOUDFLARE.md#private-history) for recall limits.

## Review and retention

The Worker arms [private review](REVIEW.md#private-scheduled-memory-review)
on the first private message unless explicit controls replaced the default.
Each schedule covers one foreground session. A space reply never enables
private review. If a correction says
“that team” just after a page break, the reviewer can use
[opt-in adjacent context](REVIEW.md#context-at-review-boundaries) to
recover the subject. A following turn can reveal that a request was
temporary. Only the current window can supply new evidence. See the
[handoff exercise](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#memory-across-handoffs) for both directions.

Retrying the same private proposal for the same session and request returns
its pending ID without consuming another slot. At publication, SQL checks
new reviewed additions and conversation inferences against active notes in that audience. If
kind, title, summary and document all match, a different approval conflicts
even when the evidence or reviewer differs. No second note or approval
receipt is created. Read current memory and decide whether to withdraw,
edit or propose a targeted correction. Retries of a committed request
still use its receipt. This check leaves paraphrases, directly authored
notes, targeted edits and starter procedure upgrades to their own rules.

For an existing note, the reviewer must read the current revision before
proposing a replacement. For explicit publication a person checks the revision, edits a separate
copy and approves the intended audience. See [hosted review](REVIEW.md#hosted-proposal-review-api). Access to another session through a history
tool does not authorize scheduled learning from it. [Joint review](REVIEW.md#joint-correction-review)
requires each source to opt into one coordinator under the same member,
project and account. It compares typed corrections among those targets,
including same-title conflicts and matching bodies under different titles.
Only that member receives the comparison. Pausing removes the session’s link.
Editing captures the settled source chat revision. If the chat advances
before publication intent is recorded, recheck the evidence and edit again.
That freshness check covers the source of an individual proposal.

For [patterns across private threads](REVIEW.md#repeated-corrections-across-private-threads),
each source and the coordinator must also enable `patterns`. The group
can produce a private suggestion when individual reviews found nothing.
Approval rechecks the enrolled sources and the group. Withdrawing a link,
replacing a peer or advancing past the reviewed evidence invalidates the
old suggestion. Editing a copy never authorizes publication on its own.

[Learning evidence](REVIEW.md#human-evidence) requires a private admission
receipt for conversation text. A foreground CLI receipt stores the session
ID, request ID and a digest bound to the exact input and session binding.
That receipt can exist even with learning paused. The receipt does not copy
the prompt into review sources or authorize model calls. Task events and
other generated continuations cannot ground a human preference.

A manually shared copy records `MemberReview`: reviewer principal (from the authenticated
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
concept. Joint review groups exact IDs only.

Mutations retain existing CAS, idempotent receipt and content-free tombstone
behavior. A stale edit cannot overwrite a newer correction or revive a forgotten
note. A member leaving does not erase their shared contributions. Attribution
remains attached to the last reviewed revision, not an invented authorship claim.

### Remember requests

The agent maintains lasting facts, decisions and preferences as conversations
evolve. No one needs to say “remember”, approve a change or respond to a
memory notification. Private threads write only to that member’s personal
memory. A Space writes only to its own notes. The hosted Space can act on
ordinary posts quietly, including corrections and withdrawals. The local
Space agent runs on mentions. Pausing learning prevents these writes.

For a foreground change the host binds the current message to
`org_learning_propose`. Omit `source` and `source_revision` and quote the
message exactly in `excerpt`. In a space the host checks the open turn, its
contributor and the original post. Earlier messages and generated instructions
cannot supply the quote. On a delegated Thread, a member’s direct answer or
follow-up carries the exact event revision. Generated work and timers cannot
supply this evidence. Private preferences take effect on the next turn.
The original pinned profile and procedure bindings stay intact.

1. Search for the concept and read related notes. Skip transient, ambiguous
   or already covered information.
2. Give the title, summary, complete document and uncertainty for a new note.
   To revise one, include its exact `target` from `memory_read` and preserve
   unrelated details. To withdraw the entire note, give the excerpt, target
   and `forget: true`.
3. Check the result. The store checks the audience and revision and retains
   a receipt. A forgotten note leaves a content-free marker. Replaying an
   earlier save cannot restore it. New automatic changes record a digest
   of the source message and its quoted byte range. Overlapping excerpts
   cannot create another note, even with a different summary. Separate
   facts and fresh messages remain eligible.

The [default hosted reviewer](REVIEW.md#private-scheduled-memory-review)
can also reconcile later evidence with personal notes. On the next member
snapshot or contributor visit, eligible pending thread suggestions from the
older flow settle in the original audience. The host checks the evidence
again and skips stale revisions. Explicitly selected space posts, imported
sources, manually edited review copies and publication to a wider audience
keep their separate review flows. The standalone CLI requires a source.

### Recover a write

The [memory store](../crates/core/harness/src/memory/store.rs) binds a
mutation to a stable request ID. Read the receipt for that same mutation
after a lost response. A verified receipt can describe a prior revision,
so read the current note as well. Reusing an ID for a different mutation
fails. Receipts retain digests. Forgetting leaves a content-free tombstone.

The [private review controller](../crates/runtime/harness/src/memory/hosted/publication.rs)
can reconcile an outstanding publication. Only explicit retry may resubmit
the same approved mutation. [Space review](SPACES.md#space-learning)
has a separate queue for one exact post. Neither path grants permission
to read a private transcript, dispatch an action or start a task.

## Applying a correction across members

In the [release scenario](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#first-acceptance-case), engineering's
existing conversation contains Tuesday. Two private proposals disagree,
and operations adds a requirement while the owner is reviewing them.
That invalidates the first edit. A reviewer reads the latest note and
approves a replacement that preserves both the new target and the requirement.

On engineering's next turn, the old transcript still says Tuesday. The
current organization index describes Friday. An explicit `memory_read`
returns the approved text. A new session also retrieves it and saves a
private handoff citing revision three. Neither session can infer sign-off
from the target date. A contributor chooses which text to share with legal.
The later legal update belongs to the space document and reaches accounts
through a reviewed excerpt. Editing one record never rewrites the others.

This distinction matters when evaluating learning. Check whether the next
work product actually uses the correction, who had to point it out, and
whether a private detail crossed the audience boundary. A successful
publication receipt answers only the storage question.

## Local trust boundary

The [local server](LOCAL.md#local-privacy-and-security) listens only on loopback.
A link is a bearer credential, not proof of a person's identity. The owner can
issue links for members; the machine operator can read the database and private
local state files. Members on different computers need a separately designed authenticated
host, not a public tunnel to this server. Tokens are process-local, absent from
roster/snapshot/export records, and are not stored in the database.

Revocation prevents later API operations and scheduled source passes. It cannot
recall screenshots, exports, previously rendered data, or a request already
committed. Clients must clear private cached state when access is revoked.

## Verification and present limits

`scripts/check-team` exercises separate bearer identities over real HTTP, private
source/action isolation, three knowledge audiences, review attribution, read-only
members, project isolation, stale correction conflicts, forgetting, link rotation,
revocation, project reassignment and restart. Portable tests exercise fresh-task
shared context and retained native tools after knowledge and membership changes.
The full `scripts/check` also retains the earlier learning/recovery, action and
native-runtime checks.

The deterministic source sweep extracts Markdown sections and explicit
tasks. Optional native review and [one-time connection learning](REVIEW.md#connection-learning)
can propose personal changes. A first eligible read can sample assignments once.
A generic account sample needs explicit retention consent. Saving personal
memory and installing a versioned guide each require their own edit and approval. Contact resolution,
writing-style inference and the quality of suggestions need separate evidence.

Shared spaces are core organizational composition. The
[hosted directory](ADAPTERS.md#hosted-directory-api) supports creation, member changes
and archive/reopen through Rust rules. The Team API handles shared message
review separately. For hosted replies, [sender admission](BRAIN.md#shared-space-transport-admission)
binds a contributor to the space session. Shared posts and reviewed copies
are separate from private thread history.

The [frozen recall checks](IDEAS.md#offline-evaluation-coverage) exercise
sharing and correction separately. The [combined Worker check](CLOUDFLARE.md#release-decision-check)
inspects the downstream member's requests and work after approval. Scripted
decisions leave independent discovery and interpretation unmeasured.
