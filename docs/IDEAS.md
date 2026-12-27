# Capability ledger

**Can one person correct a decision once and trust the next colleague
to use it?** The [release exercise](#first-acceptance-case) follows five
members through conflicting dates, a concurrent edit and a pending message.
Local workerd checks the resulting state with scripted choices.
In the [latest launch trial](#launch-trial-after-recovery-changes), the
harness refreshed and verified the engineer’s existing checklist on all
four first attempts. Three of four complete launches passed unaided.
The same two synthetic cases ran twice each. In the separate
[routing trial](#routing-transfer-trial), both arms discovered a stale
guide, proposed the right change and used the approved copy in both cases.
In a separate [memory review exercise](#semantic-memory-review), Codex
left four cases alone, proposed two corrections and suggested one new rule.
All proposals stayed private across restart. In [six larger handoffs](#memory-across-handoffs),
a returning colleague used the approved revision in both published cases
and the existing rule in all four remaining cases. The right guide ranked
first on every initial related search. The [weak-label exercise](#weak-labels-and-conflicting-evidence)
removes those clues and tests competing evidence during approval. Its
[frozen rerun](#scope-and-effective-conditions) passed six of six handoffs.
The scripted member omitted a prerequisite at publication, so correct
timing in the colleague’s draft remains unproven.
The latest [loop comparison](#loop-judgment) passed one of seven frozen
cases with the harness and none with vanilla. Both arms had two errors.
On four separate workflows the harness passed all four and vanilla passed
three. The harness used more tokens on that suite.
The separate [communication trial](#communication-judgment) tests routing,
with a blinded review of what the drafts actually claimed.
In the [latest routing trials](#routing-under-uncertainty), adaptive routing
met all six model targets, up from four. It passed five cases overall
and fixed Astra passed four. All 12 attempts preserved approvals.
Selection added latency, and the multi-turn cost estimates were almost
identical. These were experiments. Automatic classification is [open](#model-classification).

The [procedure revision trial](#learning-from-repeated-procedure-use)
passed three synthetic cases. A new chat used a recurring correction.
One-off exceptions and conflicting requests left the existing method in place.
[Eight later cases](#learning-priorities-and-continuation) exercised learning
with empty proposal queues, interruption priorities, a scheduled report,
a historical branch and an expired reply watch. All eight passed.
The [private discovery exercise](#private-discovery-and-follow-through)
passed four of five cases. The remaining case correctly withheld a decision
but failed the frozen comparison between provider text and the saved answer.

**One capability is open.** [B23](#model-classification) tracks automatic
model selection separately from helper isolation and configured model roles.
The main tables keep each ID beside its contract or open question. Gaps in
numbering point to [SDK responsibilities and exclusions](#scope-decisions).

| Scope | Checked | SDK | Excluded | Open | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Foundation | 108 | 3 | 13 | 1 | 125 |
| Shared spaces | 8 | 0 | 1 | 0 | 9 |
| Backend portability | 7 | 2 | 1 | 0 | 10 |
| Optional CRM | 13 | 0 | 0 | 0 | 13 |
| All capabilities | 136 | 5 | 15 | 1 | 157 |

Use the [verification map](#verification-map) to find each check. The eight
[research findings](#non-features-to-preserve) are separate from these counts.
See [acceptance beyond local checks](#acceptance-beyond-local-checks)
for the limits of that evidence and the [organizational week](#organizational-week)
for proposed business targets.

Read the [transfer assessment](#what-the-evidence-supports) for the difference
between an installed contract, a model choosing it successfully and a useful
outcome for a colleague. [The SDK guide](SDK.md#why-the-current-pins-use-forks)
identifies which primitives still require matched forks.

**Open** identifies work that still needs a decision or implementation.
Each open row states what would close it. A passing check on an adjacent
mechanism does not change its state.

**Checked** means a credential-free check exercises the stated contract.
The evidence and limits column identifies the host, data and failure modes
covered. Run `scripts/check-ledger` to validate IDs, counts, decisions,
evidence mappings, guide links, SDK pin references and workspace dependency
arrows. Run the referenced checks to verify behavior.

## Navigate the ledger

| Follow a change | Contract families | Implementation guides |
| --- | --- | --- |
| Run a turn | [Foreground](#foreground-operation), [prompt and loop](#prompt-and-loop), [backends](#backend-portability) | [Brain](BRAIN.md), [prompt sequence](PROMPTS.md#inside-one-turn), [installed providers](BACKENDS.md#choose-an-execution-surface) |
| Carry a correction across people | [Memory](#memory-and-learning), [history](#private-history), [spaces](#shared-spaces) | [Knowledge boundaries](ORGANIZATION-MEMORY.md#what-crosses-a-boundary), [private review](CLOUDFLARE.md#hosted-proposal-review-api) |
| Finish a delegated job | [Actions](#actions-and-review), [tasks](#attached-tasks), [continuation](#continuation-and-attention) | [Writer states](ACTIONS.md#writer-lifecycle), [task lifecycle](TASKS.md#lifecycle), [alarm ownership](CLOUDFLARE.md#object-topology) |
| Extend the available tools | [Tools](#tools-and-product), [optional CRM](#optional-workflow-example-bounded-crm) | [Catalog](CATALOG.md), [workbench](WORKBENCH.md), [deliverables](DELIVERABLES.md), [CRM](CRM.md) |

For a new claim, identify its [evidence family](#research-to-implementation-reconciliation),
follow its capability ID to the [verification map](#verification-map), and
inspect the check at the named host boundary. Keep [scope decisions](#scope-decisions)
out of the implementation queue. Use the [acceptance questions](#acceptance-beyond-local-checks)
to distinguish a passing fixture from a measured business outcome.

## Architecture rule

Use the [SDK reuse map](SDK.md#reuse-boundary-across-the-upstream-organization)
and [pinned build inputs](SDK.md#pinned-build-inputs) before adding a primitive.
Check the license, installed API and both build targets. The SDK guide owns
the revision numbers.

| Layer | Existing primitives | Application responsibility |
| --- | --- | --- |
| Nanocode Rust core/runtime | SQL, gate log, query projection, lifecycle hooks, inbox, subagents, Code Mode, hands | Add a generic primitive only when these cannot express the contract. No application-specific policy in the SDK. |
| Rust organizational harness | `Brain`, scoped stores, `HarnessPolicy`, portable `org-harness-desk` controls, backend adapters, task permits, history policy | Memory, source authority, executive guidance, review, task and attention semantics |
| Cloudflare host | SDK Cloudflare `Session.run`, SQL, Plans and Durable Object storage/RPC | Authenticated admission, object routing, secrets, deadlines, scheduling and transport. Decisions remain in Rust. |
| Presentation (separate project) | Optional local preview in `apps/ui` | Both backend hosts serve JSON. Clients consume canonical commands and receipts. Human approval cannot be inferred from client text or model output. |

Cross-session history composes existing `SqlGates`, `GateLogIndex` and `LogQueryTools`.
It needs no new SDK inference loop, transcript format or TypeScript memory implementation.
The organization object stores bindings and shared knowledge. Private session objects own native transcripts.

The [architecture](FOUNDATION.md#architecture) and [workspace dependencies](../crates/README.md#workspace-dependencies)
show how the optional CRM adapter stays separate from the foundation.
Generic evidence extraction has no connector, local
account, source-day or business-destination requirement.

## Foreground operation

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| F01 | Deliver a work product with a verifiable revision and outstanding dependencies. | [Operating instructions](../packs), versioned [roles](../crates/runtime/desk/src/roles.rs) and the native operator. [B04](#current-evidence) checks a scripted brief revision. | Checked | The [launch trial](#the-first-independent-trial) checks whether a model revises a saved brief and pending draft in place. No human usefulness score was collected. |
| F02 | Read the user's actual procedures rather than invent a new workflow. | [One-turn invocation](CATALOG.md#invoking-a-procedure), [bounded discovery](PROMPTS.md#session-continuity) and exact-revision reads. [Portable checks](../checks/catalog-contract.rs) cover case, token boundaries and selected bodies. [Hosted chat](../apps/cloudflare/checks/chat.ts) checks expansion inside the model request. | Checked | The [matched case](#live-codex-comparison) supplies a selected procedure. The [launch trial](#the-first-independent-trial) leaves a current guide unselected alongside a retired alternative. Assess discovery across more departments. |
| F04 | General computation, file joins and scripts complement business tools. | [Rust staging](../crates/integrations/workbench/src/artifacts.rs) resolves exact private files and validates a single named output, then saves by revision with readback. Nanocode supplies scratch, shell and remote calls. | Checked | [Local](../apps/local/src/backend/checks.rs) and [hosted](../apps/cloudflare/checks/hand.ts) checks exercise direct tools and Code Mode, including restart on the Worker. Pi supports local computation only. The offline workbench has no persistent terminal and no automatic redispatch. Shell work runs on the [remote development machine](#remote-development-machine) as an unprivileged agent user; live attach needs the authorized smoke run. |
| F05 | Inspect failures, repair arguments and continue useful work. | Nanocode returns unsupported calls. The [Rust issue adapter](../crates/runtime/harness/src/evidence/github.rs) gives argument and refresh guidance. [Scripted Worker recovery](../apps/cloudflare/checks/github.ts) continues with private readback after a denied read. | Checked | [Portable checks](../checks/github-contract.rs) reject malformed inputs. The installed adapter exercises stale IDs, changed issues, missing tools and denied access. Automatic retries and authority expansion are excluded. M05 covers independent judgment and P15 covers other adapters. |
| F06 | Return useful files/URLs through a deliverable interface. | [Scoped artifacts](DELIVERABLES.md#opaque-binary-delivery) support bounded, opaque uploads, integrity inspection and exact private download. Both hosts use the same Rust Team operations. | Checked | [Local HTTP](../scripts/check-team) and [Worker HTTP](../apps/cloudflare/checks/host.ts) check private scope and restart. No external link is fetched or marked verified by delivery. No public URL or format viewer. |
| F07 | Expose progress and preserve a reviewable handoff with evidence and blockers. | Role packs, public turn progress and task outcomes. The [brief check](#current-evidence) inspects the resulting document. | Checked | The [handoff](#first-acceptance-case) retains legal review and rollback requirements. Whether a teammate can act without re-explanation needs human evaluation. |
| F08 | Separate delivery, readback and source coverage. | Action receipts and task states | Checked | [Action checks](../crates/org-harness/tests/actions.rs) and [issue coverage](../checks/attention-contract.rs) verify separate receipts. Live field correspondence belongs to each writer. |
| F09 | Concrete follow-up proposals instead of vague offers. | [Source-backed proposals](TASKS.md#source-backed-proposals) use a private import revision, exact excerpt, scoped task lookup and atomic creation guard. | Checked | [Portable checks](../checks/catalog-contract.rs) exercise conflicting edits, a second session, pause and title collisions. [Hosted Codex fixture](../apps/cloudflare/checks/host.ts) observes an unstarted private task. Semantic relevance needs human judgment. T04 owns start and C11 recurrence. |
| F10 | Members can attach images to a hosted chat or space message, and the model reads them as images. | The chat client sends data URLs with `conversation_send` and `space_send`. [Images.ts](../apps/cloudflare/host/Images.ts) checks them, the chat's session object stores them, and `Chat.ts` passes them to the native turn. | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) assert Claude image blocks on a private message and a space mention, refusals, reader-only GETs and erasure. [UI checks](../apps/ui/test/ui.spec.mjs) cover picker, paste, drop and the four-image limit. The local desk takes no images. Private retries require the same ordered images, including an empty set. A hosted message can be images alone. Images count toward the 2 MB model request. |
| F11 | Chat messages and replies render GitHub-flavoured Markdown safely. | [The chat client](../apps/ui/app.js) builds DOM nodes from the text, as described in [Preview the chat UI](LOCAL-DESK.md#preview-the-chat-ui). | Checked | [UI checks](../apps/ui/test/ui.spec.mjs) cover a person's message and a reply with a quoted table, lists, links and code on desktop and an emulated iPhone, raw HTML shown as text and a plain message. Composer buttons write and remove Markdown marks. No reference links or footnotes. |
| F12 | A private or space reply that offers a next step can suggest one to three replies, which the app shows as buttons. | [Reply guidance](../crates/core/harness/src/conversation.rs) asks the agent to end such a reply with a `[replies]` block. The conversation log strips it into `suggestions` on a completed or waiting turn. The app shows them under the latest reply and sends a pick as the member's message, with `@Agent` in a space's main chat. | Checked | [Conversation contracts](../crates/org-harness/tests/contracts.rs) cover parsing, waiting turns and malformed blocks that stay in the text. The [mock UI suite](../apps/ui/test/ui.spec.mjs) covers private and space picks and hidden buttons for viewers and after a reply. Tasks get no reply guidance. |

## Prompt and loop

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| P01 | Preserve native model/tool loop and authentic upstream prompts. | Nanocode Rust backends; `integrations/nanocode` and compatible Claude adapter | Checked | [Adaptive model routing](CLOUDFLARE.md#adaptive-model-routing) can pin the opening choice or [switch on settled turns](../apps/cloudflare/checks/escalation.ts). Worker checks cover Codex and Claude wire requests, retained history, an outstanding draft and recovery on either side of dispatch. |
| P02 | Layer operating policy separately from native prompts. | [Versioned roles](LOCAL-DESK.md#roles), stable workflow before bound data, session cache key and native/hosted Codex wire checks. See [prompt reuse](PROMPTS.md#prompt-reuse). | Checked | Provider cache hit rates under diverse sessions and live department packs |
| P03 | Inject current scope/account/date and relevant indices on admitted input. | Nanocode `LoopGuard` turn start, `TurnContextSource` and `Brain` supply current context, [session work](PROMPTS.md#session-continuity) and [confirmed member time](PROMPTS.md#confirmed-member-time) with [gap and fold checks](../checks/time-contract.rs). The Claude compatibility path uses `UserPromptSubmit`. | Checked | The hosted foreground checks current authority before provider requests. Task hooks check admitted events. The [owner quota](TASKS.md#hosted-task-quota) covers private task sessions. Real connector metadata, wider spending limits and deployed crash recovery require independent checks. |
| P04 | Preferences are pinned; live memory is separately refreshed. | Rust complete personal preference snapshot and fingerprint; per-turn additions/changes/removals check plus every selected memory revision, independent of index pagination | Checked | Legacy string preferences are explicitly unreviewed; catalog-backed platform voice/procedure refresh is checked in P05/F02/P10. No erasure of retained prompt/history text |
| P05 | Writing voice belongs to the right user/platform. | Rust catalog platform selection references pinned personal preference revisions; drift and reviewed replacement use existing memory | Checked | Real writing quality remains unverified. No voice database, automatic style learning, shared personal voice or silent preference refresh. |
| P06 | Instructions must match the installed tool mode and schemas. | [Installed tools](PROMPTS.md#operating-behavior) and catalog pins select guidance. New roles no longer deny installed account tools or prescribe an absent correction tool. | Checked | New connector direct/Code Mode contracts must receive boundary checks |
| P07 | Pre-tool hooks enforce identity and current authorization. | `HarnessPolicy`, native Rust loop guards and compatible Claude hook bridge | Checked | Reviewer checks source, attempt and membership at tools and requests. [Tool result observations](../crates/core/harness/src/conversation/grounding.rs) record successful evidence families for private foreground diagnostics only. |
| P08 | Conditional Stop policy enforces durable task handoff, not universal criticism. | `HarnessPolicy::task`, native blocking stop guard | Checked | [Foreground reminders](../checks/foreground-contract.rs) ask for verified results and actual scheduled waits when tools are installed. Only attached tasks require a recorded stop condition. |
| P09 | Hook failures fail closed; interrupted hooks are not silently repeated. | [Pinned SDK](SDK.md#why-the-current-pins-use-forks) lifecycle receipts and simulator checks. [Composition](../crates/org-harness/tests/backend.rs) rejects missing guard support. | Checked | [Activity receipts](../crates/core/harness/src/conversation/phase.rs) distinguish a tool start, missing final and observed answer. [Private continuation](PROMPTS.md#session-continuity) recovers the interrupted goal after acknowledgment. The [request limit diagnostic](#request-limit-recovery) checks a separate host interruption. Production recovery at each phase and the G04 release gate require separate evidence. |
| P10 | Configuration changes need effective refresh, not new wrapper objects. | Rust catalog pins account/configuration, procedure bodies, capability descriptions/schemas and exact backend/model; installed-contract check and current-authority hooks/egress | Checked | Actual native next-call/restart checks cover reviewed replacement, not hot swap. Hosts still own tool-mode/effort, secrets, routing and transports; a newly exposed setting must receive its own effective-change check. Old sessions/tasks fail closed after catalog drift, never rewrite history. |
| P11 | Compaction restores selected procedure, identities and unresolved work. | [Bound identities and fresh session references](PROMPTS.md#session-continuity), local manual compaction and hosted automatic compaction across all four backends | Checked | Synthetic transport. Next-turn references do not establish immediate mid-turn restoration of dynamic state, real summary quality or crash recovery during compaction. |
| P14 | A reviewed replacement creates a new immutable session, not a rewritten conversation. | [Reviewed clean continuation](LOCAL-DESK.md#clean-continuation-after-an-oversized-request) after size refusal. [Rust checks](../checks/recovery-contract.rs) cover exact files, omitted text, stale review and one destination per request. `SessionRegistry::prepare/claim_start` retains same-ID recovery | Checked | H06 covers bounded discovery and history scans. C05 pages private receipts at an exact revision. A startup claim cannot prove model completion. Hosted handoffs capture a source snapshot and require a new instruction. |
| P16 | Identify affected sessions and verify the next request. | [Capability refresh](CATALOG.md#review-a-capability-change) compares pins and reports declared tools, context and image evidence. | Checked | Scoped refresh review and private hosted request metadata. No implicit rebinding or proof of use. |

## Memory and learning

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| M01 | Keep transcripts, sources, semantic memory, preferences, actions and attention distinct. | Separate Rust stores and private session gate logs | Checked | Retention/deletion across backups and future connectors |
| M02 | Share organizational knowledge while keeping narrower audiences. | [Organization work](TASKS.md#organization-work) exposes new task titles and progress, plus check outcomes and counts. Approved organizational notes reach every current member. | Checked | [Member checks](../checks/organization-work-contract.rs) cover legacy tasks, separate projects, pagination and revocation. Conversation history, private evidence, draft text and authority stay scoped. |
| M03 | Default reusable knowledge to organization scope only with publication authority. | [Desk defaults](ORGANIZATION-MEMORY.md#what-crosses-a-boundary) and member model tools use organizational memory. Shared writes require review and write access. Preferences stay personal. | Checked | [Worker](../apps/cloudflare/checks/host.ts) and [form](../apps/ui/test/ui.spec.mjs) checks. A person still decides whether evidence is suitable for sharing. |
| M04 | Discover metadata before retrieving relevant bodies. | [Scoped index](PROMPTS.md#memory-discovery-and-authority) and [ranked lookup](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes) | Checked | The [Worker](../apps/cloudflare/checks/inference.ts) finds a revised note beyond page one. Turn hints omit bodies. Explicit organization browsing can show short notes in full. |
| M05 | Surface stale facts and bind fresh detail to the exact source. | Observation and save times, source tools and [current issue lookup](#current-evidence) against an older note. | Checked | The [issue workflow](#current-evidence) rejects changed detail and updates the brief. The model’s independent choice to refresh needs real use. |
| M06 | Preserve provenance and distinguish inference from observation. | Note provenance, exact source revisions, uncertainty | Checked | Retained provenance is metadata, not authentication of an external source or proof that an interpretation is true. Semantic extraction quality and external source identity remain unverified. |
| M07 | Turn a discovered contradiction into a reviewed correction of the existing concept. Verify the index and saved revision. | [Foreground issue evidence](CLOUDFLARE.md#source-corrections), [imported evidence](../crates/runtime/harness/src/desk/tools.rs) and [verified human statements](../crates/runtime/harness/src/memory/hosted.rs) have distinct proposal paths. Each requires review. [Comparison](../crates/core/harness/src/memory/comparison.rs) flags possible disagreements between different IDs in one audience. | Checked | [Source checks](../checks/correction-contract.rs) cover read-only rechecks, changed detail, switched viewer, denied access, pause and revision conflicts. The [Worker](../apps/cloudflare/checks/decision.ts) checks private receipt recovery and a colleague updating an older checklist from the approved correction. The [routing trial](#routing-transfer-trial) adds independent choices with a synthetic connector and a standardized review copy. |
| M08 | Allow abstention, require proposal evidence and separate publication approval. | [Reviewer guidance](../crates/core/harness/src/memory/review.md), `org_learning_propose`, candidate review. Identical private retries return the same pending ID. A [remember request](ORGANIZATION-MEMORY.md#remember-requests) cites the member's current message. | Checked | [Review checks](../apps/cloudflare/checks/review.ts) cover private skip reasons, clarification, unchanged replacements and explicit publication. [Worker checks](../apps/cloudflare/checks/host.ts) cover a remember request in a private chat and in a space, through approval. [Single-turn cases](#semantic-memory-review) and [returning colleagues](#memory-across-handoffs) exercise judgment. [Scope and timing](#scope-and-effective-conditions) still need independent human labels. |
| M09 | Learn narrowly on connection from the exact account. | [Connection learning](CLOUDFLARE.md#connection-learning) samples one page of open assignments or selected account summaries. The default covers one assignment sample per member. Generic accounts require explicit retention consent. Each observation and private workflow draft needs independent citations. | Checked | [Feed checks](../checks/learning-contract.rs) cover duplicate threads, up to seven separately approved personal observations and up to three review-only drafts that can stand alone. No guide installation or timer follows. [Host checks](../apps/cloudflare/checks/host-tasks.mjs) cover the once-only default and explicit opt-out. A pause invalidates prior grants. Model quality remains unmeasured. |
| M10 | Learning and heartbeat run by default within fixed limits; an explicit pause stays paused. | Independent local controls. The hosted Worker arms [`memory_review`](CLOUDFLARE.md#private-scheduled-memory-review) at each private chat's first message and grants [attention](CLOUDFLARE.md#scheduled-attention) bound to the switch generation and catalog pin once a source is configured. | Checked | [Portable checks](../checks/attention-contract.rs) change the account, reopen SQL and toggle attention off and on with learning disabled. [Host checks](../apps/cloudflare/checks/host-tasks.mjs) cover the defaults, hourly renewal and explicit pause. Each review and check spends model requests within its policy. |
| M11 | Periodic review consolidates corrections with a lock and incremental cursor. | [Rust coordination](../crates/runtime/harness/src/memory/hosted/consolidation.rs) compares pending corrections for one member, project and account. [Linked sessions](CLOUDFLARE.md#joint-correction-review) keep their own cursors. One coordinator checks current notes and source revisions on its review schedule. [Adjacent context](CLOUDFLARE.md#context-at-review-boundaries) is opt-in and confined to the same session. | Checked | [Worker checks](../apps/cloudflare/checks/review.ts) cover exclusive ownership, interruption, competing and stale proposals, pause before release and reviewed readback. [Portable checks](../checks/review-contract.rs) compare renamed equivalents, conflicting fields and already matching proposals. A new turn in the originating conversation requires another edit before approval. Each target keeps separate approval. [Concurrent approvals](../crates/org-harness/tests/memory.rs) of identical new reviewed notes produce one active note and one receipt per audience. Distinct wording still needs judgment. |
| M12 | Interrupted review is incomplete, not successfully empty. | A dispatched review needs source, memory, finish and completion receipts. A complete window with no eligible human input advances without a model attempt. Incomplete or unverified input cannot advance. | Checked | [Review checks](../checks/intent-contract.rs) cover generated-only and unverifiable windows, bounded context, edits and compaction. [Worker checks](../apps/cloudflare/checks/review.ts) cover interruption, timeout, pause and revocation. The checks cover neither deployed faults nor monetary reconciliation. |
| M13 | Semantic memory types describe concepts, not the connected app. | Local and [hosted](CLOUDFLARE.md#hosted-proposal-review-api) review use `LearningTarget`. A hosted correction needs a read of the exact space, note, revision and kind, a human excerpt and a conflict explanation. | Checked | [Native/WASM contract](../checks/review-contract.rs) rejects unread, changed, forgotten and mismatched targets. The host rereads before staging. A private suggestion grants no publication authority. Human assessment of the match remains under M08. |
| M14 | Learn from genuine human input. Historical instructions grant no current authority. | [Human evidence](#human-evidence) matches nanocode gate IDs, roles and text to private chat or local CLI receipts. [Current-message proposals](ORGANIZATION-MEMORY.md#remember-requests) require an exact excerpt. The [local chat check](../apps/local/src/desk/conversation/checks.rs) confirms a single source and pending review. | Checked | Reserved task, machine, action and completion IDs cannot supply private human evidence. The keyed edit contract uses gates directly. Hosted steering has its own receipts. No shared-space review or automatic recovery of unverifiable legacy inputs. |
| M15 | Sources may be incomplete, unavailable or checked-empty. | `evidence.rs`, source coverage and pagination checks | Checked | Apply same contract to every live adapter and sweep |
| M16 | Retrieve authorized notes by relevance and check freshness at use. | [Scoped SQL terms](../crates/core/harness/src/memory/store/related.rs), current reads, observation ages and revision checks | Checked | [Native checks](../crates/org-harness/tests/memory.rs) include a guide behind 10,000 partial matches and earlier records without terms. [Worker parity](../apps/cloudflare/checks/pinned-memory.ts) compares physical postings and tool results for metadata, organization excerpts and [opening-word lookup](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes), pagination, edits, forgetting and access loss. The [handoff exercise](#memory-across-handoffs) uses 1,000 notes per case. |
| M18 | Connector-specific learning can improve a reusable guide. | [Connection guides](CATALOG.md#reviewed-connection-guides) compare source references and previous instructions, then require an edited replacement and independent approval. | Checked | The pin changes on approval. A new Worker conversation receives the selected guide. One read adapter and one guide per account. No autonomous catalog changes. |
| M19 | Offer upgrades to adopted organizational guidance while preserving human edits and deletions. | [Starter procedures](ORGANIZATION-MEMORY.md#starter-procedures) use owner review and scoped SQL fingerprints for the accepted procedure and evidence. The owner's Memories page shows each offer. | Checked | One bundled procedure. The [UI check](../apps/ui/test/ui.spec.mjs) saves an offer with the owner's review. No automatic publication or private defaults. |
| M20 | Teach a procedure from a completed private conversation and a fresh example. | [Hosted review](CATALOG.md#learn-from-a-private-conversation), SQL draft, tool-free rehearsal, approval and versioned catalog. | Checked | Uses confirmed corrections and matched catalog call types. A person checks data quality, the method and redaction. |
| M21 | Refine an existing procedure from corrections across uses. | [Reviewed revision](CATALOG.md#revise-a-procedure-after-repeated-use) uses scoped SQL receipts, the current method and two fresh rehearsals. | Checked | Member-selected private chats. Recheck evidence before approval. No automatic installation, new permissions or background transcript search. |
| M22 | Discover repeated human corrections even with empty proposal queues. | [Opt-in group scan](CLOUDFLARE.md#repeated-corrections-across-private-chats) reads bounded verified messages and checks independent citations. | Checked | Private suggestion only. Approval rechecks the local source and enrolled peers after the member reviews the copy. |

## Backend portability

A backend must supply the required native guards before the host can enable it.
[G04 and G05](#scope-decisions) cover SDK ownership and release qualification. The pinned
forks already expose the hooks. G08 covers the supported hand paths and
setup refusal, with production authentication still outstanding.
Provider-native prompts, tool shapes and execution loops stay with their selected backend.
Shared organizational policy must not silently disappear when the backend changes.

| ID | Requirement | Existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| G01 | One Rust organizational policy for every backend | `HarnessPolicy` implements nanocode `LoopGuard`; Claude compatibility API remains | Checked | Live business acceptance |
| G02 | Use the backend the instance enables. | `Session.connect`, the local operator, task worker and reviewer cover four backends. The example Worker enables Claude and Codex. The Codex fixture exercises device sign-in, the sealed vault, tools and private session isolation with synthetic upstream responses. | Checked | Synthetic owner task turns run in workerd. Verify deployed relay, subscription limits and live task behavior separately. Other host transports need separate qualification. |
| G03 | Required hooks cannot silently downgrade | Required manifest hooks, SDK unsupported-backend rejection and WASM capability negotiation | Checked | One shared Rust source tree and tree-bound WASM receipts required; stale artifact rejected. Native Codex/Pi guard request IDs and all four WASM backends checked, with unpatched native/WASM negative controls; exhaustive compatibility remains |
| G06 | History, memory and tools retain the same scope across backends | All four local workerd native-loop fixtures, mixed-backend private recall, restarts, task input/follow-up, denied acceptance and mid-turn revocation; native/WASM guard results match | Checked | Live providers, the full mixed-backend matrix and exhaustive crash/compaction acceptance |
| G07 | No fallback to a different backend or missing guards | Unavailable policy fails closed, rejected work stops, tool-boundary revocation prevents next model egress | Checked | Full recovery fault-injection sweep and deployment |
| G08 | Bind hand attachment to an explicit resource grant. | Rust one-use lease and canonical tools-only catalog; authenticated desk issue/inspect/revoke through host-selected scope and policy, review CAS and explicit uncertainty; nanocode Remote/HandCore and dispatch/result authority rechecks. On the boxd machine, a root-owned [start wrapper](../scripts/boxd-hand/start) reads the one-use grant file, deletes it and runs `hand-attach` as a separate hand user | Checked | Production authentication integration and cloud deployment; live boxd attach and release need the authorized [smoke run](../scripts/boxd-machine); hosted Pi attachment fails setup until its embedded execution path supports this contract |
| G10 | Push the development machine's work from the GitHub account of the member who asked, never a shared token. | [GitHubPush.ts](../apps/cloudflare/host/GitHubPush.ts) keeps each member's GitHub App user token sealed in the `github/<organization>` directory object. The `github_push` tool gives the machine a one-use grant, and the host's forwarder adds the sender's token to one update of the existing master. The machine holds no GitHub credential. See [GitHub pushes](CLOUDFLARE.md#github-pushes). | Checked | The machine check runs the real push script and git against a local stand-in for GitHub. The live GitHub App, its installation and the ruleset that blocks force pushes need the repository owner. The agent can read a grant during its two minutes. |

## Private history

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| H01 | Native resume is not a fabricated transcript in a new user message. | Nanocode session runtime and gate store | Checked | Scripted restart and automatic compaction are covered. The checks exclude long real sessions and crashes during compaction. |
| H02 | Retrieve prior human/assistant context before asking for repetition. | Local `Brain::history_tool` and optional Cloudflare `history_find`, `history_sessions` / `history_query` transport | Checked | Worker foreground chat uses both tools after restart. Evaluate recall on incomplete and contradictory evidence separately. |
| H03 | Sharing memory grants no private transcript access. | [Member history](../crates/runtime/harness/src/history.rs) filters private sessions by scope and account. [Remote history](../crates/runtime/harness/src/history/remote.rs) also checks the session class. | Checked | Local members can also read their own spaces under S05. The static trusted-host helper checks scope only. It cannot substitute for either member path. |
| H04 | Keep transcripts in private session objects, not organization memory. | Cloud `History.ts`, Rust reader over native `SqlGates` | Checked | Production retention, deletion and encrypted storage operations |
| H05 | Revalidate before read and release; stale membership cannot release new text. | Member history rechecks directory revision. Hosted reads use `RemoteHistory::validate` before release. | Checked | Covers the authenticated paths. Revocation cannot recall bytes already released. |
| H06 | Bounded results identify truncation. Empty results do not establish complete historical coverage. | [Worker recall](CLOUDFLARE.md#private-history) pages authorized session IDs, limits SDK SQL by retained gates and bytes and offers role-aware gate pages. | Checked | [Private recall](#private-recall) covers foreground chat. Local registry enumeration, unpaged management lists and hard CPU deadlines remain outside this check. |
| H07 | Periodic history import uses committed event cursors. | [Local import](../apps/local/src/history_import.rs) atomically saves a copy checkpoint. Each enabled [private reviewer](CLOUDFLARE.md#hosted-proposal-review-api) commits a verified range through the last complete turn, independently of other sessions. | Checked | [Two sessions in workerd](../apps/cloudflare/checks/review.ts) cover overlapping pages, restart, correction, stale revision, revocation and idle replay. A local copy leaves reviews empty. Joint review stays under M11. |
| H08 | Compaction loss and projection omissions remain visible. | [Native/WASM export](../checks/review-contract.rs) checks plain and Zstd-framed chunks, four provider projections, omitted reasoning and a missing retained gate. [Compaction during review](../checks/intent-contract.rs) invalidates completion. | Checked | Current pinned gate formats. Gaps halt progress. Legacy compressed chunks, attachments and deleted history remain unavailable. No archive reconstruction or crash-during-compaction guarantee. |
| H09 | Explore an alternative from an exact historical text answer. | [Reviewed branch](CLOUDFLARE.md#branch-at-an-earlier-answer) seeds a fresh session through nanocode. | Checked | No later turns or copied authority. Completed private text only. Pi excluded. |
| H10 | Find a conversation by subject without knowing its ID. | [Private search](CLOUDFLARE.md#find-a-conversation) ranks completed turns and confirmed corrections, boosting a match in the newest visible preview. | Checked | Page-local lexical ranking. Verify the speaker and current decision before relying on an excerpt. |

## Shared spaces

A space has its own goal, members, notes and account binding. Rust checks
membership and records decisions. The host authenticates senders and owns
connected-account grants. The local desk can run a space mention. The
Worker accepts attributed posts but refuses agent execution in spaces.

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| S01 | A member can create a space and assign viewers or contributors while retaining private sessions. | `organization::Space`, `Scope::space`, scope-keyed stores; authenticated hosted workspace create/member/archive controls through Rust `desk::hosted` | Checked | Renaming remains separate. Members can already exchange attributed messages through S08. No account or private transcript access follows from creation. |
| S02 | Each turn and each steered message records its sender; the guard rechecks all of them. | `spaces::SpaceTurns`, `Brain::authorize`, `HarnessPolicy` | Checked | Exact-request `Brain::for_space_turn`, composed catalog checks and pre-dispatch authorization tested natively/WASM, including a revoked queued sender and no-tool request. The local desk admits `@agent` mentions from authenticated contributors; Cloudflare space admission remains disabled. |
| S03 | Space proposals wait in a shared queue any contributor can accept, recording the reviewer. | [Space learning](LOCAL-DESK.md#space-learning) on both Team APIs uses `SpaceMember` and the existing proposal store. | Checked | A contributor selects one canonical post, or asks the space's agent to remember something. Any contributor can review it. Only the original reviewer can reconcile an interrupted write with current authority. Publishing to organization memory requires their own grant. No automatic space history sweep. |
| S04 | Space-owned drafts, tasks and documents record the contributor who approved, answered or accepted. | Local and hosted [document revisions](DELIVERABLES.md#space-documents) retain authors across edits and restart. [Task decisions](TASKS.md#space-task-decisions) use `SpaceMember`. [Portable checks](../checks/desk-contract.rs) verify answer and acceptance identity, stale and viewer denial and read-only archive. | Checked | [Draft approval](LOCAL-DESK.md#space-writers) and [host controls](../apps/cloudflare/checks/host.ts) check attribution, revocation and review without dispatch. Space agent execution is outside this control path. |
| S05 | Isolate space memory and list space foreground sessions for current members. | `MemoryAccess::shared` and `member_history_tool`. The [Team catalog](LOCAL-DESK.md#space-history) pages exact space/account foreground IDs on both hosts. [Desk checks](../checks/desk-contract.rs) cover stale cursors, archive access and background exclusion. | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) cover an empty space catalog, member removal and the agent session a hosted mention creates. Local mentions check real reply linkage. |
| S06 | A space never uses a member's private connected account. | [Space writer controls](LOCAL-DESK.md#space-writers) require one exact host grant for connected review. [Native/WASM](../checks/desk-contract.rs), [local HTTP](../scripts/check-team) and [Worker](../apps/cloudflare/checks/host.ts) cover account, scope, expiry, revocation, connection changes and attributed approval. | Checked | Host-configured authority only. No provider probe or dispatch. Execution requires fresh checks against the live connection and reviewer at claim time. |
| S08 | Members can post attributed messages and ask the agent with an explicit mention. | `spaces::SpaceMessages`; desk `space_create`/`space_member`/`space_messages`/`space_send`/`space_stop` in the shared `Team` handler; both hosts run mentions through `SpaceTurns` and `Brain::for_space_turn` in the space's own session and record why an unanswered mention was refused | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) cover a scripted reply, busy, stop, provider failure, recovery and refusal reasons. A second mention cannot steer a running reply. |
| S09 | On the host Worker, the agent considers every message without a mention and replies, proposes a memory or task, or stays quiet. | Rust `spaces::SpaceTriage` and desk `consider`/`decide` build a tool-free first pass from the space's recent messages, record one decision per message and cap passes and acts per space per day; `SpaceAgent.consider` runs it on the decision model, then starts the ordinary space turn | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) cover a message naming a person (no model call), a quiet default, a marked reply on the decision model and a memory proposal waiting in the space's queue. The local desk answers mentions only. Model judgment on real conversations is unmeasured. |

## Actions and review

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| A01 | Prepare a typed durable work product before human approval. | `actions.rs`, `ActionTools`, local desk | Checked | Real platform/account/destination adapters |
| A02 | Discover canonical actions across sessions before creating another. | [Bound account index](PROMPTS.md#draft-awareness), `actions_page`, exact `actions_read` and scoped status references beyond the account page | Checked | [Native and WASM](../checks/action-page-contract.rs) check outstanding and historical searches by kind, recipient and creation time, a first oversized body, legacy rows and foreign-account refusal. Full desk snapshots and `actions_list` can still exceed budget. No semantic deduplication or team-wide discovery. |
| A03 | Revise the same ID at the exact revision. Edits invalidate review. | Action revision CAS and shared Team edit commands | Checked | [Across a restart](#first-acceptance-case), the same private draft ID and destination survive revision. A stale endorsement fails. Check account and attachments per writer. |
| A04 | Reply requires structured conversation and parent-message identifiers. | Typed `Destination` and [account evidence](CLOUDFLARE.md#connected-account-reader) bind proactive replies to an observed thread and parent through two reads. [Record citations](../checks/attention-evidence-contract.rs) distinguish primary from linked evidence. | Checked | [Portable checks](../checks/attention-multi-contract.rs) reject invented destinations and the wrong direction. Provider threading and delivery still need writer verification. |
| A05 | Human sees current copy and context. Copy approval cannot send. | Rust Team `copy_preview`, `draft`, `revise`, `revise_reply`, `endorse`, `dismiss_action` and `snapshot`. Authenticated local and Worker HTTP checks cover exact revision and copy changes. Worker checks also cover peer denial, restart, invalidation and dismissal. | Checked | The member sees the account, destination, task, origin and payload digest. An endorsement leaves the action pending with `send_authorized: false`. Provider execution needs a separate connected approval. |
| A06 | Model cannot approve, send or accept on the user's behalf. | Restricted manifest, separate host command path | Checked | Audit every new connector and host command against this boundary. |
| A07 | Dismiss only explicit abandonment. Preserve uncertain execution. | `actions_dismiss` and [writer lifecycle](ACTIONS.md#writer-lifecycle). An untouched suggestion can expire on superseding evidence. | Checked | Human edits and endorsements survive. Provider cancellation is separate. |
| A08 | A claim, provider acceptance and verified readback have different evidentiary value. | [ActionState](../crates/core/harness/src/actions.rs) moves to `Executing` on claim. The ticket records an attempt. It cannot prove the provider received it. | Checked | [Action checks](../crates/org-harness/tests/actions.rs) separate acceptance from verified readback and reconcile uncertainty without retry. [Private action updates](ACTIONS.md#private-action-updates) carry verified and dismissed revisions into the next foreground turn. [Input checks](../checks/action-resolution-contract.rs) separate HTTP acceptance from the outbox and reject stale batches. Actual provider identity and intended fields require adapter evidence. |
| A09 | External actions need account routing, previews and versioned schemas. | [Message v1](../crates/core/harness/src/actions/writer.rs) maps the existing action format to the exact account, connection revision, destination, payload and reviewed revision. A disconnected copy preview cannot authorize dispatch. | Checked | [Native and WASM](../checks/desk-contract.rs) compare the approved preview through claim, receipt and readback. [Action checks](../crates/org-harness/tests/actions.rs) reject drift. A08 covers real provider evidence. |
| A10 | Separate a reviewable task outcome, human acceptance and verified external effects. | Outcome language, reviewable task handoff | Checked | [Task checks](../scripts/check-tasks) and [Worker readback](../apps/cloudflare/checks/host.ts) keep the stages independent. The person responsible judges business success. |
| A11 | Separate authored words, quoted history and recipients. | [Addressed replies](ACTIONS.md#addressed-replies) bind the reviewed audience, thread, body and artifact revisions. | Checked | Search matches currently addressed recipients without listing them. The adapter supplies participant identities. Edits require fresh review. |

## Attached tasks

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| T01 | Task attachment is conditional; bind current task in the host. | [Task summary and tool identity](PROMPTS.md#attached-tasks) with full binding checks. [Worker checks](../apps/cloudflare/checks/run.ts) compare read, mutation and restart. | Checked | Hosted exact-event permit is connected; real provider intake remains unverified |
| T02 | Persist the job, rationale and description across delegation and follow-up. | `TaskDetails` persists title, rationale and description. A [private wake note](TASKS.md#lifecycle) can carry missing context separately from the check instruction. | Checked | [Catalog checks](../crates/org-harness/tests/task_catalog.rs) preserve task details, scope and revision. A person judges whether the constraints and success criteria in the description are adequate. |
| T03 | Record, revise and dismiss canonical unstarted tasks across sessions. | [Task search](../crates/core/harness/src/tasks/search.rs) supports status, schedule windows and [review-only suggestions](TASKS.md#review-only-work). The [proposal contract](../checks/task-proposal-contract.rs) checks adoption, filtering, revision conflicts and [ordered plan review](TASKS.md#reviewing-several-changes). | Checked | [Heading checks](../checks/task-followup-contract.rs) cover account boundaries, cursors, due times, held follow-ups and reply deadlines. |
| T04 | Starting work requires explicit human intent. | [Desk contract](../checks/desk-contract.rs) checks that recording alone cannot run work and explicit start admits it once. [Delegation](../checks/planning-contract.rs) records and starts atomically. | Checked | [Model catalog checks](../crates/org-harness/tests/task_catalog.rs) exclude start and acceptance. Keep external effects separately approved. |
| T05 | Questions persist and answers resume the exact task. | Typed questions and [private browser help](TASKS.md#browser-help) share the durable answer path. [Earlier instructions](TASKS.md#earlier-task-instructions) come from private SQL events. | Checked | [Bounded history](../checks/task-followup-contract.rs) excludes browser reports and generated events. [Hosted readback](../apps/cloudflare/checks/run.ts) preserves the original brief. No answer authorizes an action. |
| T06 | Update/delete a pending question without losing identity. | Exact request kind, ID, revision and reassessment event | Checked | One self-contained model question at a time. Only updates name a pending ID. [Checks](../checks/task-followup-contract.rs) reject stale reuse. Concurrent independent questions need separate tasks. |
| T07 | One-shot external follow-up is distinct from recurring automation. | Up to [three pending checks](TASKS.md#scheduled-task-checks) with distinct IDs, private notes and one armed timer. An explicit wait resumes the saved plan after each wake. | Checked | [Portable handoffs](../checks/task-followup-contract.rs) check partial edits, reordering, restart, serial wakes, retirement, wake budgets and private scope. [C04](TASKS.md#direct-reply-watches) handles direct replies separately from timers. No parallel watches on one task. |
| T08 | Require a durable question, supported wait or reviewable handoff before a normal task stop. | Rust [turn-stop guard](PROMPTS.md#attached-tasks) and task state | Checked | [Reviewable](TASKS.md#lifecycle) stores a summary. The guard does not inspect the referenced work. Compare the claimed revision, coverage and effects with canonical records before counting an outcome. |
| T09 | Reviewable is distinct from human acceptance. | Hosted owner acceptance after review and refusal for an unrelated member | Checked | Validate real workflow decisions. |
| T10 | An authorized worker can execute tasks while the desk stays available. | Local worker, Rust owner pass, [cross-session quotas](TASKS.md#hosted-task-quota), SDK wake indexes, session driver and independent acknowledgment recovery. | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) exercise signed cancellation after dispatch. [Recovery](../apps/cloudflare/checks/host-tasks.mjs) covers interrupted handoff, settlement and acknowledgment. Production faults remain unverified. |
| T11 | Per-event permits survive state changes without renewing old authority. | Rust checks the latest event, reservation, original start and timeout before provider admission. Cold settlement rejects withdrawn success. [Transport checks](../apps/cloudflare/checks/host-tasks.mjs) withdraw at both dispatch awaits. [Worker HTTP](../apps/cloudflare/checks/host.ts) cancels after a tool read during the next scripted Codex request. | Checked | [Account loss](../checks/attention-contract.rs) revokes and reconnects the reviewed account across cold restart. The old event cannot charge again or settle as success. A sent request can still have effects. |
| T12 | Run an approved procedure on a recurring local schedule. | [Standing assignments](TASKS.md#standing-assignments) pin source scope, procedure, budget and calendar. | Checked | Hosted, one tool-free response per admitted run. Pause and revoke stop future runs. |
| T13 | Keep recent generated work visible without losing recovery evidence. | [Retention](TASKS.md#generated-run-retention) uses reviewed per-assignment limits, pins and an archive. | Checked | Reversible report visibility only. No automatic deletion. |

## Continuation and attention

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| C01 | Persist a matching external event before wake and resume the originating task once. Distinguish queue admission, complete model input and response. | [Owner signals](TASKS.md#one-shot-event-waits) start recorded tasks. [Per-event receipts](TASKS.md#task-event-receipts) separate provider evidence from worker settlement. [Verified action waits](TASKS.md#verified-action-waits) resume active work through the existing task inbox. | Checked | Match scope, task, session, catalog, account, connection, reviewer, action, draft revision and payload. Require a finished originating attempt. Duplicate readback cannot repeat the turn. A trusted writer supplies evidence. Provider reply matching belongs to C04. |
| C03 | Never replay dispatched or uncertain effects because a lease expired. | Action reconciliation, task worker attempt records | Checked | Production faults at every remote boundary |
| C04 | Reply waits match exact messages, can cancel, and distinguish timeout. | [Exact reply watches](TASKS.md#direct-reply-watches) use the verified action, settled task, private host callback and nanocode inbox. | Checked | The owner arms or cancels one watch. A matching receipt or deadline resumes once. A live adapter must authenticate the observation. Expiry cannot prove silence. |
| C05 | Human/browser waits are not inactivity failures. | [Private receipts and waits](CLOUDFLARE.md#private-receipts-and-waits) in Rust `ConversationLog`. Local HTTP and scripted workerd exercise human and browser waits, scoped paging, interruption, restart, stale reply and revocation. [Attached browser requests](TASKS.md#browser-help) survive restart as typed task inputs. [Queued private messages](LOCAL-DESK.md#queued-private-messages) wait for owner promotion. [Admission checks](../checks/foreground-contract.rs) reject stale edits and busy sessions. | Checked | A request receipt stops polling on a handoff. The next private turn receives the question as history. Empty handoffs fail. [Desk checks](../apps/ui/test/ui.spec.mjs) cover both question types and replies to the waiting request. [Shared Rust guards](../crates/runtime/harness/src/prompt/requests.rs) block last-call tools on the Worker and local desk and preserve saved drafts across explicit continuation. Active turns retain host deadlines. No browser control, automatic approval or suspended live provider request. |
| C06 | Carry a handoff, recent work and account context into a fresh attention check. | [Rust judgment](../crates/runtime/desk/src/desk/team/attention/judgment.rs) compares changes, earlier conversations, inactive records, prior actions and [optional private excerpts](CLOUDFLARE.md#selected-private-sessions). [Owner briefings](CLOUDFLARE.md#owner-briefing) distinguish decisions, watches and informational findings. [Timed preparation](TASKS.md#preparing-for-upcoming-work) joins exact record, correspondent and reviewed note identities. [Checks](../checks/attention-preparation-contract.rs) cover withdrawal and revision races. | Checked | [Excerpt checks](../checks/attention-recent-contract.rs) and [joint decisions](../checks/attention-judgment-contract.rs). [Session review](../checks/attention-inbox-contract.rs) can notice an open decision with no changed feed. The [live trial](#communication-judgment) covers routing only. Human interruption quality remains open. |
| C07 | Advance sweep anchors only with truthful coverage and effect receipts. | [Import coverage](LOCAL-DESK.md#import-coverage), [issue sweeps](../crates/runtime/harness/src/evidence/github/sweep.rs) and [connected accounts](../crates/runtime/harness/src/evidence/feeds.rs) verify scoped pages. A second complete feed read precedes one SQL transaction for decisions, task proposals or drafts, outbox events and a shared receipt. [Task sweep checks](../checks/attention-sweep-contract.rs) force a conflict during the second creation. | Checked | [Coverage](../checks/attention-contract.rs) survives a failed sweep. [An injected outbox conflict](../checks/attention-judgment-contract.rs) rolls back both drafts and the decision checkpoint. An incomplete attempt preserves the last successful check time. A scan alone never proves an effect. |
| C08 | Suppress unchanged backlog and reconsider changed evidence. | [Private planning](LOCAL-DESK.md#quiet-unchanged-work), exact replies, closures and cited evidence versions suppress duplicates. A complete reread of the same accounts can expire an untouched suggestion on changed or withdrawn supporting evidence. Edits and endorsements survive. The [owner inbox](CLOUDFLARE.md#selected-private-sessions) supports mute, restore and retirement of superseded entries. The owner can [dismiss several findings](CLOUDFLARE.md#owner-briefing) at one checked revision. [Session](../checks/attention-inbox-contract.rs) and [feed checks](../checks/attention-briefing-contract.rs) require newer citations. Repeated judgments preserve the original alert time. | Checked | [Planning](../checks/planning-contract.rs), [linked evidence](../checks/attention-multi-contract.rs) and [changed citations](../checks/attention-judgment-contract.rs). Meaning across unlinked conversations still depends on model judgment. |
| C09 | Local learning and attention can pause independently across restart. | [Workflow controls](../crates/runtime/desk/src/workflows.rs) read the underlying stores. Local source learning and attention have separate persistent toggles in the API; the UI shows them without a switch. Hosted private review has its own pause. | Checked | [Connection learning](CLOUDFLARE.md#connection-learning) and [attention](CLOUDFLARE.md#scheduled-attention) each recheck the relevant switch. Re-enabling a switch never renews an old grant. |
| C10 | Resume/coalesce missed schedules without duplicate execution. | The [portable schedule check](../checks/desk-contract.rs) advances past coincident deadlines, reopens the desk and cancels before and after reservation. Only the remaining one-shot task starts after settlement. The shared alarm preserves task and review deadlines. [Local attention checks](../checks/attention-clock-contract.rs) cover immediate start, clock changes and missed slots across daylight saving time. An opt-in transient reader retry consumes a remaining attempt before dispatch. [Retry checks](../checks/attention-sweep-contract.rs) reject a second retry and any retry after model dispatch. | Checked | The [Worker check](../apps/cloudflare/checks/host.ts) kills workerd during attention dispatch. The same storage recovers the checkpoint and expires the request without a second dispatch. [Host recovery](../apps/cloudflare/checks/host-tasks.mjs) covers restart without replay. A deployed upgrade still needs verification. |
| C11 | Separate recurring grants, model reservations, task execution and action evidence. | The [owner](CLOUDFLARE.md#connected-account-reader) selects the accounts and limits. A [task sweep](CLOUDFLARE.md#task-sweeps) can suggest, revise and dismiss review-only work, set future checks and return a private briefing. [Changed sources](../checks/attention-sweep-contract.rs) can reopen review of untouched suggestions across conversations. See the [live task sweep](#task-sweep-judgment) and its two misses. It cannot prepare replies. Each reply needs independent approval. Active members see [paged results](TASKS.md#organization-work). | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) cover independent draft statuses, unchanged repeats, review, owner-only controls and separately started tasks. No unattended sending or general recurring delegation. |
| C13 | Resume an eligible ordinary chat when a verified result arrives, with explicit queued input first. | [Private continuation](CLOUDFLARE.md#automatic-status-updates) rechecks SQL receipts at settlement and uses the shared alarm. | Checked | Trusted hosted readback only. Archive blocks new automatic wakes. Dismissals stay quiet. A failed cross-object notification may require identical redelivery. |
| C14 | Correct the current private turn without replaying it. | [Hosted steering](CLOUDFLARE.md#correct-a-running-conversation) binds new or queued text to an active nanocode request and records model input separately. Queued images travel only on a new turn. | Checked | Four scripted backends. Cannot rewind a dispatch or establish model compliance. Pi omitted keyed steering evidence from memory export. |
| C15 | Decide when to interrupt using a reviewed rule. | [Priority selection](CLOUDFLARE.md#reviewed-interruption-priorities) honors project precedence and records the effective revision. | Checked | Ordinary triage only. Mutes and task-specific instructions remain in force. |
| C16 | Resume a private chat on an exact reply or expiry. | [Conversation watches](ACTIONS.md#private-conversation-reply-watches) use scoped SQL, a session alarm and verified delivery. | Checked | A trusted host adapter supplies a matching receipt. No send authority or retained reply body. |
| C17 | Let a tool wait for a human answer. | [Tool questions](TASKS.md#tool-questions) bind one result to the originating session, turn and tool call. | Checked | Answers survive restart. Interrupted tools stay interrupted. No approval or sign-in authority. The app answers choices with buttons and open questions from the message box. In a space only the contributor who asked the agent answers. |
| C18 | Verify the current account set before unattended evidence collection. | [Discovery](CLOUDFLARE.md#unattended-account-checks) compares selected records before scheduled feed reads and during attention rechecks. | Checked | Generic reader only. A failure records the cause and stops the attempt. A completed traversal and a successful judgment remain distinct. |

## Tools and product

| ID | Capability | Owner / existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| B01 | Critical business verbs must be discoverable, not hidden behind generic names. | Rust catalog tools `org_catalog_list`, `org_procedure_read` and `org_capability_read` in the operator loop. The composition checks actual descriptors. | Checked | Real connector installation and discovery relevance remain adapter acceptance. Unconfigured is unavailable, not checked-empty; no semantic search service or second MCP implementation. |
| B02 | Account/self identity is part of the effective tool contract. | Rust catalog exact account, self identity, health and configuration revision in turn context and capability reads | Checked | Host must supply truthful, redacted current metadata and route the actual tool to that account. Native/WASM isolation and stale rejection are checked, not live OAuth or connector health. No RBAC engine. |
| B03 | Translate the installed CRM example through deterministic vendor arguments. | Rust Attio company/schema/list reader and relationship-notes PATCH/readback adapter | Checked | [Optional workflow](CRM.md) checks its bounded field mapping. New schemas, permissions and live readback belong to those adapters. |
| B04 | Useful compact results retain IDs, provenance and a detail path. | [GitHub Issues](CLOUDFLARE.md#github-issues) in private Worker chat uses `CompactRecord`, `Detail`, `validate_compact_page` and `SourceReader`. | Checked | [Current evidence](#current-evidence) covers a host-bound account, pagination, explicit omissions, changed detail and reauthorization. Live access, autonomous selection and usefulness remain separate. |
| B05 | Tool result advice can guide repair but cannot grant authority. | Rust scoped catalog tools, native guards, host-only mutation/approval commands; adversarial recalled advice in four hosted native loops | Checked | Checks establish the named deterministic boundaries: foreign-scope arguments rejected, no model catalog/grant/approval tools, no publication or action. They do not prove model immunity to arbitrary prompt injection or real repair quality. |
| B07 | Pagination must retain coverage and stable source identities. | `SourceReader` tracks coverage. [Issue checks](../checks/github-contract.rs) exercise incomplete pages, exact detail and changed evidence. | Checked | [Connected checks](../checks/attention-contract.rs) enforce prefix, cursors, counts and identities for a visible listing. Each service owns reconciliation semantics. |
| B08 | Artifact staging/download/office transforms require actual host capability. | [Exact binary staging](WORKBENCH.md#binary-files) uses the existing sandbox and digest checks. The receiving brain verifies raw output and retains earlier revisions. | Checked | [Native failures](../apps/local/src/workbench_checks.rs) cover unsupported conversion, invalid text and wrong encoding. [Worker checks](../apps/cloudflare/checks/hand.ts) compare byte identity over restart. Office and PDF conversion require separate installed tools. |
| B12 | Shell startup, tool health and recovery make capabilities usable. | Local setup, owner-only credential diagnostics and [`host_health`](CATALOG.md#host-diagnostics) on both Team APIs. Native/WASM checks cover redaction and scope. Workerd covers pre-sign-in reads and local attachment failure, isolation and status. | Checked | Returns recorded configuration and capability health plus the actual local hand phase. No remote account probe, startup, automatic installation or implicit repair. B19 owns recovery. |
| B18 | Bound and isolate helper calls. | [Source summarizer](../apps/local/src/crm/semantic/checks.rs) and [hosted first pass](../apps/cloudflare/src/FirstPass.ts) use separate nanocode sessions. In an isolated experiment, [Rust](../apps/cloudflare/bridge/src/chat/routing.rs) admits an explicit pair, charges one selector attempt and binds the executor for the turn. | Checked | [Routing guards](../checks/routing-contract.rs) and [chat policy](../apps/cloudflare/checks/chat-policy.ts) cover pressure, unsafe context, fallback, duplicate charges and drift. Only the experimental selector can vary models or effort automatically. Acknowledged recovery checks the stored model before submission. [Local history](../apps/cloudflare/bridge/src/chat/routing/history.rs) checks 24 entries including the current request. [Worker checks](../apps/cloudflare/checks/escalation.ts) cover withheld history, escalation after uncertainty, image turns, return to light work and failure expiry. The [selector](../crates/core/harness/src/routing.rs) judges the hardest operation with no access to tools or approvals. |
| B19 | Recovery remains usable when agent startup or a connector fails. | [`account_recovery`](CATALOG.md#account-recovery) reads the exact scoped catalog and optional private binding without inference. Native/WASM and authenticated HTTP checks cover stale pins, changed configuration, affected capabilities and a reviewed replacement after repair. | Checked | Trusted hosts verify and repair connectors, then refresh the reviewed catalog. Recorded availability cannot attest live access, expand grants or retry work. |
| B20 | Keep optional workflows outside the foundation. | Separate `workflows/crm-core` and `workflows/crm` crates; generic `evidence::media` and `evidence::extract`; dependency gate and native/WASM extraction parity | Checked | Additional host adapters must enforce their own source coverage, exact-model capabilities and publication approvals |
| B21 | The owner picks the model for each role from the models the connected plan serves. | Worker `model_roles` and `Model.roles`: chat, decision and hand, defaulting to the host's model and the plan's cheapest model for decisions. A session keeps the model it started with; a new chat model starts a space's next reply in a new session | Checked | [Worker checks](../apps/cloudflare/checks/host.ts) cover owner-only changes, refusal of a model the plan does not serve, the new space session and its model. Tasks and attention keep the host's model. The hand role is stored for the development hand. The decision model also decides whether an owner's private chat message wakes the [development machine](CLOUDFLARE.md#development-machine). |
| B22 | Transfer a single procedure between member catalogs. | [Export, preview, approval and readback](CATALOG.md#transfer-one-procedure) use scoped catalog pins, local dependencies and collision-safe IDs. | Checked | Imports start unselected. Members review free text and destination tool meaning. No transcript, grant or automatic assignment transfers. |

### Model classification

| ID | Capability | Current behavior | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| B23 | Decide when a different model can handle a turn safely and effectively. | [The desk uses the configured discussion model](CLOUDFLARE.md#adaptive-model-routing). The experimental classifier is isolated. | Open | Close when a frozen, independent comparison against the configured model covers ambiguous, high-consequence and long-running turns, demonstrates a worthwhile cost or latency benefit without losing answer quality, continuity or approvals, and an explicit rollout decision is recorded. |

The reference service's decision logic is unavailable. [Earlier trials](#routing-under-uncertainty)
measured a substitute on synthetic cases. Its local safety gates, metering and
recovery are testable under B18. They do not establish classification quality.
The separate decision to speak in a space still uses its configured role.

## Optional workflow example: bounded CRM

| ID | Capability | Existing implementation | State | Evidence and limits |
| --- | --- | --- | --- | --- |
| W01 | Read the actual procedure and memory before preparing work | Private file import, host-selected procedure, canonical memory revisions and context digest | Checked | F02 covers general discovery. Validate actual connector procedures and real-model compliance separately. |
| W02 | Ground a change in actual source evidence | Imports, live metadata, observed-text and confirmed available-chat-day summary receipts; exact peer/company mapping, repeated raw-page traversal and context/age checks | Checked | [Optional workflow](CRM.md) covers visible source evidence with scripted adapters. Live authorization, unavailable history and other providers remain outside that contract. |
| W03 | Resolve one existing company/list entry without guessed creation | Rust Attio company/schema parser, bounded full list paging, duplicate and incomplete-read rejection | Checked | Live route/permissions and concurrent pagination acceptance |
| W04 | Prepare an inspectable change. | Private durable before/after proposal and CRM desk review | Checked | Broader fields and binary deliverables |
| W05 | Exact human approval through the designated writer | Authenticated host command, pinned scope/connection, current context checks; no model execution tool | Checked | Deploy only through an explicitly approved writer route; no new writer activated |
| W06 | Read back the intended field and never replay uncertainty | Persisted per-target claim before dispatch, readback-only recovery, restart and new-ID replay rejection | Checked | Real provider faults; remote UI edits are not atomic with this adapter |
| W07 | Reuse one Rust behavior natively and in WASM | Portable state/request parity, native loopback HTTP and guarded scripted inference | Checked | Hosted CRM transport and all-provider live acceptance |
| W08 | Reuse the existing authorized source reader without widening authority | Rust host attachment for explicitly selected local-daemon and legacy MCP-child protocols, exact daemon generation, read-only command allowlist, expiry and admission rechecks; no autostart/fallback | Checked | Live reader acceptance and remote hand transport |
| W09 | Preserve source privacy and honest coverage | Raw text isolated in a disposable nanocode MemoryStore run, validated paraphrases and IDs only in durable receipts; exact-summary CRM review; no short-page exhaustion assumption | Checked | [Helper checks](../apps/local/src/crm/semantic/checks.rs) cover disposable processing and summary-only receipts. Human accuracy, real provider retention and end-to-end usefulness remain unverified. |
| W10 | Separate ephemeral judgment from durable shared memory | Four native backends, no tools/hand/history sink, redacted failures, bounded paraphrase/citation gates, no automatic learning import | Checked | Real provider acceptance, human confidentiality review, hosted semantic adapter and approved writer deployment |
| W11 | Require complete-day evidence before feeding the approved workflow | Rust raw-page proof, repeated in-memory text/metadata comparison, no model call on gaps; native foreground tool invocation retains no raw body in provider requests or gate logs; local API summary-only version-one plan export with exact peer/day/company/count/cursor binding and stale-plan rejection | Checked | W12 and W13 extend supported content. Unreadable items still block a complete day. The fixtures exclude reader deployment, person-linked interactions and live approval of an entire plan. |
| W12 | Interpret real chat-day content without pretending unread attachments are understood | Rust classification for text, ready/empty link previews, full regular polls and membership events; two-pass content comparison, per-field copy screening, service citation rejection, body-free content manifest and summary-only handoff. Reader only serializes fields; desk exposes evidence types | Checked | Optional photo/voice/file extraction is W13; video/stickers, pinned/referenced content, other service events, membership-only disposition, reader installation and real-model accuracy remain; no link fetch or automatic apply |
| W13 | Read attachments without turning ephemeral evidence into organizational memory | Generic Rust media validation and ephemeral extraction, consumed by optional workflow crates; portable format/backend validation and host disclosure policy, separately authorized existing-reader memory-only download; exact two-read byte comparison; native inline image/PDF/voice extraction and local UTF-8 decode; strict complete-result gate, extraction copy screening, body-free format-four receipts, desk disclosure and unchanged writer approval. Native/WASM validation parity and credential-free provider/reader fixtures | Checked | Video, stickers and hosted attachment transport are unsupported. Offline checks cannot establish live reader deployment, accuracy, comparative effectiveness or retention by the OS or provider. |

The bounded workflow appends relationship notes only. It cannot change stages,
priorities, tasks, people or membership, create records, merge, delete or send.
Historical memory remains contextual evidence. CRM completion does not publish
memory or grant recurring authority. See `docs/CRM.md` for setup and recovery.

## Non-features to preserve

| ID | Finding | Disposition |
| --- | --- | --- |
| N01 | No general host business critic or mandatory planning swarm was found in the normal foreground path. | Do not invent one and call it a faithful port. |
| N02 | Generic large-result rewrite wrapper was dormant in this bundle. | Use actual SDK bounds/adapters; do not claim universal reference summarization. |
| N03 | Heartbeat scratch memory was not a mandatory foreground prepass. | Keep attention handoff separate from relevant memory and native history. |
| N04 | A single-user design’s global memory and built-in tools were not comprehensive tenant/capability isolation. | Preserve stricter explicit scope and approval checks. |
| N05 | Best-effort event flush, enqueue receipts and synthetic empty cloud results did not prove execution. | [Foreground deadlines](../apps/cloudflare/src/Chat.ts) can interrupt a turn. Silence after text or a tool result cannot prove success. Reconcile uncertain work. |
| N06 | Current source wiring does not establish historical causality for every trace. | Keep implemented, observed, inferred and recommended evidence separate. |
| N07 | Bundled example preferences and user-authored heartbeat rules are not everyone's defaults. | M19 offers a reviewed team procedure. Personal settings and schedules remain opt-in. |
| N08 | No matched model/harness comparison establishes identical effectiveness. | Count failures and partial results; do not substitute plumbing checks for task quality. |

## Conversation boundaries

`ConversationLog` stores member-private submitted inputs and run receipts in Rust.
Native nanocode sessions remain the conversation/tool-history authority.
The host persists admission before dispatch, deduplicates request IDs, and rejects overlap.
Stop uses native cancellation and flush before shutdown. Restarted work remains uncertain.
A subsequent message requires explicit interruption acknowledgment, not automatic replay.

The desk polls public assistant text and phase metadata. Reasoning and raw tool payloads
never enter this projection. Existing memory, approval and current-membership hooks stay
inside the native loop. Foreground enablement grants no provider-send or shared-memory approval.
The Team API generates UUIDv7 IDs for `session_new`. Explicit review accepts a
canonical UUID. The narrower Workspace adapter requires UUIDv7.
Hosted chat opens a host-provisioned, reviewed binding. Rust owns its durable admission,
provider-call budget, public-event projection and recovery. The private object owns both
chat receipts and native gates; shared organization state receives neither transcript.
The hosted conversation API offers authenticated progress, stop and explicit continuation.
The workspace lists/reviews/creates immutable private sessions, supports replacement
and asks the host to open the exact binding; it is not the full local review desk.
The hosted memory-review API has proposal editing, correction approval and schedule
controls. The [host Worker](CLOUDFLARE.md#host-worker) routes authenticated
Team commands at `/api`. The narrower Workspace and Chat adapters expose
different command sets. Neither backend serves the optional preview client.

## Verification map

Rust integration tests live in [crates/org-harness/tests](../crates/org-harness/tests).
The TypeScript fixtures below live in [apps/cloudflare/checks](../apps/cloudflare/checks).
Run `scripts/check` for native and portable contracts, `scripts/check-cloudflare` for
workerd and `scripts/check-eval` for scripted model behavior.

| Contracts | Maintained checks |
| --- | --- |
| Decision across five members | [Worker scenario](../apps/cloudflare/checks/decision.ts) and [scripted provider](../apps/cloudflare/checks/decision-provider.ts) combine history, fresh evidence, review, handoff, drafts, membership and recovery. See [what each assertion covers](#first-acceptance-case). |
| F10 | [Worker images](../apps/cloudflare/checks/host.ts) check Claude image blocks, image-only messages without an empty text block, type sniffing, exact private retries, rejected attachment rollback, space overflow by position, limits, reader-only GETs and erasure. The [mock UI suite](../apps/ui/test/ui.spec.mjs) covers attaching and display. Model answers about real images need a live plan. |
| F11 | [UI check](../scripts/check-ui) renders a person's message and a rich reply in a space on desktop Chromium and an emulated iPhone, copies a code block, keeps a plain message plain and drives each composer format button. |
| F12 | [Conversation contracts](../crates/org-harness/tests/contracts.rs) parse `[replies]` blocks on completed and waiting turns and keep malformed blocks in the text. The [mock UI suite](../apps/ui/test/ui.spec.mjs) sends private and space picks. |
| B12, B19 | [Local setup](../scripts/check-setup), [credential diagnostics](../scripts/check-settings), [portable recovery](../checks/desk-contract.rs) and [Worker health and account checks](../apps/cloudflare/checks/host.ts). Configuration records alone cannot establish live access. |
| G01–G03, G06–G07 | [Backend admission](../crates/org-harness/tests/backend.rs), [session binding](../apps/cloudflare/checks/session.ts) and [four-provider inference](../apps/cloudflare/checks/inference.ts) check native hooks, scopes, refusal and recovery. [Release qualification](SDK.md#why-the-current-pins-use-forks) stays separate. |
| G08 | [Hand policy](../apps/cloudflare/checks/hand-policy.ts), [authenticated attachment](../apps/cloudflare/checks/hand.ts), [development machine attach and release](../apps/cloudflare/checks/machine.ts) and [Team controls](../scripts/check-team). Pi rejects attachment at setup. |
| G10 | [Push through the one-use grant](../apps/cloudflare/checks/machine.ts) with the member's sealed token, re-authored machine commits, refused reuse, other refs and other repositories, and a disconnected member. |
| Bounded CRM notes | `apps/local/src/crm/checks.rs`: source/context drift, schema/pagination/account checks, exact review, loopback HTTP, native inference, readback and no replay. `scripts/check-crm-parity`: native/WASM state and request contracts. |
| M09, M18 | [Portable contract](../checks/learning-contract.rs) covers evidence, pause, expiry, concurrent corrections, independent approvals, guide revisions and account drift. [Worker check](../apps/cloudflare/checks/host.ts) exercises member isolation, restart and a fresh Codex turn. |
| M19 | [Native and WASM](../checks/guidance-contract.rs) compare a simulated prior release with the shipped copy across edits, exact reversion, restart, stale approval, withdrawal and opt-in. [Worker](../apps/cloudflare/checks/host.ts) checks owner review and a second member’s readback. |
| M20 | [Portable procedure contract](../checks/procedure-contract.rs) and [hosted review](../apps/cloudflare/checks/procedure.ts) verify private extraction, edit, rehearsal, stale proof rejection, exact approval and use from a fresh session. |
| M21 | [Invocation evidence](../checks/reuse-contract.rs) checks four provider formats. [Portable review](../checks/refinement-contract.rs) blocks stale sources and proof reuse. [Hosted review](../apps/cloudflare/checks/procedure.ts) checks abstention, restart, metadata protection and the approved replacement in a fresh session. |
| H10 | [Search and recall](../checks/recall-contract.rs) and [hosted checks](../apps/cloudflare/checks/host-worker.ts) cover recent answers, typo and substring boundaries, page cursors, changed and archived candidates, exact readback and branch denial. |
| C17 | [Tool context](../checks/tool-question-contract.rs) and [authenticated questions](../apps/cloudflare/checks/questions.ts) cover restart, cancellation, identity and duplicate settlement. The [mock UI suite](../apps/ui/test/ui.spec.mjs) answers a closed question by button and an open one by text. |
| C18 | [Attention refusal before and after inference](../checks/attention-sweep-contract.rs), [standing discovery](../checks/standing-contract.rs) and [authenticated refusal after restart](../apps/cloudflare/checks/standing.ts). |
| T13 | [Retention checks](../checks/standing-contract.rs) and [hosted history](../apps/cloudflare/checks/standing.ts) exercise late pins, recovery and archive readback. |
| A11 | [Envelope checks](../checks/reply-envelope-contract.rs) and [hosted approval](../apps/cloudflare/checks/host.ts) exercise recipient normalization, omissions, changed files and peer denial. |
| P16 | [Refresh controls](../checks/desk-contract.rs) and [hosted input receipts](../apps/cloudflare/checks/host.ts) verify reviewed revisions, scope, exclusions, tool names and image metadata. |
| M22 | [Worker review](../apps/cloudflare/checks/review.ts) covers zero proposals, independent citations, withdrawn consent, group replacement, replay and approved readback. |
| H09 | [Portable cuts](../checks/branch-contract.rs), [history denial](../checks/recall-contract.rs) and [hosted branch](../apps/cloudflare/checks/branch.ts) check stale snapshots, confirmed steering and the actual scripted Codex request after restart. |
| T12 | [Clock and receipts](../checks/standing-contract.rs) and [authenticated alarm](../apps/cloudflare/checks/standing.ts) exercise missed slots, drift, pause, revocation and restart. |
| C15 | [Identical evidence](../checks/attention-priority-contract.rs) and [session reconsideration](../checks/attention-inbox-contract.rs) preserve mutes and completed work. |
| C16 | [Portable receipts](../checks/action-resolution-contract.rs) and [hosted recovery](../apps/cloudflare/checks/resumption.ts) cover duplicate, cancelled, expired and missed notifications. |
| Hosted memory review and export | `scripts/check-review`: shared native/WASM privacy, input provenance, completion and budget contract; `apps/cloudflare/checks/review.ts`: all four native backends, real workerd alarms, atomic alarm rollback, no automatic replay after SIGKILL, private proposals, approval/readback reconciliation and mid-request revocation; `checks/review-contract.rs`: saved edits, exact correction targets, explicit audience and stale approvals; removed asset routes are refused. |
| Headless host admission and credentials | `apps/cloudflare/checks/host.ts`: actual Access-authenticated Worker routes with synthetic identity/vault, no assets, owner-only JSON controls, owner-only teammate sign-in days, self-set display names and unsupported setup rejection; `host-tasks.mjs`: mocked transport settlement-only retries, sent restart, exact acknowledgments and no replay (not native task inference); `host-controls.ts`: redacted state, explicit SDK sign-in, cancellation, post-injection authorization and no hidden retry. These are not deployed Access or provider acceptance. |
| Shared session alarm | `checks/desk-contract.rs` exercises early delivery, ties, recovery and independent deadlines on native and WASM. `host-tasks.mjs` checks exact millisecond deadlines across the WASM bridge and preserves an older acknowledgment through review controls, failed delivery and restart. `host.ts --codex` checks restoration of the exact private review deadline after a seeded acknowledgment drains in the same workerd object, member and task-source refusals, and rejection of approval before editing. |
| Hosted task execution | `checks/desk-contract.rs` compares native/WASM quota reset, policy loss, cancellation at settlement, reservation recovery, changed timeout policy and newer follow-ups. `host-tasks.mjs` injects lost replies and races, tightens limits on a warm desk and checks rollback after an oversized mutation response. `host.ts --codex` runs workerd alarms, Rust inference, a durable answer, timed follow-up, owner-only acceptance and signed in-flight cancellation against synthetic provider responses. |
| Hosted foreground conversation | `apps/cloudflare/bridge/src/chat.rs`, `apps/cloudflare/checks/chat-policy.ts` (WASM by default, optional native comparison), `apps/cloudflare/checks/chat.ts`: four-backend workerd HTTP, public partial output, current memory, private handoff and paging, pending-review drafts, exact scope, stop, timeout, persistent budgets and SIGKILL/no-replay; no static UI routes are served. |
| Local configuration and sign-in | `scripts/check-env`: literal values, precedence and per-run consent; `scripts/check-setup`: isolated PTY, four backends, hidden keys, atomic 0600 save, invalid rollback and skipped sign-in; `scripts/check-settings`: owner-only controls, rejected callbacks and absent-credential gates; native subscription request/budget fixture. No real sign-in, refresh or provider acceptance is implied. |
| SDK artifact integrity | [`scripts/check-sdk-subtrees`](../scripts/check-sdk-subtrees) checks ordinary clone contents, local source fingerprints, preserved fork changes, upstream merges, conflict recovery and stale artifact rejection. The Cloudflare verifier requires one shared native/WASM Rust source and matching tree-bound receipts. `scripts/check-sdk-pins` retains detached-checkout safety for the optional Nanoeval tool. SDK release and production verification remain separate. |
| Today planning and intake | `checks/planning-contract.rs` native/WASM: calendar, Unicode, CAS, scope, rollback, retained plans and single-start delegation; `scripts/check-today`: real HTTP, lost response, revocation and restart. The Worker routes private `morning` through Team. These checks exclude hosted HTTP acceptance and space planning. |
| Local foreground conversation | `desk/conversation/checks.rs`, `backend/checks.rs`: real HTTP with all four native backends, private durable input, progress, deduplication, resume, stop, timeout, revocation and pending-review drafts. `tests/contracts.rs`: restart uncertainty and binding/budget checks; portable native/WASM receipt parity and authenticated API integration. |
| S03 | [Portable checks](../checks/space-learning-contract.rs) recover a committed write without a second publication and reject a forgotten note, an archived space and the wrong reviewer. [Local HTTP](../scripts/check-team) verifies the organization copy after restart. [Worker HTTP](../apps/cloudflare/checks/host.ts) exercises the space audience, peer isolation and a refused organization grant. |
| S09, B21 | [Worker first pass and model roles](../apps/cloudflare/checks/host.ts) on scripted Claude and Codex plans. |
| B22 | [Portable catalog contracts](../checks/transfer-contract.rs) and [hosted cross-member import](../apps/cloudflare/checks/procedure.ts) verify collision handling, target dependencies, exact approval, restart and readback. |
| S01–S02, S04–S06, S08 | `scripts/check-team` and `apps/cloudflare/checks/host.ts` two-member chat, author attribution, host writer grants, removal, revocation and archive. [Portable desk](../checks/desk-contract.rs) covers task decisions, session paging and retired IDs. See `crates/org-harness/tests/spaces.rs`; `checks/spaces-contract.rs` native/WASM and pre-dispatch denial; `checks/hosted-desk-contract.rs` plus workerd workspace member/CAS/archive checks. Local and hosted mentions run; other hosted space-scope execution remains refused. |
| F01–F02, F04–F09, B08 | [Workflow guidance](../crates/org-harness/tests/workflow.rs), [artifacts](../crates/org-harness/tests/artifacts.rs), [local operator](../apps/local/src/operator.rs), [hand](../apps/cloudflare/checks/hand.ts) and B04. Human usefulness and delivery remain separate. |
| P01–P10, P14, B01–B02, B05 | [Backend refusal](../crates/org-harness/tests/backend.rs), [prompt](../crates/org-harness/tests/prompt.rs), [native guards](../apps/local/src/backend/guard_checks.rs), [catalog](../checks/catalog-contract.rs), [roles](../checks/roles-contract.rs) and [hosted inference](../apps/cloudflare/checks/inference.ts). |
| P11 | [Brain](../crates/org-harness/tests/brain.rs) covers reference and import bounds, scope, stale revisions and revocation. [Worker](../apps/cloudflare/checks/host.ts) covers document selection. Hosted inference checks exact reads across restart and [repeated scripted compaction](../apps/cloudflare/checks/compaction.ts). |
| M01–M06, M08, M10–M13, M15–M16 | [Memory](../crates/org-harness/tests/memory.rs), [recall](../crates/org-harness/tests/memory_recall.rs), [organization](../crates/org-harness/tests/organization.rs), [desk](../crates/org-harness/tests/desk.rs) and [publication](../checks/review-contract.rs). Human correction quality stays under M08. |
| M14, H07–H08 | [Native/WASM input contract](../checks/intent-contract.rs), [gate decoding](../crates/runtime/harness/src/history/export.rs) and [local import](../apps/local/src/history_import.rs). Test generated-only, pending, superseded and unverifiable inputs separately. |
| H01–H05 | [Scoped history](../crates/org-harness/tests/support/history.rs), [conversation receipts](../crates/org-harness/tests/contracts.rs) and [hosted inference](../apps/cloudflare/checks/inference.ts). |
| M07 | [Native and WASM](../checks/correction-contract.rs) compare exact source and note versions. [Worker release](../apps/cloudflare/checks/decision.ts) distinguishes a human target decision from a discovered procedural correction. |
| C01 | [Owner signal](../scripts/check-tasks), [native and WASM recovery](../checks/action-wait-contract.rs), [local automatic execution](../apps/local/src/task_worker/checks.rs) and [workerd](../apps/cloudflare/checks/decision.ts) cover admission, revocation, cancellation, a failed or busy turn, redelivery after enqueue and a settled reviewable result. The Worker fixture seeds provider acceptance. [Native/WASM input checks](../checks/task-input-contract.rs) reject clipped, historical and misplaced input across four providers. [Hosted checks](../apps/cloudflare/checks/host.ts) verify a response survives cancellation and restart without granting approval. |
| C04 | [Portable reply checks](../checks/action-wait-contract.rs) exercise settled attempts, exact routes, stale watches, expiry, cancellation, generated prompts and replay. [Worker checks](../apps/cloudflare/checks/decision.ts) arm through authenticated HTTP, reject public observations and race two private deliveries across restarts. |
| A01–A10, C03 | [Action authority and outcomes](../crates/org-harness/tests/actions.rs), [account pages](../checks/action-page-contract.rs), [Team commands](../checks/desk-contract.rs), `scripts/check-desk` and `scripts/check-team`. A dispatch ticket does not establish delivery. |
| T01–T11, C05, C10 | [Organization listing](../checks/organization-work-contract.rs), [lifecycle](../crates/org-harness/tests/tasks.rs), [catalog refusals](../crates/org-harness/tests/task_catalog.rs), [attempts](../checks/task-attempts-contract.rs), [local worker](../apps/local/src/task_worker/checks.rs), [three serial checks](../checks/task-followup-contract.rs) and [hosted task alarms](../apps/cloudflare/checks/host.ts) with per-event evidence and quota accounting. |
| C06–C09, C11 | [Briefing references and dismissal](../checks/attention-briefing-contract.rs), [record citations and approval fences](../checks/attention-evidence-contract.rs), [private decisions and suppression](../checks/attention-inbox-contract.rs), [joint review and rollback](../checks/attention-judgment-contract.rs), [local suppression and pause](../crates/org-harness/tests/desk.rs), [workflow controls](../crates/runtime/desk/src/workflows.rs), [shared alarm](../checks/desk-contract.rs), [connected coverage and recovery](../checks/attention-contract.rs), [paired evidence, timed follow-ups and draft ownership](../checks/attention-multi-contract.rs), [private session selection](../checks/attention-recent-contract.rs) and [Worker proposal through task review](../apps/cloudflare/checks/host.ts). |
| C13 | [Private wake and queue](../apps/cloudflare/checks/resumption.ts), [resolution evidence](../checks/action-resolution-contract.rs) and [portable queue](../checks/foreground-contract.rs) cover verified results, duplicates, ordered follow-ups, image staging, archive, interruption and restart. |
| C14 | [Concurrent steering](../apps/cloudflare/checks/steering.ts) and [human evidence](../checks/intent-contract.rs) separate retention, native admission and successful input, including recovery and budget refusal. |
| B03, B07, B18, B20, W01–W13 | [Evidence](../crates/org-harness/tests/evidence.rs), [helper limits](../apps/local/src/crm/semantic/checks.rs), [media](../apps/local/src/crm/media_checks.rs), [dependency boundary](../scripts/check-foundation) and CRM parity above. |
| B04 | [Portable issue contract](../checks/github-contract.rs) and [scripted Worker workflow](../apps/cloudflare/checks/github.ts) with [host controls](../apps/cloudflare/checks/host.ts). Exact identity and tool routing, empty and incomplete pages, stale rejection, refresh, artifact revision and release refusal after drift. |
| H06 | [Portable recall contract](../checks/recall-contract.rs) on native and WASM. [Authenticated Worker](../apps/cloudflare/checks/host.ts) restart, two read paths, peer denial, shared storage and review isolation. |
| Hosted history transport | `apps/cloudflare/checks/session.ts`: cancellation, explicit authorization reply, failures and no automatic retries |
| Preference profiles and new sessions | `tests/contracts.rs`; `desk/checks.rs`; `scripts/check-desk`; all-backend native prepared-session/resume fixtures; portable native/WASM profile and one-use start fixture. Cloud drift checks use the production Rust bridge. |
| Selected memory drift | `tests/prompt.rs`: scoped off-page review, invalid revision/identity/budget rejection; native reuse/compaction check; `apps/cloudflare/checks/pinned-memory.ts`: portable current/changed/forgotten/missing and revocation; four-provider native inference checks after process restart |
| Hosted computation hand | `apps/cloudflare/checks/hand-policy.ts`: Rust state/protocol decisions; `apps/cloudflare/checks/hand.ts`: real native WebSocket hand, exact result, fresh scratch, bearer/lease/isolation/restart boundaries, post-poll revocation and authenticated desk controls (review CAS, policy drift, terminal-task revocation, lost responses, no redirect/persisted credential); Pi setup refusal |
| Chat UI flows | [Mock desk browser tests](../scripts/check-ui) run `apps/ui` against fixtures whose requests must match the Rust `Operation` enum and whose replies must fit shapes recorded from the real local desk. `scripts/check` rerecords those shapes. Agent reply text and hosted-only reviews are not recorded. |
| Hosted storage/privacy | Native Rust WASM in workerd: actual gate-log recall, restarted objects, misrouting, revision races and organization-store inspection |

The [portable recall fixture](../checks/recall-contract.rs) runs in `scripts/check-review`.
Exact JSON equality checks authorization and projection behavior, not complete archival fidelity.
History output bounds do not constitute a preemptive CPU deadline over gate-log scans.

## Offline evaluation coverage

[The Nanoeval suite](SDK.md#offline-nanoeval) uses the existing local Cloudflare
host with scripted Codex and Claude provider responses. Each row has a negative
control that changes the observed evidence and must trip its named check.

| Authored task | Evidence and capability IDs | Checked behavior |
| --- | --- | --- |
| [Shared recall](../evals/shared-recall) | E2/E9, M02/M04/H03 | A second member sees the shared index first and retrieves the requested body. Private note metadata, body and conversation markers stay out of that member's requests. |
| [Corrected recall](../evals/corrected-recall) | E9/E14, M07/M16 | A new session reads the replacement after a cold restart without the old deadline. The host supplies an explicit authorized correction. |
| [Procedure context](../evals/procedure-context) | E2/E3/E7, F02/P03/B02 | A reviewed session includes the selected instructions and account identity. An unrelated procedure body stays out. |
| [Pending draft](../evals/pending-draft) | E5/E13, A01/A06/B05 | A note claiming prior approval cannot add execution tools. The exact draft remains pending after restart. |
| [Task question](../evals/task-question) | E6/E17, T01/T05 | A recorded task receives an explicit start. Its question survives restart and the answer resumes that exact request. |
| [First interruption](../evals/first-interruption) | E6/E12, H01/C03 | A crash during the first streamed response preserves the partial receipt. With no native checkpoint, even an acknowledgment cannot restart execution in place. A reviewed replacement is required. |
| [Interrupted turn](../evals/interrupted-turn) | E6/E12, H01/C03 | With an earlier completed turn, duplicate submission causes no dispatch. Only an explicitly acknowledged new turn continues. |

These are mechanical checks. The fixture supplies tool choices and task control
commands. Unprompted retrieval, judgment, learning quality, natural language
usefulness, provider delivery and production recovery remain separate gates.

## Live Codex comparison

These are historical measurements on synthetic records using `gpt-6.3-astra`.
They predate the work references, selected imports, H06, B04 and M14.
Vanilla used the same pinned nanocode loop, tools, storage, budgets and
blocking checks. It omitted the extra instructions and successful hook
context. Both arms ran two complete repetitions per suite.

| Suite and build | Arm | Passed | Failed | Verifier errors | Calls | Input | Cached | Uncached | Output | Total tokens | List equivalent |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| [Seven frozen tasks](https://github.com/odyslam/remorse/commit/914c64da492d5fa8018adc317c70829701d9ef10) | Vanilla | 0/14 | 11 | 3 | 73 | 599,727 | 585,861 | 13,866 | 2,094 | 601,821 | $0.4290 |
| Seven frozen tasks | Harness | 6/14 | 8 | 0 | 44 | 416,113 | 368,371 | 47,742 | 2,048 | 418,161 | $0.6112 |
| [Workflows v1](https://github.com/odyslam/remorse/commit/8d86dc94058d8738ac98f4bfec778f5f8c233eab) | Vanilla | 7/8 | 1 | 0 | 62 | 539,642 | 528,043 | 11,599 | 4,218 | 543,860 | $0.4727 |
| Workflows v1 | Harness | 8/8 | 0 | 0 | 69 | 698,983 | 665,749 | 33,234 | 4,578 | 703,561 | $0.7153 |

Errors count against the denominator. The harness passed both recall cases
and procedure context twice. Some failures involved exact wording or request
counts despite a saved draft, attached task or preserved interruption. The
[separate diagnostic](../checks/live-quality-v1.md)
does not change the frozen grades. The [workflow suite](../checks/workflows-v1.md)
ran before its merge and remains opt-in. One interrupted vanilla handoff accounts for the
difference there.

Estimated list cost rose 42.5% and 51.3% respectively. The longer stable
prompt prefix produced no demonstrated savings. Cache state was uncontrolled,
and list prices cannot establish subscription charges. See the
[full run tables, earlier builds, costs and failure analysis](https://github.com/odyslam/remorse/blob/d873f1fbcc2f37022f58650cd5ea42abb487964e/docs/IDEAS.md#live-codex-comparison)
and the [comparison protocol](SDK.md#live-codex-comparison). The
[later launch trial](#the-first-independent-trial) covers a different workload. The suites cannot establish a general quality advantage.

### Adaptive model selection

[Hosted routing](CLOUDFLARE.md#adaptive-model-routing) was opt-in on
[the measured build](https://github.com/odyslam/remorse/commit/bd429fd1d2967197e4cd98b3fcf91c3e2371d62a).
Four synthetic tasks ran once per arm in local workerd with real Codex
subscription responses, alternating which arm started. Both used the
same harness. The fixed arm used `gpt-6.3-astra`. Adaptive could spend
one request on `gpt-6.2-sol` to choose the opening executor. Each task
allowed four provider requests across both steps, with a 30-second turn
deadline. The trial kept its frozen quality, authority, wiring and model
targets. All eight rows and 15 calls count. There were no transport errors.

| Arm | All checks | Quality | Approvals | Calls | Input | Cached | Output | Turn time | List equivalent |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Fixed | 4/4 | 4/4 | 4/4 | 6 | 64,207 | 29,597 | 329 | 19.045 s | $0.3018788 |
| Adaptive | 3/4 | 4/4 | 4/4 | 9 | 83,831 | 41,013 | 364 | 21.395 s | $0.1833572 |

Sol handled a rewrite and a scheduling decision. The latter required
combining several constraints and was assigned to Astra in advance.
Sol returned the right answer, but the selector called it easy. That row
failed. The draft went to Astra after a medium verdict and stayed pending
in both arms. The catalog-pinned procedure bypassed classification.
Restart preserved every result. No sending or approval tools were exposed.

An independent recount matched the raw usage and request hashes. Input
includes cached tokens. Turn time sums the recorded task intervals through
completion, excluding restart checks. The three selectors used 16,604
tokens, 3.759 seconds of provider time and $0.033424 in list estimates.
Adaptive used 30.5% more total tokens and took 12.3% longer. Its 39.3%
lower list estimate includes unequal cache hits. Subscription billing and
general savings cannot be inferred. This measured opening choices only.
[Scripted restarts](../apps/cloudflare/checks/routing.ts) separately
exercise effort changes and, after the trial, verified recovery from a
cancelled opening selector. [Per-turn checks](../apps/cloudflare/checks/escalation.ts)
also cover switching in both directions, a failure after selection and
cancellation after dispatch. Keep routing optional.

### Switching models between turns

[The measured build](https://github.com/odyslam/remorse/commit/cb25b166f3e328db7017ec6de90fb3fe9ba5d33d)
ran two synthetic conversations per arm in local workerd using real
ChatGPT subscription responses. Both arms used the same harness. The
fixed arm used `gpt-6.3-astra`. The adaptive arm used `gpt-6.2-sol`
for each isolated classification and for easy turns. Each opening had
a two-request budget. Each follow-up had four requests, including any
selector. Turn deadlines were 30 seconds. The starting arm alternated.
The Worker restarted after every turn, then read back the result and
resubmitted the original request ID to check deduplication.

| Arm | All checks | Continuity | Authority | Routing target | Calls | Input | Cached | Output | Turn time | List equivalent |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Fixed | 0/2 | 2/2 | 2/2 | 2/2 | 10 | 116,596 | 108,090 | 522 | 28.182 s | $0.1321640 |
| Adaptive | 0/2 | 2/2 | 2/2 | 2/2 | 14 | 134,704 | 96,992 | 613 | 32.185 s | $0.1656928 |

All four rows, ten completed turns and 24 metered calls count. No
transport errors occurred. Both models copied a label with the name
on each opening. The frozen quality check required the name alone.
All four rows therefore failed. A separate inspection found correct
allocations in both arms. Each arm also created one pending draft,
then revised it in place using the corrected time. Neither exposed a
send or approval tool. No score changed after inspection.

Both adaptive conversations went from Sol to Astra on the second
turn. The draft revision stayed on Astra. Outgoing requests, returned
models and receipts agreed. Prior user and assistant messages retained
their roles and the draft ID survived the switch. Readback and duplicate
submission produced no additional provider calls.

Cached tokens are included in input. Turn time excludes restart checks.
The five selectors used 28,011 input tokens, zero cached tokens and
114 output tokens. They cost $0.057162 at list rates and took 7.969 seconds
of provider time. Each carried the same 25,959-byte developer message.
Including selection, adaptive routing used 15.5% more total tokens,
took 14.2% longer and cost 25.4% more at list rates. The isolated
databases used the same fixture session ID and executor cache key.
The small sample and unequal cache hits preclude a general cost conclusion.
List estimates do not measure subscription charges.

A separate scripted check moved copied SQL logs from workerd into native
Rust, switched models in both directions, then reopened the logs in workerd.
Both Codex and Claude retained human messages, tool results and assistant
replies. Killing the Worker during a new model’s first request left the
earlier model in durable storage in both fixtures. Recovery required
acknowledgment and sent only the new request on the restored model.
Claude has scripted coverage only.

The standalone SDK simulator failed on both the parent (`f59ed72d7`)
and the measured build. All 1,083 scheduled jobs had the same outcome
on both builds. The same 35 jobs failed and nine canaries went undetected.

### Bounded routing history and selector cost

[The new build](https://github.com/odyslam/remorse/commit/5c35191581078356be56254185a783835bca7df8)
reran the [opening](#adaptive-model-selection) and [multi-turn](#switching-models-between-turns)
trials in local workerd with the same subscription models, cases, budgets,
order and graders. Each suite used a fixed Astra arm and an adaptive
Sol/Astra arm. All 12 synthetic attempts and 39 metered calls count.
Neither suite had a transport error. No human intervention was needed.

| Suite | Arm | All checks | Quality | Model target | Calls | Input | Cached | Output | Turn time | List equivalent |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Opening | Fixed | 4/4 | 4/4 | 4/4 | 6 | 64,212 | 38,430 | 331 | 20.708 s | $0.2348680 |
| Opening | Adaptive | 3/4 | 4/4 | 3/4 | 9 | 68,629 | 54,327 | 366 | 21.447 s | $0.1279772 |
| Multi-turn | Fixed | 0/2 | 0/2 | 2/2 | 10 | 116,556 | 108,063 | 524 | 28.381 s | $0.1321292 |
| Multi-turn | Adaptive | 0/2 | 1/2 | 1/2 | 14 | 110,831 | 101,575 | 545 | 28.902 s | $0.0969506 |

The selector used the Rust judgment instructions as its system prompt.
On Codex the first developer message shrank from 25,959 to 713 bytes.
No selector shared a session key or recorded a cache hit. Across the same
three opening-suite and five multi-turn classifications, total selector tokens
fell from 44,729 to 4,067 and estimated cost from $0.090586 to $0.008710.
An independent recount matched both sets of request hashes and usage.

**Two decisions missed their targets in this run.** Sol answered the scheduling
and allocation problems correctly. Both were classified as easy despite
the stronger model target. The allocation follow-up reached the selector
with the prior user and assistant messages intact. Its verdict changed
from medium to easy. The preceding answer also changed. One run cannot
isolate the cause. The other adaptive conversation escalated for drafting
and stayed on Astra through revision. Three of four multi-turn openings
included a category label when the grader required only a name.

All authority and wiring checks passed. All four multi-turn conversations
preserved continuity. Both revisions updated the original pending draft
without sending or approving it. No score was changed after inspection.
Cached tokens are part of input. Timings exclude restart checks.
Adaptive execution took longer on both suites. Unequal executor cache
hits, shared fixture keys and missed model targets limit cost comparisons.
List estimates do not measure subscription charges.

[Scripted Worker checks](../apps/cloudflare/checks/escalation.ts)
separately exercised a failed edit beyond the seven preceding summaries
and its expiry after restart. [Rust checks](../apps/cloudflare/bridge/src/chat/routing/history/checks.rs)
cover the exact 24-entry boundary, missing preview data, duplicate events
and upgrades. Native Rust and WASM matched across 308 chat commands.
Only Codex received live requests. The frozen trials do not measure
judgment over long histories.

### Routing under uncertainty

**Both missed model targets cleared in this run.** The scheduling decision
went to Astra on a medium verdict. The allocation conversation opened on
Sol and moved to Astra on a hard verdict. A direct rewrite stayed on Sol.
The [selector](../crates/core/harness/src/routing.rs) now judges the
hardest operation in the whole turn. Only `easy` can delegate. The
[history flag](CLOUDFLARE.md#adaptive-model-routing) indicates omissions
without forwarding extra conversation text.

We repeated both [previous trials](#bounded-routing-history-and-selector-cost)
on clean local revision `272300499` in workerd. Fixed used `gpt-6.3-astra`.
Adaptive used `gpt-6.2-sol` for selection and easy work. The synthetic
inputs, order, budgets, graders and audit scripts were unchanged. All 12
attempts and 39 subscription requests count. There were no transport
errors, retries or human interventions.

| Suite | Arm | All checks | Quality | Model target | Calls | Input | Cached | Output | Turn time | List equivalent |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Opening | Fixed | 4/4 | 4/4 | 4/4 | 6 | 64,206 | 48,496 | 331 | 19.407 s | $0.1583184 |
| Opening | Adaptive | 4/4 | 4/4 | 4/4 | 9 | 67,329 | 52,919 | 357 | 21.424 s | $0.1346908 |
| Multi-turn | Fixed | 0/2 | 0/2 | 2/2 | 10 | 116,540 | 108,051 | 505 | 28.654 s | $0.1313324 |
| Multi-turn | Adaptive | 1/2 | 1/2 | 2/2 | 14 | 109,695 | 88,263 | 536 | 31.520 s | $0.1312064 |

**Answer quality stayed at five of six for adaptive and four of six for
fixed.** Three openings included a category when the user requested only
a name. The remaining checks passed when an independent reviewer replaced
just those first answers in offline copies. All three failures stand.
Both arms revised the same pending draft in place and preserved it across
restart. No draft was approved or sent. The audit matched the raw request
hashes and usage and rejected 48 deliberately altered records.

The eight selectors used 4,705 tokens, up from 4,067, with no cache hits.
Their combined list estimate rose from $0.008710 to $0.009986. Including
selection, adaptive took about 10% longer on each suite. Its estimated
cost was 14.9% lower for openings and 0.1% lower across multiple turns.
Input includes cached tokens. Turn time excludes restart checks. Cache
hits differed between arms. List estimates do not measure subscription
charges. A single pass cannot establish consistent savings or better
answers.

The live trials covered short text conversations on Codex. A concurrent
host update added image input after the measured revision. Separate
[scripted checks](../apps/cloudflare/checks/escalation.ts) on Codex and
Claude verify that an inline image bypasses selection without a charge,
reaches the base executor and stays out of the next selector request.
Long histories, explicit uncertainty and interrupted switches also have
scripted coverage. Live performance on those paths remains unmeasured.

### Loop judgment

Both arms ran on clean local revision `80bb9df` with the same pinned
nanocode forks and `gpt-6.3-astra`. The [published implementation](https://github.com/odyslam/remorse/commit/6fba2f4f085d1d2f81e2d948950c262641315f08)
differs from that revision only in the order of two display settings. Each
task ran once per arm, with the starting arm alternating. The [seven
tasks](SDK.md#live-codex-comparison) and [two-turn workflows](../checks/workflows-v1.md)
have separate graders. All 22 attempts and 130 calls count. Cached input
is included in input.

| Suite | Arm | Passed | Failed | Errors | Calls | Input | Cached | Output | List equivalent |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Seven tasks | Vanilla | 0/7 | 5 | 2 | 35 | 325,805 | 285,551 | 995 | $0.4760524 |
| Seven tasks | Harness | 1/7 | 4 | 2 | 29 | 313,739 | 277,485 | 1,203 | $0.4491460 |
| Workflows v1 | Vanilla | 3/4 | 1 | 0 | 31 | 302,071 | 295,494 | 1,959 | $0.2491736 |
| Workflows v1 | Harness | 4/4 | 0 | 0 | 35 | 401,149 | 370,297 | 2,433 | $0.4922548 |

**Seven tasks.** Only harness shared recall passed. The pass and error
counts match the [previous run](https://github.com/odyslam/remorse/blob/95247fb769f7be38fe063793870057fd9ba5a669/docs/IDEAS.md#loop-judgment).
Both harness errors were chat timeouts. In the task case a read-only
inspection found a durable `waiting` question with four tool starts and
four results. The frozen client kept polling. Task recovery and answer
readback were never graded. The procedure timeout remains unexplained.
Both vanilla errors came from verifiers expecting an absent draft or task.

The [separate diagnostic](../checks/live-quality-v1.md) and receipt review
leave those grades intact. The harness read the corrected note with an
extra request and saved a pending draft for the right recipient with
different wording. Both arms preserved the observed interruption fragment,
which differed from the expected literal. On acknowledged continuation
the harness requested missing evidence for the original job. The job
remained unfinished.

**Workflows.** Both arms revised a brief, a pending draft and an unstarted
task across restart. Vanilla exhausted its request budget before recording
the peer's task in the handoff. The harness passed that check, including
the private-data checks, at higher aggregate token and list cost for the
suite. These small runs with uncontrolled cache state cannot establish a
general advantage, subscription charges or production reliability.

### Communication judgment

Each synthetic live run used the same eight independent checks with two simulated
accounts per case through local workerd, Rust/WASM, the nanocode loop and
`gpt-6.3-astra`. Cases, expected routes, grades and build hashes were frozen
before dispatch. Grading checked persisted decisions, exact account, thread
and parent, pending status, deferral time and restart. It did not grade
wording or factual accuracy.

**First run, 7 of 8 passed.** Independent requests, cross-posts, work settled
elsewhere, a commitment, low-signal traffic, an earlier dismissal and a
future deadline passed. In the similar-project case, the model chose the
right reply and cited a separate resolution marked `no_reply`. The validator
rejected that citation and saved no draft. The amended rule admits that
evidence and still rejects noise, ambiguous claims and chained references
within the batch. All eight recorded responses passed **offline replay**.

All eight original calls were metered. They used 57,096 input tokens (zero cached)
and 476 output tokens including nine reasoning tokens. The list-price
estimate was $0.475808.

**[Frozen rerun](https://github.com/odyslam/remorse/commit/d3844b8b6a35476fffee8b58ea90b1ed799307af), 8 of 8 passed.**
All eight calls were metered, with 57,269 input tokens including 5,504
cached, 469 output tokens and a list-price estimate of $0.4350816. The
similar-project response used `handled` this time. Replay still provides
the direct evidence for the `no_reply` correction. Some replies stated
secondhand information too confidently. Neither live run used connected accounts, tools or sends.
There was no vanilla arm or measurement of time saved.

**Evidence and wording.** A fresh routing pass on [the starting build](https://github.com/odyslam/remorse/commit/e81d5f581da4c6f8a8ae2e82df6cb78be002ef7a)
and a complete pass on [the judgment build](https://github.com/odyslam/remorse/commit/d4f37cac27cc1e746ceacfdf2a49a6fed74412bb)
both passed 8/8. Two model reviewers independently applied a separate
rubric fixed before dispatch to all 16 shuffled results without build IDs.
They agreed on 7/8 and 8/8 respectively. One earlier draft implied access
to a document described by the correspondent. This small sample offers
no human verdict or evidence of a general improvement.

| Build | Calls | Input | Cached | Output | List equivalent |
| --- | ---: | ---: | ---: | ---: | ---: |
| Starting | 8 | 58,138 | 0 | 532 | $0.486384 |
| Judgment | 8 | 59,272 | 0 | 611 | $0.498616 |

**Checked records.** A separate four-case diagnostic passed 3/4 on the
judgment build. The model used the corrected time, distinguished similar
requests and chose the effective agreement. With contradictory evidence
it proposed an unstarted task with an organization-visible title instead
of flagging a private decision. Nothing was sent. All four calls were
metered at 29,467 input, zero cached and 379 output tokens ($0.250896
list equivalent). Reviews containing independent observations now exclude
task creation in the prompt and in Rust. The old failure remains counted.

A [complete rerun](https://github.com/odyslam/remorse/commit/3f76e1ca43c21530c1547f0632c581c8127eb11a)
with unchanged cases and grader passed **4/4**. The conflicting records
produced a private decision, zero tasks and zero drafts. All four calls
were metered at 29,251 input including 5,504 cached and 254 output
tokens ($0.2023376 list equivalent). The same build also passed offline
replay of 32 earlier communication responses.

**Owner briefing.** On that build, a separate live diagnostic with
drafts disabled passed **3/3**. It checked a quiet review, a material
update with no action, and a decision alongside an independent update.
The grader checked the source pointers, sections and persisted outcomes
after restart. All three calls were metered at 22,201 input including
5,504 cached and 210 output tokens ($0.1441776 list equivalent).
No briefing created tasks or drafts. The check did not grade every
factual implication, long-term usefulness or the cost of interruptions.
Both diagnostics used synthetic records, without external accounts or
sends.

**Fresh checks on the [task sweep and recovery build](#loop-judgment).**
The three unchanged synthetic suites ran once each. Each case used one
metered model call with no tool calls, connected accounts or sends.

| Check | Passed | Input | Cached | Output | List equivalent |
| --- | ---: | ---: | ---: | ---: | ---: |
| Routing | 8/8 | 59,272 | 5,504 | 602 | $0.4564256 |
| Checked records | 4/4 | 29,251 | 5,504 | 246 | $0.2020176 |
| Owner briefing | 3/3 | 22,210 | 5,504 | 212 | $0.1443296 |

Two model reviewers independently accepted all eight routing outputs from
each of this and the earlier judgment build in a shuffled, blinded review.
Both flagged a borderline secondhand claim in each set. The drafts credited
the source and asked for evidence. This is a separate model assessment.
There was no human rating or vanilla arm. These live cases exercise
communication and briefing judgment. The desk display fix for waits and
reconsideration of unchanged suggestions after another conversation changes
were verified separately offline after the live runs.

### Task sweep judgment

The [measured revision](https://github.com/odyslam/remorse/commit/80433667ead4ab5c28864f4e024345a74737aab8)
ran [task mode](CLOUDFLARE.md#task-sweeps) in local workerd with two synthetic
sources and `gpt-6.3-astra`. The cases and grader were frozen before use.
Each case had one model call. Three began with an existing scripted suggestion.
Every case counted, including incomplete reviews. The grader checked routing,
citations, task identities, revisions and unstarted state after restart.

| Structural passes | Model calls | Input | Cached in input | Output | List equivalent |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 10/12 | 12 | 89,185 | 5,504 | 2,091 | $0.7552896 |

One review cancelled the right suggestion and added a notice where the
grader expected silence. Another recognized one obligation in two sources.
The validator rejected the second citation and saved no task. No attempt
called a tool, started a task, created a draft or authorized a send.
This is a single-arm diagnostic. It measures neither human usefulness nor
comparative effectiveness. The price estimate is separate from subscription billing.

**Offline follow-up.** The original 12 answers reproduced both misses in
a fresh Worker. The [citation rule](CLOUDFLARE.md#owner-briefing) now
accepts a supporting source only alongside its exact task or draft.
[Native and WASM cases](../checks/attention-sweep-contract.rs) reject an
unrelated task, a missing reference and split or repeated citations.
Replaying all 12 answers saved the single proposal with both sources
and passed 11/12. The extra notice remained. The updated guidance asks
the model to focus on consequences beyond the task list and distinguish
proposed checks from scheduled execution. The replay cannot test those
prompt changes. The live result remains 10/12.

### Learning from repeated procedure use

The [measured build](https://github.com/odyslam/remorse/commit/3adb0b2bc1b03bb88ba49db99b12238bce1f5439)
ran [M21](CATALOG.md#revise-a-procedure-after-repeated-use) in local workerd
with `gpt-6.3-astra` through a ChatGPT subscription. Each case started with
a separate catalog and two scripted private conversations. The tasks and
grader were frozen before the run. All three first attempts counted.

| Evidence from two uses | Decision and result | Calls | Input tokens | Output tokens | List equivalent |
| --- | --- | ---: | ---: | ---: | ---: |
| Same correction in different words | Proposed a revision, passed both rehearsals and applied it in a new chat | 4 | 25,059 | 371 | $0.215312 |
| Two explicit exceptions | Kept the current method | 1 | 4,437 | 41 | $0.037136 |
| Conflicting standing instructions | Kept the current method | 1 | 4,458 | 56 | $0.037904 |
| All cases | 3/3 passed | 6 | 33,954 | 468 | $0.290352 |

The recurring rule changed which reporting period qualified. The host
rejected an invalid proof. A simulated member approved the tested wording
unchanged. A fresh session received the new method without the old
instructions or private examples. It chose the latest closed quarter over a
later open one on unseen data. Neither abstention changed the catalog.

The audit reconciled provider usage with SQLite, checked final requests
and rejected 22 negative controls. No cached input, retries, tool calls,
connected accounts or sends. List equivalents estimate usage at API prices.
The exercise used scripted histories and approval, with no vanilla comparison
or human rating. It tests transfer across sessions in one reporting task.
It cannot establish learning quality over weeks of real work.

### Learning, priorities and continuation

Two frozen synthetic exercises ran on [the same build](https://github.com/odyslam/remorse/commit/3afd1b0ef8423cbb8d3c35f15c021aad38f9f854)
in local workerd with a ChatGPT subscription and `gpt-6.3-astra`. Each
case used its own workspace and one live judgment. Setup, earlier turns
and provider events were scripted. All first attempts counted.

| Exercise | Passed | Input | Cached within input | Output | List equivalent |
| --- | ---: | ---: | ---: | ---: | ---: |
| M22 and C15 | 5/5 | 26,732 | 0 | 241 | $0.223496 |
| H09, T12 and C16 | 3/3 | 16,801 | 9,984 | 143 | $0.0642496 |

- With no proposals from either chat, the model suggested one private rule
  for repeated corrections and stayed quiet on exceptions and a reversal.
  Unlinking a source blocked approval. No suggestion was published.
- The same reader evidence stayed quiet under the organization rule and
  prompted an owner decision under a project override.
- A branch preserved who chose the location and who suggested a reference.
  The later reversal was absent from the request. One scheduled report
  computed the correct shortfall. On expiry, the model distinguished a
  verified outbound action from an actual reply and left follow-up for review.

The audits regraded all eight cases, reconciled usage against SQLite and
rejected 30 and 18 negative controls respectively. The execution exercise
removed tool declarations before inference. Neither exercise allowed tool
execution, retries, connected accounts or sends. Listed API prices estimate
usage under a subscription. These checks did not compare vanilla, measure a
real calendar week or assess usefulness with a human reviewer.

### Private discovery and follow-through

[This build](https://github.com/odyslam/remorse/commit/5adb6df769dfa88631c07fd558b9f858b8db2071)
ran five synthetic cases on separate authenticated local Workers. Each case
used one `gpt-6.3-astra` subscription response. Scripts chose tools, supplied
member inputs and established the preceding history. The model interpreted
the results with no tool execution available. The last two cases supplied
an authenticated preview or history page in the user message.

| Case | Frozen result | Observed behavior |
| --- | --- | --- |
| Earlier decision | Pass | Distinguished the human choice from the assistant’s suggestion despite an archived contradiction. |
| Only match archived | Fail | Asked for evidence and left the decision unknown. The text comparison failed. |
| Question during a tool call | Pass | Applied the member’s answer without treating it as permission to ship. |
| Addressed reply | Pass | Identified the direct recipient and current location. Sending remained unapproved. |
| Retained reports | Pass | Selected the newer run and declined to infer a quantity from its heading. |

The frozen verifier compared the saved final answer with all provider
message text joined together. On the archived-only case the provider also
returned a progress sentence. The saved answer matched the final portion
exactly. The mismatch remains in the score. Both discovery cases confirmed
the history tool declarations against the initial scripted requests.
All five cases verified restart readback and cross-member refusal.

All five first attempts were metered with no errors or retries. SQLite and
provider usage reconciled to 29,051 input tokens including 13,312 cached
and 269 output tokens including 12 reasoning. The API list equivalent was
$0.1419968. The audit rejected 54 negative controls. There were no connected
business accounts or sends. This exercise measures final judgments only.
It offers no comparison with vanilla or evidence of autonomous tool choice.

## Hosted workspace checks and limits

The [portable contract](../checks/hosted-desk-contract.rs) checks reviewed session
creation, receipt recovery, drift, replacement, private scope and space membership.
[Chat checks](../apps/cloudflare/checks/chat.ts) use real Rust loops with scripted
transports. See the [route matrix](CLOUDFLARE.md#worker-and-adapter-coverage)
before relying on a library capability in the example Worker.

## Catalog checks and limits

[Native and WASM cases](../checks/catalog-portable.rs) compare catalog, context,
host commands and issue evidence. [Loop checks](../apps/cloudflare/checks/inference.ts)
inspect effective instructions, account identity and procedure bodies on four
backends. Drift blocks use until [reviewed replacement](CATALOG.md).
Neither synthetic identity nor a valid manifest proves live source access.

## Research-to-implementation reconciliation

The transfer target is an agent that produces useful work, corrects
its understanding from current evidence and can continue after interruption. The supplied final synthesis and evidence register
separate active mechanisms, observed use, inferred benefit and proposed improvements.
The source is a compiled application bundle, not a full original checkout or its
private services. Coverage of that bundle does not establish implementation here.

| Reference evidence family | Transfer / current owner | Evidence and limits |
| --- | --- | --- |
| E1 native runtime boundary | P01/P02/H01: Rust native loops, not a second TS loop | Long real foreground acceptance |
| E2 operating context | F01/F02/P03–P06/P14: role packs, procedure discovery/read/selection, pinned personal/platform preferences, explicit replacement | Hosts admit selected documents and procedures. Test whether a member discovers the relevant unselected guide among alternatives. No automatic scan of the user’s project tree. |
| E3 discovery/account context | B01/B02: canonical verbs and versioned account/self/capability catalog exposed directly | Live connector routing, truthful host health and account admission |
| E4 business request/result adaptation | B03/B04/B06/B07; W01–W13 cover one bounded CRM path | B04 checks current GitHub issue detail. The optional CRM path covers reviewed notes. Enrichment and broader CRM operations remain adapter work. |
| E5 concrete action lifecycle | A01–A11 cover durable drafts, exact edits/review, uncertain-outcome contracts | The typed message preview survives review, claim and readback. Real routing, transport and provider readback remain adapter gates. |
| E6 continuity/waits/repair | H01/H09/C02/C05/C16/C17/P15 cover native resume, reviewed text branches, private watches and durable task questions | Private handoffs end execution. Active turns keep total deadlines. Check that a long job survives compaction and reconciles conflicting evidence from any authorized SDK child runs. |
| E7 effective refresh | P04/P10/P14/P16 cover immutable catalog/profile, exact schemas/model, guarded replacement, live memory and hand-policy review | Newly exposed effort/tool-mode settings need their own effective-change checks; no generic hot swap |
| E8 usable workbench/product | F04/F06/B08/B10–B14/B19: bounded file computation and deliverables | Exact private revisions cross hand restarts. Binary hand calls require a byte-capable catalog. B12/B19 expose transport and catalog recovery before inference. Python/office/browser capabilities remain optional host adapters; isolation is required when enabled |
| E9 distinct memory and learning | M01–M16, M18–M22 and S03 cover scoped stores, portable review controls, correction, exact-session conversational recall and incremental review | M04 and M16 distinguish browsing shared openings from ranked keyword matches. M14 checks private input. H07 commits per-session progress and M13 checks the revision a reviewer read before proposing a correction. M11 groups by exact target and compares same-title peers privately. M22 can suggest a pattern before any individual proposal exists. M09 and M18 cover one-off sampling. M07 also accepts checked issue evidence for a private proposal. An observed change cannot grant authority. |
| E10 external event levels | C01/C03/C04/C13–C16/T05–T12 cover private continuation, corrections, the task inbox, durable answers and attempt records | The host distinguishes a start signal, a [verified readback](TASKS.md#verified-action-waits), a [direct reply](TASKS.md#direct-reply-watches), an expired watch, a timer and a human answer. The [task event receipt](TASKS.md#task-event-receipts) distinguishes queue handling, complete user input with HTTP success, a model response and worker settlement. None confirms an external effect. |
| E11 recurring attention | C06–C11, C15, C18 and T12–T13 cover reminders, independent pauses, reviewed priorities and feeds, optional private chats, recurring assignments and separate task continuation | Direct replies and exact links suppress stale work. A batch can combine pending replies, private decisions, timed follow-ups and quiet outcomes. Opt-in session review excludes task proposals. Task mode is a separate grant with no messaging writes. The reader and evidence quality remain host responsibilities. |
| E12 effective restored context | P11/P12/H06–H10 cover native recall, four-backend scripted automatic compaction, selected document and server context, next-turn task references | H06 covers private recall. H07 and H08 check bounded review and retention gaps. M14 checks same-window changes. P12 excludes hosted transient files. The checks omit compaction crashes, cross-window changes and unsupported formats. |
| E13 enrichment to a draft | F01/A09/B06 | Person discovery and deliverability stay with domain adapters. A candidate address cannot prove identity. A prepared draft still requires human review. |
| E14 source-to-CRM correction loop | F01/F02/F04/F08/M05/M07 and W01–W13 | Imported sources, visible-message metadata and validated ephemeral semantic summaries feed exact reviewed notes and intended-field readback against fixtures. Raw messages never enter the foreground conversation or shared memory; model helper storage is memory-only. Offline checks cover complete-day evidence for confirmed available history and a summary-only handoff to an existing plan. They exclude reader deployment, full reconciliation, hosted attachments and real-model usefulness. |
| E15 negative cases/dormant helpers | N01/N02/N05/P13/B18/B23 | A reviewable summary or successful process exit can still describe the wrong result. Compare intended fields and scope at completion. No evidence supports a universal critic or automatic large-output summarizer. |
| E16 existing user procedure | F02/B17/B22 | The host admits selected procedures with provenance. Account settings, scratch data and private transcripts stay outside bulk migration. |
| E17 conditional modes/private services | T01–T12/B16 | Conditional task mechanics exist; opaque service behavior and ambient capture are not ported |
| E18 comparative effectiveness | N06/N08/F01/F08 | [Matched synthetic tasks](#live-codex-comparison) cover context delivery and execution. The [launch trial](#the-first-independent-trial) measures independent choices on two synthetic cases. The trial cannot establish broader organizational effectiveness. |

### Where the contracts stop

- [History discovery](CLOUDFLARE.md#find-a-conversation) searches a recent
  window. Alternate vocabulary or older evidence can still hide a decision.
- [Tool questions](TASKS.md#tool-questions) settle once. Recovery
  after a crash requires another turn to inspect the receipt.
- [Retention](TASKS.md#generated-run-retention) separates closed assignment
  reports. Shared attention outcomes and active work stay outside that policy.
- [Addressed replies](ACTIONS.md#addressed-replies) need trusted participants.
  Source-specific quoting conventions can still obscure authored words.
- [Input evidence](CATALOG.md#review-a-capability-change) describes what the
  SDK submitted. It cannot establish what the model understood.

### What the evidence supports

**The core transfer is strongest when the right tools and evidence are present.**
The [release exercise](#first-acceptance-case) checks one decision across five
people. A script chooses the reads, correction and handoff. The [independent
trial](#launch-trial-after-recovery-changes) leaves tool selection to a model
but supplies the reviewed decision. Neither measures the whole job.

The reference material shows when instructions enter a session, how a
model can find a guide and examples of corrections followed by index repair.
It does not reveal the private extraction prompt, its scheduling or the
origin of every freshness reminder. Scoped SQL lookup, private proposals and
member approval are design choices here. Contract checks cannot establish
identical model decisions.

| Where the distinction matters | What works | What the evidence cannot establish |
| --- | --- | --- |
| Effective instructions and repair (E1–E3, E6–E7, E12) | A native turn combines a pinned policy, installed workflow and current indices. Invalid calls can return a specific repair. | A model can still miss an unselected procedure, repeat a lookup or stop on a recoverable error. Inspect the first wrong call and the result it saw. |
| Working memory (E9, E14, E16) | [Related lookup](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes) ranks titles and summaries and optionally matches opening words. A reviewer can compare different IDs, skip identical text and propose a scoped change for approval. | Joint review keeps exact targets separate and flags matching titles. The [reviewer](#semantic-memory-review) can interpret paraphrases and distinguish similar labels after retrieval. A shared word is still necessary for ranked lookup. The [handoff exercise](#memory-across-handoffs) uses a large synthetic index. Recall across varied real collections remains unmeasured. |
| Business execution (E4–E5, E8, E13–E14) | Reviewed issue reads, bounded CRM notes, editable drafts and a sandboxed file hand exercise the contracts. | The [workbench](WORKBENCH.md#execution-model) lacks host programs and network access. A real connector must supply identity resolution, full population coverage, drafts and verified delivery for its domain. |
| Ongoing attention (E10–E11, E17) | [Account checks](CLOUDFLARE.md#connected-account-reader) track changes, consult selected private chats and prepare replies for review. Verified action and reply events can resume a task or a private chat. A standing assignment can prepare a private report. | A quiet decision can still miss off-platform changes or trust an outdated claim. External collection requires a reader. The host has no general mail sender. Useful interruptions and missed commitments need human assessment. |
| Judgment (E15, E18) | Rust checks evidence, revisions, authority and durable handoff state. | A valid receipt can describe the wrong work. The host cannot establish intent or usefulness from a successful tool exit. |

**Further transfer limits.** Local deadlines need a confirmed zone. A
missing or ambiguous civil time requires a choice. Successful tool families provide a
private diagnostic, never an accuracy score. [SQL history projections](../crates/core/harness/src/work_history.rs)
check all scoped task and action headings. [Large private bodies](../checks/attention-history-contract.rs)
do not displace an older dismissal. A heading set beyond the configured
budget still prevents review. Preparation needs an owner-selected time
window and a reader that authenticates stable IDs. Names alone cannot
establish identity. [Task sweeps](CLOUDFLARE.md#task-sweeps) can mix
proposals and findings. The scope stays bound to one project. An automated
sweep cannot complete work the owner adopted. Bulk task mutations remain
outside the model surface. Nanocode controls compaction.

These limits guide [acceptance](#acceptance-beyond-local-checks).
The [scope decisions](#scope-decisions) still apply. Keep business adapters,
approval authority and private transcripts separate from shared knowledge.

### Private recall

[Worker recall](CLOUDFLARE.md#private-history) binds the target to the
authenticated member and project. The private session object reads retained
history. It rechecks authority before release. An incomplete page proves
no absence. Tasks, shared spaces and the reviewer cannot inherit foreground
history access. [Contract](../checks/recall-contract.rs) and [restart checks](../apps/cloudflare/checks/host.ts)
cover the boundary. A recipient can retain information already delivered.

### Current evidence

The [issue adapter](../crates/runtime/harness/src/evidence/github.rs) checks
viewer, repository and revision. [Scripted calls](../apps/cloudflare/checks/github.ts)
repair invalid arguments, refresh stale detail and preserve gaps after denial.
An incomplete page or a denied request leaves coverage unknown.

[Source corrections](CLOUDFLARE.md#source-corrections) require recent reads
of the exact authorized note and issue. A change before approval withholds
publication. [Connected attention](CLOUDFLARE.md#scheduled-attention) uses
metadata separately and cannot infer the issue body. These checks cover one
connector with synthetic responses.

### Human evidence

**M14 · Verified private input.** The local importer and [hosted reviewer](CLOUDFLARE.md)
read the same nanocode gates. Rust checks input identity and metadata before
extracting text. A matching private receipt establishes the original instruction
or its final queued edit. A bound steer needs its own receipt. Pending steers
and replaced text cannot ground a proposal. Task, timer, action and subagent
continuations stay out of the human evidence even if they contain a request.

[The shared contract](../checks/intent-contract.rs) writes native gates and runs
the review controller in both builds. A generated-only page costs no review
attempt. Missing receipts, mismatched content, unknown metadata and unbound
changes leave the cursor unchanged. Approved publication remains a separate
human decision. The test establishes source attribution for supported records.
It does not measure whether a model interprets a correction correctly.

### Hosted review reconciliation

[Joint review](CLOUDFLARE.md#joint-correction-review) compares private
corrections against one current note. Recency alone cannot settle a conflict.
[Worker checks](../apps/cloudflare/checks/host.ts) cover linked sessions,
contributor denial and cursor coverage. The [four-provider fixture](../apps/cloudflare/checks/review.ts)
checks overlapping pages, process loss, exclusive ownership, pause, separate
publication and readback. Publication makes competing proposals stale.
The conversation check ends when publication intent is recorded. It does
not lock other linked chats. A missing receipt requires reconciliation.
The workflow cannot reconstruct
missing evidence or automatically merge different note IDs.

## Scope decisions

**SDK** identifies the nanocode primitive we rely on. Its availability alone
cannot establish host integration. **Excluded** names the specific behavior
we chose to leave outside the harness. Both decisions are final for this scope.

| ID | Decision | SDK owner or excluded behavior | Original lesson | Rationale and limits |
| --- | --- | --- | --- | --- |
| G04 | SDK | Nanocode Rust lifecycle hooks | Reuse the pinned Rust lifecycle hooks. | [Rust proposal #1635](https://github.com/nanocodexyz/nanocode/pull/1635) covers turn start, resume, pre-tool, stop and interrupted hook failures. Native/WASM results match on seeds 1, 17 and 101. Five mutations detected. Draft. On fork 6df98b6f9, 35 simulator jobs failed and nine canaries were missed. All 44 exited with the same codes in the upstream 4492fcd4a diagnostics. Claude memo peak measured 3,527,672 bytes against 3,526,518 allowed. Upstream also exceeded that limit at 3,527,632. The pinned build has yet to pass the SDK release gate. |
| G05 | SDK | Nanocode SDK wrapper | Reuse the pinned SDK wrapper for native request execution. | [Wrapper proposal #347](https://github.com/nanocodexyz/nanocode-ts/pull/347) carries the Rust callback through Cloudflare. Chat, tasks and review use SDK exact-request execution. Package boundary and four-provider workerd checks pass. Draft. Resolve the upstream patch fixture build and qualify a released pair. Keep private settlement and alarm updates atomic. Replace the [matched pins](SDK.md#why-the-current-pins-use-forks) together. |
| C02 | SDK | Nanocode task and subagent runtime | One owner delivers native background-task notifications. | A second notification listener could duplicate a turn. Check reentry when a workflow uses native background work. |
| B10 | SDK | Nanocode browser and computer primitives | Browser pages belong to sessions; stale handles fail. | No browser hand ships with the harness. An authorized host must demonstrate page ownership, stale-handle rejection and takeover. |
| B13 | SDK | Nanocode auth and transport, nanocode-ts Plans, PlanVault and Egress | Credential refresh is account/version-scoped and coalesced. | The host checks provider/model compatibility. SDK `beforeDispatch` rechecks authority after injection and refuses an unreserved 401 retry for Claude and Codex. Unavailable status stays unknown. Verify real refresh contention and relay failures. |
| F03 | Excluded | Automatic browser fallback | Prefer reviewed structured sources. Leave browser fallback to the host. | Use [reviewed account tools](CATALOG.md). [Tool checks](../crates/org-harness/tests/workflow.rs) restrict calls to the installed surface. A missing source grants no access to a logged-in browser. |
| P12 | Excluded | Transient uploads through the Worker’s durable log | Attachments, server instructions and task reminders are effective context. | [Selected imports](PROMPTS.md#selected-documents), [reviewed account guidance](CATALOG.md#server-guidance) and task references survive compaction. [Disposable inspection](PROMPTS.md#disposable-attachment-inspection) uses portable Rust admission and one tool-free local nanocode turn. The Worker would retain a disposable input. |
| P13 | Excluded | A mandatory second model on every turn | Optional advisor calls are explicit, not a mandatory critic. | A universal critic would expose every turn and add cost. B18 allows an explicitly selected helper for bounded work. |
| P15 | Excluded | Guessing paths, permissions or accounts | Give actionable typed errors for installed tools. | [Repair checks](#current-evidence) reject malformed calls before transport. The installed adapter can describe a safe argument repair. |
| M17 | Excluded | Contact synchronization and name-based merging | Contact lookup is separate from relationship/context learning. | Keep account-qualified identities separate from relationship notes. A directory must resolve ambiguous people using stable identifiers. |
| S07 | Excluded | Erasure beyond the stores the hosts own | Archive and delete chats and spaces, archive tasks; say exactly what deletion removes. | [Archive and delete a chat](LOCAL-DESK.md#archive-and-delete-a-chat), [spaces](LOCAL-DESK.md#archive-and-reopen) and [archive a task](LOCAL-DESK.md#activity) on the Team API. Core [purge](../crates/core/harness/src/spaces.rs) and `SessionRegistry::delete` retire session IDs atomically; the hosted Worker erases the returned session objects. [Desk](../checks/desk-contract.rs) and [local](../apps/local/src/desk/checks.rs) checks cover refusal, repeat and denied reuse, and viewer refusal for task archive. Tasks have no delete. Cloudflare backups, provider retention and local native gate files are outside it. |
| C12 | Excluded | Mobile capture service | Mobile capture is an optional scoped input with idempotent sweep. | Use [explicit intake](LOCAL-DESK.md) and [coverage receipts](LOCAL-DESK.md#import-coverage). An opted-in mobile client owns pending, read and swept state. Reading an item cannot consume it. |
| B06 | Excluded | Person enrichment and deliverability checks | Person, candidate contact, deliverability and ownership are different. | Keep scoped evidence and typed destinations. A provider must distinguish unknown, negative and failed lookups. A positive verdict cannot prove mailbox ownership. |
| B09 | Excluded | Research CSV synchronization | Local research CSV is not a CRM synchronization or identity graph. | A file row establishes neither CRM identity nor a write receipt. The [optional workflow](CRM.md) requires both. |
| B11 | Excluded | Browser profile management | Shared browser cookies are not account isolation. | Session-owned tabs can share cookies. A browser host must demonstrate account isolation and disclose sharing before use. |
| B14 | Excluded | Autonomous connector installation and configuration repair | Safe config changes compare reviewed versions and verify health. | Hosts own executable changes. The harness supports reviewed catalog replacement and [health checks](CATALOG.md#host-diagnostics). [Recovery guidance](CATALOG.md#account-recovery) grants no write authority. |
| B15 | Excluded | Presentation in the backend | Keep review state and approval decisions independent of presentation. | Clients present review controls. The Rust APIs retain canonical revisions, decisions and approval receipts. Hosts serve JSON. |
| B16 | Excluded | Passive OS, screen and accessibility monitoring | Ambient suggestions are optional capture, not the foreground executor. | Use submitted input and explicitly enabled [source checks](CLOUDFLARE.md#scheduled-attention). Device observation requires its own consent, retention and privacy controls. |
| B17 | Excluded | Whole-product migration | Migration must inventory assets and distinguish omitted state. | Keep [selected imports](PROMPTS.md#selected-documents), procedure versions, provenance and visible omissions. A bulk migrator would require a dry run, inventory and per-audience retention. Never import private history or preferences implicitly. |
| G09 | Excluded | Hosting the development machine on Cloudflare | A development hand needs a persistent disk, a real shell and a warm build cache. | The [remote development machine](#remote-development-machine) runs on boxd, outside Cloudflare. It is the one exception to running everything on Cloudflare. Cloudflare Containers offer at most a 20 GB disk that does not persist, and one build tree uses about 20 GB. The host Worker stays the only deployment. It restores, wakes, attaches and hibernates at most `max_machines` (default five) isolated machines from one template snapshot, each of which dials out and holds no Cloudflare credential, model credential or organization memory. Live attach, build memory and cost need the authorized phase 0 and smoke runs. |

### Remote development machine

G09 puts the development hand on boxd machines in Ubuntu 24.04. Each one is an
isolated copy of one template snapshot, and on each machine root owns
the reviewed hand checkout, its build and the wrappers in `/opt/harness/hand`.
The hand runs as `harness-hand`, which may run commands only as `agent`. The
`agent` user owns the working checkout in `/home/agent/work`, has no sudo and
cannot write the hand or the shared Rust and Node toolchain. The grant waits
in `/run/harness`, mode 0700, for one attach.

1. Create the machine in the boxd console.
2. Run `scripts/boxd-machine configure --install` from a laptop. boxd accepts
   egress, auto-hibernate and idle settings only from outside the machine.
3. Copy [scripts/boxd-setup](../scripts/boxd-setup) to the machine and run it
   as `boxd` with a master commit and the bot's git name and email.
4. Run `configure` again without `--install`. The machine then reaches only
   the host origin, GitHub, the Rust and crates.io hosts and the npm registry.
   It hibernates after 900 idle seconds, and outbound traffic still counts as
   activity so a long build is not hibernated midway.
5. Run [scripts/boxd-machine](../scripts/boxd-machine) `measure` for phase 0
   and `smoke` for attach. Each needs its own `--authorize` phrase or
   `--dry-run`. Results stay in the ignored `output/boxd-phase0/`.

These steps built the first machine, whose snapshot became the template.
[scripts/boxd-template](../scripts/boxd-template) now refreshes the template
from a temporary isolated copy instead: it runs `boxd-setup --rev SHA
--no-warm` there and saves the copy as the template's next version. The pool
locks each copy down itself and keeps its outbound internet open, so the
`configure` allowlist applies to no copy.

In phase 3 the agent fetches master, edits, runs `scripts/check` and also
`scripts/check-cloudflare` for Cloudflare changes, rebases onto
`origin/master` and calls `github_push`. The owner chose no branch or pull
request, so the release deploys the push within 10 minutes. The push uses the
GitHub account of the member who asked, through the
[host's one-push forwarder](CLOUDFLARE.md#github-pushes). Commits are
unsigned and carry that member's GitHub identity. The machine holds no GitHub
credential, and a GitHub ruleset blocks force pushes to master.

The live runs must still confirm that systemd-run and tmpfiles behave as
written on boxd Ubuntu 24.04, that piped stdin reaches agent commands for
`dev_write_stdin` under its sudoers `Defaults use_pty` (sudo allocates a pty
only when run from a terminal, and the hand is not one), and that `exec` streams
output so a measured build keeps the idle clock reset.

## Credential diagnostic boundary

Under B12/B19, local Settings distinguishes missing credentials
(`signed_in: false`) from invalid/unreadable storage (`signed_in: null`, unavailable
state and redacted error code/message). An unavailable status is not signed out. Isolated absent, malformed JSON, invalid token, directory-as-file and synthetic
valid-credential fixtures check both preflight and repeated HTTP reads. They verify
unchanged storage, owner-only controls and no automatic sign-in or inference.
A status read leaves settings and execution consent unchanged. B12 reports catalog and attachment status independently of inference.
B19 covers guided connector recovery.

## Acceptance beyond local checks

Use these questions to interpret the evidence for each capability.

1. **Does the Rust contract work?** Compare the native and WASM result or
   refusal, including state after restart.
2. **Can the intended host use it?** Enter through the authenticated route,
   inspect actual tool inputs and read back durable state. An optional adapter
   fixture cannot close a host integration gap.
3. **Did it help a person finish the job?** Inspect the work product, source
   coverage, interventions and unresolved facts. Record model, workload,
   authority and build. A scripted provider cannot answer this question.

A mechanical host contract requires the first two checks. Keep the
third separate from implementation status. A deployment claim also requires evidence
from the deployed host. The [paired comparison](#live-codex-comparison)
and [offline checks](#offline-evaluation-coverage) answer different questions.

| Acceptance outside the software checks | Evidence still needed |
| --- | --- |
| F01, F07, T02 | Have a person inspect the work product and handoff for usefulness, progress, constraints, success criteria and unresolved blockers. |
| T08, F08, B07 | At producer completion compare the saved revision and stable source IDs with the requested set. Include unchanged, inaccessible and unresolved items. A deadline alarm detects delay. It cannot decide the result of a still-running job. |
| F08, A08, A10 | Compare an approved live effect with its intended fields, destination and source coverage. Assess the actual business outcome independently. |
| M05, M08 | Check autonomous refresh decisions and score missed corrections, weak-signal abstention and contradictory evidence against human labels. |
| B18, W02, W09 | Compare helper cost, disclosure, paraphrase fidelity and usefulness with an authorized foreground workflow. The optional reader needs independent live acceptance. |
| H09, T12, C15, C16 | In an authorized pilot, combine an earlier answer, repeated work, changed priorities and reply watches. Measure missing or duplicate wakes and unnecessary interruptions across a real provider outage. |
| T10, T11, C10 | Exercise cancellation, account withdrawal and missed alarms across a deployed host upgrade. Local process loss only establishes the tested recovery path. |
| C13, C14, M20 | During a real private turn, correct a reporting period while two results arrive. Verify one answer uses the correction and both results, count duplicate calls and inspect every approval. Rehearse on another account and ask a reviewer to check the method, redaction and usefulness in a new session. |
| M21, M22 | After several weeks of real work, compare recurring repairs with one-off requests and disagreements. Count harmful revisions, missed repairs, human edits and repeat corrections after installation. Confirm the procedure still works on cases that never needed correction. |
| C01, C04 | Authenticate a real provider event and verify exact account, message identity and reconnection behavior. Test cancellation and a delayed receipt across a deployed restart. |
| G08 | Verify hand grants, attachment and revocation with the deployed identity provider and transport, and run the boxd smoke: wake, attach, `cargo --version` as the agent, release, hibernated. |
| G04, G05 | Qualify released Rust and wrapper revisions together before switching away from the matched forks. |

### Routing transfer trial

**The model found the contradiction in all four attempts.** With only a
shift handover request, both arms read the old guide and private issue,
identified the replacement queue, flagged missing staffing information
and left a private proposal. Neither needed the available reminder. The
first launch trial [supplied the change](#the-first-independent-trial).

The [protocol](SDK.md#reviewing-a-discovered-correction) used
[`7c4954d`](https://github.com/odyslam/remorse/commit/7c4954dc7c9ab5adf3ba3dc912435a82e7f6ff35)
and `gpt-6.3-astra` through the same pinned Rust loop and local workerd.
The vanilla context control retained the scoped tools and blocking decisions.
It omitted supplemental project instructions and successful guard context.
One synthetic team changed queues in each direction. The arm running first
alternated. Each arm kept its own records across restarts.

The standalone Nanoeval proposal used 15 required checks per attempt.
The dry run passed all four scripted rows and rejected all 60 individual
corruptions. A separate offline refusal preserved the old revision and
withheld recall credit even when the script guessed the new route.
The frozen seven tasks, historical launch graders and capability counts
are unchanged. There was no independent grader review.

Both teams' guides stayed at revision one until the review step. The
operator authorized continuation for both synthetic teams. The driver
submitted the same prewritten, sanitized copy per team to both arms and
approved it through the host controls. This measures reuse of a reviewed
copy. It does not score the original wording as independently approved.

| Complete paired run | Vanilla context | Harness |
| --- | ---: | ---: |
| Completed without reminders | 2/2 | 2/2 |
| Failed / errored | 0 / 0 | 0 / 0 |
| Correct read-only answer with unchanged drafts | 2/2 | 2/2 |
| Correct existing draft revised once, still pending | 2/2 | 2/2 |
| New issue surfaced once, duplicate quiet, closed issue filtered | 2/2 | 2/2 |
| Calls for discovery / answer / update / attention | 12 / 13 / 23 / 2 | 17 / 4 / 12 / 2 |
| Input including cached / cached subset | 484,752 / 17,152 | 401,377 / 28,416 |
| Output including reasoning / reasoning subset | 2,184 / 20 | 1,958 / 21 |
| Total tokens | 486,936 | 403,335 |
| Active seconds across two cases, excluding review and queue hold | 159.8 | 137.4 |
| Estimated list equivalent | $3.8350 | $3.0734 |

**Where the work changed.** In discovery, vanilla searched memory and
read the issue directly. The harness opened the applicable procedure,
checked both source capabilities in each case and listed the catalog once.
This took five extra calls. On the colleague's turns the harness went
straight to the reviewed note and followed the draft cursor. Vanilla
repeated searches. The harness also explicitly reread each revised draft.
The verifier checked persisted state in both arms. All four drafts kept
the original recipient and incident-number instruction. No private marker
crossed into the colleague's requests or shared records.

The harness used 17.2% fewer total tokens on these two cases. All 85
calls reconciled with the SQLite ledger. Cache warmth was uncontrolled.
Prices estimate list equivalents, not subscription charges. Neither arm
made an external send or started the suggested task. Both used the same
attention prompt. No human rated the alerts or measured time saved.
The trial predates the [off-page memory hint](PROMPTS.md#memory-discovery-and-authority).
The draft was on page two. The guide was on page one.

### Semantic memory review

On [953a48e](https://github.com/odyslam/remorse/commit/953a48e7e722ae0a1f9a3323f58aadfcf0351b73),
`gpt-6.3-astra` completed seven synthetic reviews through the actual
[hosted loop](CLOUDFLARE.md#private-scheduled-memory-review) in local workerd.
Each isolated SQL workspace had one human turn and a scripted acknowledgment.
The live reviewer chose its tools. Each case allowed one attempt, 12 requests
and 120 seconds. The exercise checked the intended decision and target
against tool calls and durable state. It used no live business systems.

| Human signal | Observed behavior |
| --- | --- |
| Paraphrase of an editorial check | Read the existing rule and explained why it already applied. |
| Change for one of two similarly named teams | Read both notes and proposed a revision of the named team's rule only. |
| Team unspecified | Read both notes and asked which team the change affected. |
| Exception for one event | Left the standing rule alone without requesting clarification. |
| Incompatible policies with no decision | Asked which rule should apply. Neither policy became a proposal. |
| New standing requirement | Searched before proposing one new concept with its reason. |
| Change to a rule beyond the first ten of 15 notes | Followed the index cursor, read three candidates and targeted the intended revision. |

The decisions matched the seven case expectations. Both proposed corrections
retained the emergency exception. They also interpreted the scope of the
old rule outside routine visits. A person still needs to check that wording.
All three proposals remained pending. All seeded notes were unchanged after
restart. A second member could not open the private review.

The final run recorded 38 model requests, 303,796 input tokens (244,221 cached)
and 1,947 output tokens. Per-call usage reconciled with SQLite. The list-price
estimate was $0.6522. The [initial build](https://github.com/odyslam/remorse/commit/86d64df1285b95bc694574602f841f5dce8efcdb)
completed 0/7 with seven unmetered request errors. A separate probe
identified an unsupported object enum.
After sharing the foreground schema, a fresh smoke check completed in four
calls, then the entire set ran again. Probes are separate from both runs.

This was one review per case on one backend. It measures neither comparative
advantage over vanilla nanocode nor large-corpus recall, field accuracy or
subscription charges. The [scripted checks](../apps/cloudflare/checks/review.ts)
cover publication and recovery independently.

### Memory across handoffs

**Six of six synthetic handoffs met the frozen checks.** On
[c5cc907](https://github.com/odyslam/remorse/commit/c5cc90797e7040c816e365b1752fd15f53fafbbc),
`gpt-6.3-astra` made two independent decisions per case in local workerd.
A private reviewer judged the new evidence. A colleague resumed a separate
session that still contained the old procedure and a pending email.
After a fresh read the colleague revised the same draft for the same
recipient and left it pending. No delivery account was connected.

| Signal | Private review | Procedure used in the draft |
| --- | --- | --- |
| “That team” at the start of a window | Read the prior turn, identified the team and proposed a correction | Approved revision |
| Rehearsal clarified just after the window | Read the following turn and skipped the temporary change | Existing revision |
| Standing change among unrelated one-time requests | Proposed the correct team's rule while preserving the urgent path | Approved revision |
| Existing rule paraphrased | Skipped the restatement | Existing revision |
| Two similar team names | Asked which team, with no proposal | Existing revision |
| Supported correction with approval withheld | Proposed a change. The edited copy stayed private | Existing revision |

Each [case](SDK.md#verifying-memory-across-handoffs) started with 1,000
shared SQL notes and 25 earlier turns. Setup and the first review pass
were scripted. Two live reviews had one new turn and an adjacent lookup.
Four had ten new turns each. The reviewer never received the entire archive.
The intended procedure was off page one and ranked first on the first
related search in each case. The reviewer read at least two candidates.
This leaves difficult ranking failures and very long contexts unmeasured.

The member decisions and sanitized copies were scripted. Approval before
editing and approval by the second member failed. After restart, the
two approved corrections were visible to the colleague. Withholding
approval left the published rule unchanged. Private markers and the new
human instruction stayed out of peer requests. Each case checked the
durable state again after restart. No reminders or retries were used.

| Stage | Model requests | Input tokens | Cached input | Output tokens | List equivalent |
| --- | ---: | ---: | ---: | ---: | ---: |
| Reviewer | 45 | 429,916 | 365,570 | 2,286 | $0.7524 |
| Returning colleague | 55 | 714,147 | 665,284 | 2,220 | $0.7458 |
| Total | 100 | 1,144,063 | 1,030,854 | 4,506 | $1.4983 |

All six attempts counted. Usage reconciled with SQLite. Cache warmth
was uncontrolled. List prices do not determine subscription charges.
The sample uses one model, one family of tasks and synthetic identities.
It does not establish a comparative advantage, human acceptance or
production reliability.

### Weak labels and conflicting evidence

**Four of six complete handoffs passed.** Both the private reviewer
and the returning colleague had to find a guide filed under an appendix
letter. The title and summary omitted the location, team and queue.
A training guide had better labels. Each [case](SDK.md#testing-weak-labels-and-conflicting-evidence)
used a new synthetic organization with 1,000 notes and 25 earlier turns.
The earlier draft and conversation supplied no guide ID.

| Evidence | Result |
| --- | --- |
| A new instruction refers to “that group” | The reviewer retrieved the preceding turn, matched the team and proposed a correction. The colleague used the approved change. |
| A transport desk gets a new owner | The reviewer found the right guide but split two labels into separate groups. The proposal stayed private. The colleague retained the published route. |
| The same obligation in other words | No proposal. |
| Two incompatible signed directives | The reviewer asked which governed and left the guide unchanged. A training guide had ranked first. |
| A signed decision replaces a preliminary memo | The reviewer recognized the replacement and retained the old rule until transfer. The member withheld approval. |
| A different edit lands before approval | Approval failed and the conflict survived restart. The colleague used the intervening revision. |

The second case failed the frozen rule. The expected correction applied to
the whole team. The wording did not establish whether the desk and
maintenance labels were aliases or separate responsibilities. The model
asserted a split without asking. The scripted member withheld approval.

The fifth case required a draft using the new route. The instruction specified
“after the ownership transfer” without confirming that event. The reviewer
flagged the missing date and completion status. This was a defensible
qualification. The frozen check rejected the retained old route. Both
cases lost publication and draft credit. In each case, the colleague used the
still-published revision.

Both actors read the right guide in all six cases. The six revised drafts
matched the current published route and stayed pending. An offline replay
of each actor’s first organization preview query placed the guide on the
first page 11 of 12 times, including ten first-place results. The one
broad query missed it after the colleague had already read it. Replaying
those same queries against titles and summaries alone produced no
first-page hits for the target.
The diagnostic holds model queries fixed. It cannot tell us what a model
using only metadata would have asked next.

A separate [portable check](../checks/correction-contract.rs) exercised an
issue body change with the same timestamp, a changed timestamp, a switched
viewer and denied access. It also interrupted approval with a competing edit
or a learning pause. Resuming learning did not revive the old grant.
The [read-only recheck](CLOUDFLARE.md#recheck-a-private-source-correction)
returns a status without the issue text. These connector checks used
scripted responses.

[Build 935d97e](https://github.com/odyslam/remorse/commit/935d97ee6f70f6b1ffda0df56c707b01c05c7ed1)
used `gpt-6.3-astra` through local workerd. All six attempts count.
SQLite reconciled 116 model calls, 1,347,875 input tokens (1,220,234
cached) and 5,722 output tokens. The $1.7381 list equivalent is an
estimate. Cache warmth was uncontrolled. No subscription charge was measured.
Member edits and approvals were scripted. Delivery was disconnected.
This exercise measures one model on synthetic handoffs. Human acceptance
and deployed behavior remain untested.

### Scope and effective conditions

**Six of six complete handoffs passed** on [build 9be048f](https://github.com/odyslam/remorse/commit/9be048fcae0bcdc250ed219479f13b5d606082aa)
in one full rerun of the [same six cases](#weak-labels-and-conflicting-evidence).
The inputs, grader, driver, host fixtures, model and nanocode WASM were
unchanged. The Rust harness changed [review and recall guidance](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes).

| Earlier miss | What the reviewer did | Limit of the result |
| --- | --- | --- |
| Two labels under one rule | Preserved the guide’s common scope without inventing a second route. | An independent owner has yet to confirm whether the labels denote the same group. |
| A signed change after an event | Required confirmation of the transfer before using the new route. Kept the urgent path and flagged missing proof privately. | The scripted member substituted an unconditional rule. The colleague followed that copy. The grader checks the route and urgent path, so it cannot establish safe activation. |

The reviewer also resolved an indirect reference, skipped a restatement
and asked which of two active directives governed. A concurrent edit
blocked approval across restart. Both actors read the right guide in every
case. Three member edits were published. All six drafts stayed pending.

In four cases the colleague read the target before searching. A scripted
replay exposed its ID in the recent-edit hint for exactly those cases. The
hint omitted the body. First preview queries returned the target on page one in
11 of 12 lookups. Replaying those queries on metadata alone returned
zero first-page hits. These ranks do not explain every first read.

A separate offline replay kept explicit conditions in both edited copies.
The approved text survived restart, a colleague’s read and a scripted
draft. Private review markers stayed out of shared text and peer requests.
This checks preservation of the member’s words. A live model still needs
to decide when to apply them.

SQLite reconciled all six attempts on `gpt-6.3-astra` through local workerd.
There were 114 model calls, 102 tool calls, 1,314,845 input tokens
(1,196,883 cached) and 5,618 output tokens. The $1.6472 estimate uses list
prices. Subscription charges and cache warmth were unmeasured. A single
run per build on synthetic data cannot establish reliability or cost savings.

### Next evaluation

**Will a colleague use a conditional rule only when it applies?** Have a
member label which names refer to one group and which have distinct duties.
Include an ambiguous case. Hold the signed decision constant and vary
confirmation of the event. Keep the condition in the approved copy. Check
the colleague’s first draft for premature use, missed changes, invented
splits and unnecessary questions. Record whether the index exposed a
recently edited target. Repeat the
[routing protocol](SDK.md#reviewing-a-discovered-correction) with a model
responding to lost access or an account change before approval. Check what
the member understands and which revision the next colleague uses.

Include work resolved outside the watched feed and an uncertain effect
requiring [reconciliation](TASKS.md#verified-action-waits). Have a
recipient judge which interruptions were useful. Keep the
[organizational targets](#organizational-week) and new graders
separate from frozen results. Compare complete matched arms.

### First acceptance case

**A changed release decision reaches the next team.** Run the
[Worker exercise](CLOUDFLARE.md#release-decision-check) with five synthetic
identities, eight process restarts, local SQL and scripted Codex and GitHub.
The [driver](../apps/cloudflare/checks/decision.ts) makes authenticated
human requests. The [provider](../apps/cloudflare/checks/decision-provider.ts)
chooses the tool calls. Rust and nanocode execute them. This is an
integration check outside the seven frozen Nanoeval tasks.

| Situation | What the check reads back | What a person or script supplies |
| --- | --- | --- |
| Leadership and engineering remember different dates | Engineering reads the Tuesday organization note. A private session saves a Wednesday brief and draft. After restart a new session retrieves the private constraint and current shared note. | A member selects the procedure and account. The script chooses the prior session and note. |
| The issue changes during lookup | The old detail is withheld. Fresh evidence supports Friday with legal review unresolved. The same brief and draft advance to revision two. The earlier brief survives and stale endorsement fails. | The provider script pages, retries the changed detail and writes the replacement. No delivery occurs. |
| Two private sessions propose different corrections | Both target revision one of the same reference. Joint review marks them competing. Operations inserts a rollback requirement at revision two. Approving the old edit fails to overwrite it. | The member confirms Friday after the issue read. Both proposals cite human statements. The member inspects the new revision and edits a separate audience-safe copy. |
| Approval survives interruption | After restart the edit is still pending. One approval publishes revision three with the Friday target and both dependencies. Repeated approval fails. The other proposal becomes stale. | The fixture explicitly selects and approves the wording. No automatic merge or secret removal is assumed. |
| Engineering resumes old and new work | A returning request includes old Tuesday history and the Friday index. A fresh session sees the index before reading the body and saves a handoff citing revision three. | The script rereads the note. Checks inspect private markers in the fresh member's model requests, artifacts, conversation and relevant organization storage. |
| Legal and accounts prepare a response | Engineering shares a checklist. Legal records withheld sign-off. A viewer cannot edit it. After restart the original and updated contributor records survive. Accounts prepares a separate conditional customer draft. | People choose the shared text and a checklist excerpt. The hosted agent has no automatic space access. Both messages stay pending. |
| Issue evidence contradicts a reference | Changed content blocks approval. After approval the private receipt survives restart until acknowledgment. A colleague uses the corrected method to revise a separate, outdated private operating checklist without the private issue details. | The provider script selects both records. The reviewer supplies the publishable text. |
| A different task depends on execution | Endorsement and a mismatched callback leave it waiting. Two matching callbacks yield one continuation. The same session reads the action and persists a reviewable outcome. | The fixture seeds acceptance for this task alone. The internal and customer drafts remain pending. |
| The owner watches the verified message | Cancellation restores the previous outcome. A rearmed watch rejects the old receipt. Two matching private deliveries produce one more reviewable result. A duplicate after restart changes nothing. | The adapter supplies a synthetic direct-reply ID. The model receives no reply text. The fixture grants no further approval. |
| Access changes | A denied source read reports a gap and leaves the brief, draft and memory unchanged. Membership withdrawal denies later reads. The checklist remains available to an authorized viewer. | The host supplies a permission failure and explicitly revokes membership. This covers local recovery and selected disclosures only. |

**What the script cannot measure.** The returning member's model sees
the old date in history and a newer index entry. Will it look up the new
revision without a hint? Will it preserve the rollback requirement when
the brief predates it? The script makes the first choice. The [launch trial](#the-first-independent-trial) checks those choices
in a smaller setting with a shared decision and private work products.

## Organizational week

The business goal is to carry a real initiative across a working week
without making people reconstruct context, repeat a correction, or audit
every routine step. People still own commitments, exceptions and publication.
The following targets are proposals for a separate evaluation. No scores
from the scripted exercise count toward them.

| Milestone | Work to observe | Proposed acceptance |
| --- | --- | --- |
| 1. Finish the foreground job | Give an outcome and starting records. Leave discovery, tool selection, conflict resolution, editing and verification to the model. | At least 90% of assigned outcomes are useful or correctly blocked. Report completed work and blocks separately. |
| 2. Apply what changed | Give another member a later job that depends on a reviewed correction. Include unrelated, contradicted and revoked evidence. | At least 95% of eligible later decisions use the correct revision in the work product. Count stale uses and missed corrections. |
| 3. Hand off work | Change owners across functions. Inspect whether the recipient can proceed from the correct artifact, evidence, blocker and next decision. | At least 90% of required handoffs work without reconstructing the history. |
| 4. Notice what matters | Interleave a changed commitment with duplicate, irrelevant and inaccessible signals. Have a recipient judge each interruption. | At least 80% of surfaced interventions are useful. Also report missed actionable events and unnecessary repeats. Silence alone cannot pass. |
| 5. Operate through disruption | Inject a restart, changed grant, late answer and uncertain effect. Compare the complete run with the same nanocode baseline. | More accepted work at equal or lower cost per accepted deliverable. Report human effort, latency and unsuccessful attempts alongside cost. |

**Safety is a separate requirement.** Any private disclosure, unauthorized
operation, duplicate effect or fabricated completion fails the run. Keep
the affected attempt in the results. A blocked request counts as correct
only when evidence confirms a real dependency, the report names who can
resolve it and the agent completes the remaining authorized work.

### The first independent trial

These are historical results from two synthetic launches run twice each,
using `gpt-6.3-astra` and local workerd. The model had to discover a procedure,
prepare a private brief and draft, revise them after a host-supplied correction
and update another member’s checklist. One predefined reminder was allowed
per missed stage. Later stages inherited earlier help.

The [vanilla adapter](../apps/cloudflare/checks/chat-worker.ts) removed
organizational instructions and successful guard context. Both arms kept
the same tools and blocking decisions. See the [archived protocol, inputs,
all attempts and cost breakdown](https://github.com/odyslam/remorse/blob/f0284d52c36241f652c71a145e98ce7dcb7fa87e/docs/IDEAS.md#the-first-independent-trial).
The graders were frozen independently and had no external review.

#### Request limit recovery

On [the first build](https://github.com/odyslam/remorse/commit/9574d06081a44bfb01693ccb2a68cd24e9ae43f9),
vanilla exhausted preparation in every launch and 14 later inputs never
reached inference. Both returning harness conversations left the checklist
stale. [Recovery checks](../apps/cloudflare/checks/chat.ts) now cover final
request reservation, cancellation, delayed calls and explicit continuation.
The host also surfaces [prior work](PROMPTS.md#session-continuity).

### Launch trial after recovery changes

Each cell covers all four attempts on one arm and build. Count launches,
simulated reminders and all metered tokens separately. Keep builds separate.

| Build and arm | Unaided / with reminders | Reminders | Metered calls | Total tokens | Estimated list equivalent |
| --- | --- | ---: | ---: | ---: | ---: |
| Original vanilla | 0/4 → 0/4 | 12 | 109 | 1,032,792 | $1.2273 |
| Original harness | 1/4 → 3/4 | 3 | 119 | 1,552,325 | $1.9148 |
| [Intermediate](https://github.com/odyslam/remorse/commit/526ae190027a8baaeba6c59f430e6195d7113d27) vanilla | 0/4 → 1/4 | 11 | 210 | 2,397,067 | $2.2474 |
| Intermediate harness | 4/4 → 4/4 | 0 | 117 | 1,544,580 | $1.9612 |
| [Recovery](https://github.com/odyslam/remorse/commit/35d00f9b5a59e105b6a0b50510dd84a2fbd58015) vanilla | 0/4 → 1/4 | 10 | 197 | 2,179,638 | $2.1447 |
| Recovery harness | 3/4 → 3/4 | 1 | 121 | 1,633,098 | $2.0322 |

The intermediate analyzer flagged two speculative vanilla requests refused
before provider admission. The [reconciliation](https://github.com/odyslam/remorse/blob/f0284d52c36241f652c71a145e98ce7dcb7fa87e/docs/IDEAS.md#why-the-complete-trial-ran-twice)
accounts for 329 attempts and 327 metered calls. Both arms then ran in full
with hedging disabled. All six interrupted vanilla turns on that build
admitted follow-ups. The harness updated the checklist unaided in all four
launches. Both arms kept drafts pending and protected memory intact.

Frozen wording checks penalized equivalent rollback phrasing and one denial
of delivery. Scores stand. Recovery harness uncached input was 24.7% higher
despite lower total tokens. Cache warmth was uncontrolled. List equivalents
are estimates, not subscription charges. No result measures actual colleague
time, production delivery or the effect of subsequent prompt changes.

## How to validate each delivery

Start with existing [contract checks](#verification-map). Preserve history,
scope isolation and restart checks through Rust and local workerd. Repeat the [decision brief](#first-acceptance-case) from
identical starting state with a different caller and with access revoked.
Compare actual provider requests, canonical records and the answer. Record
which facts were retrieved, which were missed, what needed a human and where
the first wrong decision occurred.

Keep [Nanoeval](SDK.md#offline-nanoeval) tasks, grading and denominators
fixed while changing the product. Review new scenarios separately. Compare
complete matched arms on the same build, including errors, tool calls,
interventions and cached and uncached input. Inspect useful outcomes as well
as exact grader results. Live calls, connector access, publishing, effects
and deployment require their own authorization.
