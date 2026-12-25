# Crate layout

The layers mirror nanocode. All library crates compile natively and for WASM;
native serving, clocks, files, credentials and local hands stay in `apps/local`.

| Layer | Crate | Owns |
| --- | --- | --- |
| Core | `org-harness-core` | Scoped domain values, context, procedures, memory, actions, learning, review and persistence against SDK contracts; no inference backend or native host |
| Runtime | `org-harness-runtime` | Scoped tool adapters, turn-context assembly, history policy and continuation using nanocode APIs |
| Runtime/control | `org-harness-desk` | Shared headless Team, role/session/task commands and explicit host extension; no native CRM, credential or network-hand dependency |
| Backend | `org-harness-claude` | Claude composition, prompt adaptation and native SDK hooks |
| Integration | `org-harness-nanocode` | Capability-checked SDK composition with the portable Rust policy |
| Facade | `org-harness` | Re-exports only; existing public paths remain usable |

Nanocode owns inference, tool dispatch, Code Mode, subagents, checkpoints and
compaction. The organizational layer adds business policy, reviewed knowledge
and scoped tools; it does not implement a second model loop or durability engine.
Provider prompts and tool shapes remain in the pinned SDK. Department prompts
live in `packs/` and select application policy without replacing the SDK prompt.
See [prompt lifetimes and composition](../docs/PROMPTS.md).

The public facade retains the integration checks for the assembled layers.
`scripts/check` validates every layer and the local application.

Private versioned deliverables use `core/harness/src/artifacts` for persistence and revision checks.
`runtime/harness/src/artifact_tools.rs` adds scoped model tools through the SDK tool host.
The local service supplies authenticated JSON controls, and the Cloudflare manifest
reuses `Brain::tools`. Presentation lives outside this repository.
