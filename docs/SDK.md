# SDK dependency boundary

Nanocode owns the native loop, persistence and transport. The harness owns
memory scope, task outcomes and explicit approvals. Cloudflare bindings live
in nanocode-ts and the application host in `apps/cloudflare`.

## SDK extensions

Use the sources in [vendor](../vendor) and inspect the caller before adding
a primitive. The Rust [loop guards](BACKENDS.md#cloudflare-binding) run at
start, resume, tool dispatch and completion. The wrapper binds them to
sessions and supports per-attempt plan checks and HTTPS for Codex.
Check both trees for changes before replacing either implementation.

## Pinned build inputs

The source lives in [`vendor/nanocode`](../vendor/nanocode) and
[`vendor/nanocode-ts`](../vendor/nanocode-ts) as full-history Git subtrees.
A normal clone includes both. There are no submodules or nested repositories.
SDK and application changes can share an ordinary remorse commit.

The Rust subtree includes upstream through `b9e809b5fd91890bd5488c0f0e1202d36b9bba92`.
The TypeScript subtree includes upstream through `6c7052afcde6b83c63ca5120838db9a599571964`
and retains the later fork changes. Both retain the local lifecycle and request
bindings. The Rust update changes gate-event cursor numbering. Cursors from a
previous SDK build do not name positions in the new numbering; resume at zero.
The upstream format defaults are unchanged. A source update and local checks do
not establish compatibility with production state or an older rollback build.

[`nanocode.rev`](../nanocode.rev) and [`nanocode-ts.rev`](../nanocode-ts.rev)
record the last imported commits. These pins describe ancestry, not the complete source after local
edits. The remorse commit and actual SDK tree IDs identify the integrated build.

The wrapper's Cargo manifest and build scripts point directly to `../nanocode`.
Cargo excludes the SDK workspaces from the application workspace. The native
build, agent WASM and application WASM all consume the same Rust source. There
is no `vendor/nanocodex` alias.

`scripts/bootstrap` and `scripts/bootstrap-cloudflare` acquire locked Cargo and
npm dependencies only. They never clone, reset or update SDK source. Neither accepts a source argument.

`scripts/verify-sdk` checks imported ancestry, ordinary tracked source, the
direct Cargo paths and the wrapper's `sdk-revision.json` against the Rust pin.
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
branches. Local SDK edits live alongside application code in remorse.
Full upstream ancestry lets Git merge future changes without replacing those
improvements with an upstream snapshot. Do not squash subtree merges or rewrite
import history. No separate SDK checkout or remote configuration is required.

```sh
scripts/sdk-upstream check                 # fetch and report, without source changes
scripts/sdk-upstream update                # merge both configured upstream tips
```

For one subtree, pass its name and a reviewed commit or tag as in
`scripts/sdk-upstream update nanocode "$ref"`. Use `nanocode-ts` for the wrapper.

Run updates on a clean `master`. The helper refuses existing edits, unrelated
histories and overlapping Git operations. An already-imported upstream commit
is a no-op, including an upstream tip already in the subtree. It fetches exact targets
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
Resolve each conflict and stage the selected files with `git add -- "$path"`.
Inspect the staged diff before committing the merge and resuming.

```sh
git commit
scripts/sdk-upstream continue
```

To abandon an active merge, use `git merge --abort`, then
`scripts/sdk-upstream cancel`. Cancel removes only pending update metadata;
earlier completed merge commits remain. Inspect and revert those explicitly
if needed. Never reset unrelated work. Before pushing, commit the integration
fixes, fetch remorse, and rebase with both subtree handling and preserved merges:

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
these subtrees. Use remorse's root build and update scripts.

The optional Nanoeval tool remains a separate pinned development checkout in
`.deps/nanoeval`. Its `checkout-sdk`, `verify-checkout` and `check-sdk-pins`
helpers are not used to install or update either vendored SDK.

## Reuse boundary across the upstream organization

Start with the [installed pins](#pinned-build-inputs). Check the relevant
module in this checkout and its consumer, then exercise the denial and
recovery paths. [The upstream inventory at the time of integration](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/SDK.md#reuse-boundary-across-the-upstream-organization)
is historical. Use the [update workflow](#updating-upstream) to check new upstream code.

### Existing primitives, application semantics

- **Hosting** uses the public `nanocode-ts/cloudflare/session` entry point for
  private SQL and native execution. The SDK's `App` and `Split` compositions now
  accept the same guard in the tracked SDK. Their standard session object owns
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
- **Team API** imports `SessionLog` from `nanocode-agent` and wake types
  from `nanocode-turnlog`. The dependency check runs on the Team crate in
  isolation so a full application build cannot mask a provider dependency.
- **Task scheduling** uses nanocode `WakeIndex` and `WakeRider` in the
  organization's SQL transaction. Rust owns task transitions and exact-event
  authority. Cloudflare delivers alarms. A retryable Board lease would allow a
  second dispatch after expiry, so the organization scheduler uses the existing
  reservation and settlement receipts. [Task quota](SCHEDULING.md#hosted-task-quota)
  counters use the SDK SQL transaction and the same wake index. Board pool
  limits and estimated spend do not track actual task admissions across
  member and space sessions.
- **Private alarms** use the same SDK primitives in each session's own SQL.
  Rust indexes [session recovery, review and reply watches](REVIEW.md#one-alarm-per-private-session)
  separately and selects one due source. The Worker applies the next alarm in the same
  storage transaction. The organization index never receives review deadlines,
  transcript content or proposals.
- **[Attention](ATTENTION.md)** uses a dedicated directory object and alarm.
  Rust checks coverage, priorities, revisions and authority before committing
  the results and checkpoint. The [account reader](ATTENTION.md#connected-account-reader)
  translates the provider response. Private session projections remain scoped.
- **[Connection learning](REVIEW.md#connection-learning)** uses `Session.run`
  in a separate object per member and project without an alarm. A first read
  can start a sample. Approval and the new revision commit in one SQL transaction.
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
- **Model selection** uses the configured discussion model in the Worker.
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
once. The SDK is part of this checkout. Run the scripts with fresh directories, or use `scripts/check`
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

## Changing a dependency

1. Find the actual consumer in the [crate map](../crates/README.md) or
   [host](CLOUDFLARE.md#ownership). Inspect the API and license at the revision
   you intend to install.
2. For Rust or wrapper changes, check `sdk-revision.json`, both subtrees,
   direct vendored paths and both import revision files together. Keep [Cargo overrides](../Cargo.toml)
   and the [compiler wrapper](../.cargo/config.toml). Acquire dependencies
   separately from offline checks. Rebuild both WASM modules.
3. Run [native and Worker checks](../README.md#verify). Exercise refusal,
   replay, saved-format compatibility and an actual captured model request.
   Verify raw input and edit attribution again if gate encodings change.
4. Keep [`nanoeval.rev`](../nanoeval.rev) separate. Changes to the grader,
   fixture, task set or aggregation require independent review before a new
   comparison. Previous scores describe their original build only.

Format only owned packages, for example `cargo fmt -p remorse-runtime`.
`cargo fmt --all` can traverse local SDK dependencies. [`scripts/check`](../scripts/check)
lists all owned packages and checks formatting, Clippy, the Rust suite,
WASM libraries, portable traces, local command flows and the three demos.
The application checks cannot qualify an SDK release or a hosted deployment.

## Engineering and evidence contract

Follow [placement and ownership](FOUNDATION.md#engineering-principles).
Extend SDK simulation for generic invariants. Include a mutation the
simulator catches. Exercise policy in the application checks on native and WASM.
Preserve the [evaluation protocol](EVALUATION.md#live-codex-comparison)
when changing a driver. Count every attempted row, including timeouts
and infrastructure failures. Replace whole comparison arms on rerun.
