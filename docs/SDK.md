# SDK dependency boundary

The application is a Rust consumer of nanocode, not an application inside its SDK.
Memory, organizational scope, task completion and explicit approvals live in the
harness. Native desk hosting lives in `apps/local`; Cloudflare I/O and WASM bindings
live in `apps/cloudflare` and nanocode-ts.

## Why the current pins use forks

Compared with upstream nanocode master `5bfbc0e87ba0d6c3ff497194c800f8f28afd32bd`
on December 21, 2026, the pinned SDK contains two additional generic changes:

| Commit | Contract used by this application |
| --- | --- |
| `d147e46dc` | Extends Rust failure blocking to Stop/SubagentStop, preserving upstream lifecycle receipts and interrupted-callback non-replay. |
| `915d7b5e3` | `LoopGuard` supplies TurnStart context and checks Resume, BeforeTool and TurnStop inside the native Claude, Codex, Antigravity and Pi loops. |

That inspected upstream revision has the Claude lifecycle API, but its failure
handler blocks only UserPromptSubmit and PreCompact. It has no `LoopGuard` contract
or equivalent four-backend integration. Its Codex stream-interruption callback is not a
replacement for turn-start, pre-tool, resume and conditional completion hooks.
The fork and inspected upstream share base `9991007c5`; that upstream is nine commits
beyond that base, while the fork has the two changes above. This is a source/API
comparison, not a claim that the application has been built against that newer head.

The nanocode-ts pin is three commits beyond the inspected upstream master
`405c3b6aeb13fb8c1dd52e491658afc4cf56a8ad`: `9989e35` exposes native lifecycle/pre-tool
callbacks, `b7cf30c` delegates failure handling to Rust, and `83a2ee3` transports
native loop guards. The wrapper also pins the corresponding Rust SDK. It contains
callback marshaling, not the organizational memory or task policy.

Using those inspected unmodified upstream revisions would require removing the
application's native hooks or rebuilding the loop outside Rust. Neither preserves
the current behavior. This is a dated comparison, not a claim about current upstream
heads; recheck the contracts before changing pins.
The minimal upstream contribution is the generic hook contract, its backend
integration and native/WASM binding. Organizational policy must remain here.
Once upstream provides these contracts, the application can switch pins and delete
its dependency on the forks after the native and workerd checks pass. There is no
architectural reason for a permanent application-specific nanocode fork.

## Pinned build inputs

The Rust pin is `915d7b5e30b84740d0bda160a84974463b3d9c05` in
[`nanocode.rev`](../nanocode.rev); the wrapper pin is
`83a2ee38a19c07125adcbf49fb0f3662096cdb77` in
[`nanocode-ts.rev`](../nanocode-ts.rev). Bootstrap applies the carried patches:

- [`patches/nanocode`](../patches/nanocode): consistent host request identity in
  native guard callbacks and the rusqlite 0.41 store/lockfile update.
- [`patches/nanocode-ts`](../patches/nanocode-ts): the matching SQLite dependency
  lockfile, not a second implementation of storage or harness policy.

`scripts/verify-sdk` checks the exact pin-plus-patches tree, not merely ancestry.
`scripts/verify-cloudflare-sdk` also checks identical native/WASM Rust trees and
the wrapper tree. A supplied agent-WASM receipt binds both trees and the exact
artifact bytes/hash. These integrity checks do not establish the SDK's full release
gate. The earlier SDK-wide failures described in the ledger are historical
baseline evidence, not a current green or red verdict.

## Capabilities that do not require fork changes

Desk hand attachment adds no SDK primitive. It composes existing `HandCore`,
`HandHost`, WebSocket/TLS transport, wire encoding, `Atom` and `Signal`. Cloudflare
uses `Remote`, `HostCells` and `LoaderCells`. The harness provides the bounded
workbench, exact-session lease policy and approval rules outside nanocode.

Shared memory uses nanocode SQL. Private history uses `SqlGates`, `GateLogIndex`
and `LogQueryTools`. These do not require a second persistence engine or a copied
inference loop. The architectural need for the fork is its execution hooks, not
Cloudflare hosting, hand attachment, SQLite or shared organizational memory.
The carried SQLite compatibility update remains a build input until incorporated
into the chosen dependency pins; it does not justify an application-specific SDK.
Hosted session review and space management also add no SDK primitive: they compose
the existing session registry, preference snapshot, catalog CAS and organizational
space rules in Rust. TypeScript authenticates/routes and asks the host to provision
the exact registered private session; it does not recreate those decisions.
