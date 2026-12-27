# Organizational harness

Start at the [decision map](docs/ARCHITECTURE.md#decision-map). Follow one
row to the source and owning guide. For a restart or missing result, trace
[the original request](docs/ARCHITECTURE.md#trace-a-wake-or-a-restart)
before changing recovery. Use the [module index](crates/README.md#module-index)
for file locations and [principles](docs/FOUNDATION.md#engineering-principles)
for placement. Before adding a primitive, check the [SDK reuse map](docs/SDK.md),
installed pin, license and an actual consumer.

## Find the guide

Open only what the change needs. The [README map](README.md#how-it-works)
names the owning guide for each kind of change; [access control](docs/ACCESS.md)
summarizes who can see and do what. Guides are long: read the linked section,
not the whole file. The evaluation write-ups in the [ledger](docs/IDEAS.md#live-codex-comparison)
and [acceptance evidence](docs/IDEAS.md#acceptance-beyond-local-checks) matter
only when you change routing, adapters or evaluated behavior.

## Place the change

- Reuse nanocode for inference, durability, hands, credentials and hosting.
  Put missing generic primitives upstream. Keep one inference loop.
- Keep memory, context, learning, tasks and approvals in portable Rust.
  TypeScript authenticates, routes and marshals. Keep the Rust desk handler
  headless. `apps/ui` is a separate client of authenticated commands and receipts.
- Everything runs on Cloudflare. The host Worker is the only deployment and the
  only host for `apps/ui`. The local desk runs the same Rust handler for
  development and credential-free checks, not as a second product. The one
  exception is the [remote development machine](docs/IDEAS.md#remote-development-machine)
  on boxd: it dials out to the host Worker and holds no Cloudflare credential,
  model credential or organization memory.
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
  a decision with a concrete discrepancy. B23 classification remains open.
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
- The same rule binds the remote development hand: it pushes fast-forwards to
  master with the GitHub account of the member who asked, with no branch or
  pull request. GitHub records each pushed commit as signed by the Remorse
  Harness bot with that member as co-author. Master releases automatically, so
  run the affected checks before every push. Set the machine's `user.name` and
  `user.email` if they are empty, or `git commit` fails.

SDK source lives in the tracked `vendor/nanocode` and `vendor/nanocode-ts`
subtrees. Edit and commit it in Remorse; do not create nested repositories or
push an SDK fork as a prerequisite. Use `scripts/sdk-upstream` for updates and
preserve subtree merge ancestry. See [the workflow](docs/SDK.md#updating-upstream).

The SDK guides still govern code, simulator, downstream, persisted-format and
release checks. Standalone Git/release commands in imported guides do not apply
inside Remorse. Use root build scripts and Remorse delivery rules instead.
