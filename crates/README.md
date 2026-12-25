# Crate layout

The layers mirror nanocode. All library crates compile natively and for WASM;
native serving, clocks, files, credentials and local hands stay in `apps/local`.

| Layer | Crate | Owns |
| --- | --- | --- |
| Core | `org-harness-core` | Scoped domain values, context, procedures, memory, actions, learning, review and persistence against SDK contracts; no inference backend or native host |
| Runtime | `org-harness-runtime` | Scoped tool adapters, turn-context assembly, history policy and continuation using nanocode APIs |
| Runtime/control | `org-harness-desk` | Shared Team API, session and role commands, task reservations and private alarm decisions |
| Backend | `org-harness-claude` | Claude composition, prompt adaptation and native SDK hooks |
| Integration | `org-harness-nanocode` | Capability-checked SDK composition with the portable Rust policy |
| Integration | `org-harness-workbench` | Bounded computation and file access through nanocode workspace and Code Mode primitives |
| Optional workflow | `org-harness-crm-core`, `org-harness-crm` | Source coverage, evidence and CRM-specific workflow adapters |
| Facade | `org-harness` | Re-exports only; existing public paths remain usable |

Nanocode owns inference, tool dispatch, Code Mode, subagents, checkpoints and
compaction. The organizational layer adds business policy, reviewed knowledge
and scoped tools; it does not implement a second model loop or durability engine.
Provider prompts and tool shapes remain in the pinned SDK. Department prompts
live in `packs/` and select application policy without replacing the SDK prompt.
See [prompt lifetimes and composition](../docs/PROMPTS.md).

The shared desk depends on `org-harness-runtime` and the workbench. Its
[task scheduler](runtime/desk/src/task/schedule.rs) uses nanocode's
`WakeIndex` for the organization's task reservations. The
[private scheduler](runtime/desk/src/alarm.rs) uses a separate index per
session for task recovery and review. The host owns alarm delivery and selects
the provider. `scripts/check-foundation` checks both the native and WASM
dependency graphs for accidental provider dependencies.

The public facade retains the integration checks for the assembled layers.
`scripts/check` validates every layer and the local application.

Private versioned deliverables use `core/harness/src/artifacts` for persistence and revision checks.
`runtime/harness/src/artifact_tools.rs` adds scoped model tools through the SDK tool host.
The local service supplies authenticated JSON controls, and the Cloudflare manifest
reuses `Brain::tools`. Presentation stays outside the Rust crates.
