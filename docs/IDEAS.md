# Capability ledger

Stable IDs track behavior, owning code, validation and remaining acceptance gates.
Checked mechanics do not establish model effectiveness or production readiness.

## Status meanings

- **Checked:** the named mechanical contract has credential-free automated checks. This does not establish model effectiveness or production readiness.
- **Partial:** working pieces exist, but the row's full behavior or integration remains incomplete.
- **Open:** no working application implementation of the described behavior.
- **SDK:** reuse nanocode's existing primitive. Its availability alone does not prove application integration.
- **Intentional:** retain the useful lesson without copying unsafe, dormant, incompatible or unproven mechanisms.

Native and Cloudflare suites use scripted models. A bounded live Codex check also covers draft persistence, restart and corrected-memory retrieval. No row claims identical model effectiveness, cloud deployment or business success.
An item is not closed merely because its schema, prompt or underlying SDK capability exists.

## Architecture rule

| Layer | Existing primitives | Application responsibility |
| --- | --- | --- |
| Nanocode Rust core/runtime | SQL, gate log, query projection, lifecycle hooks, inbox, subagents, Code Mode, hands | Add a generic primitive only when these cannot express the contract. No application-specific policy in the SDK. |
| Rust organizational harness | `Brain`, scoped stores, `HarnessPolicy`, backend adapters, task permits, history policy | Memory, source authority, executive guidance, review, task and attention semantics |
| Cloudflare host | Nanocode-ts SQL and native runtime bridge, Durable Object storage/RPC | Authenticated admission, object routing, secrets, deadlines, scheduling and transport. Decisions remain in Rust. |
| Presentation | Local desk and review UI | Make scope, pending approval, incomplete coverage and uncertain outcomes visible. Never infer authority from UI text. |

Cross-session history composes existing `SqlGates`, `GateLogIndex` and `LogQueryTools`.
It needs no new SDK inference loop, transcript format or TypeScript memory implementation.
The organization object stores bindings and shared knowledge; private session objects own native transcripts.

## Foreground operation

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| F01 | Own the useful business result, not merely explain it. | `packs/executive`, `packs/business-development`; native operator | Partial | Real bounded goal with a useful artifact/effect and precise blocker reporting |
| F02 | Read the user's actual procedures rather than invent a new workflow. | `core/harness/src/procedures.rs`, selected role packs | Partial | Project/skill discovery and proof of actual retrieval in ordinary work |
| F03 | Structured sources first; browser fallback for missing capability. | Scoped imported-source tools | Partial | Real source connectors and authorized browser hand |
| F04 | General computation, file joins and scripts complement business tools. | Rust `integrations/workbench`, nanocode virtual filesystem/shell, explicit durable hand-tool registration | Partial | Local operator/task hand provides bounded offline transforms and exact file readback; persistent scratch, Python, binary files and hosted hand attachment remain open |
| F05 | Inspect failures, repair arguments and continue useful work. | Native loop, typed errors, tool-aware guidance | Partial | Real connector repair cases without credential or permission escalation |
| F06 | Return useful files/URLs through a deliverable interface. | Rust versioned artifact store, native model tools and desk preview/edit/download | Partial | UTF-8 files checked natively and in WASM; binary attachments, external URLs and live quality remain open |
| F07 | Progress by meaningful phases; self-contained evidence-backed handoff. | Role packs and task outcome tools | Partial | Human acceptance of long workflows; no metric based solely on confident final prose |
| F08 | Completion is proportional readback, not exit status or enqueue acknowledgment. | Action receipts and task states | Partial | Real provider readback and complete declared input coverage |
| F09 | Concrete follow-up proposals instead of vague offers. | Task catalog, source-grounded learning proposals | Partial | Source-backed workflow cards and explicit recurring-work activation |

