<p align="center">
  <img src="assets/brand/banner.svg" alt="remorse. Memory for people and agents. Your approval is required. Your enthusiasm is optional." width="100%" />
</p>

# remorse

**Memory for people and agents. Your continued involvement is administratively necessary.**

[Orientation](#try-it-without-credentials) · [System map](docs/ARCHITECTURE.md) · [Guides](#how-it-works) ·
[Evidence & limits](docs/IDEAS.md#what-the-evidence-supports) · [Verify](#verify) · [Brand kit](docs/BRAND.md)

**ReMORSE** — **Re**viewed **M**emory, **O**rganizational **R**ecall & **S**coped **E**xecution.
A Rust organizational layer built on nanocode: reviewed knowledge, ongoing tasks,
private threads and explicit approvals. The acronym has completed its own performance review.

[Terms](docs/LOCAL-DESK.md#terminology): a `thread` is one conversation with the agent; a `space` is where a team plans and directs work.

A colleague corrects a release date. An authorized reviewer publishes the correction.
The next person revises the existing checklist. The private thread stays private;
the customer message stays pending until someone separately authorizes it.

## Standard procedure

| Department | Actual responsibility | Administrative observation |
| --- | --- | --- |
| Memory | Reviewed corrections and procedures, with scope and revisions | Confidence is not a publication permission. |
| Continuity | Existing tasks, questions, drafts and versioned deliverables | Repeating the briefing is not a team-building exercise. |
| Approval | Separate decisions for publication, task acceptance and external actions | Preparing a draft does not grant permission to send it. A recurring disappointment. |

**One model loop. The committee declined a second.** Nanocode runs inference and
recovery. Rust handles organizational decisions. The hosted desk uses the
[configured model](docs/CLOUDFLARE.md#adaptive-model-routing).
Automatic model selection stays off. [Issue #44](https://github.com/odyslam/remorse/issues/44)
tracks the rollout decision.

New reviewed knowledge defaults to the organization. Active members can
see [new task summaries and attention results](docs/TASKS.md#organization-work).
Personal preferences, private threads and drafts stay with their owners.

[Contributor guide](AGENTS.md) · [Architecture diagrams](docs/ARCHITECTURE.md#diagram-index) ·
[Capability ledger](docs/IDEAS.md) · [Why the crates still use `org-harness`](docs/BRAND.md#repository-identity)

## Try it without credentials

Use Git, the [pinned Rust toolchain](rust-toolchain.toml) with rustfmt, Clippy
and `wasm32-unknown-unknown`, Python 3.11+ and Node.js 24+ with npm for the
full checks. Use Node 26 for the [Worker](docs/CLOUDFLARE.md).
Run commands from the repository root. A normal clone includes both
[SDK subtrees](docs/SDK.md#pinned-build-inputs). Bootstrap fetches only locked
Cargo and npm dependencies.
The demo builds offline and needs only local loopback access.

```sh
export SHIPPY_REMOTE_BUILD=0
scripts/bootstrap
mkdir -p output
run=$(mktemp -d output/example-XXXXXX)
scripts/operator-demo "$run/operator"
```

Inspect the JSON reports under `"$run/operator"`. The scenario saves a
correction, reopens work, revises a draft and loses a synthetic provider
response. Recovery reconciles the original attempt without sending twice.
The model and provider are scripted. SQLite, the nanocode loop, tool calls
and process restarts are real. See [all three demos](docs/SDK.md#native-demonstrations).

## SDK source

Edit `vendor/nanocode` and `vendor/nanocode-ts` directly and commit changes
with the application. No submodule initialization or SDK fork push is required.
Use `scripts/sdk-upstream check` to inspect upstream updates and
`scripts/sdk-upstream update` to merge them locally. Follow the
[update and conflict workflow](docs/SDK.md#updating-upstream) before pushing.

## Use the local backend

```sh
env -u DESK_CHAT_AUTHORIZE scripts/desk "$HOME/org-harness-desk"
```

The desk serves a headless JSON API on loopback. Keep its printed URL and
`desk-url.txt` private. The fragment contains the per-process owner bearer.
In a second terminal, [read a snapshot](docs/LOCAL-DESK.md#connect-without-a-ui).
Use a dedicated directory, reuse it on restart and back it up with the process
stopped. Local state is unencrypted. The machine operator can access it.
Before upgrading existing state, check [role pin compatibility](docs/LOCAL-DESK.md#roles).

The command above enables no model worker. To use OpenAI locally, choose
Codex and a ChatGPT login or API key in [backend setup](docs/BACKENDS.md#local-setup).
Claude, Antigravity and Pi also have guarded local routes. Review
[per-run consent](docs/BACKENDS.md#per-run-consent) before enabling chat,
automatic tasks or paid review. The [optional preview](docs/LOCAL-DESK.md#preview-the-chat-ui)
runs separately.

## How it works

For a code change, start with the [decision map](docs/ARCHITECTURE.md#decision-map).
It links each behavior to its Rust owner and host caller. For incident recovery,
[trace the original request](docs/ARCHITECTURE.md#trace-a-wake-or-a-restart)
before considering another attempt.

```mermaid
flowchart TD
    Member["Member"] --> Host["Worker or local development desk"]
    Host --> Team["Rust Team commands"]
    Host --> Session["Bound private, space or task session"]
    Session <-->|"Guards and tools"| Brain["Rust organizational brain"]
    Brain --> Store["Scoped records and reviewed knowledge"]
    Team --> Store
    Session --> History["Session gates and intake"]
    Session -.->|"Eligible hosted task"| Hand["Development machine"]
```

Nanocode runs inference and recovery. Rust selects authorized context,
checks the task at stopping time and controls changes to canonical records.
The host binds identity, budgets and resources. A shared note grants no
access to a colleague's private transcript, credentials or hand. The
[decision walkthrough](docs/FOUNDATION.md#how-a-decision-travels) traces
one change through those boundaries.

| I want to… | Read |
| --- | --- |
| Add a feature or change a dependency | [Placement rules](docs/FOUNDATION.md#adding-a-capability), [crate dependencies](crates/README.md), [SDK pins and reuse](docs/SDK.md) |
| Understand what a model sees | [Brain composition](docs/BRAIN.md), [prompt lifecycle](docs/PROMPTS.md), [stop and recovery rules](docs/PROMPTS.md#when-a-turn-ends), [SQL memory in the loop](docs/ORGANIZATION-MEMORY.md#sql-memory-in-the-loop), [procedures and accounts](docs/CATALOG.md) |
| Run or embed a host | [Local API](docs/LOCAL-DESK.md), [Cloudflare routes](docs/CLOUDFLARE.md), [provider support](docs/BACKENDS.md) |
| Teach a correction and check its audience | [Memory and learning](docs/ORGANIZATION-MEMORY.md), [starter procedures](docs/ORGANIZATION-MEMORY.md#starter-procedures), [related notes and conflicts](docs/ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes), [hosted review](docs/CLOUDFLARE.md#hosted-proposal-review-api) |
| Resume work after a question, timer or direct reply | [Task lifecycle](docs/TASKS.md#lifecycle), [event receipts](docs/TASKS.md#task-event-receipts), [approval and recovery](docs/ACTIONS.md) |
| Organize new work | [Private captures](docs/LOCAL-DESK.md#private-captures), [task groups](docs/TASKS.md#task-groups), [research rows](docs/DELIVERABLES.md#private-research-rows) |
| Integrate a read adapter | [Deferred reads](docs/CATALOG.md#deferred-reads), [observed JSON](docs/CATALOG.md#inspect-observed-json), [conversation members](docs/CATALOG.md#resolve-conversation-members) |
| Save a versioned file or compute offline | [Deliverables](docs/DELIVERABLES.md), [workbench](docs/WORKBENCH.md) |
| Integrate a department workflow | [Foundation boundary](docs/FOUNDATION.md#optional-workflows), [optional CRM example](docs/CRM.md) |
| Check who can see or do something | [Access control](docs/ACCESS.md) |
| Change the chat UI | [Preview the chat UI](docs/LOCAL-DESK.md#preview-the-chat-ui), [test without Rust](docs/LOCAL-DESK.md#test-the-ui-without-rust), [what the app does not expose yet](docs/UI-GAPS.md) |
| Work in a shared space | [Spaces](docs/LOCAL-DESK.md#spaces), [the agent in a space](docs/LOCAL-DESK.md#the-agent-in-a-space), [space rules](docs/ORGANIZATION-MEMORY.md#shared-spaces) |
| Use the development machine or push | [Development machine](docs/CLOUDFLARE.md#development-machine), [GitHub pushes](docs/CLOUDFLARE.md#github-pushes), [development shell](docs/WORKBENCH.md#development-shell) |
| Assess a claim | [Checked contracts](docs/IDEAS.md#verification-map), [scope decisions](docs/IDEAS.md#scope-decisions), [organizational outcomes](docs/IDEAS.md#organizational-week) |

## Hosted backend

The [host Worker](docs/CLOUDFLARE.md#worker-and-adapter-coverage) serves the
signed-in client and authenticates Cloudflare Access requests to `POST /api`.
Its plan routes are Claude and Codex. **Check [which reads can start work](docs/CLOUDFLARE.md#reads-that-can-start-work)
before using a configured host for diagnostics.** Some controls are
[API-only](docs/UI-GAPS.md).

| Goal | Start here |
| --- | --- |
| Recover a conversation | [Find the original](docs/CLOUDFLARE.md#find-a-conversation), [check the receipt](docs/CLOUDFLARE.md#private-receipts-and-waits) and [correct a running turn](docs/CLOUDFLARE.md#correct-a-running-conversation). An uncertain correction needs review. |
| Track work | Ask the chat to do several independent jobs and it can [start a thread for each](docs/TASKS.md#follow-ups-from-chat). Ask to [save work for later](docs/TASKS.md#tracking-work-from-an-operator-turn) to leave it idle. See [hosted execution](docs/TASKS.md#hosted-execution). |
| Reuse a method | [Extract](docs/CATALOG.md#learn-from-a-private-conversation), rehearse and approve a procedure. [Invoke it](docs/CATALOG.md#invoking-a-procedure), [revise it after corrections](docs/CATALOG.md#revise-a-procedure-after-repeated-use) or [transfer a reviewed copy](docs/CATALOG.md#transfer-one-procedure). |
| Monitor work | [Confirm local time](docs/PROMPTS.md#confirmed-member-time), [select accounts](docs/CLOUDFLARE.md#connected-account-reader) and review [sweeps](docs/CLOUDFLARE.md#task-sweeps), [interruption priorities](docs/CLOUDFLARE.md#reviewed-interruption-priorities) and [recurring assignments](docs/TASKS.md#standing-assignments). |
| Respond to a request | [Check existing drafts](docs/PROMPTS.md#draft-awareness), approve the [exact message and recipients](docs/ACTIONS.md#addressed-replies) separately and [watch for a reply](docs/ACTIONS.md#private-conversation-reply-watches). |
| Change a binding | [Review affected sessions](docs/CATALOG.md#review-a-capability-change) and inspect the declarations in the next receipt. [Existing task pins](docs/TASKS.md#attached-tasks) remain in place. |

Try the [five-person release exercise](docs/CLOUDFLARE.md#release-decision-check)
to see a changed date, a concurrent rollback requirement, a legal hold
and two pending drafts survive restart. This runs in local workerd. The
fixture needs no deployed Worker, real accounts or provider credentials.

## Verify

Run each row after the previous prerequisites are installed. Acquisition
uses the network. The checks use local fixtures.

| Scope | Acquire once | Check |
| --- | --- | --- |
| Documentation, module coverage, diagram index and ledger | Python 3.11+ and Mermaid CLI (`mmdc`) for rendering | `scripts/check-ledger` and [render changed diagrams](docs/ARCHITECTURE.md#check-the-map) |
| [Chat UI against a mock desk](docs/LOCAL-DESK.md#test-the-ui-without-rust), no Rust | Node 22+ | `scripts/check-ui` |
| Subtree imports, merges and artifact integrity | Git with `git subtree`, Python 3.11+ | `scripts/check-sdk-subtrees` |
| Native, portable Rust and local API | `scripts/bootstrap` | `scripts/check` |
| Worker, SDK bindings and four scripted providers | `scripts/bootstrap-cloudflare` | `scripts/check-cloudflare` |
| [Scripted handoff](docs/CLOUDFLARE.md#organizational-handoff) covering correction, restart and scoped peer reuse. See [live results](docs/IDEAS.md#organizational-handoff-gate) | Included in the Worker check | `(cd apps/cloudflare && node checks/host.ts --decision --handoff)` |
| Seven frozen scenarios on scripted Codex and Claude | `scripts/bootstrap-eval` after the Worker build | `scripts/check-eval` |
| Four separate [two-turn workflows](checks/workflows-v1.md) on both providers | Same setup | `scripts/check-eval workflows-v1` |

In an Amp orb, [`.agents/setup`](.agents/setup) prepares the build and test
dependencies and prebuilds the Rust workspace and SDK. Supply Mermaid CLI
separately for diagram rendering.
`scripts/check-cloudflare` runs its Worker checks in parallel. Set `CHECK_JOBS`
to change how many run at once.

[Worker build details](docs/CLOUDFLARE.md#build-and-verify) explain the
artifact checks. [Offline Nanoeval](docs/SDK.md#offline-nanoeval) checks
behavior under scripts. The [live comparison](docs/SDK.md#live-codex-comparison)
and [live memory exercise](docs/BACKENDS.md#opt-in-live-model-memory-check)
require separate permission and can spend quota. Results of earlier live
trials are in the [ledger](docs/IDEAS.md#live-codex-comparison); read them
only when changing routing, adapters or evaluated behavior. All exercises use
synthetic organizations. Real workloads and production deployments need
separate validation.
