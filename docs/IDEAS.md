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

The foundation and optional workflow dependency boundaries are described in
`docs/FOUNDATION.md`. CRM is an example adapter, not the acceptance target for
organizational behavior. Generic evidence extraction has no connector, local
account, source-day or business-destination requirement.

## Foreground operation

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| F01 | Own the useful business result, not merely explain it. | `packs/executive`, `packs/business_development`; native operator | Partial | Real bounded goal with a useful artifact/effect and precise blocker reporting |
| F02 | Read the user's actual procedures rather than invent a new workflow. | `core/harness/src/procedures.rs`, selected role packs | Partial | CRM context now retrieves a host-selected actual procedure and canonical memory revisions; general project/skill discovery and real-model compliance remain open |
| F03 | Structured sources first; browser fallback for missing capability. | Scoped imported-source tools | Partial | Real source connectors and authorized browser hand |
| F04 | General computation, file joins and scripts complement business tools. | Rust `integrations/workbench`, nanocode virtual filesystem/shell, explicit durable hand-tool registration | Partial | Native and authenticated Cloudflare hand provide bounded offline transforms and exact file readback; member-private desk attachment/status/disconnect uses the same Rust client; persistent scratch, Python, binary files, live acceptance and deployment remain open |
| F05 | Inspect failures, repair arguments and continue useful work. | Native loop, typed errors, tool-aware guidance | Partial | Real connector repair cases without credential or permission escalation |
| F06 | Return useful files/URLs through a deliverable interface. | Rust versioned artifact store, native model tools and desk preview/edit/download | Partial | UTF-8 files checked natively and in WASM; binary attachments, external URLs and live quality remain open |
| F07 | Progress by meaningful phases; self-contained evidence-backed handoff. | Role packs and task outcome tools | Partial | Human acceptance of long workflows; no metric based solely on confident final prose |
| F08 | Completion is proportional readback, not exit status or enqueue acknowledgment. | Action receipts and task states | Partial | Bounded CRM relationship-note intended-field readback checked against fixtures; live acceptance and full source coverage remain open |
| F09 | Concrete follow-up proposals instead of vague offers. | Task catalog, source-grounded learning proposals | Partial | Source-backed workflow cards and explicit recurring-work activation |

