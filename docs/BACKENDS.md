# Backend policy

The organizational harness uses the backend enabled by the host's nanocode instance.
A model served through Claude wire compatibility is not its own native backend.

`org_harness::prompt::HarnessPolicy` implements nanocode Rust `LoopGuard`:

- Turn start loads fresh authorized organizational memory and attached-task context.
- Resume and pre-tool checks validate the current member, session and root authority.
- Stop requires a durable question, external wait or reviewable task outcome.
- Memory and reviewable outcomes never grant external-action or acceptance approval.

Nanocode owns the inference loops, upstream prompts, tool schemas and recovery.
`RuntimeBuilder::loop_guard` installs the policy. `SpawnBuilder::loop_guard` can select
one for a session. Routed children inherit the guard and remain subject to its root checks.
`ClaudePrompt` preserves the existing native Claude integration API.

## Cloudflare binding

`Session.connect` supplies `RuntimeOptions.loopGuard`, independent of `provider`.
The TS callback transports `GuardInvocation` to `session.guard`; Rust evaluates policy.
The WASM bridge installs the same Rust primitive used natively. It rejects a module
without native loop-guard support before opening a guarded session.
The manifest declares required `policy_hooks`; missing hooks fail closed.

Guard reads may repeat after recovery. They cannot mutate state or grant approvals.
Tools retain durable execution semantics. Effectful Claude lifecycle callbacks retain
their separate receipt protocol. A fresh authorization check occurs before resumed
execution, tool dispatch and the next model round, including after tools return.

## Verified integration

| Backend | Native Rust loop | Local WASM/workerd with scripted provider |
| --- | --- | --- |
| Claude | Existing lifecycle adapter plus fresh resume authorization | Shared memory, private history, tasks, approval and revocation checks |
| Codex | Native turn, tool, resume and stop boundaries | Same organizational checks |
| Antigravity | Native driver boundaries, including post-tool authorization | Same organizational checks |
| Pi | Native turn and tool boundaries with existing durable facts | Same organizational checks |