## Prompt and loop

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| P01 | Preserve native model/tool loop and authentic upstream prompts. | Nanocode Rust backends; `integrations/nanocode` and compatible Claude adapter | Checked | Broader live model compatibility and matched work quality |
| P02 | Layer operating policy separately from native prompts. | `ContextSnapshot`, `HarnessPolicy`, role packs | Checked | Additional credential routes and live provider acceptance |
| P03 | Inject current scope/account/date and relevant indices on admitted input. | `UserPromptSubmit`, `TurnContextSource`, `Brain` | Checked | Real connector metadata and provider-egress admission on cloud |
| P04 | Preferences are pinned; live memory is separately refreshed. | Immutable `SessionBinding`, live membership/memory tools | Partial | Preference drift notification and explicit new-session/rebinding UX |
| P05 | Writing voice belongs to the right user/platform. | Personal preference memories | Partial | Platform profiles and observable refresh; never share private voice implicitly |
| P06 | Instructions must match the installed tool mode and schemas. | `core/harness/src/prompt/workflow.rs`, manifest selection | Checked | New connector direct/Code Mode contracts must receive boundary checks |
| P07 | Pre-tool hooks enforce identity and current authorization. | `HarnessPolicy`, native Rust loop guards and compatible Claude hook bridge | Checked | Every future host capability must participate, including recovery paths |
| P08 | Conditional Stop policy enforces durable task handoff, not universal criticism. | `HarnessPolicy::task`, native blocking stop guard | Checked | Hosted task-event permit and crash-boundary coverage |
| P09 | Hook failures fail closed; interrupted hooks are not silently repeated. | Nanocode native lifecycle receipts and simulator invariants | Checked | Production recovery of every interrupted hook phase |
| P10 | Configuration changes need effective refresh, not new wrapper objects. | Exact binding conflict, coherent SDK/artifact pins | Partial | Live account/schema/model/effort changes and capability fingerprint invalidation |
| P11 | Compaction restores selected procedure, identities and unresolved work. | Nanocode native compaction; local scripted compact/next-turn check | Partial | Hosted automatic compaction, legacy/chunked history and long real tasks |
| P12 | Attachments, server instructions and task reminders are effective context. | Native SDK supports attachments; app primarily text tools | Partial | File attachment restoration and selected connector guidance after compaction |
| P13 | Optional advisor calls are explicit, not a mandatory critic. | Native model/tools can compose bounded helpers | Intentional | Add an authorized helper only for an identified need; no hidden universal critic |

## Memory and learning

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| M01 | Keep transcripts, sources, semantic memory, preferences, actions and attention distinct. | Separate Rust stores and private session gate logs | Checked | Retention/deletion across backups and future connectors |
| M02 | Shared organizational knowledge with narrower project/personal boundaries. | `core/harness/src/organization`, scoped memory access | Checked | Production identity; multiple project memberships per principal |
| M03 | Default reusable knowledge to organization scope only with publication authority. | Local review, audience selection and sanitized reviewed copy | Checked | Authenticated hosted review UI; no automatic raw transcript publication |
| M04 | Index first, retrieve relevant bodies, avoid universal note injection. | Memory index pages, `memory_search`, `memory_read` | Checked | Retrieval relevance and semantic recall on real tasks |
| M05 | Mutable facts require fresh source verification. | Observation/save age, source tools, workflow guidance | Partial | Live account reads and current source checks |
| M06 | Preserve provenance and distinguish inference from observation. | Note provenance, exact source revisions, uncertainty | Checked | Semantic extraction quality and external source identity |
| M07 | Correct existing concepts, keep index consistent, verify persisted result. | Revision-targeted proposals, CAS mutation, readback | Checked | Real consolidation and contradictory evidence handling |
| M08 | Prefer no learning over weak guesses; review before publication. | Bounded reviewer, `org_learning_propose`, candidate review | Partial | Real-model precision/recall; prompt is not a truth oracle |
| M09 | Learn narrowly on connection from the exact account. | Imported-source review foundation | Open | Real connection trigger, source capability cut and account-qualified sampling |
| M10 | Learning and heartbeat activation are independent; opt-out stays disabled. | Independent persistent local learning/attention toggles | Partial | Hosted settings and connection lifecycle integration |
| M11 | Periodic review consolidates corrections with a lock and incremental cursor. | `apps/local/src/review.rs`, review checkpoints and exclusive host owner | Partial | Hosted scheduler and full conversational-context exporter |
| M12 | Interrupted review is incomplete, not successfully empty. | Review attempt state, explicit recovery, source revision checkpoints | Checked | Hosted lease/crash tests and durable paid budget |
| M13 | Semantic memory types describe concepts, not the connected app. | Typed preferences/procedures/reference notes and reviewed proposals | Partial | Automatic duplicate-concept selection without overwriting explicit preferences |
| M14 | Do not learn from fabricated human turns or historical instructions as current authority. | Explicit user-prompt importer and prompt trust rules | Partial | Rich transcript export preserving actor, event identity and provenance |
| M15 | Sources may be incomplete, unavailable or checked-empty. | `evidence.rs`, source coverage and pagination checks | Checked | Apply same contract to every live adapter and sweep |
| M16 | Team references are relevance-scoped and refreshed on use. | Live authorized memory tools instead of reference cache polling | Checked | Hosted read scaling, recovery and relevance selection |
| M17 | Contact lookup is separate from relationship/context learning. | No contact store | Open | Stable account-qualified identities, ambiguity and safe deduplication |
| M18 | Connector-specific learning can improve a reusable guide. | Procedure notes, no connector-guide writer | Open | Reviewed versioned guide changes, source authority and runtime refresh |