## Prompt and loop

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| P01 | Preserve native model/tool loop and authentic upstream prompts. | Nanocode Rust backends; `integrations/nanocode` and compatible Claude adapter | Checked | Broader live model compatibility and matched work quality |
| P02 | Layer operating policy separately from native prompts. | `ContextSnapshot`, `HarnessPolicy`, role packs | Checked | Additional credential routes and live provider acceptance |
| P03 | Inject current scope/account/date and relevant indices on admitted input. | `UserPromptSubmit`, `TurnContextSource`, `Brain` | Checked | Real connector metadata; hosted foreground has bounded current-authority provider egress, while hosted autonomous task permits remain open |
| P04 | Preferences are pinned; live memory is separately refreshed. | Rust complete personal preference snapshot and fingerprint; per-turn additions/changes/removals check plus every selected memory revision, independent of index pagination | Checked | Legacy string preferences are explicitly unreviewed; platform voice/procedure refresh remains P05/F02/P10. No erasure of retained prompt/history text |
| P05 | Writing voice belongs to the right user/platform. | Personal preference memories | Partial | Platform profiles and observable refresh; never share private voice implicitly |
| P06 | Instructions must match the installed tool mode and schemas. | `core/harness/src/prompt/workflow.rs`, manifest selection | Checked | New connector direct/Code Mode contracts must receive boundary checks |
| P07 | Pre-tool hooks enforce identity and current authorization. | `HarnessPolicy`, native Rust loop guards and compatible Claude hook bridge | Checked | Portable reviewer now checks source/attempt/membership at tools and every provider request; future host capabilities and recovery paths must participate |
| P08 | Conditional Stop policy enforces durable task handoff, not universal criticism. | `HarnessPolicy::task`, native blocking stop guard | Checked | Hosted task-event permit and crash-boundary coverage |
| P09 | Hook failures fail closed; interrupted hooks are not silently repeated. | Nanocode native lifecycle receipts and simulator invariants | Checked | Production recovery of every interrupted hook phase |
| P10 | Configuration changes need effective refresh, not new wrapper objects. | Exact binding conflict, coherent SDK/artifact pins; reviewed hand-control policy fingerprint and separate current-lease limits | Partial | Live account/schema/model/effort changes beyond hand policy |
| P11 | Compaction restores selected procedure, identities and unresolved work. | Nanocode native compaction; local scripted compact/next-turn check | Partial | Hosted automatic compaction, legacy/chunked history and long real tasks |
| P12 | Attachments, server instructions and task reminders are effective context. | Native SDK supports attachments; app primarily text tools | Partial | File attachment restoration and selected connector guidance after compaction |
| P13 | Optional advisor calls are explicit, not a mandatory critic. | Native model/tools can compose bounded helpers | Intentional | No hidden universal critic; the application helper interface is tracked separately in B18 |
| P14 | A reviewed replacement creates a new immutable session, not a rewritten conversation. | Rust `desk/sessions.rs`, `SessionRegistry::prepare/claim_start`, Sessions UI; stale review rejection and same-ID receipt recovery | Checked | Local foreground conversation uses the existing Rust loop; hosted picker remains B15; startup claims do not prove model completion |
| P15 | Small pre-tool repairs reduce friction without inventing authority. | Installed-tool guidance and typed repair errors | Partial | Connector-specific path/schema/skill repairs and post-repair observations; do not copy arbitrary permissive rewrites |

## Memory and learning

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| M01 | Keep transcripts, sources, semantic memory, preferences, actions and attention distinct. | Separate Rust stores and private session gate logs | Checked | Retention/deletion across backups and future connectors |
| M02 | Shared organizational knowledge with narrower project/personal boundaries. | `core/harness/src/organization`, scoped memory access | Checked | Production identity; multiple project memberships per principal |
| M03 | Default reusable knowledge to organization scope only with publication authority. | Local and authenticated hosted review UI; explicit audience selection, separate edited copy and Rust approval | Checked | Human sanitization and live deployment remain unverified; no automatic raw transcript publication |
| M04 | Index first, retrieve relevant bodies, avoid universal note injection. | Memory index pages, `memory_search`, `memory_read` | Checked | Retrieval relevance and semantic recall on real tasks |
| M05 | Mutable facts require fresh source verification. | Observation/save age, source tools, workflow guidance | Partial | Live account reads and current source checks |
| M06 | Preserve provenance and distinguish inference from observation. | Note provenance, exact source revisions, uncertainty | Checked | Semantic extraction quality and external source identity |
| M07 | Correct existing concepts, keep index consistent, verify persisted result. | Revision-targeted proposals; hosted full-target inspection, saved edits, CAS correction, index/readback and receipt reconciliation | Checked | Real consolidation, automatic target selection and contradictory evidence handling |
| M08 | Prefer no learning over weak guesses; review before publication. | Bounded reviewer, `org_learning_propose`, candidate review | Partial | Real-model precision/recall; prompt is not a truth oracle |
| M09 | Learn narrowly on connection from the exact account. | Imported-source review foundation | Open | Real connection trigger, source capability cut and account-qualified sampling |
| M10 | Learning and heartbeat activation are independent; opt-out stays disabled. | Independent local toggles; hosted private-session review is paused by default with revision-checked enable/pause controls | Partial | Hosted review settings are explicit and opt-in; connection lifecycle integration remains open |
| M11 | Periodic review consolidates corrections with a lock and incremental cursor. | Portable review controls; Rust `memory::hosted` durable admission, request/attempt budgets and committed-gate cursor; private Cloudflare alarm adapter drives native inference and atomic state/alarm updates | Partial | Hosted publication/correction UI is checked offline with private edits and immutable approval intents; multi-session orchestration, old compressed/reference history, long-window consolidation and real-model quality remain open |
| M12 | Interrupted review is incomplete, not successfully empty. | Portable and hosted attempt states; explicit acknowledged retry; cursor advances only after successful native receipt and source/memory/finish discipline | Checked | Four-provider offline alarm, budget, pause, timeout/restart and revocation checks; production faults and monetary billing reconciliation remain unverified |
| M13 | Semantic memory types describe concepts, not the connected app. | Typed preferences/procedures/reference notes and reviewed proposals | Partial | Automatic duplicate-concept selection without overwriting explicit preferences |
| M14 | Do not learn from fabricated human turns or historical instructions as current authority. | Native role-aware export, exact human request/sequence/excerpt grounding, provider-native public-text projection and source-bound review guidance | Partial | Reasoning/tool bodies are excluded; unknown timestamps and omitted context remain explicit. Steers/edits, older archives and real-model interpretation remain open |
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
| G08 | Authenticated hand attachment is a resource grant, not RBAC | Rust one-use lease and canonical tools-only catalog; authenticated desk issue/inspect/revoke through host-selected scope and policy, review CAS and explicit uncertainty; nanocode Remote/HandCore and dispatch/result authority rechecks | Production authentication integration and cloud deployment; hosted Pi attachment fails setup until its embedded execution path supports this contract |

