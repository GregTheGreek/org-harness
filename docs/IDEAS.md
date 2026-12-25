# Capability ledger

Stable IDs track behavior, owning code, validation and remaining acceptance gates.
Checked mechanics do not establish model effectiveness or production readiness.
Reconciled against the implementation on December 25, 2026. Credential diagnostics,
hosted session APIs, portable headless control parity and space management are checked below; remaining host and
effectiveness gates stay explicit. The host serves no UI. The separate static
source under `apps/ui` has no execution authority. Human approval remains required.

## Status meanings

- **Checked:** the named mechanical contract has credential-free automated checks. This does not establish model effectiveness or production readiness.
- **Partial:** working pieces exist, but the row's full behavior or integration remains incomplete.
- **Open:** no working application implementation of the described behavior.
- **SDK:** reuse nanocode's existing primitive. Its availability alone does not prove application integration.
- **Intentional:** retain the useful lesson without copying unsafe, dormant, incompatible or unproven mechanisms, or defer presentation explicitly outside this backend scope.

Native and Cloudflare suites use scripted models. A bounded live Codex check also covers draft persistence, restart and corrected-memory retrieval. No row claims identical model effectiveness, cloud deployment or business success.
An item is not closed merely because its schema, prompt or underlying SDK capability exists.

## Decisions for partial items

All 42 Partial rows have an explicit disposition in their remaining-gate column:

| Decision | Rows | Meaning |
| --- | --- | --- |
| **Finish** | 25 | Required foundation or host-composition work, bounded by the named exit gate and S1–S5 workstream below. Reuse existing SDK primitives first. |
| **Validate** | 10 | No additional generic mechanism is justified yet. Keep the existing behavior and run the named acceptance check; implement only a demonstrated gap. This is not a passed acceptance result. |
| **Adapter-only** | 7 | Excluded from the foundation build queue. Retain existing optional code and regression coverage; an enabled adapter must satisfy its own gate before use. This is not a claim of parity for that adapter. |

These decisions do not turn Partial into Checked. A mechanical test, a real-model
behavioral check and production acceptance are different gates. The excluded
expansions in each row are not a deferred promise to rebuild the whole desktop
product. Reopen one only for a concrete required workflow or host capability.
The implementation order groups overlapping rows into five named workstreams,
with shared-space host composition alongside S2/S3, not 25 independent subsystems.
Each delivery includes its relevant validation rows. The committed foundation queue
also includes the selected Open items M09, M18 and the portable part of A09;
the other Open rows are not implicit build commitments.

## Architecture rule

