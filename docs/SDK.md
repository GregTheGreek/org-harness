# SDK dependency boundary

The application is a Rust consumer of nanocode, not an application inside its SDK.
Memory, organizational scope, task completion and explicit approvals live in the
harness. Shared headless controls live in `org-harness-desk`; native hosting lives in `apps/local`; Cloudflare I/O and WASM bindings
live in `apps/cloudflare` and nanocode-ts.

## Why the current pins use forks

The inspected upstream Rust head is `7092281e4320c916e426441d65d59a5ee81e85cb`
(December 25, 2026 UTC). The pinned SDK contains two generic changes required by
this application:

| Commit | Contract used by this application |
| --- | --- |
| `d147e46dc` | Extends Rust failure blocking to Stop/SubagentStop, preserving upstream lifecycle receipts and interrupted-callback non-replay. |
| `915d7b5e3` | `LoopGuard` supplies TurnStart context and checks Resume, BeforeTool and TurnStop inside the native Claude, Codex, Antigravity and Pi loops. |

[Upstream proposal #1635](https://github.com/nanocodexyz/nanocode/pull/1635)
covers generic loop guards and lifecycle failure handling. The harness keeps its
verified pins until a compatible Rust and wrapper pair passes the same checks.

Inspected upstream still has no `LoopGuard` or equivalent all-backend contract.
Its Claude lifecycle error branch blocks UserPromptSubmit and PreCompact, but
turns Stop/SubagentStop callback failures into diagnostics. A completion callback
that cannot refuse completion does not preserve the harness's task discipline.
See [Claude hooks at the inspected revision](https://github.com/nanocodexyz/nanocode/blob/7092281e4320c916e426441d65d59a5ee81e85cb/crates/backends/claude/src/hooks.rs).

The inspected nanocode-ts head is `6c7052afcde6b83c63ca5120838db9a599571964`.
It also lacks this generic guard in `RuntimeOptions`. The application's wrapper
fork exposes native lifecycle/pre-tool callbacks, delegates failure handling to
Rust and marshals native loop guards. It does not own organizational policy.
Its exact request-identity patch remains part of the behavior contract.

Using those unmodified upstream heads would remove required hooks or move policy
outside the native loop. Neither is acceptable. The fork is therefore still
needed for this bounded generic delta, not for organizational memory, hosting or
hands. There is no architectural reason for a permanent application-specific SDK
fork. Once upstream provides the equivalent contracts, switch a qualified Rust/TS
pair and remove carried patches only after the native/WASM, denial, interruption
and downstream persisted-format gates pass.

Do not independently repin the two repositories to master. The inspected TS head
itself pins Rust `0ab9e0929ae710ddd7cbffcd43801d2ecb319955`, not the Rust head above;
its latest returned release artifact is also a different revision. A source/API
review does not prove installed compatibility or a passing SDK release gate.

## Pinned build inputs

The Rust pin is `915d7b5e30b84740d0bda160a84974463b3d9c05` in
[`nanocode.rev`](../nanocode.rev); the wrapper pin is
`83a2ee38a19c07125adcbf49fb0f3662096cdb77` in
[`nanocode-ts.rev`](../nanocode-ts.rev). Bootstrap applies the carried patches:

- [`patches/nanocode`](../patches/nanocode): consistent host request identity in
  native guard callbacks and the rusqlite 0.41 store/lockfile update.
- [`patches/nanocode-ts`](../patches/nanocode-ts): the matching SQLite lockfile and
  an opt-in `codex_options.subscription_https` switch. It exposes the existing
  Rust Responses HTTPS and full-history mode to hosts that authorize each
  HTTP dispatch. Default ChatGPT WebSocket behavior stays unchanged.

`scripts/verify-sdk` checks the exact pin-plus-patches tree, not merely ancestry.
`scripts/verify-cloudflare-sdk` also checks identical native/WASM Rust trees and
the wrapper tree. A supplied agent-WASM receipt binds both trees and the exact
artifact bytes/hash. These integrity checks do not establish the SDK's full release
gate. The earlier SDK-wide failures described in the ledger are historical
baseline evidence, not a current green or red verdict.

## Capabilities that do not require fork changes

Desk hand attachment adds no SDK primitive. It composes existing `HandCore`,
`HandHost`, WebSocket/TLS transport, wire encoding, `Atom` and `Signal`. Cloudflare
uses `Remote`, `HostCells` and `LoaderCells`. The harness provides the bounded
workbench, exact-session lease policy and approval rules outside nanocode.

Shared memory uses nanocode SQL. Private history uses `SqlGates`, `GateLogIndex`
and `LogQueryTools`. These do not require a second persistence engine or a copied
inference loop. The architectural need for the fork is its execution hooks, not
Cloudflare hosting, hand attachment, SQLite or shared organizational memory.
The carried SQLite compatibility update remains a build input until incorporated
into the chosen dependency pins; it does not justify an application-specific SDK.
Hosted session review and space management also add no SDK primitive: they compose
the existing session registry, preference snapshot, catalog CAS and organizational
space rules in Rust. TypeScript authenticates/routes and asks the host to provision
the exact registered private session; it does not recreate those decisions.

## Reuse boundary across the upstream organization

The following map covers the 18 non-archived public repositories returned by the
[organization inventory](https://github.com/orgs/nanocodexyz/repositories) on December 25, 2026 UTC. The linked commits are the inspected snapshots,
not dependencies installed by this table. Root guidance, manifests and relevant
source/API paths were reviewed; this is not an exhaustive security audit of every
file. Only build a capability here when these foundations cannot express it.

| Repository / inspected commit | Use at this boundary |
| --- | --- |
| [nanocode `7092281`](https://github.com/nanocodexyz/nanocode/tree/7092281e4320c916e426441d65d59a5ee81e85cb) | Sole Rust inference/runtime foundation: stores, logs, compaction, TurnInbox, subagents, Code Mode, hands and synchronization. Keep the minimal generic hook delta above. |
| [nanocode-ts `6c7052a`](https://github.com/nanocodexyz/nanocode-ts/tree/6c7052afcde6b83c63ca5120838db9a599571964) | Thin WASM bridge and maintained platform composition: Cloudflare App/Split/Objects, plans/vault/egress, workspace and hand adapters. No second TS policy/inference loop. |
| [durable-cloudflare `4fce807`](https://github.com/nanocodexyz/durable-cloudflare/tree/4fce80733f14335b013c8c4d56cc90d1bac3fea8) | Cloudflare composition reference: front/runtime workers, session storage objects and lazy execution workers. Consume licensed SDK exports; no declared template license was found, so do not copy its source. |
| [durable-vercel `b6952a9`](https://github.com/nanocodexyz/durable-vercel/tree/b6952a921b140974341977fe868072ed613fecb6) | Alternate-host App/Workflow integration if Vercel is selected. No Next UI or parallel journal in the Cloudflare harness. |
| [nanocloud `49cb98d`](https://github.com/nanocodexyz/nanocloud/tree/49cb98d501d7bed7e8018ade3084405653426374) | Native Postgres/Kubernetes service reference, not a Cloudflare library. Reuse its underlying SDK primitives. Manifest is UNLICENSED; do not copy service source. Deployment keys are not organization grants. |
| [libkrun `abe0a0f`](https://github.com/nanocodexyz/libkrun/tree/abe0a0f69a980d693327fbb1ea17d60912d30cc6) | Optional native microVM hand isolation, with platform-specific host security requirements. Not a WASM brain or organizational permission system. |
| [nanocode-swift `df06855`](https://github.com/nanocodexyz/nanocode-swift/tree/df06855f74f97ec8f7545a76462ae18962f787ca) | Future Apple client: Rust runtime, thin native wrapper, separately optional presentation. No current backend dependency. |
| [libnanocode `e52214e`](https://github.com/nanocodexyz/libnanocode/tree/e52214ed27ef9a6b65a7ee5bf115c2807b4aeffe) | Future C/JSON client boundary. Rust consumers should not add this extra serialization layer. |
| [nds `c63623f`](https://github.com/nanocodexyz/nds/tree/c63623f3a51ed4d1119e4f3424733589cf3a4d79) | Existing future presentation foundation; deliberately outside this headless repository's dependency graph. |
| [harnesslang `4032b5d`](https://github.com/nanocodexyz/harnesslang/tree/4032b5daff7105055ea47777c3a1aaac6c377fa3) | Explicit-effect/state-machine and simulator design reference. No replacement DSL inference loop is needed. |
| [nanograde `a84da24`](https://github.com/nanocodexyz/nanograde/tree/a84da24025b935e28480199fce6d6cab439d12b2) | Log-fold/effect reference. Do not add a second actor, memory or agent runtime; it is unpublished and pins a different SDK. |
| [nanoeval `e6180b8`](https://github.com/nanocodexyz/nanoeval/tree/e6180b8ab86b78a77760545524cea34925d9c53a) | External task-version, attempt-ledger, sandbox and evaluation orchestration. Add only a harness adapter and organization-specific cases, not another evaluator fleet. |
| [nanoevolve `abe37d7`](https://github.com/nanocodexyz/nanoevolve/tree/abe37d777289333d943b8933b2dfd1dbe1c9bea1) | Optional external code optimization and frozen-evaluator tooling. Not the organizational learner and not authority to self-modify production policy. |
| [nanoversion `41fab69`](https://github.com/nanocodexyz/nanoversion/tree/41fab69bc886e518c992e29fd995914d6d915755) | Optional coding-swarm source control. Not a memory database; no current runtime adoption. Verify notices before source redistribution. |
| [nanorust `759d310`](https://github.com/nanocodexyz/nanorust/tree/759d310e6e4534d44f321c325ebdaa0259d81000) | Optional compiler/toolchain infrastructure. No current harness capability requires changing compilers. |
| [nanocode-durability-bench `1c27258`](https://github.com/nanocodexyz/nanocode-durability-bench/tree/1c27258fb6b6ac46ec68b51258082ed492dc310e) | Existing external crash/recovery/performance workloads. Pin SDK/driver/toolchain inputs; keep harness privacy, approval and task-outcome checks here. |
| [nanocode-eval-results `69c8a29`](https://github.com/nanocodexyz/nanocode-eval-results/tree/69c8a2938515cecd828bb4acededd970a3b6958d) | Raw-evidence and independent-arithmetic reference, not evidence of this harness's effectiveness. Retain every attempted row and full cost. |
| [.github `db3b8b4`](https://github.com/nanocodexyz/.github/tree/db3b8b412f2c53238b89f7d65867c4e274c0ee33) | Product discovery and architecture overview, not source-level capability or compatibility proof. |

### Existing primitives, application semantics

- **Hosting:** qualify a matched SDK pair, then compose maintained Cloudflare
  `App`, `Split` and `Objects` exports rather than expanding a parallel host
  scheduler/storage protocol. Thread the required native guards through that
  composition first. Preserve the current headless Rust controllers and private
  session routing. SDK Workspace is a virtual filesystem, not organization
  membership, shared knowledge or a space-owned account grant.
- **Credentials:** use `Plans.Account`, `PlanVault` and `Egress` for provider state,
  refresh and destination-bound injection. `Egress.subscription()` currently
  catches status failures and returns false; it is not an adequate diagnostic.
  Preserve explicit redacted missing/invalid/unreadable/unavailable states and
  prohibit fallback identity/model selection on a failed status read. Status can
  advance a pending sign-in in some providers; do not label it a non-mutating
  diagnostic without checking the selected API. One 401 refresh retry can mean
  two physical requests: budgets, revocation and cancellation cover both. The
  [example host](CLOUDFLARE.md#host-worker) uses `Plans.serves`, `Pool.endpointFor`,
  `Cloudflare.durable`, `PlanVault` and `Egress.send`. ChatGPT adds the SDK
  `Cloudflare.relay` and Node relay. The higher-level binding caches injections
  and can retry on 401. The host instead supplies a guarded fetch to `send` so
  Rust rechecks authority after injection and a second physical send needs a new
  reservation. The pinned socket admission callback lacks request byte length.
  Use the existing HTTPS transport for byte-budgeted subscription turns.
  This does not qualify a newer SDK pair or a Pi subscription route.
- **Artifacts/hands:** use native workspace manifests, file movement and hand
  dispatch. Rust still admits exact private artifact revisions and current grants.
  Transport ownership, a VM or credential availability is not publication approval.
  Lost dispatched effects remain uncertain; do not replay them from a fresh lease.
- **History/learning:** use native logs, queries, compaction and TurnInbox. Rust
  selects authorized scopes, checks scan coverage/cursors and constructs private
  proposals. Semantic memory publication/correction and task acceptance are not
  supplied by a generic transcript store. Current upstream gate-log APIs include
  unreleased opt-in formats; do not silently migrate persisted sessions.
- **Portable desk** imports `SessionLog` from `nanocode-agent` and wake types
  from `nanocode-turnlog`. The dependency check runs on the desk crate in
  isolation so a full application build cannot mask a provider dependency.
- **Task scheduling** uses nanocode `WakeIndex` and `WakeRider` in the
  organization's SQL transaction. Rust owns task transitions and exact-event
  authority. Cloudflare delivers alarms. A retryable Board lease would allow a
  second dispatch after expiry, so the single-owner path uses the existing
  reservation and settlement receipts.
- **Private alarms** use the same SDK primitives in each session's own SQL.
  Rust projects task recovery and review deadlines into two fixed scopes and
  selects the earliest due one. The Worker applies the next alarm in the same
  storage transaction. The organization index never receives review deadlines,
  transcript content or proposals.
- **Session execution** shares one host binding for chat, tasks and review.
  `AgentRuntime.submit` and `drive` use nanocode's Rust inbox with the admitted
  request ID. The pinned `Session.ask` generates a new ID and drains pending
  work. Here an unexpected pending request, refusal or mismatched receipt stops
  the turn. Only a specifically acknowledged interrupted request can be cancelled
  before a new submission. Review keeps its own private cursor and approval state.
- **Capability setup:** reject enabled backends missing required hooks, tool/hand
  contracts or subagent support. Four advertised providers do not establish
  feature parity; inspected native wrappers/services have narrower subagent or
  provider surfaces. A wrapper, service, unreleased source and release artifact
  are distinct adoption boundaries.

### Engineering and evidence contract

Keep core contracts, backend-generic runtime orchestration, provider wire/driver
code and host adapters separate. Preserve public APIs, native provider prompts
and tool shapes; add organizational guidance separately. Model lifecycles as
explicit tagged states, use caller-derived bounds and surface invalid/incomplete
results instead of truncation or silent fallback. Prefer SDK owning-task,
Actor/Atom/Mailbox primitives; perform effects after durable commits. Wrappers
marshal typed commands/events and platform I/O, not organizational decisions.

Keep deterministic positive/denial/restart checks and native/WASM parity. Extend
SDK simulation for genuinely generic invariants, and harness checks for domain
ones; a new simulator invariant needs a mutation/canary demonstrating detection.
Follow the destination repository's actual delivery rules: the reviewed repos do
not all share one test, packaging, licensing or release workflow. Public source
is not automatically licensed for copying or compatible with installed artifacts.

Use external nanoeval/durability workloads when relevant, but retain this
repository's measurement integrity: every attempted row, error, timeout and
infrastructure failure stays in the denominator; reruns replace whole cells;
compare identical tasks/builds; freeze evaluators independently from candidates.
Inspected nanoeval comparisons exclude errored attempts from scored denominators,
and the published-results verifier stitches selected retry rows. Its chart script
contains fixed intervals rather than the documented bootstrap calculation. Do not
inherit those aggregation/chart claims. An arithmetic verifier does not establish
statistical, business or production acceptance. No reviewed published score closes
this harness's learning/usefulness gates.

The [capability ledger](IDEAS.md#implementation-order) applies this reuse boundary
to S1–S5. Source review alone neither changes dependency pins nor closes a Partial
row. New work should be the smallest missing Rust policy or host adapter on these
foundations, with a contract check before replacing current behavior.