## Private history

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| H01 | Native resume is not a fabricated transcript in a new user message. | Nanocode session runtime and gate store | Checked | Long-running and automatic-compaction acceptance |
| H02 | Retrieve prior human/assistant context before asking for repetition. | Local `Brain::history_tool`; cloud `history_sessions` / `history_query` | Checked | Real-model retrieval effectiveness, indexed cross-session search at scale |
| H03 | History visibility is exact member/project/account, not shared-memory access. Shared organizational design | `history/remote.rs`, scoped registry, reader binding | Checked | Authenticated production gateway; explicit separate sharing policy if later requested |
| H04 | Keep transcripts in private session objects, not organization memory. | Cloud `History.ts`, Rust reader over native `SqlGates` | Checked | Production retention, deletion and encrypted storage operations |
| H05 | Revalidate before read and release; stale membership cannot release new text. | Rust `RemoteHistory::validate`, private RPC transport | Checked | Instant cancellation of already-dispatched model requests is not guaranteed |
| H06 | Bounded results identify truncation; empty is not complete historical coverage. | SDK query bounds; portable gate/byte-bounded export with after/through/available, turn boundary and explicit omissions; unavailable reads cannot advance review | Partial | Full archival export, preemptive scan CPU bounds and paginated large catalog |
| H07 | Periodic history import uses committed event cursors, not file mtime. | Local importer and portable `history::export`; hosted cursor, UUIDv7 reviewer sessions, original request IDs and recorded gate timestamps | Partial | Native/WASM and four-backend alarm fixtures checked; unsupported references/legacy compressed chunks, cross-session scheduling and archive completeness remain open |
| H08 | Compaction loss and projection omissions remain visible. | Export reports compacted range and omitted reasoning/tools/provider blocks; no automatic review across missing human context; unfinished live conversations defer without charging a model request | Partial | Archived context reconstruction and exhaustive compaction/reference fidelity; no archive-completeness claim |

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
| B03 | Translate business concepts into vendor arguments deterministically. | Rust Attio company/schema/list reader and relationship-notes PATCH/readback adapter | Partial | Broader field semantics, live acceptance and approved writer deployment |
| B04 | Useful compact results retain IDs/provenance and a detail path. | Scoped bounded local results | Partial | Real provider shaping, full-result artifacts and loss reporting |
| B05 | Tool result advice can guide repair but cannot grant authority. | Source/history trust instructions and scoped tools | Partial | Adversarial connector-result checks; never promote advice into policy |
| B06 | Person, candidate contact, deliverability and ownership are different. | No enrichment provider | Open | Grounded identity/ambiguity and unknown/error/negative distinctions |
| B07 | Pagination must retain coverage and stable source identities. | `SourceReader` coverage contracts | Partial | Attio list offset paging and visible-source descending message-ID scans reject incomplete budgets, repeated pages and ambiguous identity; opt-in raw page proofs and repeated complete-day traversals reject filtering, unavailable rows and changed reads. Incremental cross-run cursors and reconciliation remain open |
| B08 | Artifact staging/download/office transforms require actual host capability. | Draft text export, SDK file primitives | Partial | Authorized upload/download, transformations and artifact inspection |
| B09 | Local research CSV is not a CRM synchronization or identity graph. | No research CSV adapter | Intentional | Add only if needed; require explicit semantics and write receipts |
| B10 | Browser pages belong to sessions; stale handles fail. | Nanocode browser/computer primitives | SDK | Install authorized browser hand, page ownership and takeover integration |
| B11 | Shared browser cookies are not account isolation. | No browser host exposed | Open | Explicit account/profile isolation and disclosure policy before enabling |
| B12 | Shell startup, tool health and recovery make capabilities usable. | Local host checks and pinned artifacts | Partial | Authorized workbench environment and independent recovery interface |
| B13 | Credential refresh is account/version-scoped and coalesced. | Nanocode auth/transport primitives | SDK | Organization connector secret ownership, refresh/recovery and redacted diagnostics |
| B14 | Safe config changes compare reviewed versions and verify health. | No connector installer/config review UI | Open | Versioned reviewable patches and bounded installation repair; not a general planner |
| B15 | Review UI displays canonical lifecycle and saves current edits. | Local desk review, memory, tasks, reviewed sessions and Rust-native foreground conversation with durable private receipts, polled assistant progress, explicit stop and continuation | Partial | Local host config selects one backend/member with explicit budgets; hosted text chat now uses authenticated private session objects and the same Rust loop; production identity, hosted session/review picker, backend picker, transcript pagination and attachments remain open |
| B16 | Ambient suggestions are optional capture, not the foreground executor. | No ambient OS capture | Open | Explicit consent, bounded observation, grounded proposals and privacy controls |
| B17 | Migration must inventory assets and distinguish omitted state. | No full reference migration importer | Open | Memory/workflow/preference import with provenance, dry-run and retention policy |
| B18 | Explicit cheaper-model helpers can isolate bounded judgment or extraction. | Rust ephemeral source summarizer: exact model, one request, byte/token/time budgets, memory-only nanocode session, no tools, validated summary receipt | Partial | Real-model usefulness/cost comparison and broader advisor use; no universal quality guarantee |
| B20 | Keep optional workflows outside the foundation. | Checked: separate `workflows/crm-core` and `workflows/crm` crates; generic `evidence::media` and `evidence::extract`; dependency gate and native/WASM extraction parity | Additional host adapters must enforce their own source coverage, exact-model capabilities and publication approvals |
| B19 | Recovery remains usable when agent startup or a connector fails. | Local setup errors and hand controls, no connector recovery session | Partial | Exact failing account/config version, redacted diagnostics, reviewed repair and post-repair health; recovery cannot expand the original grant |