## Backend portability

The target is every backend enabled in the host's nanocode instance, not every model routed through the Claude harness.
Provider-native prompts, tool shapes and execution loops stay with their selected backend.
Shared organizational policy must not silently disappear when the backend changes.

| ID | Requirement | Implementation / status | Remaining gate |
| --- | --- | --- | --- |
| G01 | One Rust organizational policy for every backend | Checked: `HarnessPolicy` implements nanocode `LoopGuard`; Claude compatibility API remains | Live business acceptance |
| G02 | Reuse the instance's enabled backend rather than forcing Claude | Checked for `Session.connect`, local operator, task worker and reviewer | Local desk selection checked across four backends; additional credential routes remain gated |
| G03 | Required hooks cannot silently downgrade | Checked: required manifest hooks, SDK unsupported-backend rejection and WASM capability negotiation | One older WASM artifact verified to fail closed; exhaustive compatibility remains |
| G04 | Generic lifecycle primitives belong in nanocode Rust | Implemented: read-only turn-start/resume/pre-tool/stop guards, native adapters, three simulator mutations | SDK-wide gate remains red; compared recovery/parity failures and all 16 memory-gate verdicts reproduce on the pre-change SDK |
| G05 | TS transports data, never copies memory/approval policy | Checked: single callback bridge; Rust policy owns every decision | Keep future host additions thin |
| G06 | History, memory and tools retain the same scope across backends | Checked: all four local workerd native-loop fixtures, mixed-backend private recall, restarts, task input/follow-up, denied acceptance and mid-turn revocation; native/WASM guard results match | Live providers, the full mixed-backend matrix and exhaustive crash/compaction acceptance |
| G07 | No fallback to a different backend or missing guards | Checked: unavailable policy fails closed, rejected work stops, tool-boundary revocation prevents next model egress | Full recovery fault-injection sweep and deployment |

## Private history

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| H01 | Native resume is not a fabricated transcript in a new user message. | Nanocode session runtime and gate store | Checked | Long-running and automatic-compaction acceptance |
| H02 | Retrieve prior human/assistant context before asking for repetition. | Local `Brain::history_tool`; cloud `history_sessions` / `history_query` | Checked | Real-model retrieval effectiveness, indexed cross-session search at scale |
| H03 | History visibility is exact member/project/account, not shared-memory access. Shared organizational design | `history/remote.rs`, scoped registry, reader binding | Checked | Authenticated production gateway; hosted catalog listing of space sessions (S05) |
| H04 | Keep transcripts in private session objects, not organization memory. | Cloud `History.ts`, Rust reader over native `SqlGates` | Checked | Production retention, deletion and encrypted storage operations |
| H05 | Revalidate before read and release; stale membership cannot release new text. | Rust `RemoteHistory::validate`, private RPC transport | Checked | Instant cancellation of already-dispatched model requests is not guaranteed |
| H06 | Bounded results identify truncation; empty is not complete historical coverage. | SDK query rows/bytes and explicit truncation; missing store errors | Partial | Complete export, scan-time/CPU bound and paginated large catalog |
| H07 | Periodic history import uses committed event cursors, not file mtime. | `apps/local/src/history_import.rs` | Partial | Cloud import/review scheduling, assistant context, old reference archives and unsupported chunks |
| H08 | Compaction loss and projection omissions remain visible. | Import gap reporting; query prompt limitations | Partial | End-to-end hosted compaction/export fidelity; no archive-completeness claim |

## Shared spaces