Run `scripts/check-cloudflare` for all four compiled backends, without live credentials.
The optional Cloudflare computation hand requires Code Mode hand calls: Claude,
Codex and Antigravity pass; Pi is rejected at setup before inference. This does not
disable Pi organizational tools or the native local-desk hand. See [attachment](CLOUDFLARE.md#authenticated-computation-hand).
New task sessions use UUIDv7 identifiers accepted by Codex. Repeated task requests keep
the canonical stored session, including older non-UUID sessions. Old sessions are not
silently migrated to a different backend.

## Cloudflare host

The [headless Worker](CLOUDFLARE.md#host-worker) accepts Claude or ChatGPT
subscription plans. Configure `modelProvider` as `codex` for OpenAI GPT models.
The SDK handles device authorization, refresh and relay delivery. Local API-key
environment variables do not provision the Worker.

## Local setup

The local operator, task worker and periodic reviewer use one Rust composer.
`org_harness::compose_harness` rejects a backend without native loop guards before building its runtime.
The adapter adds policy separately from each backend's upstream prompt.

| `OPERATOR_BACKEND` | Enabled local credential route | Authorization suffix |
| --- | --- | --- |
| `claude` (default) | `ANTHROPIC_API_KEY` | `anthropic` |
| `codex` | `OPERATOR_AUTH=chatgpt` or `api-key` | `openai` |
| `antigravity` | Gemini API key, through nanocode endpoint configuration | `google` |
| `pi` | OpenAI Responses API key and an OpenAI model | `openai` |

Unsupported backends, routes, models and missing credentials fail during setup.
Other nanocode credential routes need a bounded host adapter before this desk enables them.
There is no automatic provider or account fallback.

For Codex subscription authentication, set `OPERATOR_AUTH_FILE` to an existing Codex `auth.json`.
Without this override, nanocode uses its own authentication file location.
The SDK loads and refreshes credentials. The harness does not copy tokens or implement OAuth.

To sign in without the Codex CLI, run `target/debug/org-harness-local login`.
It prints the ChatGPT authorization URL on stdout and waits up to five minutes.
The SDK listens for the redirect on `localhost:1455` or `1457` and writes the credential file.
If the browser runs on another machine, paste the final callback URL into the command.
The command writes to `OPERATOR_AUTH_FILE` when set, otherwise to nanocode's own file.
It makes no model request and does not enable a backend or authorize disclosure.

The desk owner can also sign in through the JSON `settings_sign_in` command. It uses the same SDK flow and file.
A desk whose chat is configured for a ChatGPT subscription starts without chat when the file is absent.
Chat then starts after the Settings sign-in, without a restart, under the configured authorization and limits.
Re-authenticate replaces the credential and chat loads it. Sign out removes the file and turns that chat off.
Sign out is refused while a foreground turn runs.
A pending sign-in must finish or expire before sign-out; a running foreground turn must finish or stop before changing credentials. Settings names the credential file: re-authentication replaces it and sign-out removes it for every client sharing that file. Other already running processes may retain their loaded credential. Missing credentials never bypass model, member, disclosure or budget configuration checks.

Other members cannot read Settings or start a sign-in. `scripts/check-settings` covers the rejected-redirect path.
API-key mode requires `OPENAI_API_KEY` instead.

### Claude subscription

The claude backend can also use a Claude Pro or Max subscription instead of
`ANTHROPIC_API_KEY`. Set `OPERATOR_AUTH=subscription`, then run
`target/debug/org-harness-local login claude` or use the owner-only `settings_sign_in` command.
The SDK stores the credential in `$NANOCODE_HOME/claude.json` (default `~/.nanocode`).
Anthropic may not support subscription access through third-party clients, and
it can restrict the account. Requests go to the subscription Messages endpoint
under the same model, byte, token and request limits. `scripts/setup` offers both routes.

```sh
export OPERATOR_BACKEND=codex
export OPERATOR_AUTH=chatgpt
export OPERATOR_AUTH_FILE="$HOME/.codex/auth.json"
export OPERATOR_MODEL='your-enabled-codex-model'
export OPERATOR_AUTHORIZE=workspace-data-to-openai
export OPERATOR_MAX_REQUESTS=12
export OPERATOR_MAX_OUTPUT_TOKENS=4096
export OPERATOR_MAX_REQUEST_BYTES=2097152
export OPERATOR_TIMEOUT_MS=120000

target/debug/org-harness-local --operator-preflight
printf '%s\n' 'Inspect the imported notes and prepare a draft. Do not send.' |
  scripts/operator /path/to/desk-state owner new executive
```

Preflight validates configuration without a model request. It does not prove remote credential validity.
Task workers and reviewers also require their separate `periodic-workspace-data-to-PROVIDER` opt-ins and existing budgets.
Selecting a backend does not enable autonomous work, sending, acceptance or shared-memory publication.

Every model attempt, including failures and retries, consumes its configured request budget.
The host checks the endpoint, model, encoded request bytes and output-token policy before dispatch.
Limits are not a dollar cap. Authentication refresh is separate from model inference.
Antigravity's host layer applies the exact configured output-token limit to its native request.

New sessions use UUIDv7 IDs. Reopening requires the stored backend and model to match configuration.
A change requires a new session, not migration or fallback. Existing legacy sessions retain their identity.
The same authorized history tools can recall earlier sessions without sharing private transcripts.

## Acceptance limits

Synthetic native checks cover foreground memory refresh/reopen, task questions/answers and periodic review on all additional backends.
The existing Claude checks cover drafts, publication boundaries, revocation, budgets and failure recovery.
Local WASM/workerd checks cover all four backends. This is not exhaustive crash or compaction parity.

A bounded synthetic live Codex subscription check created an unapproved draft, then hit its request limit before a final response.
An explicit continuation after restart read corrected memory and revised the same draft to revision 2, still pending review.
Both attempts count. Nothing was sent or accepted. This does not establish general model quality or live verification of other providers.

An earlier SDK-wide run reported a malformed macOS proc-macro library, recovery/parity
assertions and memory-budget failures. The compared recovery/parity cases and all
16 memory-gate verdicts reproduced on its pre-change baseline; the guard mutation
canaries passed. This is historical evidence, not a fresh green or red SDK verdict.
The pinned SDK still needs its separate full release gate. Application fixtures do
not close that gate, cloud deployment or production acceptance.

See the [capability ledger](IDEAS.md#backend-portability) for remaining scope.

## Local setup and checks

`scripts/setup` asks for an enabled backend, credentials, limits and optional local
features. Model defaults come from the pinned Rust SDK. It validates a private
candidate configuration through Rust before atomically replacing `.env` with mode
0600; invalid limits or member IDs leave the previous file untouched. Keys are
read without terminal echo, saved literally, and never printed. Unmanaged settings
are retained, but their values are hidden. A skipped subscription sign-in leaves
chat waiting for Settings; it does not start paid work. No consent or retention
opt-in is written to `.env`.

`--setup-preflight` validates configuration and reports whether a subscription is
present, without a model request. `--operator-preflight` additionally requires a
loaded credential. Both retain the per-run disclosure authorization check. Neither
proves that a key, model, subscription or live provider request will be accepted.
Settings status uses SDK-owned credential reads without a joined helper thread
on the desk loop. The subscription endpoint retains exact request-budget checks.
ChatGPT Settings distinguishes a missing credential file from invalid/unreadable
storage, returning redacted unavailable status instead of false signed-out status.
See the [diagnostic boundary](IDEAS.md#credential-diagnostic-boundary); no automatic
sign-in or model request is authorized by an error or a signed-out display.

The internal `ORG_HARNESS_ENV_FILE` override lets setup validate its staged file
through the same literal loader; ordinary launchers default to the repository's
`.env`. Exported shell values otherwise take precedence. `scripts/check-env`,
`scripts/check-setup` and `scripts/check-settings` use synthetic inputs, isolated
credential paths and rejected callbacks. They do not complete provider sign-in,
refresh a real token or establish provider permission for third-party clients.
