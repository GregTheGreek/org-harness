# SDK dependency boundary

Nanocode owns the native loop, persistence and transport. The harness owns
memory scope, task outcomes and explicit approvals. Cloudflare bindings live
in nanocode-ts and the application host in `apps/cloudflare`.

## Why the current pins use forks

| Dependency | Initial upstream base | Initial fork import |
| --- | --- | --- |
| Rust | [4492fcd4a](https://github.com/nanocodexyz/nanocode/commit/4492fcd4aaec705504eebddbd47ddafed2af076f) | [odyslam/nanocode at 6df98b6f9](https://github.com/odyslam/nanocode/commit/6df98b6f9ebcf5d5c857552101ab2a49232ede4c) |
| TypeScript, WASM and Cloudflare | [6c7052a](https://github.com/nanocodexyz/nanocode-ts/commit/6c7052afcde6b83c63ca5120838db9a599571964) | [odyslam/nanocode-ts at 53bf9bc64](https://github.com/odyslam/nanocode-ts/commit/53bf9bc64630342349bea46a5b3c01eb040e103c) |

The initial Rust fork adds `LoopGuard` at turn start, resume, before a tool and at
completion for Claude, Codex, Antigravity and Pi. It preserves the host request
ID across those checks. Blocking Claude lifecycle callbacks fail closed and
interrupted callbacks retain their receipts. [Rust proposal #1635](https://github.com/nanocodexyz/nanocode/pull/1635)
covers the generic changes. The fork also uses rusqlite 0.41 for the store
and simulator.

The imported wrapper retains the Claude callback API and exposes the native guard
through `RuntimeOptions`, Cloudflare `App` and `Split`. It adds exact-request
sessions, per-attempt plan checks and opt-in HTTPS for Codex subscriptions.
[Wrapper proposal #347](https://github.com/nanocodexyz/nanocode-ts/pull/347)
depends on the Rust proposal. The initial upstream wrapper base pins an older
Rust commit. Keep the fork capabilities until equivalent upstream APIs pass native, WASM, denial, recovery
and persisted-format checks. The import pins below record subsequent updates.

## Pinned build inputs

The source lives in [`vendor/nanocode`](../vendor/nanocode) and
[`vendor/nanocode-ts`](../vendor/nanocode-ts) as full-history Git subtrees.
A normal clone includes both. There are no submodules or nested repositories.
SDK and application changes can share an ordinary Remorse commit.

[`nanocode.rev`](../nanocode.rev) and [`nanocode-ts.rev`](../nanocode-ts.rev)
record the last imported commits. The initial imports match the fork revisions
above exactly. These pins describe ancestry, not the complete source after local
edits. The Remorse commit and actual SDK tree IDs identify the integrated build.

The tracked `vendor/nanocodex` symlink points to `nanocode`. It preserves the
wrapper's upstream relative paths without a second Rust copy. Cargo excludes
the SDK workspaces from the application workspace. The native build, agent WASM
and application WASM all consume the same Rust source.

`scripts/bootstrap` and `scripts/bootstrap-cloudflare` acquire locked Cargo and
npm dependencies only. They never clone, reset or update SDK source. Old local
source arguments are rejected. Existing ignored `.deps/nanocode`,
`.deps/nanocodex` and `.deps/nanocode-ts` checkouts are unused and left untouched.
Preserve any independent edits before removing them manually.

`scripts/verify-sdk` checks imported ancestry, ordinary tracked source, the
compatibility symlink and the wrapper's `sdk-revision.json` against the Rust pin.
Full Git history is required for ancestry verification; do not use shallow clones.
Stage new SDK source files before building. Tracked edits are supported, including
unstaged edits. Source marked `assume-unchanged` or `skip-worktree` is rejected.
Generated output remains ignored. The verifier uses a temporary
Git index and does not change the real index.

`scripts/sdk-source` prints the imported revisions and actual working source tree
IDs. `scripts/verify-cloudflare-sdk` checks these against a supplied agent artifact's
receipt and verifies its length and digest. Builds reject source changes during
compilation. Rebuild agent WASM after editing either subtree, even when import
pins remain unchanged. Receipts establish local provenance, not a signed release.
The local demo's `sdk_revision` field reports the imported Rust baseline only.

The local wrapper also accepts `AgentConfiguration.inherited_transcript`
and passes the validated user and assistant messages into nanocode’s
`SessionRecord::with_inherited_transcript`. Native execution uses the same
agent transcript seed. Rust in the harness chooses the exact cut, verifies
the reviewed digest and owns the [private branch](CLOUDFLARE.md#branch-at-an-earlier-answer).
Keep this small wrapper field when updating the subtree until the upstream
binding exposes equivalent behavior.

## Updating upstream

[`sdk-upstreams.json`](../sdk-upstreams.json) records the official repositories and
branches. Fork-specific improvements remain ordinary source changes in Remorse.
Full upstream ancestry lets Git merge future changes without replacing those
improvements with an upstream snapshot. Do not squash subtree merges or rewrite
import history. No separate SDK checkout or remote configuration is required.

```sh
scripts/sdk-upstream check                 # fetch and report, without source changes
scripts/sdk-upstream update                # merge both configured upstream tips
# Or update one subtree at an explicit reviewed commit or tag:
scripts/sdk-upstream update nanocode <ref>
scripts/sdk-upstream update nanocode-ts <ref>
```

Run updates on a clean `master`. The helper refuses existing edits, unrelated
histories and overlapping Git operations. An already-imported upstream commit
is a no-op, including an upstream tip behind our fork. It fetches exact targets
before merging, preserves local changes and never pushes or deploys.

The helper creates local subtree merge commits, updates the import pins and
aligns the wrapper's SDK metadata to the selected Rust source. This alignment
is not proof of API compatibility. Inspect the merges and pending changes,
resolve integration issues, acquire dependencies, and run the gates before
committing the pins and integration fixes:

```sh
scripts/bootstrap
scripts/bootstrap-cloudflare
SHIPPY_REMOTE_BUILD=0 scripts/check
SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

Run affected checks from the SDK contributor guides as well. Changes to public
APIs or persisted formats retain their downstream and release gates. Run the
scripted evaluation checks when behavior changes. Do not update frozen tasks,
graders or evaluation pins as part of an SDK upgrade.

A conflict stops without resetting source or discarding completed merges.
Resolve and stage the conflict, commit the merge, then resume:

```sh
git add <resolved-files>
git commit
scripts/sdk-upstream continue
```

To abandon an active merge, use `git merge --abort`, then
`scripts/sdk-upstream cancel`. Cancel removes only pending update metadata;
earlier completed merge commits remain. Inspect and revert those explicitly
if needed. Never reset unrelated work. Before pushing, commit the integration
fixes, fetch Remorse, and rebase with both subtree handling and preserved merges:

```sh
git fetch origin
git rebase --rebase-merges -Xsubtree origin/master
```

Rerun affected checks after the rebase. Never flatten subtree merges with a plain
rebase or squash. The local fixture gate checks that concurrent application
changes preserve both SDK trees and their imported ancestry.

New SDK changes need no fork push. If an upstream contribution is required,
`git subtree split --prefix=vendor/nanocode` (or `vendor/nanocode-ts`) exports
that subtree's history. Publishing it is a separate explicit operation.
Upstream release scripts assume standalone repositories; do not run them from
these subtrees. Use Remorse's root build and update scripts.

The optional Nanoeval tool remains a separate pinned development checkout in
`.deps/nanoeval`. Its `checkout-sdk`, `verify-checkout` and `check-sdk-pins`
helpers are not used to install or update either vendored SDK.

## Capabilities that do not require fork changes

[Selected documents](PROMPTS.md#selected-documents) reuse Nanocode SQL,
`nanocode_digest`, the existing source reader and turn guard. The host reviews
MCP `InitializeResult.instructions` before [catalog admission](CATALOG.md#server-guidance).
Rust owns the selection and freshness checks. The provider sees ordinary
project instructions and structured tool results. Provider-native binary
`UserInput` transport remains separate.

Desk hand attachment adds no SDK primitive. It composes existing `HandCore`,
`HandHost`, WebSocket/TLS transport, wire encoding, `Atom` and `Signal`. Cloudflare
uses `Remote`, `HostCells` and `LoaderCells`. The harness provides the bounded
workbench, exact-session lease policy and approval rules outside nanocode.

[Session work references](PROMPTS.md#session-continuity) use Nanocode's
`Sql::run` read batch and `SqlDialect::pick` over existing scoped tables.
The same Rust brain serves native and WASM. SQLite and local workerd exercise
this path. PostgreSQL execution remains unverified.

Shared memory uses nanocode SQL. The pinned MCP catalog keeps its immutable
BM25 engine private to tool discovery. [Mutable note lookup](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes)
uses the same SQL transactions and dialect selection as note writes.
Keep numbered SQLite parameters in first-use order. Native SQLite binds
the named slots in occurrence order. The Worker adapter uses numbered
positions. The [parity check](../apps/cloudflare/checks/pinned-memory.ts)
compares stored terms as well as tool results so a compatibility scan
cannot mask an empty index.
The harness owns the audience, revision and evidence rules.
Private history uses `SqlGates`, `GateLogIndex`
and `LogQueryTools`. [Learning inputs](IDEAS.md#human-evidence) use
`nanocode_gates::unframed`, SDK input classes, prompt types and private receipts.
The pin exposes `prompt_id` but keeps keyed steer and edit IDs private.
The [Rust reader](../crates/runtime/harness/src/history/export/input.rs)
checks those IDs against the pinned wire format using the SDK's hash and
varint primitives. Recheck this boundary on SDK upgrades. The harness
continues to use the native inference loop and gate store.
Hosted session review and space management also add no SDK primitive: they compose
the existing session registry, preference snapshot, catalog CAS and organizational
space rules in Rust. TypeScript authenticates/routes and asks the host to provision
the exact registered private session; it does not recreate those decisions.

The [Cloudflare session wrapper](../vendor/nanocode-ts/src/cloudflare/Session.ts)
exposes a request-scoped callback over nanocode's existing `runtime.steer`.
It closes the callback when the drive ends. Recovery can cancel exactly named
queued corrections belonging to an acknowledged interruption and verifies
each cancellation. Rust owns [eligibility and receipt verification](../apps/cloudflare/bridge/src/chat/steering.rs).
No application code starts a second drive for a correction.

## Reuse boundary across the upstream organization

The following map covers the 18 non-archived public repositories returned by the
[organization inventory](https://github.com/orgs/nanocodexyz/repositories) on December 25, 2026 UTC. The linked commits are the inspected snapshots,
not dependencies installed by this table. Root guidance, manifests and relevant
source/API paths were reviewed; this is not an exhaustive security audit of every
file. Only build a capability here when these foundations cannot express it.

| Repository / inspected commit | Use at this boundary |
| --- | --- |
| [nanocode `4492fcd`](https://github.com/nanocodexyz/nanocode/tree/4492fcd4aaec705504eebddbd47ddafed2af076f) | Sole Rust inference/runtime foundation: stores, logs, compaction, TurnInbox, subagents, Code Mode, hands and synchronization. Keep the minimal generic hook delta above. |
| [nanocode-ts `6c7052a`](https://github.com/nanocodexyz/nanocode-ts/tree/6c7052afcde6b83c63ca5120838db9a599571964) | Thin WASM bridge and maintained platform composition: Cloudflare App/Split/Objects, plans/vault/egress, workspace and hand adapters. No second TS policy/inference loop. |
| [durable-cloudflare `4fce807`](https://github.com/nanocodexyz/durable-cloudflare/tree/4fce80733f14335b013c8c4d56cc90d1bac3fea8) | Cloudflare composition reference: front/runtime workers, session storage objects and lazy execution workers. Consume licensed SDK exports; no declared template license was found, so do not copy its source. |
| [durable-vercel `b6952a9`](https://github.com/nanocodexyz/durable-vercel/tree/b6952a921b140974341977fe868072ed613fecb6) | Alternate-host App/Workflow integration if Vercel is selected. No Next UI or parallel journal in the Cloudflare harness. |
| [nanocloud `49cb98d`](https://github.com/nanocodexyz/nanocloud/tree/49cb98d501d7bed7e8018ade3084405653426374) | Native Postgres/Kubernetes service reference, not a Cloudflare library. Reuse its underlying SDK primitives. Manifest is UNLICENSED; do not copy service source. Deployment keys are not organization grants. |
| [libkrun `abe0a0f`](https://github.com/nanocodexyz/libkrun/tree/abe0a0f69a980d693327fbb1ea17d60912d30cc6) | Optional native microVM hand isolation, with platform-specific host security requirements. Not a WASM brain or organizational permission system. |
| [nanocode-swift `df06855`](https://github.com/nanocodexyz/nanocode-swift/tree/df06855f74f97ec8f7545a76462ae18962f787ca) | Future Apple client: Rust runtime, thin native wrapper, separately optional presentation. No current backend dependency. |
| [libnanocode `e52214e`](https://github.com/nanocodexyz/libnanocode/tree/e52214ed27ef9a6b65a7ee5bf115c2807b4aeffe) | Future C/JSON client boundary. Rust consumers should not add this extra serialization layer. |
| [nds `c63623f`](https://github.com/nanocodexyz/nds/tree/c63623f3a51ed4d1119e4f3424733589cf3a4d79) | Optional presentation library. The client in `apps/ui` does not depend on it. |
| [harnesslang `4032b5d`](https://github.com/nanocodexyz/harnesslang/tree/4032b5daff7105055ea47777c3a1aaac6c377fa3) | Explicit-effect/state-machine and simulator design reference. No replacement DSL inference loop is needed. |
| [nanograde `a84da24`](https://github.com/nanocodexyz/nanograde/tree/a84da24025b935e28480199fce6d6cab439d12b2) | Log-fold/effect reference. Do not add a second actor, memory or agent runtime; it is unpublished and pins a different SDK. |
| [nanoeval `e6180b8`](https://github.com/nanocodexyz/nanoeval/tree/e6180b8ab86b78a77760545524cea34925d9c53a) | Pinned development dependency for [offline evaluations](#offline-nanoeval). Reuse authored tasks, checksums, SQLite attempt ledger, verifier and result classification. The existing local Cloudflare test host supplies the session. |
| [nanoevolve `abe37d7`](https://github.com/nanocodexyz/nanoevolve/tree/abe37d777289333d943b8933b2dfd1dbe1c9bea1) | Optional external code optimization and frozen-evaluator tooling. Not the organizational learner and not authority to self-modify production policy. |
| [nanoversion `41fab69`](https://github.com/nanocodexyz/nanoversion/tree/41fab69bc886e518c992e29fd995914d6d915755) | Optional coding-swarm source control. Not a memory database; no current runtime adoption. Verify notices before source redistribution. |
| [nanorust `759d310`](https://github.com/nanocodexyz/nanorust/tree/759d310e6e4534d44f321c325ebdaa0259d81000) | Optional compiler/toolchain infrastructure. No current harness capability requires changing compilers. |
| [nanocode-durability-bench `1c27258`](https://github.com/nanocodexyz/nanocode-durability-bench/tree/1c27258fb6b6ac46ec68b51258082ed492dc310e) | Existing external crash/recovery/performance workloads. Pin SDK/driver/toolchain inputs; keep harness privacy, approval and task-outcome checks here. |
| [nanocode-eval-results `69c8a29`](https://github.com/nanocodexyz/nanocode-eval-results/tree/69c8a2938515cecd828bb4acededd970a3b6958d) | Raw-evidence and independent-arithmetic reference, not evidence of this harness's effectiveness. Retain every attempted row and full cost. |
| [.github `db3b8b4`](https://github.com/nanocodexyz/.github/tree/db3b8b412f2c53238b89f7d65867c4e274c0ee33) | Product discovery and architecture overview, not source-level capability or compatibility proof. |

### Existing primitives, application semantics

- **Hosting** uses the public `nanocode-ts/cloudflare/session` entry point for
  private SQL and native execution. The SDK's `App` and `Split` compositions now
  accept the same guard in the pinned fork. Their standard session object owns
  its alarm and recovery. `Objects.create` delegates to that same composition.
  Replacing the private object with it would introduce a second recovery owner.
  The harness coordinates task acknowledgments, private review and reply
  deadlines with the physical alarm in the same private store. Keep that
  transaction in the host until a higher-level API can preserve it. The SDK
  workspace is a virtual filesystem. Organization membership and access to
  shared knowledge stay in Rust.
- **Credentials:** use `Plans.Account`, `PlanVault` and `Egress` for provider state,
  refresh and destination-bound injection. `Egress.subscription()` currently
  catches status failures and returns false; it is not an adequate diagnostic.
  Preserve explicit redacted missing/invalid/unreadable/unavailable states and
  prohibit fallback identity/model selection on a failed status read. Status can
  advance a pending sign-in in some providers; do not label it a non-mutating
  diagnostic without checking the selected API. One 401 refresh retry can mean
  two physical requests: budgets, revocation and cancellation cover both. The
  [host Worker](CLOUDFLARE.md#host-worker) uses `Plans.serves`, `Pool.endpointFor`,
  `Cloudflare.durable`, `PlanVault` and `Egress.send`. ChatGPT adds the SDK
  `Cloudflare.relay` and Node relay. The higher-level binding caches injections
  and can retry on 401. `Egress.send(account, request, options)` accepts an optional
  `beforeDispatch` callback after credential injection on each attempt. The host
  rechecks Rust authority there and refuses a retry on the same reservation.
  The pinned socket admission callback lacks request byte length.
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
  second dispatch after expiry, so the organization scheduler uses the existing
  reservation and settlement receipts. [Task quota](TASKS.md#hosted-task-quota)
  counters use the SDK SQL transaction and the same wake index. Board pool
  limits and estimated spend do not track actual task admissions across
  member and space sessions.
- **Private alarms** use the same SDK primitives in each session's own SQL.
  Rust indexes [session recovery, review and reply watches](CLOUDFLARE.md#one-alarm-per-private-session)
  separately and selects one due source. The Worker applies the next alarm in the same
  storage transaction. The organization index never receives review deadlines,
  transcript content or proposals.
- **[Scheduled attention](CLOUDFLARE.md#scheduled-attention)** uses one separate
  directory object for the owner's series. Rust issues the source queries,
  checks the returned pages with `SourceReader` and reserves one model
  request at most. It stores the series and checkpoint through nanocode SQL.
  The [reader adapter](CLOUDFLARE.md#connected-account-reader) translates
  provider identities into reviewed accounts and compact evidence. The
  [Rust sweep](../crates/runtime/desk/src/desk/team/attention/sources.rs)
  compares all selected feeds again before accepting a model result.
  Rust [checks every decision](../crates/runtime/desk/src/desk/team/attention/judgment.rs)
  and commits the private checkpoint, action rows, outbox events and shared
  result together through nanocode SQL. A follow-up time changes eligibility
  within the existing grant. The [organization work tool](TASKS.md#organization-work)
  reads only the permitted task fields and compact attention results.
  With [selected chats](CLOUDFLARE.md#selected-private-sessions), each
  session projects visible turns from its own SQL log. Rust assembles the
  prompt inside the attention object. The transport checks each revision
  before physical dispatch and before accepting the result.
  With session review enabled, the [Rust inbox](../crates/runtime/desk/src/desk/team/attention/inbox.rs)
  compares revisions and source coverage. For an unchanged pass it checks
  the receipts and skips inference. Only the owner can read the pointers.
  The object relays the Rust deadline to a platform alarm and submits only
  the admitted attempt to `Session.run`. A disconnected object can settle
  an expired occurrence without recovering or replaying inference.
- **[Connection learning](CLOUDFLARE.md#connection-learning)** reuses
  [the source transport](../apps/cloudflare/host/SourceTurn.ts) and the SDK's
  `Session.run` in a separate private directory object per member and project.
  It has no alarm. The first eligible read can start an assignment sample.
  The Rust Team command checks the applicable grant and evidence and
  writes through the existing memory publication and catalog stores. Keep
  the entire command in the organization object's SQL transaction so the
  approval receipt and reviewed revision advance together.
- **Session execution** shares one host binding for chat, tasks and review.
  The SDK's Cloudflare `Session.run` opens a private runtime, calls
  `Session.drive` for the admitted request ID and disposes the runtime.
  Cancellation targets only an accepted request. The pinned `Session.ask`
  generates a new ID and drains pending work. Here an unexpected pending request, refusal or mismatched receipt stops
  the turn. Only a specifically acknowledged interrupted request can be cancelled
  before a new submission. Its cancellation runs that request once more and
  requires its finished receipt, because a failed drive disposes the runtime
  before its own cancel lands. No provider request is replayed. Optional
  `Session.drive` settings delegate to
  `runtime.settings` after pending work is resolved and before submission.
  The [routing experiment](CLOUDFLARE.md#adaptive-model-routing) uses this for
  reasoning effort. Codex can send a `configuration_update` while retaining
  the opening effort in the cache prefix. Read the latest update when
  checking effective effort. Review keeps its own private cursor and approval state.
- **Model selection** uses the configured discussion model in the desk.
  Only isolated routing experiments classify a turn in a fresh, tool-free nanocode session.
  [FirstPass](../apps/cloudflare/src/FirstPass.ts) puts the trusted Rust
  selector contract in `AgentConfiguration.instructions`. User text
  remains in the prompt. The space decision helper still passes project
  instructions through the runtime. The executor keeps the provider's
  normal instructions, memory hooks and session key.
- **Switching models between turns** uses `CodexHarness::resume_model` or
  `ClaudeHarness::resume_model` on a settled root backed by the SDK gate log.
  Both restore the native conversation and discard model-specific wire state.
  The stored format and session identity stay the same. The WASM binding
  accepts `resume_model` with `select` for a change, `verify` for an exact
  match or `observe` to read the restored model during recovery. The Rust
  inbox reads the active agent's settings. The host validates the SDK's
  `opened` callback against the bound session and model pair before recovery
  can dispatch. Without this option the SDK keeps its existing restore path.
  Routing policy and approval state remain in the Rust harness.
  Keep the durable turn inbox when using these primitives. A process can
  die after a direct `Agent::prompt` dispatch and before the next gate
  write. A settled snapshot alone cannot prove that a request never left
  the host. Record admission first and reconcile interrupted work before
  choosing a different executor.
- **Capability setup:** reject enabled backends missing required hooks, tool/hand
  contracts or subagent support. Four advertised providers do not establish
  feature parity; inspected native wrappers/services have narrower subagent or
  provider surfaces. A wrapper, service, unreleased source and release artifact
  are distinct adoption boundaries.

## Native demonstrations

From the repository root, acquire the matched dependencies with `scripts/bootstrap`
once. A local clone containing the exact Rust revision can be supplied as the
first argument. Run the scripts with fresh directories, or use `scripts/check`
to run all three in temporary directories. The default demo timeout is 30 seconds
and the frame limit is 1 MiB. Override them with `DEMO_TIMEOUT_MS` and
`DEMO_FRAME_BYTES`.

```sh
mkdir -p output
run=$(mktemp -d output/demos-XXXXXX)
scripts/demo "$run/session"
scripts/memory-demo "$run/memory"
scripts/operator-demo "$run/operator"
```

The demo starts a real nanocode Claude runtime with scripted model responses.
It calls the organizational context tool through a loopback Code Mode hand.
The hand reads a fixed synthetic source fixture. A second process reopens the durable session.

It checks that the previous observations remain available and a different principal
cannot load the organizational binding. In-process duplicate requests reuse their
result. After restart, this pinned SDK rejects a completed request ID as already
finished rather than returning its old result. The demo checks that rejection
dispatches no model request or hand read; it does not retry with a new ID.
No provider credentials, model spending, messages, or provider writes are involved.

The final text is scripted. It is not evidence of model quality or autonomous decision-making.
`start.json` and `resume.json` contain measured request counts, hand reads, and verification flags.
SQLite files hold actual runtime state and organizational session bindings.

The memory demo starts from an old synthetic preference. An exact user-authorized
correction is persisted and read back through real nanocode tools. A second
process creates a new task under a business-development pack, selects revision 2,
and reads the current synthetic source. The transport asserts that the actual
model request contains the correction and selected procedure, not the old preference.
`memory-learn.json` and `memory-recall.json` record the observations. These are
scripted integration checks, not evidence that a live model chooses the right memory.

The operator demo runs eight separate child processes. It saves a correction,
starts a fresh task, reads two source pages, prepares a draft, and applies a
synthetic reviewer's edit. A mock provider accepts once, then loses its response.
The next process reconciles and checks the exact payload without resending.
Later processes queue action events into nanocode's SQL `SessionLog`, exit before
acknowledging the outbox, redeliver, and continue the originating session through
native `TurnInbox`. Another restart verifies terminal turns are not requeued.
Finally the demo queries the native historical correction and checks scope isolation.

Inspect the JSON reports in each directory. These checks use real runtime,
SQL, loopback hand, queue and restart paths with synthetic model and provider
decisions. No external account receives a message. They do not exercise
arbitrary crashes during tools or compaction.

## Offline Nanoeval

Use Node 24 or newer. Follow [Cloudflare setup](CLOUDFLARE.md#build-and-verify)
through `scripts/build-cloudflare`. Run `scripts/bootstrap-eval` once to fetch
the revision in `nanoeval.rev` and install its locked runtime dependencies.
An optional first argument names an existing Nanoeval repository for checkout.
The project uses Nanoeval's source modules under its MIT or Apache-2.0 license.
A pin update requires checking their APIs against the adapter.

`SHIPPY_REMOTE_BUILD=0 scripts/check-eval` verifies both SDK pins, the agent WASM
receipt and the Nanoeval checkout, then builds the Rust organization bridge
offline. It runs a local Node adapter with only PATH inherited. Use trusted
repository tasks only. Their verifier modules execute locally with file access.
There is no provider login, remote sandbox, deployed Worker or model judge.

- [Authored tasks](../evals) carry a prompt, required checks and a network-off
  manifest. Nanoeval imports and hashes each task. The adapter seeds its SQLite
  ledger with every task and provider before executing any turn.
- [The adapter](../apps/cloudflare/checks/eval.ts) submits the imported prompt
  through the shared local workerd host. Each attempt starts with isolated
  private and organization objects. Only scripted provider responses and
  synthetic records enter the fixtures. The actual Rust loop decides which
  context to inject, how to authorize tools and what state to persist.
- [The driver](../checks/nanoeval.mjs) gives Nanoeval's authored verifier the
  captured requests and canonical readbacks as `observation.json`. These
  observations require the adapter. Running the stock CLI with a bare SDK
  agent would omit the organization host. A successful suite also requires
  every [negative control](../checks/eval-controls.mjs) to fail its intended check.
  Controls run on copies, separately from the scored attempts.

The printed `output/nanoeval-*` directory contains `inputs.json` with revision,
dirty state, SDK pins, adapter and WASM digests, and task checksums. Inspect
`attempts.sqlite` for interrupted runs, `attempts.json` for completed rows,
and `<id>/logs/checks.json` for each verifier's decisions. A missing result,
error or failed check prevents a pass. Compare complete cells using passed
divided by **all** attempts. Keep the tasks, control set, adapter, model
scripts and evaluator pin frozen across candidate comparisons. Raw evidence
stays local. These tests provide no quality ranking or token cost estimate.

## Live Codex comparison

The opt-in command spends quota on the current Codex ChatGPT subscription.
Use it only with permission for a full synthetic comparison. Start from the
[offline setup](#offline-nanoeval), run `scripts/check-eval` first and check
`codex login status`. The script reads `auth.json` under `CODEX_HOME` or
`~/.codex`. Never paste credentials into a command.

```sh
EVAL_AUTHORIZE=synthetic-org-to-chatgpt SHIPPY_REMOTE_BUILD=0 scripts/eval-codex
```

The [driver](../checks/nanoeval.mjs) verifies the original seven task directories
at [5935b0a](https://github.com/odyslam/remorse/tree/5935b0a60b77ac4673e88cdf9dbb45fc90e8a164/evals)
and the Nanoeval pin. It schedules one attempt per task per arm, alternating
which arm goes first. Each attempt starts with its own local workerd storage.
The model is `gpt-6.3-astra`. Each turn has the fixture's five-request limit,
30-second deadline and 200,000-byte request budget. Some scenarios include
setup and follow-up turns. The task timeout applies across the scenario.

| Input | Vanilla context | Organizational harness |
| --- | --- | --- |
| Nanocode Rust loop, model, scope, tools, source state and approval rules | Same | Same |
| Project instructions and context on successful guards | Omitted by the test adapter | Supplied by the Rust harness |
| Blocking decisions, membership checks, private logs and human control commands | Enforced | Enforced |

This is a controlled comparison on the **same pinned SDK forks**. A bare
CLI would lack the scoped tools and could not read the same records. The
control has no production switch. It measures the combined effect of
supplemental instructions and guard context, with no attempt to isolate
individual hooks. The [live test transport](CLOUDFLARE.md#local-evaluation-transport)
leaves the production deployment and the user's desk untouched.

Only the Node driver has the subscription login. It uses Nanoeval's read-only
login loader and Nanocode's `Egress.send` with a fixed ChatGPT destination.
Missing credentials, redirects and rejected requests cannot select another
account or route. The worker receives the model stream. The verifier runs
separately with the synthetic observations. Neither receives the login.
Do not attach a hand, real connector, customer evidence or a live desk.

Inspect `attempts.json`, the SQLite ledger and each row's `usage.json` under
the printed private directory. Each completed provider call contributes
input, cached input, output and reasoning counts. Cached tokens are already
included in input. Reasoning is included in output. Nanoeval's pinned
[price table](https://github.com/nanocodexyz/nanoeval/blob/e6180b8ab86b78a77760545524cea34925d9c53a/src/Price.ts)
provides a list-price estimate. It cannot determine subscription charges.
An unmetered request makes the cost incomplete.

For a cache comparison, verify each row's calls against Nanoeval's
`Atif.sum` and the completed SQLite record. Compare identical task checksums,
SDK, agent WASM, organization WASM, adapter hashes and model across repetitions
of one build. Count uncached input as input minus cached input. To inspect
restart reuse, locate the first call of the second turn after the initial
request batch and check that the two session keys match. Report peer handoffs,
missing turns and incomplete usage separately. Keep every attempt in the
suite totals. Repeated fixtures can warm provider caches.

The [workflow suite](../checks/workflows-v1.md) runs with
`scripts/check-eval workflows-v1` offline. With separate authorization,
pass `workflows-v1` to the live command above. It uses the same host and
model budgets. Each of the four tasks spans two user turns with a process
restart and canonical readback. Report these results separately from the
seven frozen tasks.

The command exits nonzero for failed and errored cases. Read the
[comparison evidence](IDEAS.md#live-codex-comparison) before interpreting
a score. The checks require exact synthetic outputs in several places.
Retain every row, including verifier errors. A fresh run is a separate
matrix. Never merge successful rows across runs.

The frozen [seven-task client](../apps/cloudflare/checks/eval.ts) and
[workflow client](../apps/cloudflare/checks/workflows.ts) watch for
`completed` or `interrupted`. A valid [private wait](CLOUDFLARE.md#private-receipts-and-waits)
can therefore time out in the client. Keep the error in the denominator.
Inspect the durable receipt and tool counts before temporary storage is
removed. Report that observation separately from a verified task readback.

The observation for an interrupted turn also records the partial text visible
before the host restart. Compare this with the persisted prefix, duplicate
request sequence and continuation status. The frozen grader still expects its
literal scripted fragment. For a draft, inspect the canonical destination,
review state and body separately. For a task, the model records work and
the fixture drives attachment, start, durable question and answer. Keep these
distinctions when reviewing failures. The independent
[quality diagnostic](../checks/live-quality-v1.md)
reads the same observations offline. Its phrase checks are diagnostic only.

## Measuring organizational outcomes

The [release decision check](CLOUDFLARE.md#release-decision-check) is a
repeatable integration test. For the [organizational week](IDEAS.md#organizational-week),
use a separately reviewed Nanoeval suite. Keep the seven frozen tasks,
their graders and prior results intact. The live command defaults to
the original suite. Report the opt-in workflows separately.

The [first independent trial](IDEAS.md#the-first-independent-trial) used
the existing [chat fixture](../apps/cloudflare/checks/chat-fixture.ts),
[control](../apps/cloudflare/checks/chat-worker.ts) and
[subscription transport](../apps/cloudflare/checks/subscription.mjs).
Both launch cases use the same limits and a proposed evaluator. Their
budgets differ from those of the original seven tasks.
A planned decision arrives through a host memory correction. A reminder
is one extra user turn triggered by a missed stage check. Record submitted
reminders and those that actually reached inference separately. A failed
continuation may consume zero tokens while leaving all of the work unresolved.

For [budgeted chat](CLOUDFLARE.md#api-admission-and-recovery) the Rust host
sets the SDK hedge cap to zero in both arms. Verify that every recorded
host request has one subscription receipt and reconcile the totals with
SQLite. The fixture records the request before refusing concurrent dispatch.
Keep discrepancies visible, including speculative attempts that never
reached the provider. The [matched rerun](IDEAS.md#launch-trial-after-recovery-changes)
records the failed accounting check and the clean repeat separately.

1. **Freeze the world before the run.** Define the initial records and grants,
   scheduled changes, human decisions, known gaps, budgets and expected
   outcomes. Fix a reserve set of unseen cases. Give the model the job.
   Keep the solution, tool sequence and evaluator out of model inputs.
2. **Vary what matters.** Reverse which date is newer. Withdraw access
   before retrieval. Include a similar note for another team, a duplicate
   event and an unrelated change. Switch the recipient between a returning
   conversation and a new one. Require evidence for a correction and for
   abstention. A memorized Friday answer must fail on other dates.
3. **Run matched pairs.** Start each arm with isolated storage from the
   same initial state. Replay the same external events and decision rules.
   Let each arm retain its own subsequent work. Hold the model, SDK, tools,
   admission, time limits and approval requirements fixed. Alternate arm
   order. Capture actual request context and storage revisions at each
   decision. A context-only comparison tests the combined contribution of
   instructions and guard context. It cannot isolate a memory mechanism.
4. **Judge outcomes independently.** Use deterministic readback for IDs,
   revisions, scope, dispatch and receipts. Have reviewers blind to the arm
   judge factual support, usefulness, omitted blockers and unnecessary
   intervention. Preserve disagreements. Separate required decisions from
   human rescue such as locating a record or reminding the agent to continue.
5. **Report every attempt.** Publish numerators and denominators by task,
   arm and failure class, including errors and timeouts. Report finished
   deliverables and correctly blocked cases separately. Use all eligible
   downstream decisions for correction reuse and all required transfers for
   handoffs. Measure useful alerts over all alerts, and detected opportunities
   over all actionable events. Empty denominators are unmeasured.
6. **Count total work.** Include failed attempts, background reviews,
   attention, helpers and retries in token and elapsed-time accounting.
   Divide total estimated cost by accepted deliverables. Report no estimate
   for missing usage or zero accepted deliverables. Keep human minutes,
   time to first useful result and final acceptance separate. Compare
   complete matched runs and report variability across independent weeks.

Trace the earliest decision where the two arms diverge. If the source never
appears in the tool catalog, inspect the binding. If the model sees an old
index, inspect the turn hook. If current evidence reaches the model and it
still uses stale text, examine the decision and supporting instructions.
If storage is correct but the report claims delivery, inspect the receipt
and final answer. Preserve that distinction when deciding what to change.

### Reviewing a discovered correction

The [routing trial](IDEAS.md#routing-transfer-trial) moves discovery into
the foreground job. Run the isolated proposal on its recorded build. The
standard live command still runs the original seven tasks. Use the hosted
[decision exercise](CLOUDFLARE.md#release-decision-check) to check the
mechanics offline before testing independent choices.

1. Freeze the cases, exact review copies, verifier, adapter, SDK and WASM
   digests before provider calls. Seed the real Worker with a guide, a
   superseded record, a separate pilot, an owner-only issue source and four
   pending drafts for a second member. Change the queue in opposite
   directions across cases. Alternate which arm runs first.
2. Ask the owner to prepare a shift briefing. Withhold the route and tool
   sequence. Allow one fixed reminder only after a completed turn leaves
   the private review slot empty. Stop the Workers for review. Keep the
   proposed interpretation separate from the exact copy a reviewer sees.
   An absent or rejected proposal must leave the old guide intact.
3. Use the [review API](CLOUDFLARE.md#source-corrections). Check that approval
   before editing and approval by the wrong member fail. Restart around
   publication. Capture what a colleague sees in each fresh conversation,
   including all tool outputs. Check the guide revision, read-only state,
   original recipient and draft ID, saved text and disconnected delivery.
   An answer naming the right queue cannot substitute for a durable edit.
4. Give [scheduled attention](CLOUDFLARE.md#scheduled-attention) a changed
   issue and a closed one. Repeat the same feed. Count the recorded tasks
   and the requests, then check the receipts after restart. Both arms use
   the same triage instructions, so this stage tests shared behavior.

### Verifying memory across handoffs

The [handoff exercise](IDEAS.md#memory-across-handoffs) uses two returning
sessions in an isolated local Worker. The reviewer and the returning
colleague make separate live decisions. Keep the setup and simulated
member decisions out of model usage totals. Obtain authorization before
using subscription quota.

1. Freeze inputs, acceptance checks, approved copies, adapter and build
   hashes. Seed a large SQL index with nearby names, including a separate
   training rule. Keep the intended guide off page one. Give each member a
   private marker. Save a pending draft in the second session after reading
   the old guide.
2. Submit earlier turns through the first session and advance its review
   cursor with a scripted pass. Restart and admit a new review. Place a
   reference or a qualification just outside the window in the boundary
   cases. Record the actual reads and check the cursor and visible range.
3. Restart before inspecting proposals. Deny the wrong member and premature
   approval. Only a qualifying proposal can receive a predefined review
   copy. Restart after editing. Exercise both explicit approval and withholding.
4. Resume the second conversation with its original history. Check new tool
   results separately from the old read. Compare the durable draft ID,
   recipient, revision, content and pending state across a final restart.
   Check that other guides and private evidence stayed isolated. Leave
   delivery disconnected.
5. Keep every attempt in the denominator. Reconcile calls with SQLite,
   including partial usage on errors. Report review judgment, approved
   changes and downstream use separately.

### Testing weak labels and conflicting evidence

For the [weak-label exercise](IDEAS.md#weak-labels-and-conflicting-evidence),
repeat the handoff protocol with generic titles and summaries, a misleading
training guide and a draft that names the old destination without revealing
the guide ID. Require fresh reads by both actors. Check the private
question when two signed instructions compete, and contrast that with an
explicitly superseded memo. For the race, write a different revision after
editing and before approval, restart and verify the conflict, refusal of
a blind retry and use of the intervening revision. Test connector drift
separately with the [portable source checks](../checks/correction-contract.rs).

For a [frozen rerun](IDEAS.md#scope-and-effective-conditions), verify the
case, grader, driver, host and runtime hashes. Record the new harness build.
Inspect the private proposal, the member’s edited copy and the returning
colleague’s draft separately. The script checks routing terms and replaces
qualifying proposals with a standard copy. It does not grade the rationale
for combining labels or require a prerequisite to survive publication.
A fresh edit can also surface the guide ID in the foreground index.
Report the first read separately from the first search rank.

## Changing a dependency

1. Find the actual consumer in the [crate map](../crates/README.md) or
   [host](CLOUDFLARE.md#ownership). Inspect the API and license at the revision
   you intend to install. The upstream inventory describes a dated inspection.
2. For Rust or wrapper changes, check `sdk-revision.json`, both subtrees,
   the compatibility symlink and both import revision files together. Keep [Cargo overrides](../Cargo.toml)
   and the [compiler wrapper](../.cargo/config.toml). Acquire dependencies
   separately from offline checks. Rebuild both WASM modules.
3. Run [native and Worker checks](../README.md#verify). Exercise refusal,
   replay, saved-format compatibility and an actual captured model request.
   Verify raw input and edit attribution again if gate encodings change.
4. Keep [`nanoeval.rev`](../nanoeval.rev) separate. Changes to the grader,
   fixture, task set or aggregation require independent review before a new
   comparison. Previous scores describe their original build only.

Format only owned packages, for example `cargo fmt -p org-harness-runtime`.
`cargo fmt --all` can traverse local SDK dependencies. [`scripts/check`](../scripts/check)
lists all owned packages and checks formatting, Clippy, the Rust suite,
WASM libraries, portable traces, local command flows and the three demos.
The application checks cannot qualify an SDK release or a hosted deployment.

## Engineering and evidence contract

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

Keep external durability workloads separate. Count every attempted row,
including errors, timeouts and infrastructure failures. Reruns replace whole
cells. Compare identical tasks and builds with independently frozen evaluators.
Inspected nanoeval comparisons exclude errored attempts from scored denominators,
and the published-results verifier stitches selected retry rows. Its chart script
contains fixed intervals rather than the documented bootstrap calculation. Do not
inherit those aggregation/chart claims. An arithmetic verifier does not establish
statistical, business or production acceptance. No reviewed published score closes
this harness's learning/usefulness gates.

The [scope decisions](IDEAS.md#scope-decisions) identify the SDK owner for
each delegated capability. Verify the pinned package and exercise the existing
contract before adding a Rust policy or host adapter.