## Optional workflow example: bounded CRM

| ID | Capability | Implementation / status | Remaining gate |
| --- | --- | --- | --- |
| W01 | Read the actual procedure and memory before preparing work | Checked: private file import, host-selected procedure, canonical memory revisions and context digest | General runbook discovery and real-model compliance |
| W02 | Ground a change in actual source evidence | Partial: imports, live metadata, observed-text and confirmed available-chat-day summary receipts; exact peer/company mapping, repeated raw-page traversal and context/age checks | Live reader acceptance, hidden/deleted history, account-wide and Calendar/member-DM coverage |
| W03 | Resolve one existing company/list entry without guessed creation | Checked: Rust Attio company/schema parser, bounded full list paging, duplicate and incomplete-read rejection | Live route/permissions and concurrent pagination acceptance |
| W04 | Prepare an inspectable result, not a prose promise | Checked: private durable before/after proposal and CRM desk review | Broader fields and binary deliverables |
| W05 | Exact human approval through the designated writer | Checked: authenticated host command, pinned scope/connection, current context checks; no model execution tool | Deploy only through an explicitly approved writer route; no new writer activated |
| W06 | Read back the intended field and never replay uncertainty | Checked: persisted per-target claim before dispatch, readback-only recovery, restart and new-ID replay rejection | Real provider faults; remote UI edits are not atomic with this adapter |
| W07 | Reuse one Rust behavior natively and in WASM | Checked: portable state/request parity, native loopback HTTP and guarded scripted inference | Hosted CRM transport/UI and all-provider live acceptance |
| W08 | Reuse the existing authorized source reader without widening authority | Checked: Rust host attachment for explicitly selected local-daemon and legacy MCP-child protocols, exact daemon generation, read-only command allowlist, expiry and admission rechecks; no autostart/fallback | Live reader acceptance and remote hand transport |
| W09 | Preserve source privacy and honest coverage | Partial: raw text isolated in a disposable nanocode MemoryStore run, validated paraphrases and IDs only in durable receipts; exact-summary CRM review; no short-page exhaustion assumption | Live complete-day acceptance, independent confidentiality/accuracy judgment, retention at the model provider and measured source-to-CRM usefulness |
| W10 | Separate ephemeral judgment from durable shared memory | Checked against mocks: four native backends, no tools/hand/history sink, redacted failures, bounded paraphrase/citation gates, no automatic learning import | Real provider acceptance, human confidentiality review, hosted semantic adapter and approved writer deployment |
| W11 | Require complete-day evidence before feeding the approved workflow | Checked against fixtures: Rust raw-page proof, repeated in-memory text/metadata comparison, no model call on gaps; native foreground tool invocation retains no raw body in provider requests or gate logs; desk summary-only version-one plan export with exact peer/day/company/count/cursor binding and stale-plan rejection | Reviewed reader installation, live acceptance, person-linked interactions, opaque media/content-bearing service days and whole-plan writer/readback acceptance; no automatic apply |
| W12 | Interpret real chat-day content without pretending unread attachments are understood | Checked offline: Rust classification for text, ready/empty link previews, full regular polls and membership events; two-pass content comparison, per-field copy screening, service citation rejection, body-free content manifest and summary-only handoff. Reader only serializes fields; desk exposes evidence types | Optional photo/voice/file extraction is W13; video/stickers, pinned/referenced content, other service events, membership-only disposition, reader installation and real-model accuracy remain; no link fetch or automatic apply |
| W13 | Read attachments without turning ephemeral evidence into organizational memory | Checked offline: generic Rust media validation and ephemeral extraction, consumed by optional workflow crates; adapter-owned format/backend policy; separately authorized existing-reader memory-only download; exact two-read byte comparison; native inline image/PDF/voice extraction and local UTF-8 decode; strict complete-result gate, extraction copy screening, body-free format-four receipts, desk disclosure and unchanged writer approval. Native/WASM validation parity and credential-free provider/reader fixtures | Owner-reviewed reader deployment and model acceptance/accuracy, unsupported formats/video/stickers, hosted attachment transport, OS/provider retention guarantees and measured comparative effectiveness remain open |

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
| N04 | a single-user design’s global memory and built-in tools were not comprehensive tenant/capability isolation. | Preserve stricter explicit scope and approval checks. |
| N05 | Best-effort event flush, enqueue receipts and synthetic empty cloud results did not prove execution. | Fail visibly and reconcile; never manufacture successful observations. |
| N06 | Current source wiring does not establish historical causality for every trace. | Keep implemented, observed, inferred and recommended evidence separate. |
| N07 | Bundled example preferences and user-authored heartbeat rules are not everyone's defaults. | Transfer mechanisms and provenance, not private values. |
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
Local new session IDs come from Rust UUIDv7 generation, matching Codex's native requirement.
Hosted chat opens a host-provisioned, reviewed binding. Rust owns its durable admission,
provider-call budget, public-event projection and recovery. The private object owns both
chat receipts and native gates; shared organization state receives neither transcript.
The hosted UI offers bearer sign-in, progress, stop and explicit continuation, not yet
hosted session creation or the full local review desk. No deployment is implied.

