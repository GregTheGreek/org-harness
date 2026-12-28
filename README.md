<p align="center">
  <img src="assets/brand/banner.svg" alt="remorse. Memory for people and agents. Your approval is required. Your enthusiasm is optional." width="100%" />
</p>

# remorse

remorse gives a team shared memory and background tasks on nanocode.
[Conversation memory](docs/REVIEW.md#human-evidence) follows member input
automatically, including changes and withdrawals.
A member can correct a procedure and, with a publishing grant, approve a
copy for the team. Colleagues can reuse it while the Thread stays private.
[Tracked Threads](docs/TASKS.md#a-tasks-thread) show routine results without
asking for acceptance. [Saved files](docs/DELIVERABLES.md#download-a-saved-revision)
stay in their Thread. [Authorizations](docs/CLIENT.md#drafts-and-schedules)
stay visible until withdrawal, expiry or dispatch.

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

| Concept | Meaning |
| --- | --- |
| Organization | The team, its members and shared memory. The directory records membership and grants. |
| Member | A person in the organization. The principal ID identifies who acts. |
| Space | An [invite-only conversation](docs/ACCESS.md#member-scopes-and-spaces) with its own tasks and notes. Mention `@agent` to direct work. |
| Thread | A [conversation with the agent](docs/CLIENT.md#writing-and-replying). Use its [session link](docs/CLIENT.md#activity) to return, [answer a question](docs/CLIENT.md#answer-a-question), [correct a live reply](docs/CLIENT.md#correct-a-live-reply) or [queue a follow-up](docs/CLIENT.md#queue-a-follow-up). In a private conversation you can [branch from an answer](docs/CLIENT.md#branch-from-an-answer) or [recover an oversized request](docs/CLIENT.md#recover-an-oversized-request). A Thread can track a task in private or in a Space. |
| Task | A [record of work](docs/TASKS.md#lifecycle) with progress, questions and an outcome. Its ID is local to its scope. |

A session holds execution history. Internal sessions such as reviews need no
visible Thread. A [scope](docs/ACCESS.md#member-scopes-and-spaces) identifies
whose records an operation may use. Memory has three audiences. A private
Thread reads the member’s notes and organization memory. A Space reads its
own notes and organization memory. [Sharing](docs/ACCESS.md#memory-audiences)
requires the appropriate grant and review. A workspace is a filesystem for computation.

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
Hosted Spaces, private chats and Threads [summarize older context](docs/ADAPTERS.md#api-admission-and-recovery)
between replies and during long runs of tool calls. If saved history already
exceeds the request limit, the Worker can omit older exchanges from the model's
request without deleting them from the conversation. If the provider rejects
the summary request, the Worker can retry it with less history without repeating
tool actions. The Worker maintains
[Space notes](docs/SPACES.md#the-agent-in-a-space) silently using only memory tools.

If a turn hits its time or request limit during a build, the hosted Thread
[waits for the build and resumes](docs/SCHEDULING.md#hosted-execution) without a new message.

In the hosted app, ask the agent for two independent jobs in a private
Thread or a Space. It can [start both](docs/TASKS.md#follow-ups-from-chat) without a click,
subject to [worker capacity](docs/SCHEDULING.md#hosted-execution).
If a release interrupts a [Thread](docs/TASKS.md#a-tasks-thread), check what
ran before sending a follow-up. The host does not replay uncertain work.
Asking to track work for later leaves it idle. New reviewed notes default
to the organization. Personal preferences stay private. In [Memories](docs/CLIENT.md#memories),
inspect the copy for each [audience](docs/ACCESS.md#memory-audiences) and compare
an edit against the current note before replacing a newer revision.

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
| Model connections | The owner can [connect ChatGPT alongside Claude](docs/CLOUDFLARE.md#connect-openai-beside-claude) for their new private Threads and Space replies without an API key. |
| Local development | `scripts/serve` starts the [local server](docs/LOCAL.md#choose-a-mode) on loopback. [Upgrade existing state](docs/LOCAL.md#local-state) before switching versions. Model execution needs separate consent. See [backend setup](docs/BACKENDS.md#local-setup). |
| Custom integration | [Adapters](docs/ADAPTERS.md) expose narrower contracts. Use the [route matrix](docs/CLOUDFLARE.md#worker-and-adapter-coverage) to distinguish them from installed endpoints. |

| Change | Owning references |
| --- | --- |
| Runtime or dependency | [System map](docs/ARCHITECTURE.md), [engineering principles](docs/FOUNDATION.md#engineering-principles), [SDK subtrees and updates](docs/SDK.md#updating-upstream) |
| Agent turn | [Brain](docs/BRAIN.md), [prompts, hooks and stop conditions](docs/PROMPTS.md), [procedures and tools](docs/CATALOG.md) |
| Sharing and learning | [Access](docs/ACCESS.md), [Space decisions](docs/SPACES.md#the-agent-in-a-space), [automatic memory in chats, Threads and Spaces](docs/ORGANIZATION-MEMORY.md#remember-requests), [hosted review](docs/REVIEW.md) |
| Background work | [Threads](docs/TASKS.md#follow-ups-from-chat), [timed reminders](docs/TASKS.md#tracking-work-from-an-operator-turn), [scheduler and quotas](docs/SCHEDULING.md), [attention](docs/ATTENTION.md), [Heartbeat setup and discussion](docs/CLIENT.md#heartbeat) and [reviewing suggested tasks](docs/CLIENT.md#review-suggested-tasks) |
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