The [SDK reuse map](SDK.md#reuse-boundary-across-the-upstream-organization) covers
all 18 active public upstream repositories. Reuse their existing primitives
before adding code here; preserve destination-repository API/design conventions.
Source availability does not establish licensing, installed compatibility or a
passed acceptance gate. The minimal generic native-hook fork remains necessary;
new platform reuse must retain that contract rather than move policy into TS.


| Layer | Existing primitives | Application responsibility |
| --- | --- | --- |
| Nanocode Rust core/runtime | SQL, gate log, query projection, lifecycle hooks, inbox, subagents, Code Mode, hands | Add a generic primitive only when these cannot express the contract. No application-specific policy in the SDK. |
| Rust organizational harness | `Brain`, scoped stores, `HarnessPolicy`, portable `org-harness-desk` controls, backend adapters, task permits, history policy | Memory, source authority, executive guidance, review, task and attention semantics |
| Cloudflare host | Nanocode-ts SQL and native runtime bridge, Durable Object storage/RPC | Authenticated admission, object routing, secrets, deadlines, scheduling and transport. Decisions remain in Rust. |
| Presentation (separate project) | None bundled | Future clients consume canonical commands and receipts. Human approval cannot be inferred from client text or model output. |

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
| F01 | Own the useful business result, not merely explain it. | `packs/executive`, `packs/business_development`; native operator | Partial | **Validate.** Run a bounded organizational goal through the existing native operator and inspect its useful artifact/effect and precise blockers. Keep the role policy; do not build a second goal controller or score confident prose as success. |
| F02 | Read the user's actual procedures rather than invent a new workflow. | Rust versioned `catalog`, `ProcedureRegistry`, `ContextSnapshot`; metadata discovery and exact-revision reads in native loops | Checked | Host admission must supply the actual approved project/runbook content; no filesystem crawler or automatic execution of procedure-like memory. Scripted next-call checks do not prove real-model compliance. |
| F03 | Structured sources first; browser fallback for missing capability. | Host-reviewed account/capability catalog, exact installed tool contract validation and explicit health | Partial | **Adapter-only.** S1 admission is implemented; each installed source/browser adapter must bind the actual account, health, schema, coverage and host grant. Browser fallback and every connector are not foundation deliveries. Catalog metadata cannot authenticate an account or install a tool. |
| F04 | General computation, file joins and scripts complement business tools. | Rust `integrations/workbench`, nanocode virtual filesystem/shell, explicit durable hand-tool registration | Partial | **Finish S2.** Connect bounded private artifact revisions to hand inputs/outputs so multi-step computation can resume without copying datasets through chat. Retain explicit readback and fresh sandbox calls. Persistent host terminals, Python runtimes and package installation are optional hand capabilities, not a second execution engine in the harness or Durable Object. |
| F05 | Inspect failures, repair arguments and continue useful work. | Native loop, typed errors, tool-aware guidance | Partial | **Validate.** Exercise malformed arguments, stale IDs, unavailable tools and denied access through a representative installed adapter. The native loop and typed repair guidance already exist; add only repairs demonstrated by a failing case. Never use credential or permission escalation as recovery; adapter-specific work is P15. |
| F06 | Return useful files/URLs through a deliverable interface. | Rust versioned artifact store, native model tools and desk preview/edit/download | Partial | **Finish S2.** Add bounded private binary artifact/attachment transport, exact-version download and non-executing previews alongside UTF-8 deliverables. Host-returned HTTPS references must disclose whether content was fetched and verified. No arbitrary URL fetch/proxy or automatic public hosting. |
| F07 | Progress by meaningful phases; self-contained evidence-backed handoff. | Role packs and task outcome tools | Partial | **Validate.** Have a human assess a long workflow for meaningful progress, usable handoff, evidence and unresolved work. Role packs and task outcomes exist. No extra progress agent or mandatory phase machine without an observed failure. |
| F08 | Completion is proportional readback, not exit status or enqueue acknowledgment. | Action receipts and task states | Partial | **Validate.** Run a permitted effect through its adapter and compare the intended fields and requested source coverage. Generic receipts and task states exist; mocks are not live acceptance. Do not turn this into a universal business-success verifier; adapter receipts remain A08. |
| F09 | Concrete follow-up proposals instead of vague offers. | Task catalog, source-grounded learning proposals | Partial | **Finish S5.** Use the canonical task catalog for source-backed follow-up proposals, then separately review recurrence, scope and budgets before activation. Reuse the S4 scheduler; do not create a second workflow-card database or infer recurring authority from a suggestion. |

## Prompt and loop

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| P01 | Preserve native model/tool loop and authentic upstream prompts. | Nanocode Rust backends; `integrations/nanocode` and compatible Claude adapter | Checked | Broader live model compatibility and matched work quality |
| P02 | Layer operating policy separately from native prompts. | `ContextSnapshot`, `HarnessPolicy`, role packs | Checked | Additional credential routes and live provider acceptance |
| P03 | Inject current scope/account/date and relevant indices on admitted input. | `UserPromptSubmit`, `TurnContextSource`, `Brain` | Checked | Real connector metadata; hosted foreground has bounded current-authority provider egress, while hosted task hooks/egress check admitted events; aggregate budgets and crash-boundary qualification remain open |
| P04 | Preferences are pinned; live memory is separately refreshed. | Rust complete personal preference snapshot and fingerprint; per-turn additions/changes/removals check plus every selected memory revision, independent of index pagination | Checked | Legacy string preferences are explicitly unreviewed; catalog-backed platform voice/procedure refresh is checked in P05/F02/P10. No erasure of retained prompt/history text |
| P05 | Writing voice belongs to the right user/platform. | Rust catalog platform selection references pinned personal preference revisions; drift and reviewed replacement use existing memory | Checked | Real writing quality remains unverified. No voice database, automatic style learning, shared personal voice or silent preference refresh. |
| P06 | Instructions must match the installed tool mode and schemas. | `core/harness/src/prompt/workflow.rs`, manifest selection | Checked | New connector direct/Code Mode contracts must receive boundary checks |
| P07 | Pre-tool hooks enforce identity and current authorization. | `HarnessPolicy`, native Rust loop guards and compatible Claude hook bridge | Checked | Portable reviewer now checks source/attempt/membership at tools and every provider request; future host capabilities and recovery paths must participate |
| P08 | Conditional Stop policy enforces durable task handoff, not universal criticism. | `HarnessPolicy::task`, native blocking stop guard | Checked | Hosted task permits are connected; broader crash-boundary and real host/provider acceptance remain |
| P09 | Hook failures fail closed; interrupted hooks are not silently repeated. | Nanocode native lifecycle receipts and simulator invariants | Checked | Production recovery of every interrupted hook phase |
| P10 | Configuration changes need effective refresh, not new wrapper objects. | Rust catalog pins account/configuration, procedure bodies, capability descriptions/schemas and exact backend/model; installed-contract check and current-authority hooks/egress | Checked | Actual native next-call/restart checks cover reviewed replacement, not hot swap. Hosts still own tool-mode/effort, secrets, routing and transports; a newly exposed setting must receive its own effective-change check. Old sessions/tasks fail closed after catalog drift, never rewrite history. |
| P11 | Compaction restores selected procedure, identities and unresolved work. | Nanocode native compaction; local scripted compact/next-turn check | Partial | **Finish S3.** Exercise hosted automatic compaction and next-turn restoration of the selected procedure, identity, artifact references and unresolved task. Restore through native context/hooks. Old proprietary archives and reconstruction of discarded content are excluded. |
| P12 | Attachments, server instructions and task reminders are effective context. | Native SDK supports attachments; app primarily text tools | Partial | **Finish S3.** Carry authorized attachment references, selected server guidance and task reminders through resume/compaction, including unavailable/changed attachment errors. Reuse S2 artifact admission and native input types; do not paste every file or tool payload into prompts. |
| P13 | Optional advisor calls are explicit, not a mandatory critic. | Native model/tools can compose bounded helpers | Intentional | No hidden universal critic; the application helper interface is tracked separately in B18 |
| P14 | A reviewed replacement creates a new immutable session, not a rewritten conversation. | Local and hosted Rust session APIs; `SessionRegistry::prepare/claim_start`, stale review rejection and same-ID receipt recovery | Checked | Local/hosted foreground uses the existing Rust loop. Bounded catalog/transcript paging remains H06/S2; startup claims do not prove model completion. |
| P15 | Small pre-tool repairs reduce friction without inventing authority. | Installed-tool guidance and typed repair errors | Partial | **Adapter-only.** Keep generic typed errors and installed-tool guidance. Implement path/schema/skill argument repairs only inside an enabled adapter after a demonstrated failure, with observable repaired arguments. Exclude a central permissive rewrite layer or account/permission guessing. |

## Memory and learning

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| M01 | Keep transcripts, sources, semantic memory, preferences, actions and attention distinct. | Separate Rust stores and private session gate logs | Checked | Retention/deletion across backups and future connectors |
| M02 | Shared organizational knowledge with narrower project/personal boundaries. | `core/harness/src/organization`, scoped memory access | Checked | Production identity; multiple project memberships per principal |
| M03 | Default reusable knowledge to organization scope only with publication authority. | Local and authenticated hosted review APIs; explicit audience, separately saved copy and Rust approval | Checked | Human sanitization and live deployment remain unverified; no automatic raw transcript publication |
| M04 | Index first, retrieve relevant bodies, avoid universal note injection. | Memory index pages, `memory_search`, `memory_read` | Checked | Retrieval relevance and semantic recall on real tasks |
| M05 | Mutable facts require fresh source verification. | Observation/save age, source tools, workflow guidance | Partial | **Validate.** Check that an agent encountering stale memory consults a current authorized source and reports unavailable evidence honestly. Age/provenance guidance already exists. Live reads belong to source adapters, not a new universal freshness oracle. |
| M06 | Preserve provenance and distinguish inference from observation. | Note provenance, exact source revisions, uncertainty | Checked | Retained provenance is metadata, not authentication of an external source or proof that an interpretation is true. Semantic extraction quality and external source identity remain unverified. |
| M07 | Correct existing concepts, keep index consistent, verify persisted result. | Local typed revision-targeted proposals; hosted human-selected target inspection, saved edits, CAS correction, index/readback and receipt reconciliation | Checked | Hosted model proposals do not yet carry typed correction targets (M13). Real consolidation, automatic target selection and contradictory evidence handling remain unverified. |
| M08 | Prefer no learning over weak guesses; review before publication. | Bounded reviewer, `org_learning_propose`, candidate review | Partial | **Validate.** Assess grounded learning, missed corrections, weak-signal abstention and contradiction handling with human-labeled examples and later authorized real-model runs. Publication controls are implemented; no amount of fixture coverage proves semantic precision/recall. |
| M09 | Learn narrowly on connection from the exact account. | Imported-source review foundation | Open | Real connection trigger, source capability cut and account-qualified sampling |
| M10 | Learning and heartbeat activation are independent; opt-out stays disabled. | Independent local toggles; authenticated `memory_review` starts paused per private foreground session and checks revisions on enable and pause | Partial | **Finish S5.** Carry the existing independent learning/attention controls through connection events and hosted schedulers. Explicit disablement must survive reconnect, restart and changed accounts. Reuse controls, not another settings service; enabling one cannot enable the other. |
| M11 | Periodic review consolidates corrections with a lock and incremental cursor. | Portable review controls; Rust `memory::hosted` durable admission, request/attempt budgets and committed-gate cursor; shared private alarm drives native inference and commits review state and scheduling together | Partial | **Finish S3.** Coordinate bounded reviews over the same authorized member/project/account session catalog with per-session cursors and a consolidated private review queue. Keep private evidence at its authorized owner; only reviewed copies enter shared memory. Resolve overlapping windows, conflicts and interrupted runs; no organization-wide transcript crawler. |
| M12 | Interrupted review is incomplete, not successfully empty. | Portable and hosted attempt states; explicit acknowledged retry; cursor advances only after successful native receipt and source/memory/finish discipline | Checked | Four-provider offline alarm, budget, pause, timeout/restart and revocation checks; production faults and monetary billing reconciliation remain unverified |
| M13 | Semantic memory types describe concepts, not the connected app. | Typed preferences/procedures/reference notes; local reviewer can target an exact existing revision, hosted human editor selects kind/target | Partial | **Finish S3.** Let the hosted reviewer propose a typed existing concept ID/revision plus evidence and conflict rationale after reading it. Its current draft schema has no typed kind/target; a textual conflict in uncertainty is not that contract. The member still inspects/approves the replacement. Avoid automatic merges, preference overwrites or a new vector/knowledge-graph store. |
| M14 | Do not learn from fabricated human turns or historical instructions as current authority. | Native role-aware export, exact human request/sequence/excerpt grounding, provider-native public-text projection and source-bound review guidance | Partial | **Finish S3.** Cover supported human steers/edits and distinguish host-generated event input from human intent before enabling review of additional session types. Preserve request identity and explicit omissions. No fabricated human messages or automatic ingestion of old private archives. |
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
| G02 | Reuse the instance's enabled backend rather than forcing Claude | Checked for `Session.connect`, local operator, task worker and reviewer across four backends. The example Cloudflare host enables Claude and Codex. Its Codex fixture exercises device sign-in, sealed vault, native tool use, reviewed organization memory and session isolation through the SDK relay client. | Verify live subscription, relay deployment, real provider limits and autonomous hosted task turns. Other host transports need separate qualification. |
| G03 | Required hooks cannot silently downgrade | Checked: required manifest hooks, SDK unsupported-backend rejection and WASM capability negotiation | Identical patched SDK trees and tree-bound WASM receipts required; stale artifact rejected. Native Codex/Pi guard request IDs and all four WASM backends checked, with unpatched native/WASM negative controls; exhaustive compatibility remains |
| G04 | Generic lifecycle primitives belong in nanocode Rust | Implemented: read-only turn-start/resume/pre-tool/stop guards, native adapters, three simulator mutations | The earlier SDK-wide run had recovery/parity and memory-gate failures also reproduced on its pre-change baseline. That is historical evidence, not a fresh green or red verdict; the pinned SDK still needs its own full release gate, separate from application checks |
| G05 | TS transports data, never copies memory/approval policy | Checked: single callback bridge; Rust policy owns every decision | Keep future host additions thin |
| G06 | History, memory and tools retain the same scope across backends | Checked: all four local workerd native-loop fixtures, mixed-backend private recall, restarts, task input/follow-up, denied acceptance and mid-turn revocation; native/WASM guard results match | Live providers, the full mixed-backend matrix and exhaustive crash/compaction acceptance |
| G07 | No fallback to a different backend or missing guards | Checked: unavailable policy fails closed, rejected work stops, tool-boundary revocation prevents next model egress | Full recovery fault-injection sweep and deployment |
| G08 | Authenticated hand attachment is a resource grant, not RBAC | Rust one-use lease and canonical tools-only catalog; authenticated desk issue/inspect/revoke through host-selected scope and policy, review CAS and explicit uncertainty; nanocode Remote/HandCore and dispatch/result authority rechecks | Production authentication integration and cloud deployment; hosted Pi attachment fails setup until its embedded execution path supports this contract |

## Private history

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| H01 | Native resume is not a fabricated transcript in a new user message. | Nanocode session runtime and gate store | Checked | Long-running and automatic-compaction acceptance |
| H02 | Retrieve prior human/assistant context before asking for repetition. | Local `Brain::history_tool`; cloud `history_sessions` / `history_query` | Checked | Real-model retrieval effectiveness, indexed cross-session search at scale |
| H03 | History visibility is exact member/project/account, not shared-memory access. | `history/remote.rs`, scoped registry, reader binding | Checked | Authenticated production gateway; explicit separate sharing policy if later requested |
| H04 | Keep transcripts in private session objects, not organization memory. | Cloud `History.ts`, Rust reader over native `SqlGates` | Checked | Production retention, deletion and encrypted storage operations |
| H05 | Revalidate before read and release; stale membership cannot release new text. | Rust `RemoteHistory::validate`, private RPC transport | Checked | Instant cancellation of already-dispatched model requests is not guaranteed |
| H06 | Bounded results identify truncation; empty is not complete historical coverage. | SDK query bounds; portable gate/byte-bounded export with after/through/available, turn boundary and explicit omissions; unavailable reads cannot advance review | Partial | **Finish S3.** Paginate the authorized session catalog and bound actual gate scanning/decoding, not just returned bytes. Use existing SDK read/query primitives and a measured cancellation/budget contract; report incomplete scans. Full archival export is not a foundation requirement. |
| H07 | Periodic history import uses committed event cursors, not file mtime. | Local importer and portable `history::export`; hosted cursor, UUIDv7 reviewer sessions, original request IDs and recorded gate timestamps | Partial | **Finish S3.** Extend committed cursors to the S3 authorized session coordinator and supported native chunk/reference readers, with restart and overlap checks. A missing/unsupported range remains incomplete. Do not implement a legacy transcript parser or use file mtime as event coverage. |
| H08 | Compaction loss and projection omissions remain visible. | Export reports compacted range and omitted reasoning/tools/provider blocks; no automatic review across missing human context; unfinished live conversations defer without charging a model request | Partial | **Validate.** Keep the implemented compaction/omission reporting and refusal to review missing human context. Verify it against the current retained-history formats and supported projections. Deliberately omit reconstruction of deleted/compacted archives; H07 covers any newly supported reads without claiming archival completeness. |

## Shared spaces

This extension is separate from the original-research partial-item totals above. A space is shared research ground, like a chat channel: its own name, goal, members and notes, owned by the organization instead of one member or project.
The generic SDK guard request-identity fix is shared across native and WASM. The harness owns membership, memory scope, review queues and recorded approvers; the host proves who sent each turn and owns connected-account grants.
This is core organizational composition, not an optional connector. Integrate it
alongside S2/S3, before autonomous cloud tasks and proactive attention. The current
Cloudflare service explicitly rejects space scopes until authenticated host
admission exists. Local member desks sharing knowledge are not shared conversations.

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| S01 | Any member creates a space with a goal, contributors and viewers; private sessions keep working alongside. | `organization::Space`, `Scope::space`, scope-keyed stores; authenticated hosted workspace create/member/archive controls through Rust `desk::hosted` | Checked | Renaming, shared conversation/review transport and execution admission; management alone grants no account or transcript access. |
| S02 | Each turn and each steered message records its sender; the guard rechecks all of them. | `spaces::SpaceTurns`, `Brain::authorize`, `HarnessPolicy` | Checked | Exact-request `Brain::for_space_turn`, composed catalog checks and pre-dispatch authorization tested natively/WASM, including a revoked queued sender and no-tool request. The local desk admits `@agent` mentions from authenticated contributors; Cloudflare space admission remains disabled. |
| S03 | Space proposals wait in a shared queue any contributor can accept, recording the reviewer. | `runtime::spaces::SpaceMember`, `DeskState::apply_as` | Checked | Authenticated shared-queue host routing and current-contributor admission; no bundled UI. |
| S04 | Space-owned drafts, tasks and documents record the contributor who approved, answered or accepted. | `ScopedActions::approve_as`, `ScopedTasks::change_by` | Partial | Task-worker execution and authenticated host control of space-owned tasks. |
| S05 | Space sessions see organization memory and the space's notes only; members find space sessions in history. | `MemoryAccess::shared`, `member_history_tool` | Partial | Hosted history catalog and Cloudflare session admission |
| S06 | A space never uses a member's private connected account. | Space account binding, space-scoped `AccountAuthority` | Partial | Host-side connected-account grants for spaces |
| S07 | Archive keeps history readable; delete removes the space's stored work. | `archive_space`, `delete_space`, `spaces::purge`; hosted archive/reopen controls | Partial | Hosts must delete native transcripts of returned sessions before exposing deletion. The workspace API deliberately exposes no deletion until cleanup is composed. |
| S08 | Members chat in a space with attributed, shared history; ordinary posts run no model, `@agent` mentions ask the space's agent. | `spaces::SpaceMessages`; desk `space_create`/`space_member`/`space_messages`/`space_send`/`space_stop` in the shared `Team` handler; local desk runs mentions through `SpaceTurns` and `Brain::for_space_turn` in the space's own session | Checked | Push delivery instead of polling, edits/deletes, steering mentions into a running reply, and agent turns on the Cloudflare host (mentions there report unavailable). |

## Actions and review

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| A01 | Prepare a typed durable work product before human approval. | `actions.rs`, `ActionTools`, local desk | Checked | Real platform/account/destination adapters |
| A02 | Discover canonical actions across sessions before creating another. | Scoped action list/read and metadata index | Checked | Semantic intent deduplication and explicit team visibility policy |
| A03 | Revise the same ID at the exact revision; edits invalidate review. | Action revision CAS and authenticated edit commands | Checked | Hosted action routing and attachments/account changes. |
| A04 | Reply requires structured conversation and parent-message identifiers. | Typed `Destination`; nonempty identifier validation | Checked | An adapter must ground those identifiers in an observed account-bound thread and preview, then verify actual provider threading semantics. Stored strings alone are not an observation receipt. |
| A05 | Human sees current copy/context; copy approval is not send authority. | Exact copy-endorsement, approval/digest and revision contracts; local command API | Partial | **Finish S2.** Compose canonical action read/edit/approval in authenticated hosted APIs. Persist current copy first; reject stale revisions/account drift and return grounded adapter preview context. Approval does not install a writer or independently authorize dispatch; no UI is required. |
| A06 | Model cannot approve, send or accept on the user's behalf. | Restricted manifest, separate host command path | Checked | Audit every new connector and host command against this boundary. |
| A07 | Dismiss only explicit abandonment; never unsend or hide uncertain execution. | `actions_dismiss`, lifecycle restrictions | Checked | Intent quality remains model policy; real provider cancellation is separate |
| A08 | Claimed, dispatched, unknown, accepted and readback-verified are different. | Action state machine and reconciliation demos | Partial | **Adapter-only.** The portable claimed/dispatched/unknown/accepted/verified lifecycle is implemented. Require each enabled writer to supply actual provider identity, intended-field readback and read-only uncertainty reconciliation. No foundation-wide promise of exactly-once delivery or new automatic sender. |
| A09 | External actions need account routing, previews and versioned schemas. | Typed generic action contracts only | Open | Platform adapters preserving kind-specific fields and source identities |
| A10 | Provider success does not prove the business goal succeeded. | Outcome language, reviewable task handoff | Partial | **Validate.** Evaluate goal-specific evidence and human acceptance separately from provider acknowledgment using existing task handoff. Do not build a generic success classifier or change Accepted into business success. |

## Attached tasks

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| T01 | Task attachment is conditional; bind current task in the host. | `TaskTools`, exact binding, `task_start` context | Checked | Hosted exact-event permit is connected; real provider intake remains unverified |
| T02 | Persist the underlying job, rationale, success criteria and constraints. | Task catalog and role guidance | Partial | **Validate.** Inspect real task records for the underlying job, rationale, constraints and measurable success criteria. Persistence and role guidance exist; add prompting changes only for observed formulation failures, not a second planning service. |
| T03 | Record, revise and dismiss canonical unstarted tasks across sessions. | `tasks/catalog.rs`, native CLI and local task API | Checked | Cross-department task visibility if explicitly authorized |
| T04 | Recording is not starting; human start is a separate boundary. | Recorded/running lifecycle and separate start command | Intentional | Preserve stricter start approval rather than copying a single-user design’s model `start_work` |
| T05 | Questions persist and answers resume the exact task. | Typed requests, exact answers and same-session hosted Codex continuation | Checked | Shared-space sender admission remains separate. |
| T06 | Update/delete a pending question without losing identity. | Exact question ID/revision and reassessment event | Checked | Multiple simultaneous requests are not implemented |
| T07 | One-shot external follow-up is distinct from recurring automation. | Due/update/cancel state and same-session continuation | Checked | Real awaited-reply watcher; multiple concurrent slots |
| T08 | Stop only after durable question, follow-up or reviewable handoff. | Native Rust Stop hook and task state | Checked | Stronger business completion is a separate acceptance gate |
| T09 | Reviewable is distinct from human acceptance. | Hosted owner acceptance after review and refusal for an unrelated member | Checked | Validate real workflow decisions. |
| T10 | Autonomous execution should not require stopping the desk. | Local worker, Rust owner pass, organization and private SDK wake indexes, native inbox and independent acknowledgment recovery | Partial | **Finish S4.** Add aggregate caller quotas, external event intake and deployed crash and cancellation checks. |
| T11 | Per-event permits survive state changes without renewing old authority. | Exact reserved revision, latest event, original admission time and stored deadline. Rust rejects late success. | Partial | **Finish S4.** Exercise revocation and cancellation between every hosted dispatch boundary, including cold starts. |

## Continuation and attention

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| C01 | Persist external events before wake; distinguish enqueue from consumption. | `continuation.rs`, task outbox/native inbox | Partial | **Finish S4.** Expose authenticated host event intake over the existing outbox/native inbox; persist before wake, deduplicate stable event IDs and record admission versus consumption. Host-supplied events are not human answers. Real webhook transports remain optional adapters. |
| C02 | One owner delivers native background-task notifications. | Nanocode native task/subagent runtime | SDK | App-level long background-work acceptance without duplicate reentry |
| C03 | Never replay dispatched or uncertain effects because a lease expired. | Action reconciliation, task worker attempt records | Checked | Production faults at every remote boundary |
| C04 | Reply waits match exact messages, can cancel, and distinguish timeout. | One-shot task timer only | Open | Provider-specific watch/match/cancel/expiry lifecycle |
| C05 | Human/browser waits are not inactivity failures. | Durable hosted questions and authenticated same-session answers | Partial | **Finish S2.** Foreground handoff and shared-space sender identity remain open. |
| C06 | Fresh heartbeat uses stable handoff, recent activity and account map. | Local deterministic attention and source state | Partial | **Finish S5.** Run an opt-in, bounded native attention turn using stable scoped handoff, recent authorized activity and the S1 account catalog. Consult canonical tasks/actions and propose useful work. No mandatory foreground prepass, shared private transcripts or automatic sending. |
| C07 | Advance sweep anchors only with truthful coverage/effect receipts. | Explicit local source coverage | Partial | **Finish S5.** Persist per-source sweep checkpoints only from truthful coverage receipts; incomplete/unavailable sources retain their prior anchor. Separate successful inference from covered sources and verified effects. Do not advance every source because the model produced a final answer. |
| C08 | Suppress unchanged backlog; changes may resurface it. | Local attention snooze/dismiss/source-revision behavior | Partial | **Finish S5.** Reconcile stable source/task/action IDs and revisions with snooze/dismiss reasons before resurfacing work. Check unchanged versus materially changed backlog. Semantic similarity may assist review, but must not silently suppress unrelated obligations or require a model call for every notification. |
| C09 | Explicit pause survives restart; learning and attention remain independent. | Persistent local settings | Checked | Hosted scheduler obeys pauses and source/member revocation |
| C10 | Resume/coalesce missed schedules without duplicate execution. | One-shot wake, persisted reservation deadline and exact settlement after lost admission. The shared session alarm preserves coincident task and review deadlines through pause, drain and restart. | Partial | **Finish S4.** Qualify missed occurrences across deployment and cancellation. Recurrence requires its own approval. |
| C11 | Automation dispatched, terminal and effect-verified are distinct. | Native inbox and action/task states | Partial | **Finish S5.** Add explicitly approved recurrence around S4 task execution with visible occurrence, dispatch, terminal and effect states. Keep recurrence approval separate from external-action approval. Exclude a general workflow/DAG builder and do not treat enqueue as completed automation. |
| C12 | Mobile capture is an optional scoped input with idempotent sweep. | No mobile capture service | Open | Authorized intake, pending/read/swept state and selective review |

## Tools and product

| ID | Capability | Owner / existing implementation | State | Remaining gate |
| --- | --- | --- | --- | --- |
| B01 | Critical business verbs must be discoverable, not hidden behind generic names. | Always-installed Rust `org_catalog_list`, `org_procedure_read`, `org_capability_read`; native composition checks actual descriptors | Checked | Real connector installation and discovery relevance remain adapter acceptance. Unconfigured is unavailable, not checked-empty; no semantic search service or second MCP implementation. |
| B02 | Account/self identity is part of the effective tool contract. | Rust catalog exact account, self identity, health and configuration revision in turn context and capability reads | Checked | Host must supply truthful, redacted current metadata and route the actual tool to that account. Native/WASM isolation and stale rejection are checked, not live OAuth or connector health. No RBAC engine. |
| B03 | Translate business concepts into vendor arguments deterministically. | Rust Attio company/schema/list reader and relationship-notes PATCH/readback adapter | Partial | **Adapter-only.** Retain the bounded CRM example and regression checks; do not expand vendor field semantics or install a live writer as foundation work. New business adapters own deterministic translation, current schema and readback. There is no generic abstraction that makes all vendor operations correct. |
| B04 | Useful compact results retain IDs/provenance and a detail path. | Rust `evidence::CompactRecord`, `Detail`, catalog-aware validation and existing `SourceReader` coverage | Partial | **Finish S1.** Portable contract checks cover account/configuration, stable IDs, provenance, explicit omissions and detail identity. An installed source adapter must still consume it end-to-end; legacy imported documents remain their own result shape. No universal summarizer or live-source coverage claim. |
| B05 | Tool result advice can guide repair but cannot grant authority. | Rust scoped catalog tools, native guards, host-only mutation/approval commands; adversarial recalled advice in four hosted native loops | Checked | Checks establish the named deterministic boundaries: foreign-scope arguments rejected, no model catalog/grant/approval tools, no publication or action. They do not prove model immunity to arbitrary prompt injection or real repair quality. |
| B06 | Person, candidate contact, deliverability and ownership are different. | No enrichment provider | Open | Grounded identity/ambiguity and unknown/error/negative distinctions |
| B07 | Pagination must retain coverage and stable source identities. | `SourceReader` coverage contracts | Partial | **Adapter-only.** Keep generic incomplete/empty/available coverage contracts. Each enabled connector owns its paging, stable cursors and cross-run reconciliation because offset/message-ID semantics differ. Do not build a universal source synchronization engine or expand account-wide collection by default. |
| B08 | Artifact staging/download/office transforms require actual host capability. | Draft text export, SDK file primitives | Partial | **Finish S2.** Finish authorized file staging/upload/download and exact artifact inspection using existing hand/storage capabilities. Preserve originals and explicit conversion failures. Office/PDF transformations are optional host tools; no bespoke document-conversion stack in the foundation. |
| B09 | Local research CSV is not a CRM synchronization or identity graph. | No research CSV adapter | Intentional | Add only if needed; require explicit semantics and write receipts |
| B10 | Browser pages belong to sessions; stale handles fail. | Nanocode browser/computer primitives | SDK | Install authorized browser hand, page ownership and takeover integration |
| B11 | Shared browser cookies are not account isolation. | No browser host exposed | Open | Explicit account/profile isolation and disclosure policy before enabling |
| B12 | Shell startup, tool health and recovery make capabilities usable. | Local setup/preflight, owner-only subscription controls, host checks and pinned artifacts | Partial | **Finish S2.** Local settings distinguishes missing, invalid and unreadable ChatGPT credentials; the headless host distinguishes unavailable/uncertain vault state from signed-out, without leaking credentials. Make host capability/health diagnostics available before agent startup and on failed hand attachment, with bounded redacted errors and exact configuration identity. Reuse nanocode host execution/health primitives; no desktop login-shell bootstrap or automatic installation. |
| B13 | Credential refresh is account/version-scoped and coalesced. | Nanocode auth/transport and maintained nanocode-ts Plans/PlanVault/Egress | SDK | The host checks provider/model compatibility, rechecks after injection and refuses the hidden 401 retry for Claude and Codex. Unavailable status stays unknown. Verify real refresh contention and relay failures. |
| B14 | Safe config changes compare reviewed versions and verify health. | No connector installer or autonomous configuration writer | Open | Versioned reviewable patches and bounded installation repair; not a general planner |
| B15 | Review UI displays canonical lifecycle and saves current edits. | Browser UIs, generated previews, static routes and UI-only checks removed; canonical Rust review/edit/approval APIs retained | Intentional | Presentation is explicitly deferred to a separate project. Future clients must render canonical lifecycle, persist current edits and obtain distinct human approval. This row is not backend parity or a foundation build commitment. |
| B16 | Ambient suggestions are optional capture, not the foreground executor. | No ambient OS capture | Open | Explicit consent, bounded observation, grounded proposals and privacy controls |
| B17 | Migration must inventory assets and distinguish omitted state. | No full reference migration importer | Open | Memory/workflow/preference import with provenance, dry-run and retention policy |
| B18 | Explicit cheaper-model helpers can isolate bounded judgment or extraction. | Rust ephemeral source summarizer: exact model, one request, byte/token/time budgets, memory-only nanocode session, no tools, validated summary receipt | Partial | **Validate.** Measure existing explicit bounded helpers for task usefulness, confidentiality and cost versus the foreground path before expanding them. Reuse native model/subagent primitives if a concrete advisor case warrants it. Exclude a new advisor framework, automatic cheaper-model routing and a universal critic. |
| B20 | Keep optional workflows outside the foundation. | Separate `workflows/crm-core` and `workflows/crm` crates; generic `evidence::media` and `evidence::extract`; dependency gate and native/WASM extraction parity | Checked | Additional host adapters must enforce their own source coverage, exact-model capabilities and publication approvals |
| B19 | Recovery remains usable when agent startup or a connector fails. | Local validated setup, provider sign-in independent of inference and hand controls; no connector recovery session | Partial | **Finish S2.** Preserve credential-storage diagnostics (B12), then expose exact failing account/configuration identity and bounded host-directed recovery independently of inference; reread health after repair. Reuse upstream credential/egress primitives when available. No autonomous installer or grant expansion. |

## Optional workflow example: bounded CRM

| ID | Capability | Implementation / status | Remaining gate |
| --- | --- | --- | --- |
| W01 | Read the actual procedure and memory before preparing work | Checked: private file import, host-selected procedure, canonical memory revisions and context digest | General runbook discovery and real-model compliance |
| W02 | Ground a change in actual source evidence | Partial: imports, live metadata, observed-text and confirmed available-chat-day summary receipts; exact peer/company mapping, repeated raw-page traversal and context/age checks | **Adapter-only.** Retain this optional workflow and its honest available-history coverage. Live reader acceptance, hidden/deleted history and additional account/Calendar/member-DM collection are not foundation milestones. Never relabel unavailable source coverage as complete. |
| W03 | Resolve one existing company/list entry without guessed creation | Checked: Rust Attio company/schema parser, bounded full list paging, duplicate and incomplete-read rejection | Live route/permissions and concurrent pagination acceptance |
| W04 | Prepare an inspectable result, not a prose promise | Checked: private durable before/after proposal and CRM desk review | Broader fields and binary deliverables |
| W05 | Exact human approval through the designated writer | Checked: authenticated host command, pinned scope/connection, current context checks; no model execution tool | Deploy only through an explicitly approved writer route; no new writer activated |
| W06 | Read back the intended field and never replay uncertainty | Checked: persisted per-target claim before dispatch, readback-only recovery, restart and new-ID replay rejection | Real provider faults; remote UI edits are not atomic with this adapter |
| W07 | Reuse one Rust behavior natively and in WASM | Checked: portable state/request parity, native loopback HTTP and guarded scripted inference | Hosted CRM transport and all-provider live acceptance |
| W08 | Reuse the existing authorized source reader without widening authority | Checked: Rust host attachment for explicitly selected local-daemon and legacy MCP-child protocols, exact daemon generation, read-only command allowlist, expiry and admission rechecks; no autostart/fallback | Live reader acceptance and remote hand transport |
| W09 | Preserve source privacy and honest coverage | Partial: raw text isolated in a disposable nanocode MemoryStore run, validated paraphrases and IDs only in durable receipts; exact-summary CRM review; no short-page exhaustion assumption | **Adapter-only.** Retain ephemeral storage and summary-only receipts. Real confidentiality/accuracy, provider retention and end-to-end usefulness remain unpassed acceptance gates for this optional adapter. Do not expand CRM collection or claim provider non-retention to close the foundation ledger. |
| W10 | Separate ephemeral judgment from durable shared memory | Checked against mocks: four native backends, no tools/hand/history sink, redacted failures, bounded paraphrase/citation gates, no automatic learning import | Real provider acceptance, human confidentiality review, hosted semantic adapter and approved writer deployment |
| W11 | Require complete-day evidence before feeding the approved workflow | Checked against fixtures: Rust raw-page proof, repeated in-memory text/metadata comparison, no model call on gaps; native foreground tool invocation retains no raw body in provider requests or gate logs; local API summary-only version-one plan export with exact peer/day/company/count/cursor binding and stale-plan rejection | Reviewed reader installation, live acceptance, person-linked interactions, opaque media/content-bearing service days and whole-plan writer/readback acceptance; no automatic apply |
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
The hosted conversation API offers authenticated progress, stop and explicit continuation.
The workspace lists/reviews/creates immutable private sessions, supports replacement
and asks the host to open the exact binding; it is not the full local review desk.
The hosted memory-review API has proposal editing, correction approval and schedule
controls. The full private Rust control RPC retains action/task operations and human answers; the narrower hosted workspace/chat APIs do not compose them all. No UI is supplied. The example host is not deployed or real-provider qualified.

## Verification map

| Contracts | Maintained checks |
| --- | --- |
| Bounded CRM notes | `apps/local/src/crm/checks.rs`: source/context drift, schema/pagination/account checks, exact review, loopback HTTP, native inference, readback and no replay. `scripts/check-crm-parity`: native/WASM state and request contracts. |
| Hosted memory review and export | `scripts/check-review`: shared native/WASM privacy, role, completion and budget contract; `apps/cloudflare/checks/review.ts`: all four native backends, real workerd alarms, atomic alarm rollback, no automatic replay after SIGKILL, private proposals, approval/readback reconciliation and mid-request revocation; `checks/review-contract.rs`: saved edits, exact correction targets, explicit audience and stale approvals; removed asset routes are refused. |
| Headless host admission and credentials | `apps/cloudflare/checks/host.ts`: actual Access-authenticated Worker routes with synthetic identity/vault, no assets, owner-only JSON controls and unsupported setup rejection; `host-tasks.mjs`: mocked transport settlement-only retries, sent restart, exact acknowledgments and no replay (not native task inference); `host-controls.ts`: redacted state, explicit SDK sign-in, cancellation, post-injection authorization and no hidden retry. These are not deployed Access or provider acceptance. |
| Shared session alarm | `checks/desk-contract.rs` exercises early delivery, ties, recovery and independent deadlines on native and WASM. `host-tasks.mjs` checks exact millisecond deadlines across the WASM bridge and preserves an older acknowledgment through review controls, failed delivery and restart. `host.ts --codex` checks restoration of the exact private review deadline after a seeded acknowledgment drains in the same workerd object, member and task-source refusals, and rejection of approval before editing. |
| Hosted task execution | `checks/desk-contract.rs` compares native/WASM reservation recovery, changed timeout policy and newer follow-ups. `host-tasks.mjs` injects lost replies and races, tightens limits on a warm desk and checks rollback after an oversized mutation response. `host.ts --codex` runs workerd alarms, Rust inference, a durable answer, timed follow-up and owner-only acceptance against synthetic provider responses. |
| Hosted foreground conversation | `apps/cloudflare/bridge/src/chat.rs`, `checks/chat-policy.ts` (native/WASM command parity), `checks/chat.ts`: four-backend workerd HTTP, public partial output, current memory, pending-review drafts, exact scope, stop, timeout, persistent budgets and SIGKILL/no-replay; no static UI routes are served. |
| Local configuration and sign-in | `scripts/check-env`: literal values, precedence and per-run consent; `scripts/check-setup`: isolated PTY, four backends, hidden keys, atomic 0600 save, invalid rollback and skipped sign-in; `scripts/check-settings`: owner-only controls, rejected callbacks and absent-credential gates; native subscription request/budget fixture. No real sign-in, refresh or provider acceptance is implied. |
| SDK artifact integrity | `scripts/check-sdk-patches`: fresh, prior-prefix and complete patch trees, idempotence, and rejection of dirty/unknown trees or invalid series before mutation. Bootstrap verifies matching native/WASM Rust trees and the wrapper tree; external agent receipts bind both trees and exact bytes. These checks do not close the SDK release or production gate. |
| Today planning and intake | `checks/planning-contract.rs` native/WASM: calendar, Unicode, CAS, scope, rollback, retained plans and single-start delegation; `scripts/check-today`: real HTTP, lost response, revocation and restart. No planning UI is bundled; hosted/multiplayer planning transport remains open. |
| Local foreground conversation | `desk/conversation/checks.rs`, `backend/checks.rs`: real HTTP with all four native backends, private durable input, progress, deduplication, resume, stop, timeout, revocation and pending-review drafts. `tests/contracts.rs`: restart uncertainty and binding/budget checks; portable native/WASM receipt parity and authenticated API integration. |
| S01–S08 | `scripts/check-team` and `checks/host.ts` two-member space chat, nonmember, removal and revocation; `crates/org-harness/tests/spaces.rs`; `checks/spaces-contract.rs` native/WASM and pre-dispatch denial; `checks/hosted-desk-contract.rs` plus workerd workspace member/CAS/archive checks. Space execution remains refused. |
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

## Hosted workspace checks and limits

`desk::hosted` composes `SessionRegistry`, scoped preference snapshots, admitted
catalogs and existing organization-space rules. Contract types live in Rust core;
the controller lives in Rust runtime. `Workspace.ts` only authenticates/routes,
transports the host's choices and invokes its exact-binding private provisioner.
Clients cannot supply account, scope, model configuration or publication authority.

`checks/hosted-desk-contract.rs` adds native/WASM cases for UUIDv7 review/creation,
same-ID receipt recovery, preference/catalog drift, immutable replacement, private
scope isolation, space membership/CAS/archive, revoked callers and bounded results.
The workerd chat suite drives the production workspace adapter into all four native
loops, saves/reads a fixture artifact, inspects shared SQL for transcript leakage,
and checks space management and cold restart. The artifact is scripted fixture
output, not a demonstrated useful organizational result.

Space creation reserves an account identifier only. No shared-session sender intake,
space grant, shared review/history or transcript deletion is installed; space scopes
remain rejected. The full Rust local operation handler also compiles to WASM through the private
`Organization.desk` RPC; this alone is not authenticated public routing.
Host authentication/provisioning, canonical task/action HTTP routing,
attachments and session/transcript paging remain backend gates, not fixture successes.
Browser assets, static routes, presentation checks and generated HTML previews
are removed. They are recoverable from git history, not maintained in this scope.

## S1 catalog checks and limits

`checks/catalog-portable.rs` runs 23 named contract groups against native SQLite
and WASM SQL, comparing exact JSON: the 22 catalog/context groups plus portable
headless controls, hosted task restart and exact finalization receipts. It covers bounded metadata/detail
retrieval, scope/account/root isolation, CAS/restart, explicit personal writing
references, installed schema/model rejection and stale-session blocking. The
local backend checks inspect actual Codex/Antigravity/Pi requests before and after
replacement; task creation preserves the pinned catalog rather than silently
selecting newer context. The API returns the reviewed catalog and drift.

`apps/cloudflare/checks/inference.ts` checks the actual Rust loops for all four
supported providers in local workerd: discovery, selected body/account injection,
exact installation, hostile recalled advice with denied scope changes, mid-tool
catalog drift, blocked egress authorization, replacement and process restart.
These checks use synthetic inputs and scripted model responses, not credentials.
See `docs/CATALOG.md` for host admission and the intentionally separate source
adapter, settings and effectiveness gates. The workspace API consumes host-admitted choices
and catalogs, not browser-supplied configuration; its Rust commands remain behind
authenticated member routing, with no public raw-command endpoint.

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
| E2 operating context | F01/F02/P03–P06/P14: role packs, procedure discovery/read/selection, pinned personal/platform preferences, explicit replacement | Host admission of real project assets and real-model compliance |
| E3 discovery/account context | B01/B02: canonical verbs and versioned account/self/capability catalog exposed directly | Live connector routing, truthful host health and account admission |
| E4 business request/result adaptation | B03/B04/B06/B07; W01–W13 cover one bounded CRM path | Reviewed relationship-notes and exact summary-plan adapters exist. Broader enrichment and CRM operations are optional adapter work, not foundation requirements; generic tools do not establish those workflows |
| E5 concrete action lifecycle | A01–A09: durable drafts, exact edits/review, uncertain-outcome contracts | Real previews, account routing, authenticated send and provider readback |
| E6 continuity/waits/repair | H01/C02/C05/P15: native resume and durable task questions | Foreground human/browser handoff, idle-vs-total timeout policy and connector repair |
| E7 effective refresh | P04/P10/P14: immutable catalog/profile, exact schemas/model, guarded replacement, live memory and hand-policy review | Newly exposed effort/tool-mode settings need their own effective-change checks; no generic hot swap |
| E8 usable workbench/product | F04/F06/B08/B10–B14/B19: bounded file computation and deliverables | Finish artifact/hand continuity, binary transport and independent recovery. Python/office/browser capabilities remain optional host adapters; isolation is required when enabled |
| E9 distinct memory and learning | M01–M18: scoped stores, portable review controls, correction, exact-session conversational recall and incremental review | Hosted scheduling and edited-copy publication exist. Remaining core work is authorized cross-session review, typed concept-target proposals and supported human-input coverage; connection learning is opt-in. Contacts and full archival reconstruction are excluded from the foundation |
| E10 external event levels | C01/C03/T05–T11: task inbox, durable answers and attempt records | Real provider events, cloud permits and recovery; enqueue remains distinct from effect |
| E11 recurring attention | C06–C12: local reminders, suppression, pauses and due task continuation | Model-backed live-source heartbeat, stable coverage checkpoints and recurring host admission |
| E12 effective restored context | P11/P12/H06–H08: native compaction/recall fixtures | Long hosted compaction and selected attachments; current role-aware export exists but steers/edits and unsupported history formats are incomplete |
| E13 enrichment to a draft | F01/A09/B06 | Optional domain workflow, not a foundation build commitment; no complete provider-backed implementation, and prepared draft is not sent mail |
| E14 source-to-CRM correction loop | F01/F02/F04/F08/M05/M07 and W01–W13 | Imported sources, visible-message metadata and validated ephemeral semantic summaries feed exact reviewed notes and intended-field readback against fixtures. Raw messages never enter the foreground conversation or shared memory; model helper storage is memory-only. Confirmed available-history complete-day evidence and summary-only existing-plan handoff are checked offline; reader deployment, full reconciliation, hosted attachment and measured real-model usefulness remain open |
| E15 negative cases/dormant helpers | N01/N02/N05/P13/B18 | Connector-neutral ephemeral extraction and explicit model futures exist; a separate advisor framework is not planned without a demonstrated need. No invented universal critic or automatic large-output summarizer |
| E16 existing user procedure | F02/B17 | Versioned discovery/selection exists; the host must admit the actual approved procedures with provenance. No full desktop migration importer or replacement generic runbook |
| E17 conditional modes/private services | T01–T11/B16 | Conditional task mechanics exist; opaque service behavior and ambient capture are not ported |
| E18 comparative effectiveness | N06/N08/F01/F08 | No matched task comparison establishing equivalent effectiveness |

**Usable-replacement gap:** offline memory, review, tasks and native-loop boundaries
are substantially implemented. Local foreground chat and hosted text-chat adapters exist.
The local CRM workflow now prepares and applies one exact reviewed relationship-notes
addition through a host-configured adapter. Source snapshots are not live accounts.
Provider setup now supports local API-key configuration and SDK-owned ChatGPT/Claude
subscription sign-in, independently of inference. This is not organization connector
onboarding or production account authentication. Communication sending and a deployed
proactive cloud service remain integration gaps, not reasons for another memory database.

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
saved note and index. These map to M03/M07/M11: the hosted API searches and reads
current notes, edits a full audience-specific replacement, retains private evidence
and uncertainty, and verifies the canonical note/index through Rust CAS receipts.
The shared-memory approval boundary is an intentional organizational adaptation,
not a claim that the original file-writing workflow required this exact approval model.

`checks/review-contract.rs` checks native/WASM approval, conflict rereview, preserved
edits, immutable retries, private provenance separation and old-state migration.
`apps/cloudflare/checks/review.ts` checks the real Cloudflare object/RPC path with
all four fixture backends, including process loss and a lost publication response.
Presentation is outside this repository; automatic concept matching,
contradiction resolution, multi-session consolidation and real learning quality
remain distinct gaps. Reconcile each next change against its source mechanism and
these IDs; fixture success is not evidence of one-to-one model effectiveness.

## Adjacent open items: scope decisions

These are not additional Partial rows. They are resolved here so excluded pieces
do not reappear as an implicit foundation backlog. Open/SDK describes current
implementation, not a commitment to build every listed product feature.

| IDs | Decision and ownership |
| --- | --- |
| M09 | **Finish with S3, after S1 source admission.** Opt-in exact-account connection learning uses bounded read-only sampling and the existing private proposal/review path. Reconnect must not renew consent, republish data or start recurring work. |
| M18 | **Finish the reusable part with S1/S3.** Treat a learned connector guide as a proposed versioned procedure change, with source evidence, human approval and observable refresh. No autonomous self-modifying prompt files or separate guide-learning service. |
| A09 | **Finish the portable adapter boundary with S2.** Exact account/schema/preview/dispatch/readback contracts compose existing actions and host grants. Actual email/chat/CRM writers remain optional and disabled unless separately configured and approved. |
| C04 | **Adapter-only.** Exact provider-message watch/match/cancel/expiry belongs to an installed source adapter using S4 events. A timer is not proof of a reply. No generic inbox watcher or automatic monitoring of every account. |
| M17, B06 | **Do not build in the foundation.** Contact synchronization, person enrichment, deliverability and relationship graphs are optional domain integrations. Retain stable account-qualified references; do not implement heuristic name merging. |
| B10, B11, B13 | **Reuse, do not rebuild.** Browser/computer and credential refresh come from nanocode/host adapters. Browser account/profile isolation and session ownership are mandatory admission checks if enabled; shared cookies must not be presented as isolation. |
| B14 | **Do not build an installer.** Host-directed recovery is B12/B19. Installing executables or changing connector configuration needs its own reviewed host workflow, not an autonomous harness repair agent. |
| B16, C12 | **Do not build ambient capture or a mobile product.** Explicitly submitted input already has a scoped path. OS observation/screenshots/background capture require a separate product and consent decision. |
| B17 | **Do not build a full reference-product migration.** Reuse explicit source/procedure imports with provenance and omissions; never import private transcripts/preferences globally. A future bulk importer needs a concrete inventory and retention requirement. |
| C02 | **SDK reuse.** Keep nanocode as the sole owner of native background/subagent notifications; test integration when a workflow uses them, not another wake service. |
| G04, G08 | **Separate release/host acceptance.** Generic hooks already live in Rust; the SDK's full gate and production authenticated hand acceptance are not closed by this ledger audit. No new SDK primitive is presumed for S1–S5. |

## Current open foundation gates

The foundation has 103 rows: 45 Checked, 40 Partial, 11 Open, 3 SDK and 4
Intentional. Its Partial rows are 25 Finish, 10 Validate and 5 Adapter-only.
Including the two optional CRM Partial rows gives the 42-row disposition above:
25 Finish, 10 Validate and 7 Adapter-only. Local setup and Today improve usability
without closing hosted or effectiveness gates. Open/SDK scope decisions are above;
they are not eleven additional promises to build every desktop feature.
The shared-space extension separately has 4 Checked and 4 Partial rows. Checked
means the stated contract, not that its remaining production gate is complete.

### Credential diagnostic boundary

The B12/B19 ChatGPT status bug is fixed: Settings distinguishes missing credentials
(`signed_in: false`) from invalid/unreadable storage (`signed_in: null`, unavailable
state and redacted error code/message). An unavailable status is not signed out. Isolated absent, malformed JSON, invalid token, directory-as-file and synthetic
valid-credential fixtures check both preflight and repeated HTTP reads. They verify
unchanged storage, owner-only controls and no automatic sign-in or inference.
Existing settings and execution consent are not changed by a status read. This
closes the named diagnostic bug, not general connector health or recovery; B12/B19
remain Partial until their independent host diagnostics are composed.

### Remaining backend acceptance

| Priority | Still open | Ledger ownership |
| --- | --- | --- |
| Foreground acceptance | One representative useful organizational result against current authorized evidence; observe recovery, stale facts, handoff and readback. No matched effectiveness result exists. | F01/F05/F07/F08, M05/M08, A10, T02, B18; Validate track |
| Hosted backend composition | Session creation/replacement/open and configured backend choices work. Still open: canonical action/task read/edit/approval and exact human-answer routes, bounded history/session scans, binary artifacts/hand continuity and independent connector diagnostics. UI is a separate project. | S2: A05/C05, F04/F06/B08, B12/B19; B15 excluded; S1 B04 still needs installed-adapter integration |
| Learning continuity | Hosted compaction with selected context, bounded session catalog/history scanning, authorized cross-session review, supported human-event provenance and typed existing-concept corrections. Then opt-in connection learning and reviewed guide changes. | S3: P11/P12, H06/H07, M11/M13/M14; M09/M18 |
| Shared organization spaces, alongside S2/S3 | Creation, member management, archive/reopen and people-only space chat are checked. Still open: authenticated turn-sender admission/rechecks, shared history/review, space-owned account grants, task execution and native-transcript deletion. Never inherit private member accounts, preferences or transcripts. | S01–S07; Checked library contracts still need authenticated host composition |
| Autonomous cloud tasks | Durable event intake and per-event permits at tools and provider egress, persistent budgets/deadlines, cancel/restart/unknown-outcome handling and one scheduling owner. | S4: T10/T11/C01/C10 |
| Useful proactive attention | Scoped handoff, real source coverage checkpoints, material-change suppression, independent pause/reconnect behavior and separately reviewed recurrence. | S5: F09/M10/C06/C07/C08/C11 |

This ordering retains the source synthesis's foreground-first finding. No source
text authorizes a live connector, publication, spend or deployment. Model quality,
provider behavior, production identity and SDK release acceptance remain separate
from credential-free native/WASM and local workerd checks.

## Implementation order

The source synthesis supports foreground usefulness before additional background
machinery. Do not postpone meaningful task validation until every optional adapter
exists. The W rows are retained as optional evidence/regressions, not the roadmap's
driver. All new behavior stays Rust-first; TS transports host decisions; it does not own behavioral policy or presentation.

1. **S1 — Effective foreground context and capability discovery.** The catalog,
   native-loop discovery and reviewed replacement mechanics implement F02,
   P05/P10 and B01/B02/B05, with F03 admission and the B04 contract: a bounded
   host-selected catalog of exact
   accounts, procedures, instructions, schemas and detail paths. Exercise actual
   next-call refresh, missing/denied capabilities and untrusted-result boundaries.
   Scripted native and hosted checks demonstrate selected procedures, account
   context, schema/model rejection, stale blocking and effective replacement.
   Remaining: connect B04 to an installed source adapter: approved procedure,
   exact account, installed operation, bounded observation with IDs/provenance/
   omissions, reachable detail and truthful coverage. The hosted fixture's imported
   source reader is not a live authenticated connector. Validate a useful
   representative foreground result (F01/F05/M05); no extra planner. New procedure
   versions are the shared substrate for M18, not a new knowledge service.
2. **S2 — Headless hosted controls and work products.** Finish A05/A09, C05,
   F04/F06/B08 and B12/B19 using canonical Rust stores and authenticated commands.
   Session review/create/replacement/open already compose preference/catalog pins
   and exact-binding provisioning. Add hosted action/task read/edit/approval and
   exact human-answer receipts, bounded artifact transport and independent health
   diagnostics. B15/presentation is outside this scope. Reuse upstream host/egress
   components where they satisfy these contracts. Retain the installed SDK plan
   and relay adapters when qualifying a new matched SDK pair. Preserve unavailable status and physical-attempt
   budgets. Do not add another auth service.
   Exit with native/WASM stale-review, revocation, restart, exact readback and
   unsupported-capability cases. Keep actual writer acceptance and useful results
   separate from scripted workspace-to-artifact success.
3. **Shared-space host composition — alongside S2/S3.** Integrate S01–S07 through
   authenticated sender admission and rechecks, shared review/history transport, space-owned
   account grants and native-transcript deletion. The hosted management API now
   creates spaces, changes members and archives/reopens through Rust CAS; it cannot
   create grants or enable shared conversation execution. Never infer space access from
   organization-memory access or inherit private member resources. Carry this scope
   through S4's worker before enabling space task execution. Exit with two-member,
   revoked/queued sender, private-resource isolation, archive and deletion checks;
   keep the host's current space-scope refusal until these admission paths exist.
4. **S3 — Context continuity and trustworthy learning.** Finish P11/P12, H06/H07,
   M11/M13/M14, then opt-in M09 and proposed guide corrections M18 using S1/S2.
   Complete the supported human/event provenance and bounded history contracts
   before broadening review to other session types. Coordinate only authorized
   private sessions, preserve per-session cursors, and suggest exact existing
   concept revisions without publishing automatically. Exit with native/WASM and
   all-supported-backend compaction, pagination, revocation, contradiction, overlap
   and restart cases; retain explicit unsupported-history gaps. Validate M08/H08;
   no archive reconstruction, new vector database or shared transcript repository.
   Use native log/query/compaction APIs; respect persisted-format rollout gates.
5. **S4 — Durable cloud task execution.** The owner path uses the SDK wake
   index in organization SQL and the native inbox inside the private session.
   Only settlement may retry after uncertain dispatch. The private session uses
   one SDK wake index for task recovery and opt-in foreground memory review.
   Scheduling never makes generated task prompts eligible for learning.
   Remaining work includes authenticated external event intake, caller quotas,
   missed schedules and cancellation or revocation at each dispatch boundary.
   Verify with process loss and deployed recovery before enabling shared-space
   execution. Preserve explicit human acceptance and external-effect review.
6. **S5 — Useful opt-in attention and recurrence.** Finish F09/M10/C06/C07/C08/C11
   only after the foreground and S4 paths work: stable handoff, canonical backlog,
   per-source coverage/checkpoints, durable suppression and explicitly reviewed
   recurrence. Exit with unchanged/changed backlog, unavailable sources, independent
   pause/reconnect behavior and truthful occurrence/effect states. No workflow/DAG
   builder, ambient observer or automatically enabled source sweep.

**Validation is a parallel track, not a sixth feature platform.** Use representative
organizational tasks with the same starting evidence, instructions, capability
set and authority. Count every attempt, failure, intervention and incomplete
result; inspect the first substantive divergence and fix that. Evaluate learning
quality and B18 helper usefulness/cost separately. Reuse external nanoeval task/attempt tooling and the existing durability
workloads when applicable, with a bounded harness adapter rather than another
evaluator fleet. Preserve every attempt and full expense, not upstream selective
retry/denominator defaults. Credential-free checks establish mechanics only. No live account query, spend, publication, writer activation or
production deployment is authorized merely by a Finish decision in this ledger.