A space is shared research ground, like a chat channel: its own name, goal, members and notes, owned by the organization instead of one member or project.
Nanocode stays unchanged. The harness owns membership, memory scope, review queues and recorded approvers; the host proves who sent each turn and owns connected-account grants.

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| S01 | Any member creates a space with a goal, contributors and viewers; private sessions keep working alongside. | `organization::Space`, `Scope::space`, scope-keyed stores | Checked | Renaming; desk UI |
| S02 | Each turn and each steered message records its sender; the guard rechecks all of them. | `spaces::SpaceTurns`, `Brain::authorize`, `HarnessPolicy` | Checked | No guard runs when nanocode reads a steer into the turn; concurrent queued turns need the guard to name the turn's request (nanocode change) |
| S03 | Space proposals wait in a shared queue any contributor can accept, recording the reviewer. | `runtime::spaces::SpaceMember`, `DeskState::apply_as` | Checked | Desk and hosted review UI for the space queue |
| S04 | Space-owned drafts, tasks and documents record the contributor who approved, answered or accepted. | `ScopedActions::approve_as`, `ScopedTasks::change_by` | Partial | Task worker execution of space tasks; desk UI |
| S05 | Space sessions see organization memory and the space's notes only; members find space sessions in history. | `MemoryAccess::shared`, `member_history_tool` | Partial | Hosted history catalog and Cloudflare session admission |
| S06 | A space never uses a member's private connected account. | Space account binding, space-scoped `AccountAuthority` | Partial | Host-side connected-account grants for spaces |
| S07 | Archive keeps history readable; delete removes the space's stored work. | `archive_space`, `delete_space`, `spaces::purge` | Partial | Hosts must delete native transcripts of the returned sessions |

## Actions and review

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| A01 | Prepare a typed durable work product before human approval. | `actions.rs`, `ActionTools`, local desk | Checked | Real platform/account/destination adapters |
| A02 | Discover canonical actions across sessions before creating another. | Scoped action list/read and metadata index | Checked | Semantic intent deduplication and explicit team visibility policy |
| A03 | Revise the same ID at the exact revision; edits invalidate review. | Action CAS and edit UI | Checked | Multi-client hosted UI and attachments/account edits |
| A04 | Reply requires observed conversation and parent-message identity. | Typed `Destination` | Checked | Actual provider threading semantics |
| A05 | Human sees current copy/context; copy approval is not send authority. | Local review UI; exact approval/digest contracts | Partial | Authenticated cloud approval and real provider previews |
| A06 | Model cannot approve, send or accept on the user's behalf. | Restricted manifest, separate host command path | Checked | Audit every new connector and UI command against this boundary |
| A07 | Dismiss only explicit abandonment; never unsend or hide uncertain execution. | `actions_dismiss`, lifecycle restrictions | Checked | Intent quality remains model policy; real provider cancellation is separate |
| A08 | Claimed, dispatched, unknown, accepted and readback-verified are different. | Action state machine and reconciliation demos | Partial | Real receipts, provider IDs, exact readback and uncertain timeout handling |
| A09 | External actions need account routing, previews and versioned schemas. | Typed generic action contracts only | Open | Platform adapters preserving kind-specific fields and source identities |
| A10 | Provider success does not prove the business goal succeeded. | Outcome language, reviewable task handoff | Partial | Goal-specific acceptance evidence and human review |

## Attached tasks

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| T01 | Task attachment is conditional; bind current task in the host. | `TaskTools`, exact binding, `task_start` context | Checked | Hosted event permit and real backend intake |
| T02 | Persist the underlying job, rationale, success criteria and constraints. | Task catalog and role guidance | Partial | Useful goal formulation on real business work |
| T03 | Record, revise and dismiss canonical unstarted tasks across sessions. | `tasks/catalog.rs`, desk Tasks UI | Checked | Cross-department task visibility if explicitly authorized |
| T04 | Recording is not starting; human start is a separate boundary. | Recorded/running lifecycle and separate start command | Intentional | Preserve stricter start approval rather than copying a single-user design’s model `start_work` |
| T05 | Questions persist and answers resume the exact task. | Typed input request, answer event, native inbox | Checked | Hosted UI/admission; no model-supplied human answer |
| T06 | Update/delete a pending question without losing identity. | Exact question ID/revision and reassessment event | Checked | Multiple simultaneous requests are not implemented |
| T07 | One-shot external follow-up is distinct from recurring automation. | Due/update/cancel state and same-session continuation | Checked | Real awaited-reply watcher; multiple concurrent slots |
| T08 | Stop only after durable question, follow-up or reviewable handoff. | Native Rust Stop hook and task state | Checked | Stronger business completion is a separate acceptance gate |
| T09 | Reviewable is not human-accepted completion. | Human acceptance command, no model acceptance tool | Checked | Production review UI |
| T10 | Autonomous execution should not require stopping the desk. | Local bounded task worker over native inbox | Partial | Cloud wakeups, authenticated admission, durable quotas and cancellation |
| T11 | Per-event permits survive state changes without renewing old authority. | Rust `TaskPermit`, local hook and egress checks | Partial | Install same permit on cloud hook/provider egress and recovery |

