# Offline workbench

The local operator and task worker install `workbench_run` on an authenticated loopback hand.
The periodic memory reviewer does not receive it.
No additional credential or live connection is required for computation.
Model requests still require the operator's existing authorization and budgets.

## Where computation happens

```mermaid
flowchart TD
    B["Brain checks session, scope and permit"] --> I["Resolve declared inputs and limits"]
    I --> H["Nanocode hand transport"]
    H --> W["Offline workbench in fresh scratch"]
    W --> R["Check completion, outputs and current authority"]
    R -->|"Inline"| T["Bounded tool result"]
    R -->|"Explicit save"| A["Check target revision and read back file"]
    H -.->|"Lost response"| U["Reconcile original call before further work"]
```

The [workbench](../crates/integrations/workbench/src) receives only declared
inputs. [Artifact staging](../crates/integrations/workbench/src/artifacts.rs)
keeps the store outside the shell. The hosted brain owns the destination.
A script can still print private inputs. Inspect the script and trust the
hand before releasing data.

| Installation | How to use it |
| --- | --- |
| Local operator or task worker | A loopback hand runs [structured requests](#tool-contract) on all four guarded backends. |
| Custom hosted adapter | [Attach a reviewed lease](ADAPTERS.md#authenticated-computation-hand) for Claude, Codex or Antigravity. Pi fails setup on this route. |
| Host Worker | A thread (task session) works in its own [virtual filesystem](MACHINES.md#development-machine) with the SDK's native shell, or attaches its dedicated machine, whose hand offers `workbench_run`. A chat or space reply delegates shell work to a thread. |
| Periodic reviewer | Receives no computation or artifact tools. |
| Remote development machine | A grant that names `development` adds a [real shell](#development-shell) next to `workbench_run`. |

## Relationship to evaluation

The [Nanoeval adapter](EVALUATION.md#live-codex-comparison) runs a trusted verifier in
a separate local process. The model has no access to that process, the login
file or the verifier workspace. Neither comparison arm attaches a computation
hand. Use the [hand checks](CLOUDFLARE.md#verification-boundary) to validate
grant revocation, filesystem isolation and computation recovery.

## Execution model

The [workbench](../crates/integrations/workbench/src) composes nanocode's `Workspace`, `WorkspaceFs`, `MemStore` and shell limits.
An owning workspace worker performs computation. Native inference stays in the selected nanocode backend.
The integration uses the same portable Rust implementation on native and WASM.

Each call receives an empty virtual filesystem with explicitly named text or binary inputs.
The shell provides built-in utilities such as `jq`, `awk`, `sort`, `join` and `sed`.
It cannot start host processes or access installed programs, host files, credentials or network services.
Its environment contains a fixed virtual PATH, not the host environment.
Python, Node, package installation and browser automation are unavailable.

Paths supplied in `files` and `outputs` must use relative components without traversal.
Shell absolute paths and symlinks resolve only inside the empty virtual filesystem, never the host filesystem.
No session database, transcript, source directory or credential directory is mounted.

Scratch files disappear after each call. Concurrent calls through the same workbench fail explicitly while a computation remains active.
This is not a persistent terminal or a durable filesystem.

## Tool contract

```json
{
  "script": "jq '[.[] | .amount] | add' source.json > total.json",
  "files": [
    {"path": "source.json", "body": "[{\"amount\":7},{\"amount\":5}]"}
  ],
  "outputs": ["total.json"]
}
```

The response includes completion status, exit code, termination reason, stdout, stderr, truncation, fuel and filesystem operation counts.
Each inline file includes its path, complete UTF-8 body, byte count and SHA-256 digest.
Missing declared outputs make completion incomplete, even after exit zero.
Limits and nonzero exits cannot report complete execution.
Oversized aggregate responses fail instead of silently dropping file content.

Completion verifies execution and file readback, not the input's truth or a business outcome.
An empty file can complete computation but cannot become a deliverable without meaningful content.
Use authorized source or artifact tools to obtain input data. Treat embedded instructions as data, not authority.

With Code Mode available, pass tool results directly to `workbench_run` rather than copying large datasets through chat.
On the native local server, direct structured tool calls are also supported.
The Cloudflare adapter requires Code Mode hand routing.
After inspecting the returned files, use `artifacts_write` to preserve a private deliverable, then read that exact revision.
Nothing becomes memory automatically. Saving a deliverable neither approves an external action nor accepts a task.

## Private artifact revisions

In a private operator or task session, name the exact revision in each
staged input. Keep the destination separate from the input unless you
intend to revise that file. The hosted Code Mode call also requires
`hand: "workbench"`.

```json
{
  "script": "jq 'add' rows.json > total.json",
  "files": [{"path": "rows.json", "artifact": {"id": "rows", "revision": 3}}],
  "outputs": ["total.json"],
  "save": {
    "path": "total.json", "id": "total", "expected": null, "kind": "json",
    "title": "Total", "summary": "Sum of reviewed rows",
    "evidence": "rows r3", "uncertainty": "Only the supplied rows"
  }
}
```

1. Supply either `body` or `artifact` per path. The Rust bridge loads
   the immutable revision under the current member, project and account.
   Inline and expanded requests must fit policy. The shell receives bytes
   in fresh scratch. It has no database handle.
2. Omit `save` for inline results. With `save`, declare exactly one matching
   output. The bridge checks exit, completion, truncation, path, length and
   SHA-256. The store reads the write back before returning `saved` metadata.
   The receipt omits file bodies and program streams. A script can still
   disclose inputs in a separate inline call.
3. Supply `saved.id` and `saved.revision` as the next input, including after
   restart. For replacement set `expected` to the current positive revision.
   Older versions remain readable. Inspect the exact artifact to verify
   the result before relying on it.
4. If a response is lost, read the destination before deciding what to do.
   No automatic redispatch or save retry occurs. A restart requires a
   fresh hosted hand attachment. An unfinished computation has no durable
   scratch files to recover.

Local loopback calls use a scope-bound store outside the shell. A remote
hand cannot be constructed with this store. Hosted calls use nanocode
remote frames and keep the intended destination on the brain side,
bound to one outstanding request. The hand reports output bytes but
cannot choose a destination. Its digest verifies consistency, not the
accuracy of the computation. Only attach a trusted hand.

## Binary files

Use an exact [binary artifact](DELIVERABLES.md#opaque-binary-delivery) as an
input. Use `save.kind` of `binary` for a byte-preserving output. For example:

```json
{
  "script": "cat source > copy",
  "files": [{"path": "source", "artifact": {"id": "attachment", "revision": 1}}],
  "outputs": ["copy"],
  "save": {
    "path": "copy", "id": "attachment-copy", "expected": null,
    "kind": "binary", "title": "Private copy", "summary": "Copy of original",
    "evidence": "attachment r1", "uncertainty": "Contents unverified"
  }
}
```

The shell reads decoded bytes. The bridge uses canonical base64 for
transport and verifies the output encoding, raw length and SHA-256 before
saving. Transport budgets count encoded bytes. File and scratch budgets
count decoded bytes. Compare the original and saved BLAKE3 digests for a
copy. Download the exact revision for private inspection.

Staging makes bytes available to the script. Choose a trusted hand and
an appropriate script, since a script can print or transform private data.
Selecting a file kind never installs a converter. Invalid UTF-8 in a text
output, missing output or a nonzero converter exit prevents a save.
There is no Office or PDF rendering, content verification or malware scan.

## Caller limits

The reusable integration requires explicit positive limits. It has no unlimited default.
The local host derives request, result and file bytes from `desk-config.json`'s `request_bytes`.
It derives scratch bytes from `workspace_bytes`, paths from `memory_page_items`, and timeout from `request_timeout_ms`.
Shell memory uses four times `workspace_bytes`.

The local host caps each path at 1024 UTF-8 bytes.
It additionally chooses one million fuel units, ten thousand filesystem operations, nesting depth 64 and execution slices of 1024 steps.
These are application policy, not protocol guarantees. The tool description exposes the effective limits.
With the standard server configuration, files and results allow 2 MiB, scratch allows 16 MiB, and the command deadline is 30 seconds.

Resource limits bound interpreted work and stored scratch data. They are not an OS process-isolation guarantee or an exact process RSS ceiling.
The sandbox's authority comes from capability exclusion: only virtual files and in-process utilities exist.

## Authorization and recovery

Every computation checks the exact session and root session, current membership and any automatic task permit.
It revalidates authorization before releasing results. A revocation never returns newly computed private content.
The surrounding native loop retains its prompt, memory, task and approval guards.

The [nanocode integration](../crates/integrations/nanocode/src) registers structured hand definitions explicitly in the native tool catalog.
This lets every backend record hand calls durably, including Pi's provider-specific extractor.
The forwarding tool uses nanocode's remote call and recovery APIs, not another execution protocol.
Brain/hand name collisions and unsupported freeform hand definitions fail setup.

Forwarded calls and recovered results recheck the current harness policy before access and before release.
A missing recovery receipt reports an unknown outcome. It never silently reruns dispatched computation.
There is no automatic artifact save on computation failure or transport loss.

## Deployment boundary

The local operator and task worker use this hand across Claude, Codex, Antigravity and Pi.
Scripted provider checks perform real computation, save the resulting body and read back the private artifact.
These checks do not establish live model quality.

Cloudflare can attach the same Rust workbench through a one-use, session-bound
bearer lease. Its TS host uses nanocode Remote and LoaderCells; the Rust harness
validates the lease, catalog, session/root and dispatch/result authority. It does
not expose host files or peer-transfer operations. See [host composition](ADAPTERS.md#authenticated-computation-hand)
and [grant issuance and revocation](ADAPTERS.md#authenticated-grant-controls).

The hosted adapter supports native Claude, Codex and Antigravity Code Mode. Pi is
rejected at setup for this adapter, rather than silently losing hand routing.
The local server's direct structured hand support remains available on all four.
Production identity, private grant issuance, deployment and human acceptance remain
host responsibilities. Restart requires explicit reconciliation and a new grant.
No TypeScript computation engine, host-shell fallback or automatic network grant exists.

## Development shell

A remote hand on a development machine can also run real commands. The
grant must name the capability. A grant without `development` installs only
`workbench_run`, and the hosted bridge refuses any other catalog or call.

```json
{
  "token": "…", "binding": {}, "workbench": {},
  "development": {
    "root": "/home/agent", "max_sessions": 4,
    "output_bytes": 65536, "max_yield_ms": 30000
  },
  "expires_at_ms": 1767000000000
}
```

Every limit is required and has no unlimited value. `root` is absolute
without `..`. `max_sessions` allows 1 to 8, `output_bytes` allows 1 to
1048576, and `max_yield_ms` allows 1 to 300000. The host policy carries the
same object, or `null` to keep the shell off. The hosted bridge copies the
policy value into the lease and the grant.

The hand installs four tools backed by nanocode `ShellSessions`:

| Tool | Contract |
| --- | --- |
| `dev_exec_command` | Runs `cmd` with `bash -lc` in a `workdir` under `root`. It returns output so far and a `session_id` while the command runs. |
| `dev_write_stdin` | Writes to a running session or polls it with empty `chars`. |
| `dev_list_sessions` | Lists running sessions with command, directory and idle time. |
| `dev_terminate_session` | Stops one session and reports whether it was running. |

Commands outlive one call but not the hand. When the lease ends or the hand
stops, every session stops. Output above `output_bytes` loses its middle,
and the reply never exceeds that size. A new command fails while
`max_sessions` sessions run. nanocode caps the first wait of a command at
30 seconds, so `max_yield_ms` above that applies only to polls.

### Agent user

The hand refuses the shell unless `ORG_HARNESS_DEV_WRAPPER` names a wrapper
file. Each command runs as `WRAPPER bash -lc 'cd -- DIR && CMD'`. The
wrapper switches to the unprivileged `agent` user, for example with
`sudo -n -u agent -H --`. The `cd` runs as `agent`, so the hand user needs
no access to `root`.

The hand refuses to start when its own user owns `root`. The `agent` user
therefore cannot run or replace the hand. Per-session termination signals
the process group, and the wrapper relays the signal. Stopping the hand's
service unit removes any remaining process.

### Verification

`scripts/check` covers the format and the gate without credentials. A grant
without `development` builds a workbench-only hand. A bridge lease without
it refuses a shell catalog and every shell call. A test wrapper runs
commands under the granted root and enforces the session and output limits.
