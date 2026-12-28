# remorse

Start with one [decision](docs/ARCHITECTURE.md#decision-map). Read its Rust
implementation and the caller that installs it. Follow the [code names](crates/README.md#naming). Use the [module index](crates/README.md#module-index)
or [guide index](README.md#how-it-works) to locate the relevant section.
For a missing result, [trace the request](docs/ARCHITECTURE.md#trace-a-wake-or-a-restart)
and check [read side effects](docs/CLOUDFLARE.md#reads-that-can-start-work) before polling.

## Change the owning layer

- Use the [shared terminology](README.md#terminology). Link a Thread by
  session ID. Change a task by scope and task ID. Resolve memory against the organization and the
  current member or Space. Check Space membership on every operation.
- Reuse nanocode for inference, durability, hands, credentials and hosting.
  Check the installed API, license and one consumer before adding a generic
  primitive. Keep one loop. Preserve public APIs, native prompts and tool shapes.
- Keep memory, context, learning, tasks and approvals in portable Rust. Use
  explicit states, caller bounds and SDK ownership primitives. TypeScript
  handles authentication, routing and transport. The Worker serves `apps/ui`.
  The local API and preview are development tools.
- Preserve existing work, [pinned roles](docs/LOCAL.md#roles) and sessions.
  Never silently switch accounts or models, widen scope, truncate evidence
  or replay uncertain effects. [Shared memory](docs/ACCESS.md) grants no
  transcript or hand access. Keep organization memory, Cloudflare and model
  credentials off the [development machine](docs/MACHINES.md).
- Edit `vendor/nanocode` and `vendor/nanocode-ts` in this repository. Use
  [subtree updates](docs/SDK.md#updating-upstream) and preserve merge ancestry.
  SDK code, simulator, downstream, format and release checks still apply.
  Use root scripts and delivery rules here. Avoid nested repos and fork pushes.

## Verify and deliver

1. Exercise the actual path in isolation. Run [affected checks](README.md#verify)
   before each push. Preserve pin and artifact checks. For client-only changes
   run `scripts/check-ui` and inspect screenshots. Rust, Worker, bridge or API
   changes require full checks. Verify prompts and packs on native and WASM.
2. Live calls, credentials, deployments and business actions require separate
   authorization. Keep private data, research and generated artifacts in ignored
   `output/`. Use the [scripted evaluations](docs/EVALUATION.md) and
   [release exercise](docs/CLOUDFLARE.md#release-decision-check).
   Read the [comparison protocol](docs/EVALUATION.md#live-codex-comparison)
   before changing adapters. Only run `scripts/eval-codex` with explicit consent
   on synthetic data. Keep credentials out of Workers, graders, reports and commits.
   Freeze tasks and graders separately. Inspect requests, verify usage and
   checksums against SQLite, count failures in matched arms on one clean build
   and publish aggregates only. Separate fixtures, model evidence and human acceptance.
3. Update the owning guide, README entry point and [capability ID](docs/IDEAS.md#navigate-the-ledger).
   Keep one contract, check or scope decision per ID. Reopen the closed transfer
   audit only with a concrete discrepancy. Track follow-ups in GitHub, including
   [model selection](https://github.com/odyslam/remorse/issues/44).
   Update module and diagram indexes when their contents change. Keep one arrow
   per direct crate dependency. Run `scripts/check-ledger` and [render changed diagrams](docs/ARCHITECTURE.md#check-the-map).
4. Commit only your work on master. Include why and verification in conventional
   commit messages. Rebase before pushing, never force-push and finish clean
   with nothing ahead. Master releases automatically. On a [remote hand](docs/MACHINES.md#github-pushes),
   set missing `user.name` and `user.email`. Work on master without a PR.
   The host handles temporary signing and credits the requesting member.
