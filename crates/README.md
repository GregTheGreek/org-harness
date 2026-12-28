# Crate layout

Choose the narrowest crate that owns the behavior. The [workspace](../Cargo.toml)
has nine reusable libraries and two host packages. All library targets build
for native and WASM. The local executable, device I/O and optional workflow
wiring use native dependencies. See [architecture and principles](../docs/FOUNDATION.md)
for the runtime view and [the decision map](../docs/ARCHITECTURE.md#decision-map) for callers.

## Naming

Use `remorse` for the Rust facade and `remorse-<role>` for workspace packages.
Cargo hyphens become underscores in imports. Follow a request through these names.

| Name | Responsibility |
| --- | --- |
| `service` | [Local server](../apps/local/src/service) started by `remorse-local serve`. The Worker uses its own [HTTP entry point](../apps/cloudflare/host/Worker.ts). |
| `team` | Both hosts dispatch member commands to [`remorse_team::Team`](runtime/team/src/api/team.rs). It resolves the caller and scope before invoking the backend. |
| `directory` | [Hosted directory](runtime/harness/src/records/hosted.rs) reviews session choices and manages Spaces. The [organization](core/harness/src/organization) stores grants and membership. |
| `records` | [`ScopeRecords` and `RecordStore`](core/harness/src/records) hold imported sources, learning candidates, attention and endorsements for one scope. [Memory](core/harness/src/memory), sessions and tasks have separate stores. |

## Workspace dependencies

Arrows point from a package to a direct dependency in this workspace.
The diagrams abbreviate the Cargo names in the table below. Use the full
package name with `cargo check -p`. The `team` node owns portable Team commands
used by both hosts. Only the native local host selects CRM.
External SDK and development dependencies are outside this diagram.

```mermaid
flowchart TD
    local --> team
    local --> workbench
    local --> facade
    local --> crm
    cloudflare --> team
    cloudflare --> workbench
    cloudflare --> facade
```

The host packages above select the reusable libraries below. Both hosts
depend directly on the workbench as well as on the team API.

```mermaid
flowchart TD
    crm --> crm_core
    crm --> runtime
    crm --> core
    crm_core --> core
    team --> workbench
    team --> runtime
    workbench --> runtime
    facade --> claude
    facade --> nanocode
    facade --> runtime
    facade --> core
    claude --> runtime
    claude --> core
    nanocode --> runtime
    nanocode --> core
    runtime --> core
```

[`scripts/check-ledger`](../scripts/check-ledger) compares these arrows with
the member manifests. [`scripts/check-foundation`](../scripts/check-foundation)
checks the actual dependency boundary on both targets, including the team API's
isolation from provider adapters.

## Source map

| Package | Change here | Follow the contract |
| --- | --- | --- |
| [`remorse-core`](core/harness/src) | Identity, session snapshots, scoped records, persistence, revisions and transitions | [Memory](../docs/ORGANIZATION-MEMORY.md), [actions](../docs/ACTIONS.md), [tasks](../docs/TASKS.md) |
| [`remorse-runtime`](runtime/harness/src) | Brain, native guard policy, discovery, history, review and typed tools | [Composition](../docs/BRAIN.md), [prompts](../docs/PROMPTS.md) |
| [`remorse-team`](runtime/team/src) | Team commands, roles, spaces, catalog review, task and alarm decisions | [Local API](../docs/LOCAL.md), [hosted controls](../docs/CLOUDFLARE.md#worker-and-adapter-coverage) |
| [`remorse-nanocode`](integrations/nanocode/src) | Guarded backend composition, hand definitions and public-text projection | [Backend support](../docs/BACKENDS.md) |
| [`remorse-claude`](backends/claude/src) | Claude-specific compatibility entry points | [SDK hooks](../docs/SDK.md#sdk-extensions) |
| [`remorse-workbench`](integrations/workbench/src) | Offline scratch computation, bounded file transfer and attachment control | [Workbench](../docs/WORKBENCH.md), [deliverables](../docs/DELIVERABLES.md) |
| [`remorse-crm-core`](workflows/crm-core/src) | Optional collection, day coverage, plan and receipt contracts | [CRM evidence](../docs/CRM.md#confirmed-complete-day-summaries-and-writer-handoff) |
| [`remorse-crm`](workflows/crm/src) | Source, tool and designated writer adapters | [CRM recovery](../docs/CRM.md#recovery) |
| [`remorse`](remorse/src/lib.rs) | Public re-exports for Rust applications. | [Integration tests](remorse/tests) |
| [`remorse-local`](../apps/local/src) | Native SQLite host, loopback API, credentials, budgets and workers | [Mode selection](../docs/LOCAL.md#choose-a-mode) |
| [`remorse-cloudflare`](../apps/cloudflare/bridge/src) | Portable endpoints and WASM command decoding | [Cloudflare ownership](../docs/CLOUDFLARE.md#ownership) |

## Module index

Start at the owning directory, then open the listed module or its subdirectory.
Names are file stems. A Rust directory with `mod.rs` counts as one module.
The index covers first-level workspace source, Worker code and client scripts.
The [system map](../docs/ARCHITECTURE.md#decision-map) traces calls between them.

| Source root | Responsibility | Modules |
| --- | --- | --- |
| [core](core/harness/src) | Contracts, errors and immutable identity | `lib` `error` `identity` `context` `session` `migration` |
| [core](core/harness/src) | Audience, grants, shared posts and scoped records | `organization` `spaces` `records` |
| [core](core/harness/src) | Recall, reusable instructions and model context | `memory` `preferences` `procedures` `roles` `catalog` `prompt` `routing` |
| [core](core/harness/src) | Turns, evidence and work state | `conversation` `evidence` `tasks` `actions` `artifacts` `planning` `work_history` |
| [runtime](runtime/harness/src) | Tool assembly, guard policy and capability checks | `lib` `brain` `prompt` `catalog` `tools` |
| [runtime](runtime/harness/src) | Scoped reads, writes and review | `memory` `history` `evidence` `artifact_tools` `action_tools` |
| [runtime](runtime/harness/src) | Task intake, action relay and scoped records | `tasks` `continuation` `planning` `records` `spaces` |
| [Team commands](runtime/team/src) | Portable command surface and installed behavior | `lib` `api` `roles` `workflows` |
| [Team commands](runtime/team/src) | Reservation, quota, scheduling and alarm policy | `task` `alarm` |
| [nanocode](integrations/nanocode/src) | Guarded backend installation and projections | `lib` `hand` `history` |
| [claude](backends/claude/src) | Claude compatibility adapter | `lib` `prompt` |
| [workbench](integrations/workbench/src) | Hand protocol, leases and execution | `lib` `hand` `control` `scratch` `development` `artifacts` |
| [crm-core](workflows/crm-core/src) | Optional evidence and intended writes | `lib` `collection` `day` `semantic` `plan` `store` |
| [crm](workflows/crm/src) | Optional workflow adapters | `lib` `source` `day` `semantic` `tools` `attio` |
| [Facade](remorse/src) | Public facade | `lib` |
| [local](../apps/local/src) | Native host entry, configuration and sign-in | `main` `lib` `service` `backend` `model` `live` `roles` `context` |
| [local](../apps/local/src) | Interactive, periodic and attached execution | `operator` `task` `task_worker` `review` `history_import` `ephemeral` |
| [local](../apps/local/src) | Files, local hands and optional workflow | `attachment` `hand` `hand_attach` `crm` |
| [local](../apps/local/src) | Demos, fixtures and workbench checks | `fixture` `continuation_demo` `history_demo` `memory_demo` `operator_demo` `workbench_checks` `run` |
| [bridge](../apps/cloudflare/bridge/src) | WASM exports, command decoding and service calls | `lib` `wasm` `service` `team` |
| [bridge](../apps/cloudflare/bridge/src) | Typed session, history and hand controls | `chat` `history` `hand` |
| [adapters](../apps/cloudflare/src) | Composable transport, SQL and RPC | `Engine` `Organization` `Body` `Directory` `Api` |
| [adapters](../apps/cloudflare/src) | Session orchestration and bounded calls | `Session` `Chat` `Turn` `ToolQuestions` `FirstPass` |
| [adapters](../apps/cloudflare/src) | Recovery, review and optional adapters | `Alarm` `History` `Review` `Hand` `HandControl` |
| [host](../apps/cloudflare/host) | Installed routes, identity, settings and client bundle | `Worker` `Host` `Access` `Settings` `Images` `ui` `deploy` |
| [host](../apps/cloudflare/host) | Object lifetimes, plan configuration and transport | `DirectoryObject` `SessionObject` `Model` `PlanTransport` |
| [host](../apps/cloudflare/host) | Space turns, isolated decisions and learning | `SpaceAgent` `Decision` `Procedure` |
| [host](../apps/cloudflare/host) | Source reads, scheduled checks and assignments | `GitHub` `Feeds` `SourceTurn` `Attention` `Standing` |
| [host](../apps/cloudflare/host) | Development machines and signed pushes | `Machine` `MachineBoxd` `GitHubPush` |
| [ui](../apps/ui) | Client entry, views and local preview | `app` `activity` `continuations` `heartbeat` `decisions` `threads` `memories` `workflows` `serve` |

## Follow a change across layers

- A new task wait starts with [state](core/harness/src/tasks/mod.rs),
  then [task tools](runtime/harness/src/tasks/tools.rs) and
  [Team controls](runtime/team/src/task.rs). The [organization scheduler](runtime/team/src/task/schedule.rs)
  and [private scheduler](runtime/team/src/alarm.rs) each use a nanocode
  `WakeIndex`. The host delivers alarms.
- A new model tool needs a real [installation](runtime/harness/src/brain.rs),
  [catalog contract](../docs/CATALOG.md) and [conditional guidance](core/harness/src/prompt/workflow.rs).
  Verify the final request and denial path. [Packs](../packs) and
  [task instructions](core/harness/src/prompt/task_v1.md) are executable inputs.
- [Cloudflare adapters](../apps/cloudflare/src) translate calls. The
  [example Worker](../apps/cloudflare/host) chooses which routes to install.
  The Worker serves the [client](../apps/ui). Its local preview runs separately.
- [Portable traces](../checks), [Worker checks](../apps/cloudflare/checks)
  and [frozen tasks](../evals) live outside the production path. See the
  [verification map](../docs/IDEAS.md#verification-map) for their coverage.
