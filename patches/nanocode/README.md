# Carried nanocode patches

`scripts/bootstrap` applies these patches in order to `.deps/nanocode`.
`scripts/bootstrap-cloudflare` applies exactly the same patches to `.deps/nanocodex`,
the Rust dependency of the pinned thin TS/WASM wrapper. Both verifiers require a
clean tree equal to `nanocode.rev` plus these patches; other changes are refused.
When the fixes land upstream, update both pins and remove the carried patches.

Bootstrap also upgrades a clean checkout at an earlier exact patch prefix. It
validates the entire series in a temporary index before applying missing patches,
retains existing commits and is idempotent at the complete tree. Unknown trees,
tracked edits and invalid patch series are refused without changing the checkout.
`scripts/check-sdk-patches` covers these paths with isolated local Git fixtures.

## Guard request identity

`0001-guard-request-turn-id.patch` preserves the host request ID in Codex pre-tool
and Pi lifecycle guards, matching Claude and Antigravity. Without a host request
ID, the backend's accepted turn ID remains the fallback. Tool context, event and
durable execution IDs are unchanged. This is generic Rust behavior, not policy.

Cloudflare supports Claude, Codex, Antigravity and Pi. `scripts/build-cloudflare`
records the exact Rust tree, wrapper revision, artifact digest and byte length.
`scripts/verify-cloudflare-sdk` rejects an external artifact without a matching
receipt, including old unpatched WASM. Rebuild instead of relabeling artifacts.

These IDs do not authorize a queued steer. Hosts must persist sender admission and
recheck current authority before every provider dispatch, including no-tool turns.
The harness keeps membership, memory and approval rules outside the SDK.

## SQLite security update

`0002-store-sqlite-rusqlite-0.41.patch` moves `nanocode-store-sqlite` and
`nanocode-sim` from rusqlite 0.38 to 0.41. The bump links libsqlite3-sys 0.39,
which fixes RUSTSEC-2026-0459 (CVE-2026-119375). The pinned upstream requires 0.38.

rusqlite 0.41 passes `&mut Wal` to the WAL hook and returns a `Result` from
`wal_hook`. The store now takes the connection mutably and reports a failed hook
install as a backend error. The patch also updates nanocode's own `Cargo.lock`.

The Cloudflare agent build resolves `.deps/nanocodex` with the pinned
nanocode-ts lockfile, so `patches/nanocode-ts` carries the matching lock update.