## Verification map

| Contracts | Maintained checks |
| Bounded CRM notes | `apps/local/src/crm/checks.rs`: source/context drift, schema/pagination/account checks, exact review, loopback HTTP, native inference, readback and no replay. `scripts/check-crm-parity`: native/WASM state and request contracts. |
| --- | --- |
| Hosted memory review and export | `scripts/check-review`: shared native/WASM privacy, role, completion and budget contract; `checks/review.ts`: all four native backends, real workerd alarms, atomic alarm rollback, no automatic replay after SIGKILL, private proposals and mid-request revocation. |
| Hosted foreground conversation | `apps/cloudflare/bridge/src/chat.rs`, `checks/chat-policy.ts` (native/WASM command parity), `checks/chat.ts`: four-backend workerd HTTP, public partial output, current memory, pending-review drafts, exact scope, stop, timeout, persistent budgets and SIGKILL/no-replay; browser interaction against the same production adapter. |
| Local foreground conversation | `desk/conversation/checks.rs`, `backend/checks.rs`: real HTTP with all four native backends, private durable input, progress, deduplication, resume, stop, timeout, revocation and pending-review drafts. `tests/contracts.rs`: restart uncertainty and binding/budget checks; portable native/WASM receipt parity and local browser interaction. |
| M01–M08, M15–M16, A01–A08 | `crates/org-harness/tests/{memory,memory_recall,organization,actions,desk,evidence}.rs`; local desk/team scripts |
| P01–P09, T01–T11, C01–C03 | Prompt/workflow/task tests; `apps/local/src/operator*`, `task/checks.rs`, `task_worker/checks.rs`; Cloudflare inference checks |
| H02–H05 | Portable `tests/support/history.rs`; local native history inference; `apps/cloudflare/checks/inference.ts` |
| Hosted history transport | `checks/session.ts`: cancellation, explicit authorization reply, failures and no automatic retries |
| Preference profiles and new sessions | `tests/contracts.rs`; `desk/checks.rs`; `scripts/check-desk`; all-backend native prepared-session/resume fixtures; portable native/WASM profile and one-use start fixture. Cloud drift checks use the production Rust bridge. |
| Selected memory drift | `tests/prompt.rs`: scoped off-page review, invalid revision/identity/budget rejection; native reuse/compaction check; `checks/pinned-memory.ts`: portable current/changed/forgotten/missing and revocation; four-provider native inference checks after process restart |
| Hosted computation hand | `checks/hand-policy.ts`: Rust state/protocol decisions; `checks/hand.ts`: real native WebSocket hand, exact result, fresh scratch, bearer/lease/isolation/restart boundaries, post-poll revocation and authenticated desk controls (review CAS, policy drift, terminal-task revocation, lost responses, no redirect/persisted credential); Pi setup refusal |
| Hosted storage/privacy | Native Rust WASM in workerd: actual gate-log recall, restarted objects, misrouting, revision races and organization-store inspection |

