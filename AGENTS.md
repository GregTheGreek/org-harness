# Organizational harness

Start with **one decision**. Read its implementation and the caller that
actually installs it. Use the linked section of a guide.

| Need | Start here |
| --- | --- |
| Change behavior | [Decision map](docs/ARCHITECTURE.md#decision-map) → [module owners](crates/README.md#module-index) → [affected checks](docs/ARCHITECTURE.md#find-the-right-check) |
| Investigate a missing result | [Trace the original request](docs/ARCHITECTURE.md#trace-a-wake-or-a-restart). Check [read side effects](docs/CLOUDFLARE.md#reads-that-can-start-work) before polling. |
| Change visibility or authority | [Access](docs/ACCESS.md) and [state ownership](docs/ARCHITECTURE.md#state-and-ownership) |
| Find a contract | [Capability ID](docs/IDEAS.md#navigate-the-ledger) → [verification map](docs/IDEAS.md#verification-map). Read historical trials only for routing, adapters or evaluated behavior. |
| Add a component | [Placement](docs/FOUNDATION.md#engineering-principles), [SDK reuse](docs/SDK.md), installed pin, license and one actual consumer |

`rg -n '^\| M09 ' docs/IDEAS.md` finds connection learning
and its checks. Use the [guide index](README.md#how-it-works) for other topics.

## Place the change

- Use Thread and Space for user-facing concepts; keep session, task record and API names. See [Terminology](docs/LOCAL-DESK.md#terminology).

- Reuse nanocode for inference, durability, hands, credentials and hosting.
  Extend the tracked SDK only for a missing generic primitive. Keep one loop.
- Keep memory, context, learning, tasks and approvals in portable Rust.
  TypeScript authenticates, routes and marshals. Keep the Rust desk handler
  headless. `apps/ui` is a separate client of authenticated commands and receipts.
- The Cloudflare Worker hosts the product and `apps/ui`. The local desk and
  UI preview are development tools. The [remote development machine](docs/CLOUDFLARE.md#development-machine)
  on boxd dials out to the Worker. Keep Cloudflare and model credentials
  and organization memory off that machine.
- Preserve APIs, native prompts, tool shapes, existing work and pinned sessions.
  Use explicit lifecycle states, caller bounds and SDK ownership primitives.
  Never silently change accounts or models, widen scope, truncate evidence
  or replay uncertain effects. Shared memory grants no transcript or hand access.

## Verify

- Run [affected checks](README.md#verify). Preserve artifact and pin checks.
  Exercise the actual path with isolated state. Live calls, credentials,
  deployments and business actions require separate authorization.
- For a change only inside `apps/ui`, run `scripts/check-ui` instead of building
  Rust or the Worker, and inspect its screenshots. Changes to Rust, the Worker,
  the bridge or the API ops the UI sends or reads also need the full checks; see
  [Test the UI without Rust](docs/LOCAL-DESK.md#test-the-ui-without-rust).
- Update the owning guide, README entry point and [ledger](docs/IDEAS.md).
  Keep each capability in one place with a check or [scope decision](docs/IDEAS.md#scope-decisions).
  Update the module index for top-level source changes and the
  [diagram index](docs/ARCHITECTURE.md#diagram-index) for new views.
  Run `scripts/check-ledger`. Render changed Mermaid blocks. Keep one
  direct dependency per crate arrow. Describe what ships and where it runs.
  The [transfer audit](docs/IDEAS.md#transfer-decisions) is closed. Reopen
  a decision with a concrete discrepancy. Follow the [B23 issue](https://github.com/odyslam/remorse/issues/44)
  for model selection. Keep implementation follow-ups in GitHub.
- Packs, task guidance and evaluation prompts are executable inputs. Verify
  changes on native and WASM. Preserve exact [legacy bindings](docs/LOCAL-DESK.md#roles).
  Keep personal data, research and generated artifacts in ignored `output/`.

## Evaluate

Use [scripted Nanoeval](docs/SDK.md#offline-nanoeval) and the [release exercise](docs/CLOUDFLARE.md#release-decision-check).
Read the [comparison protocol](docs/SDK.md#live-codex-comparison) before changing
adapters. Run `scripts/eval-codex` only with explicit authorization, in a
synthetic workspace. Never put credentials in a Worker, grader, report or commit.

Freeze tasks and graders separately. Inspect final requests. Compare complete
paired runs on one clean build, counting every attempt and failure. Verify
checksums and usage against SQLite. Publish aggregates only. Keep scripted
checks, model results, human acceptance and [targets](docs/IDEAS.md#organizational-week)
distinct.

## Deliver

- Commit only your work on master, rebase before pushing, never force-push and
  leave a clean tree with nothing ahead of origin. Record why and verification in
  conventional commit messages. Do not publish private research or history.
- Master releases automatically. Run affected checks before every push.
  On the [remote hand](docs/CLOUDFLARE.md#github-pushes), set missing
  `user.name` and `user.email`. Work on master without a PR. The host
  manages a temporary signing branch, then fast-forwards master as the
  requesting member. The bot signs and credits that member as co-author.

SDK source lives in the tracked `vendor/nanocode` and `vendor/nanocode-ts`
subtrees. Edit and commit it in Remorse; do not create nested repositories or
push an SDK fork as a prerequisite. Use `scripts/sdk-upstream` for updates and
preserve subtree merge ancestry. See [the workflow](docs/SDK.md#updating-upstream).

The SDK guides still govern code, simulator, downstream, persisted-format and
release checks. Standalone Git/release commands in imported guides do not apply
inside Remorse. Use root build scripts and Remorse delivery rules instead.
