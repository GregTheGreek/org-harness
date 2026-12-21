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

Upstream still has the Claude lifecycle API, but its failure handler blocks only
UserPromptSubmit and PreCompact. It has no `LoopGuard` contract or equivalent
four-backend integration. Its newer Codex stream-interruption callback is not a
replacement for turn-start, pre-tool, resume and conditional completion hooks.
The fork and inspected upstream share base `9991007c5`; upstream is nine commits
beyond that base, while the fork has the two changes above. This is a source/API
comparison, not a claim that the application has been built against that newer head.

The nanocode-ts pin is three commits beyond upstream master
`405c3b6aeb13fb8c1dd52e491658afc4cf56a8ad`: `9989e35` exposes native lifecycle/pre-tool
callbacks, `b7cf30c` delegates failure handling to Rust, and `83a2ee3` transports
native loop guards. The wrapper also pins the corresponding Rust SDK. It contains
callback marshaling, not the organizational memory or task policy.

Using unmodified upstream today would require removing the application's native
hooks or rebuilding the loop outside Rust. Neither preserves the current behavior.
The minimal upstream contribution is the generic hook contract, its backend
integration and native/WASM binding. Organizational policy must remain here.
Once upstream provides these contracts, the application can switch pins and delete
its dependency on the forks after the native and workerd checks pass. There is no
architectural reason for a permanent application-specific nanocode fork.

## Capabilities that do not require fork changes

Desk hand attachment adds no SDK primitive. It composes existing `HandCore`,
`HandHost`, WebSocket/TLS transport, wire encoding, `Atom` and `Signal`. Cloudflare
uses `Remote`, `HostCells` and `LoaderCells`. The harness provides the bounded
workbench, exact-session lease policy and approval rules outside nanocode.

Shared memory uses nanocode SQL. Private history uses `SqlGates`, `GateLogIndex`
and `LogQueryTools`. These do not require a second persistence engine or a copied
inference loop. The app's pinned fork is needed for its execution hooks, not for
Cloudflare hosting, hand attachment, SQLite or shared organizational memory.