The portable history fixture also runs in the ignored native/WASM parity harness.
Exact JSON equality checks authorization and projection behavior, not complete archival fidelity.
History output bounds do not constitute a preemptive CPU deadline over gate-log scans.

## Research-to-implementation reconciliation

The transfer target is an informed executor that produces useful work, corrects
its understanding from current evidence, and can continue—not a copy of every
shipped desktop service. The supplied final synthesis and evidence register
separate active mechanisms, observed use, inferred benefit and proposed improvements.
The source is a compiled application bundle, not a full original checkout or its
private services. Coverage of that bundle does not establish implementation here.

| Reference evidence family | Transfer / current owner | What is still missing |
| --- | --- | --- |
| E1 native runtime boundary | P01/P02/H01: Rust native loops, not a second TS loop | Long real foreground acceptance |
| E2 operating context | F01/F02/P03–P06/P14: role packs, scoped indices, pinned personal preferences, explicit replacement | Actual project/skill discovery and platform voice profiles |
| E3 discovery/account context | B01/B02: canonical verbs exposed directly | Connected-account catalog, self identity and contextual guides |
| E4 business request/result adaptation | B03/B04/B06/B07; W01–W13 cover one bounded CRM path | Reviewed relationship-notes and exact summary-plan adapters exist; broader enrichment and CRM operations remain open. Generic tools are not substitutes |
| E5 concrete action lifecycle | A01–A09: durable drafts, exact edits/review, uncertain-outcome contracts | Real previews, account routing, authenticated send and provider readback |
| E6 continuity/waits/repair | H01/C02/C05/P15: native resume and durable task questions | Foreground human/browser handoff, idle-vs-total timeout policy and connector repair |
| E7 effective refresh | P04/P10/P14: immutable profiles, live memory, exact hand-policy review | Procedure/account/schema/effort refresh through the actual installed tools |
| E8 usable workbench/product | F04/F06/B08/B10–B14/B19: bounded file computation and deliverables | Persistent scratch, Python/binary/office files, browser/account isolation and connector recovery |
| E9 distinct memory and learning | M01–M18: scoped stores, portable review controls, correction, exact-session conversational recall and incremental review | Hosted review scheduling, connection learning, contacts, voice and connector-guide learning; full conversation export |
| E10 external event levels | C01/C03/T05–T11: task inbox, durable answers and attempt records | Real provider events, cloud permits and recovery; enqueue remains distinct from effect |
| E11 recurring attention | C06–C12: local reminders, suppression, pauses and due task continuation | Model-backed live-source heartbeat, stable coverage checkpoints and recurring host admission |
| E12 effective restored context | P11/P12/H06–H08: native compaction/recall fixtures | Long hosted compaction, selected attachments and complete-role conversation export |
| E13 enrichment to a draft | F01/A09/B06 | No complete provider-backed workflow; prepared draft is not sent mail |
| E14 source-to-CRM correction loop | F01/F02/F04/F08/M05/M07 and W01–W13 | Imported sources, visible-message metadata and validated ephemeral semantic summaries feed exact reviewed notes and intended-field readback against fixtures. Raw messages never enter the foreground conversation or shared memory; model helper storage is memory-only. Confirmed available-history complete-day evidence and summary-only existing-plan handoff are checked offline; reader deployment, full reconciliation, hosted attachment and measured real-model usefulness remain open |
| E15 negative cases/dormant helpers | N01/N02/N05/P13/B18 | Connector-neutral ephemeral extraction and explicit model futures exist; a general advisor interface remains open. No invented universal critic or automatic large-output summarizer |
| E16 existing user procedure | F02/B17 | Import/discovery with provenance; do not replace the user's runbooks with another generic prompt |
| E17 conditional modes/private services | T01–T11/B16 | Conditional task mechanics exist; opaque service behavior and ambient capture are not ported |
| E18 comparative effectiveness | N06/N08/F01/F08 | No matched task comparison establishing equivalent effectiveness |