## Continuation and attention

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| C01 | Persist external events before wake; distinguish enqueue from consumption. | `continuation.rs`, task outbox/native inbox | Partial | Real connector events and hosted recovery receipts |
| C02 | One owner delivers native background-task notifications. | Nanocode native task/subagent runtime | SDK | App-level long background-work acceptance without duplicate reentry |
| C03 | Never replay dispatched or uncertain effects because a lease expired. | Action reconciliation, task worker attempt records | Checked | Production faults at every remote boundary |
| C04 | Reply waits match exact messages, can cancel, and distinguish timeout. | One-shot task timer only | Open | Provider-specific watch/match/cancel/expiry lifecycle |
| C05 | Human/browser waits are not inactivity failures. | Durable task questions | Partial | Native interactive question and browser takeover host; idle watchdog policy |
| C06 | Fresh heartbeat uses stable handoff, recent activity and account map. | Local deterministic attention and source state | Partial | Real model-backed heartbeat with scoped recent context and connector catalog |
| C07 | Advance sweep anchors only with truthful coverage/effect receipts. | Explicit local source coverage | Partial | Hosted sweep checkpoint and live-source completion contract |
| C08 | Suppress unchanged backlog; changes may resurface it. | Local attention snooze/dismiss/source-revision behavior | Partial | Semantic equivalence and live action/source reconciliation |
| C09 | Explicit pause survives restart; learning and attention remain independent. | Persistent local settings | Checked | Hosted scheduler obeys pauses and source/member revocation |
| C10 | Resume/coalesce missed schedules without duplicate execution. | Local due-task transition and stable inbox IDs | Partial | Cloud alarms and scheduler receipts; no automatic replay of uncertain attempts |
| C11 | Automation dispatched, terminal and effect-verified are distinct. | Native inbox and action/task states | Partial | General recurring automation host and truthful UI |
| C12 | Mobile capture is an optional scoped input with idempotent sweep. | No mobile capture service | Open | Authorized intake, pending/read/swept state and selective review |

## Tools and product

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| B01 | Critical business verbs must be discoverable, not hidden behind generic names. | Harness manifest directly exposes canonical tools | Partial | Connector discovery and account-qualified catalog |
| B02 | Account/self identity is part of the effective tool contract. | Exact bound account in Rust | Partial | Current connected identities, OAuth and schema selection |
| B03 | Translate business concepts into vendor arguments deterministically. | No business provider adapters | Open | Preserve actual filter semantics and supported values |
| B04 | Useful compact results retain IDs/provenance and a detail path. | Scoped bounded local results | Partial | Real provider shaping, full-result artifacts and loss reporting |
| B05 | Tool result advice can guide repair but cannot grant authority. | Source/history trust instructions and scoped tools | Partial | Adversarial connector-result checks; never promote advice into policy |
| B06 | Person, candidate contact, deliverability and ownership are different. | No enrichment provider | Open | Grounded identity/ambiguity and unknown/error/negative distinctions |
| B07 | Pagination must retain coverage and stable source identities. | `SourceReader` coverage contracts | Partial | Provider-specific cursors, full pages and reconciliation |
| B08 | Artifact staging/download/office transforms require actual host capability. | Draft text export, SDK file primitives | Partial | Authorized upload/download, transformations and artifact inspection |
| B09 | Local research CSV is not a CRM synchronization or identity graph. | No research CSV adapter | Intentional | Add only if needed; require explicit semantics and write receipts |
| B10 | Browser pages belong to sessions; stale handles fail. | Nanocode browser/computer primitives | SDK | Install authorized browser hand, page ownership and takeover integration |
| B11 | Shared browser cookies are not account isolation. | No browser host exposed | Open | Explicit account/profile isolation and disclosure policy before enabling |
| B12 | Shell startup, tool health and recovery make capabilities usable. | Local host checks and pinned artifacts | Partial | Authorized workbench environment and independent recovery interface |
| B13 | Credential refresh is account/version-scoped and coalesced. | Nanocode auth/transport primitives | SDK | Organization connector secret ownership, refresh/recovery and redacted diagnostics |
| B14 | Safe config changes compare reviewed versions and verify health. | No connector installer/config review UI | Open | Versioned reviewable patches and bounded installation repair; not a general planner |
| B15 | Review UI displays canonical lifecycle and saves current edits. | Local desk review, memory and tasks | Partial | Hosted multiplayer conversation/review UI with real authorization |
| B16 | Ambient suggestions are optional capture, not the foreground executor. | No ambient OS capture | Open | Explicit consent, bounded observation, grounded proposals and privacy controls |
| B17 | Migration must inventory assets and distinguish omitted state. | No full reference migration importer | Open | Memory/workflow/preference import with provenance, dry-run and retention policy |

