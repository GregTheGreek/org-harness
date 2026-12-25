# Organizational harness

Reuse the nanocode ecosystem before building another capability. The current
source/API map is in [docs/SDK.md](docs/SDK.md); check the chosen upstream contract,
license and exact pin before adoption. Do not equate source availability with
installed compatibility.

- Generic execution, durability, hands, credentials and hosting belong upstream.
  Add a generic primitive there only when its existing APIs cannot express it.
- Memory, reviewed learning, context, task outcomes and explicit approvals stay
  in the Rust harness. Keep native/WASM behavior aligned. TypeScript owns host
  authentication, routing and marshaling, not another policy or inference loop.
- No bundled UI. Future clients consume canonical typed commands and receipts.
- Preserve public APIs, native provider prompts/tool shapes and existing work.
  Use explicit lifecycle states, caller policy bounds and SDK ownership/actor
  primitives. Surface unsupported, incomplete and uncertain results; never silently
  expand authority, change account/model, truncate evidence or replay dispatched
  effects. Shared memory grants no access to private transcripts or hands.
- Verify changes with affected credential-free checks. `scripts/check` is the
  native/portable gate; `scripts/check-cloudflare` exercises local workerd and the
  supported backends. Keep artifact/pin integrity checks. Live credentials, paid
  calls, deployments and business actions require separate authorization.
- Keep research, fixtures with personal data and generated artifacts in ignored
  `output/`. Docs describe current behavior; update existing capability IDs and
  acceptance gates rather than add status or decision-log documents.
- Count every attempted measurement row and failure. Freeze evaluators separately
  from candidates; reruns replace whole cells. Mechanical, semantic, live and
  production acceptance are different claims.
- Commit only your work on master, rebase before pushing, never force-push and
  leave a clean tree with nothing ahead of origin. Record why and verification in
  conventional commit messages. Do not publish private research or history.

Changes inside an upstream checkout follow that repository's own instructions,
including simulator, downstream, persisted-format and release gates where required.