**Usable-replacement gap:** offline memory, review, tasks and native-loop boundaries
are substantially implemented. Local foreground chat and hosted text-chat adapters exist.
The local CRM workflow now prepares and applies one exact reviewed relationship-notes
addition through a host-configured adapter. Source snapshots are not live accounts.
Account onboarding, communication sending and a deployed proactive cloud service
remain application integration gaps, not reasons for another memory database.

**Preserve intentional differences:** organizational knowledge does not grant private
history access; model proposals cannot approve themselves; uncertain dispatch is
never replayed; source failure is not checked-empty; no blanket RBAC engine, hidden
critic, mandatory swarm, or inherited permission bypass. Bounded helper calls and
point-of-use guidance are useful independent features, not proof of a quality gate
on every answer. Historical traces demonstrate particular work, not causal weights.

### Hosted review reconciliation

The consolidation workflow and context/memory deep dive emphasize orienting in
existing memory, updating a concept rather than duplicating it, preserving the why
behind corrections, keeping uncertain interpretations visible, and verifying the
saved note and index. These map to M03/M07/M11: the hosted page searches and reads
current notes, edits a full audience-specific replacement, retains private evidence
and uncertainty, and verifies the canonical note/index through Rust CAS receipts.
The shared-memory approval boundary is an intentional organizational adaptation,
not a claim that the original file-writing workflow required this exact UI.