## Non-features to preserve

| ID | Finding | Disposition |
| --- | --- | --- |
| N01 | No general host business critic or mandatory planning swarm was found in the normal foreground path. | Do not invent one and call it a faithful port. |
| N02 | Generic large-result rewrite wrapper was dormant in this bundle. | Use actual SDK bounds/adapters; do not claim universal reference summarization. |
| N03 | Heartbeat scratch memory was not a mandatory foreground prepass. | Keep attention handoff separate from relevant memory and native history. |
| N04 | a single-user design’s global memory and built-in tools were not comprehensive tenant/capability isolation. | Preserve stricter explicit scope and approval checks. |
| N05 | Best-effort event flush, enqueue receipts and synthetic empty cloud results did not prove execution. | Fail visibly and reconcile; never manufacture successful observations. |
| N06 | Current source wiring does not establish historical causality for every trace. | Keep implemented, observed, inferred and recommended evidence separate. |
| N07 | Bundled example preferences and user-authored heartbeat rules are not everyone's defaults. | Transfer mechanisms and provenance, not private values. |
| N08 | No matched model/harness comparison establishes identical effectiveness. | Count failures and partial results; do not substitute plumbing checks for task quality. |

## Verification map

| Contracts | Maintained checks |
| --- | --- |
| S01–S07 | `crates/org-harness/tests/spaces.rs` |
| M01–M08, M15–M16, A01–A08 | `crates/org-harness/tests/{memory,memory_recall,organization,actions,desk,evidence}.rs`; local desk/team scripts |
| P01–P09, T01–T11, C01–C03 | Prompt/workflow/task tests; `apps/local/src/operator*`, `task/checks.rs`, `task_worker/checks.rs`; Cloudflare inference checks |
| H02–H05 | Portable `tests/support/history.rs`; local native history inference; `apps/cloudflare/checks/inference.ts` |
| Hosted history transport | `checks/session.ts`: cancellation, explicit authorization reply, failures and no automatic retries |
| Hosted storage/privacy | Native Rust WASM in workerd: actual gate-log recall, restarted objects, misrouting, revision races and organization-store inspection |

The portable history fixture also runs in the ignored native/WASM parity harness.
Exact JSON equality checks authorization and projection behavior, not complete archival fidelity.
History output bounds do not constitute a preemptive CPU deadline over gate-log scans.

## Implementation order

1. Complete the remaining G02/G04–G07 gates before claiming full backend parity. Keep H02–H05 integrated and checked: private cross-session recall, authority rechecks and no shared transcript copy.
2. Close T11/C01/C10 on cloud: native event permits, durable budgets, wake receipts and explicit interrupted-work recovery.
3. Extend H07/M11: bounded conversational export and periodic review, with private sources and separately reviewed organizational publication.
4. Close B01–B08/F03–F06 for one useful business workflow: account-bound connectors, a safe computation hand and reviewable artifacts.
5. Complete A05/A08/A09 and B15: authenticated review, exact approval, real dispatch, uncertainty reconciliation and readback.
6. Add M09/C06–C09: connection learning and proactive attention using the same source, history and approval contracts.
7. Evaluate F01/F08/N08 on both bounded tasks. Preserve the full attempted-run denominator and label synthetic versus live evidence.
8. Track secondary features B10–B17/C12 explicitly; do not drop them or claim them complete because nanocode has an underlying primitive.
