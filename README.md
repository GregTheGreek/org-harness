<p align="center">
  <img src="assets/brand/banner.svg" alt="remorse. Memory for people and agents. Your approval is required. Your enthusiasm is optional." width="100%" />
</p>

# remorse

remorse gives a team shared memory and background tasks on nanocode.
A member can correct a procedure and, with a publishing grant, approve a
copy for the team. Colleagues can reuse it while the Thread stays private.
Starting work, accepting a result and approving an external action are separate decisions.

**Changing code?** Find the [decision owner](docs/ARCHITECTURE.md#decision-map),
open the [implementation](crates/README.md#module-index) and run the
[relevant checks](#verify). See [AGENTS.md](AGENTS.md) for delivery rules.

## Try it without credentials

Use a full Git clone, the [pinned Rust toolchain](rust-toolchain.toml)
and Python 3.11+. From the repository root, fetch locked dependencies
once and run the [operator demo](docs/SDK.md#native-demonstrations).

```sh
export SHIPPY_REMOTE_BUILD=0
scripts/bootstrap
mkdir -p output
run=$(mktemp -d output/example-XXXXXX)
scripts/operator-demo "$run/operator"
```

Inspect the reports in `"$run/operator"`. The demo uses SQLite and the native
loop to verify a write after a lost response without sending it twice. The model and service
are simulated. For an interactive preview, run `scripts/check-ui` and
[open the mock client](docs/CLIENT.md#test-the-ui-without-rust).

## Terminology

- A **Thread** is one conversation with the agent. A nanocode session holds
  its execution history. A Thread doing tracked work also has a [task record](docs/TASKS.md#lifecycle)
  for progress, follow-ups and acceptance. See [writing and replying](docs/CLIENT.md#writing-and-replying)
  and [correcting a live reply](docs/CLIENT.md#correct-a-live-reply).
- A **Space** is where members plan and direct work together. Direct the agent
  with `@agent`. Follow [Threads in the side panel](docs/CLIENT.md#activity).
  [Membership](docs/ACCESS.md) determines who can participate.

```mermaid
flowchart TD
    Members["Members direct the agent with @agent"] --> Space["Space: coordinates and runs no shell work"]
    Space -->|"Spins off one per job"| Thread["Thread: works in the background as the member who asked"]
    Thread --> Needs{"Needs a repository, build, tests or git?"}
    Needs -->|"No"| VFS["Own virtual filesystem: files and builtin shell, no network"]
    Needs -->|"Yes: attaches"| Hand["Own dedicated hand: a development machine that replaces the virtual filesystem"]
    Thread -.->|"Recorded internally as"| Record["Task record and nanocode session"]
```

A private conversation coordinates the same way. Only a Thread it or a Space
spins off gets a virtual filesystem or a [hand](docs/MACHINES.md#development-machine).
Hosted Spaces and Threads [summarize older context](docs/ADAPTERS.md#api-admission-and-recovery)
between replies and during long runs of tool calls. The Worker maintains
[Space notes](docs/SPACES.md#the-agent-in-a-space) silently using only memory tools.

In the hosted app, ask the agent for two independent jobs in a private
Thread or a Space. It can [start both](docs/TASKS.md#follow-ups-from-chat) without a click,
subject to [worker capacity](docs/SCHEDULING.md#hosted-execution).
If a release interrupts a [Thread](docs/TASKS.md#a-tasks-thread), check what
ran before sending a follow-up. The host does not replay uncertain work.
Asking to track work for later leaves it idle. New reviewed notes default
to the organization. Personal preferences stay private. See [audiences](docs/ACCESS.md#memory-audiences).

## SDK source

Edit `vendor/nanocode` and `vendor/nanocode-ts` directly and commit changes
with the application. Native and WASM builds use `vendor/nanocode` directly;
Cloudflare imports `vendor/nanocode-ts`. No submodule initialization or SDK
fork push is required. Use `scripts/sdk-upstream check` to inspect upstream
updates and `scripts/sdk-upstream update` to merge them locally. Follow the
[update and conflict workflow](docs/SDK.md#updating-upstream) before pushing.

## How it works

The two hosts share one [Rust team API](crates/README.md#naming).
Use `remorse` for Rust integrations and `remorse-local` for the command line.

| Where you are working | Start here |
| --- | --- |
| Hosted application | The [Cloudflare Worker](docs/CLOUDFLARE.md#host-worker) serves the [client](docs/CLIENT.md) and authenticated `POST /api`. Check [reads that can start work](docs/CLOUDFLARE.md#reads-that-can-start-work) before inspecting a live installation. See [client coverage](docs/UI-GAPS.md) for missing controls. |
| Model connections | The owner can [connect OpenAI alongside Claude](docs/CLOUDFLARE.md#connect-openai-beside-claude) and choose a model for new private chats and the next Space reply. |
| Local development | `scripts/serve` starts the [local server](docs/LOCAL.md#choose-a-mode) on loopback. [Upgrade existing state](docs/LOCAL.md#local-state) before switching versions. Model execution needs separate consent. See [backend setup](docs/BACKENDS.md#local-setup). |
| Custom integration | [Adapters](docs/ADAPTERS.md) expose narrower contracts. Use the [route matrix](docs/CLOUDFLARE.md#worker-and-adapter-coverage) to distinguish them from installed endpoints. |

| Change | Owning references |
| --- | --- |
| Runtime or dependency | [System map](docs/ARCHITECTURE.md), [engineering principles](docs/FOUNDATION.md#engineering-principles), [SDK subtrees and updates](docs/SDK.md#updating-upstream) |
| Agent turn | [Brain](docs/BRAIN.md), [prompts, hooks and stop conditions](docs/PROMPTS.md), [procedures and tools](docs/CATALOG.md) |
| Sharing and learning | [Access](docs/ACCESS.md), [Space decisions](docs/SPACES.md#the-agent-in-a-space), [automatic memory in chats, Threads and Spaces](docs/ORGANIZATION-MEMORY.md#remember-requests), [hosted review](docs/REVIEW.md) |
| Background work | [Threads](docs/TASKS.md#follow-ups-from-chat), [timed reminders](docs/TASKS.md#tracking-work-from-an-operator-turn), [scheduler and quotas](docs/SCHEDULING.md), [attention](docs/ATTENTION.md) and [Heartbeat setup, checks and discussion](docs/CLIENT.md#heartbeat) |
| Results and effects | [Artifacts](docs/DELIVERABLES.md), [draft and schedule controls](docs/CLIENT.md#drafts-and-schedules), [writer approvals](docs/ACTIONS.md), [optional local CRM](docs/CRM.md) |
| Computation | [Virtual workspaces](docs/WORKBENCH.md), [development machines and pushes](docs/MACHINES.md) |
| Behavior and evidence | [Capability ledger](docs/IDEAS.md), [evaluation protocol](docs/EVALUATION.md), [brand assets](docs/BRAND.md) |

## Verify

Use Node 26 and npm for the Worker and full checks. Install rustfmt, Clippy
and the `wasm32-unknown-unknown` target. Bootstrap scripts fetch dependencies.
The checks below use local fixtures. Keep `SHIPPY_REMOTE_BUILD=0`.

| Scope | Prepare | Run |
| --- | --- | --- |
| Documentation and coverage | Python 3.11+ | `scripts/check-ledger` and [render changed diagrams](docs/ARCHITECTURE.md#check-the-map) |
| Client only | Node 22+ | `scripts/check-ui` and inspect `output/ui-test/screens` |
| Rust, WASM and local API | `scripts/bootstrap`, Git with `git subtree` | `scripts/check` |
| Worker and provider adapters | Also run `scripts/bootstrap-cloudflare` | `scripts/check-cloudflare`. Set `CHECK_JOBS` to limit parallelism. |
| Scripted evaluations | After the Worker build, run `scripts/bootstrap-eval` | `scripts/check-eval` and `scripts/check-eval workflows-v1` |

Both SDKs ship in the repository. [SDK checks](docs/SDK.md#changing-a-dependency)
also apply when editing them. [Live comparisons](docs/EVALUATION.md#live-codex-comparison),
connected resources and deployments require separate authorization.
