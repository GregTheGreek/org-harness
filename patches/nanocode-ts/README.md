# Carried nanocode-ts patches

`scripts/bootstrap-cloudflare` applies these patches in order to `.deps/nanocode-ts`.
`scripts/verify-cloudflare-sdk` requires a clean tree equal to `nanocode-ts.rev`
plus these patches. The agent receipt records the resulting tree as
`nanocode_ts_tree`. When upstream carries the change, update the pin and remove
the patch.

## SQLite lockfile

`0001-lock-rusqlite-0.41.patch` updates the nanocode-ts `Cargo.lock` for the
carried nanocode SQLite update (RUSTSEC-2026-0459, CVE-2026-119375). Without it,
the locked agent build refuses the patched SDK. The changed SQLite packages are
native-only; the WASM agent must still be rebuilt with a matching tree receipt.
