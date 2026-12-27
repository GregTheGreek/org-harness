# Backend policy

The organizational harness uses the backend enabled by the host's nanocode instance.
A model served through Claude wire compatibility is not its own native backend.
Check the [acceptance limits](#acceptance-limits) before relying on a provider.

`org_harness::prompt::HarnessPolicy` implements nanocode Rust `LoopGuard`:

- Turn start loads fresh authorized organizational memory and attached-task context.
- Resume and pre-tool checks validate the current member, session and root authority.
- For an attached task, Stop requires a durable question, external wait or
  reviewable outcome. Ordinary foreground chat has no such requirement.
- Memory and reviewable outcomes never grant external-action or acceptance approval.

Nanocode owns the inference loops, upstream prompts, tool schemas and recovery.
`RuntimeBuilder::loop_guard` installs the policy. `SpawnBuilder::loop_guard` can select
one for a session. Routed children inherit the guard and remain subject to its root checks.
`ClaudePrompt` preserves the existing native Claude integration API.

## Choose an execution surface

| Where the model runs | What the host can install | Start here |
| --- | --- | --- |
| Local Rust application | Claude, Codex, Antigravity or Pi with an explicit route | [Local setup](#local-setup) and [per-run consent](#per-run-consent) |
| Example Worker | Claude directly or Codex through the plan relay | [Configure a plan](CLOUDFLARE.md#configure-a-plan) |
| Custom Cloudflare adapter | Four guarded backends with a matching WASM module and host transport | [Session binding](CLOUDFLARE.md#connect-native-inference) and [hand limits](WORKBENCH.md#deployment-boundary) |
| Local evaluation | Scripted Codex and Claude by default. A separate live command uses a local ChatGPT plan. | [Nanoeval](SDK.md#offline-nanoeval) |

An adapter check establishes which hooks run. Credentials, model availability
and permission to disclose a particular workspace are separate decisions.
[The Rust composer](../crates/integrations/nanocode/src/lib.rs) checks the
installed tools, model family and loop guards before returning a runtime.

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

This table covers adapters. The [example Worker](CLOUDFLARE.md#worker-and-adapter-coverage)
enables Claude and Codex, with [private history](CLOUDFLARE.md#private-history)
in foreground chat. The Worker restart check uses scripted Codex. Eligible tasks can use an optional
[development machine](CLOUDFLARE.md#development-machine). Chat and space
replies hand shell work to a task.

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

The [host Worker](CLOUDFLARE.md#host-worker) accepts Claude or ChatGPT
subscription plans. Configure `modelProvider` as `codex` for OpenAI GPT models.
The SDK handles device authorization, refresh and relay delivery. Local API-key
environment variables do not provision the Worker.

## Local setup

The local operator, task worker and periodic reviewer use one Rust composer.
`org_harness::compose_harness` rejects a backend without native loop guards before building its runtime.
The adapter adds policy separately from each backend's upstream prompt.

| `OPERATOR_BACKEND` | Enabled local credential route | Authorization suffix |
| --- | --- | --- |
| `claude` (default) | `OPERATOR_AUTH=api-key` (default) with `ANTHROPIC_API_KEY` or `OPERATOR_AUTH=subscription` | `anthropic` |
| `codex` | `OPERATOR_AUTH=chatgpt` or `api-key` with `OPENAI_API_KEY` | `openai` |
| `antigravity` | `GEMINI_API_KEY` on the Gemini API route | `google` |
| `pi` | `OPENAI_API_KEY` and an OpenAI model on the Responses route | `openai` |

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

The local desk owner can also sign in through the JSON `settings_sign_in` command. It uses the same SDK flow and file.
A desk whose chat is configured for a ChatGPT subscription starts without chat when the file is absent.
After `settings_sign_in` completes, chat can start under its configured limits
without a restart. Reauthentication replaces the credential. The owner can
remove it and disable this chat with `settings_sign_out`.
Sign out is refused while a foreground turn runs.
A pending sign-in must finish or expire before sign-out. Stop or finish
the running foreground turn before changing credentials. The settings
response names the file. Replacing or removing that file affects all clients
sharing it. Running processes may retain a credential they already loaded.
Missing credentials never bypass model, member, disclosure or budget checks.

Other members cannot read Settings or start a sign-in. `scripts/check-settings` covers the rejected-redirect path.
API-key mode requires `OPENAI_API_KEY` instead.

### Claude subscription

The Claude backend can also use a Claude Pro or Max subscription instead of
`ANTHROPIC_API_KEY`. Set `OPERATOR_AUTH=subscription`, then run
`target/debug/org-harness-local login claude` or use the owner-only `settings_sign_in` command.
The SDK stores the credential in `$NANOCODE_HOME/claude.json` (default `~/.nanocode`).
Anthropic may not support subscription access through third-party clients, and
it can restrict the account. Requests go to the subscription Messages endpoint
under the same model, byte, token and request limits. `scripts/setup` offers both routes.

### Codex operator example

The following example assumes the local binary has been built and the desk
stopped. The final command sends workspace data to the provider. Use a
dedicated authentication file if you want to isolate other clients. Direct
binary calls read the process environment. Only the launcher scripts load
`.env`. Use a subshell to limit consent to these commands.

```sh
(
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
)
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

## Per-run consent

Use [`scripts/setup`](../scripts/setup) after bootstrap or edit a private copy
of [`.env.example`](../.env.example) at `.env`. The [loader](../scripts/load-env)
reads literal values. Exported variables win. Keep authorizations and retention
choices out of the file. The loader rejects them even when their value is empty.

For each model process, set `OPERATOR_AUTHORIZE=workspace-data-to-PROVIDER`
using the suffix in [local setup](#local-setup). Set the model and positive
request, output, byte and timeout limits. Each additional feature requires
its own choice for that process.

| Process or feature | Additional environment for that invocation |
| --- | --- |
| [Standalone operator](LOCAL-DESK.md#standalone-operator) or [one task turn](TASKS.md#local-task-api) | No further model consent. Stop the desk to release its lock. |
| [Foreground chat](LOCAL-DESK.md#foreground-conversation-api) | `DESK_CHAT_AUTHORIZE=workspace-data-to-PROVIDER`, member and turn budget |
| [Task worker](TASKS.md#local-task-api) | `TASK_WORKER_AUTHORIZE=periodic-workspace-data-to-PROVIDER`, member, turn and request budgets |
| [Periodic review](LOCAL-DESK.md#optional-periodic-reviewer) | `AUTOREVIEW_AUTHORIZE=periodic-workspace-data-to-PROVIDER`, member, cadence, recheck and attempt budget |
| Capture new CLI prompts for review | `OPERATOR_RECORD_USER_TURNS=review-explicit-user-prompts` |
| [Copy a retained page](LOCAL-DESK.md#retained-foreground-history) without inference | `HISTORY_IMPORT_AUTHORIZE=copy-retained-user-prompts-for-review` alone |
| Copy retained pages during authorized review | `AUTOREVIEW_IMPORT_HISTORY=retained-member-operator-prompts` |

Use command-scoped assignments. Unset inherited chat consent before starting a
desk that should serve only deterministic commands. A login supplies credentials
only. Each mode still needs its own authorization, and none grants approval to
send, publish shared knowledge or accept a task.

## Subscription evaluation

The [live Codex comparison](SDK.md#live-codex-comparison) is separate from
desk setup. Nanoeval reads the current Codex ChatGPT login in a local process.
Nanocode plan egress validates the destination. Expired or rejected credentials
stop that request. There is no API-key fallback or automatic sign-in.
`scripts/check-eval` needs neither this login nor a provider endpoint.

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

See [backend coverage](IDEAS.md#backend-portability) and [SDK responsibilities](IDEAS.md#scope-decisions).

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

## Opt-in live-model memory check

`scripts/live-memory NEW_OUTPUT_DIRECTORY` runs the two memory phases against
Anthropic instead of scripted responses. It uses a new isolated store, synthetic
preferences and source records, and no provider-send or approval tool. It is not
included in `scripts/check` and has not been live-validated. Normal demos never
switch to live inference merely because an API key exists.

Configure `ANTHROPIC_API_KEY` locally, not in chat or source control. Every policy
below must be chosen explicitly; the live command has no spending defaults:

| Environment variable | Required policy |
|---|---|
| `LIVE_AUTHORIZE` | Exactly `synthetic-memory`, acknowledging paid requests and transmission of the synthetic scenario |
| `LIVE_MODEL` | A Claude model supported by the pinned SDK and your API account |
| `LIVE_MAX_REQUESTS_PER_PHASE` | Positive HTTP model-request dispatch limit, separately for each of the two processes |
| `LIVE_MAX_OUTPUT_TOKENS` | Positive per-request output-token limit |
| `LIVE_MAX_REQUEST_BYTES` | Positive per-request uncompressed JSON byte limit |
| `LIVE_TIMEOUT_MS` | Positive wall-clock limit for each phase |
| `LIVE_FRAME_BYTES` | Positive local tool-frame byte limit |

`target/debug/org-harness-local --live-preflight` validates configuration and
prints only non-secret policy, without making requests. The live transport checks
the fixed Anthropic Messages URL and the exact outgoing output-token setting,
and counts dispatched requests even when they fail. **These are resource limits,
not a dollar cap.** Confirm pricing/account limits separately before authorizing a run.

The live scenario requires a persisted correction and a single unsent proposal for
the actual synthetic source record. It records all attempted phases, including
failures; a failed phase stops the run rather than retrying until it passes. A new
run uses a new directory. Inspect the actual response and `action-prepared.json`
for usefulness, tone, grounding, and whether the model used memory appropriately.
Mechanical success is not a semantic quality score or a reference comparison.

`compose_claude_configured` exposes caller model, thinking, and optional output-token
limits while retaining the original composition APIs. The portable library makes
no credential or network-transport choices for its host.