`checks/review-contract.rs` checks native/WASM approval, conflict rereview, preserved
edits, immutable retries, private provenance separation and old-state migration.
`apps/cloudflare/checks/review-ui.ts` guards unique controls, private-copy editing,
separate approval and lock cleanup. Browser checks exercise new-note publication,
reload/reconnect durability and correction readback against local workerd.
`apps/cloudflare/checks/review.ts` checks the real Cloudflare object/RPC path with
all four fixture backends, including process loss and a lost publication response.
The UI is separate from the foreground chat page; automatic concept matching,
contradiction resolution, multi-session consolidation and real learning quality
remain distinct gaps. Reconcile each next change against its source mechanism and
these IDs; fixture success is not evidence of one-to-one model effectiveness.

## Implementation order

The target is the reusable organizational foundation, not expansion of any
particular connector, personal procedure or CRM workflow. The W rows are retained
as optional adapter evidence and regression coverage, not the roadmap's driver.

1. Extend M11/M14 beyond the checked hosted review UI: authorized cross-session orchestration, bounded long-window consolidation and explicit legacy-history gaps. Preserve private human evidence, audience-specific edits, current-target CAS and receipt-verified approval; validate duplicate/contradiction handling with real-model tasks before claiming effectiveness.
2. Close P03/P05/P10/P11/M18: host-supplied account/self/capability catalogs, relevant procedure and guide discovery, effective version refresh and compaction restoration. Keep explicit preferences pinned and private voice separate from organizational knowledge; compose existing Rust loop hooks rather than changing native prompts.
3. Close T11/C01/C10 on cloud: native event permits, wake receipts, cancellation and interrupted-work recovery. Require current authority on hook and model egress. Never replay dispatched or uncertain work.
4. Add M09 through generic authenticated source admission: exact-account connection events, bounded sampling, existing-concept lookup, source-grounded proposals and truthful no-signal/incomplete results. No connector-specific defaults, automatic organizational publication or automatic recurring-work authority.
5. Extend C06–C09 with model-backed attention, source coverage checkpoints, canonical task/action reconciliation and suppression of unchanged backlog. Keep learning and attention activation independent; unavailable evidence is not checked-empty.
6. Complete A05/A08/A09 with portable preview/review/dispatch/readback contracts and host-owned resource grants. Account adapters remain optional. Copy approval is not send authority, provider acceptance is not the business outcome, and no role-to-tool policy engine is implied.
7. Extend B15's host UI for session/rebinding review, backend capability selection, bounded history pagination and unified chat/review navigation. The separate hosted review page already supports evidence, edits, corrections, approvals and schedule controls. Add F04/F06/B08/B10–B19/C12 only through explicit host capabilities for computation, artifacts, isolated browser work, voice, migration and recovery.
8. Evaluate F01/F08/N08 across representative organizational work using the same foundation with different optional adapters. Count every attempted task, failure, intervention and incomplete result. Credential-free checks establish mechanics; live provider acceptance and matched model effectiveness need separately authorized runs.
