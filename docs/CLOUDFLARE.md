# Hosted application on Cloudflare

The [host Worker](#host-worker) serves the authenticated client and
`POST /api` for one organization. Its routes use a subset of the
[portable Rust harness](FOUNDATION.md). A custom host can compose the
adapters independently.
Start with the route you actually intend to call.

| Goal | Entry points |
| --- | --- |
| Verify without deployment | [Build](#build-and-verify), [release exercise](#release-decision-check), [verification boundary](#verification-boundary) |
| Check a live read before issuing it | [Reads that can start work](#reads-that-can-start-work) |
| Understand the installation | [Object topology](#object-topology), [ownership](#ownership), [plan configuration](#configure-a-plan) |
| Embed a backend | [Organization RPC](ADAPTERS.md#compose-a-private-object), [native inference](ADAPTERS.md#connect-native-inference), [Directory](ADAPTERS.md#hosted-directory-api), [Team](ADAPTERS.md#team-command-handler), [chat](#hosted-conversation-api) |
| Resume private work | [Receipts and waits](#private-receipts-and-waits), [budget and interruption](ADAPTERS.md#api-admission-and-recovery), [history](#private-history), [task recovery](SCHEDULING.md#hosted-execution) |
| Review knowledge | [Schedule](REVIEW.md#private-scheduled-memory-review), [publish a proposal](REVIEW.md#hosted-proposal-review-api), [compare corrections](REVIEW.md#joint-correction-review), [review a starter procedure](ORGANIZATION-MEMORY.md#starter-procedures) |
| Connect evidence | [Issues](#github-issues), [corrections](REVIEW.md#source-corrections), [one-time sample](REVIEW.md#connection-learning), [attention](ATTENTION.md#scheduled-attention) |
| Add a trusted adapter | [Writer readback](#verified-writer-results), [reply observations](#direct-reply-observations), [computation hand](ADAPTERS.md#authenticated-computation-hand) |

## Worker and adapter coverage

The [host Worker](../apps/cloudflare/host/Worker.ts) authenticates Cloudflare
Access requests to `POST /api`. The owner can connect OpenAI alongside Claude
using a key or a ChatGPT plan through the Codex relay. Rust makes the memory, revision,
task and approval decisions. The host supplies identity and transport.

| Entry point | Installed Worker commands | Verification boundary |
| --- | --- | --- |
| [Team](../crates/runtime/team/src/api/team.rs) through private `Organization.team` RPC | `sessions`, `session_new`, `session_review`, `session_create`, `session_files` for retained imports, `roles`, `role_read` and owner `role_save` | [Worker checks](../apps/cloudflare/checks/host.ts) use synthetic Access identities and exercise private file selection, member isolation and stale review. Catalog and role contracts also run natively and in WASM. |
| [GitHub Issues](#github-issues) | `github_catalog` previews the configured account and tools. `catalog_read` and `catalog_replace` manage the member's catalog. | Private foreground chat and explicitly enabled task reads with synthetic GitHub responses. |
| [Connection learning](REVIEW.md#connection-learning) | `connection_learning` can start one assignment sample on first eligible read. Explicit controls replace that default. Review, edits, approvals and discard are separate. | Scripted assignments and Codex. A selected guide appears in a fresh reviewed session. Reconnecting grants no sampling authority. |
| [Scheduled attention](ATTENTION.md#scheduled-attention) | Owner-only `attention` with `read`, `enable` or `pause`. | Local workerd and scripted Codex. Multiple accounts, pending reply, edited copy, dismissal, separate task start, selected chat and stale result refusal. |
| Team `tasks` | Record, start or explicitly delegate, [wait for a signal](TASKS.md#one-shot-event-waits), [resume on readback](#verified-writer-results), [watch a direct reply](TASKS.md#direct-reply-watches), answer the exact question, inspect outcomes and accept. Hosted callers cannot run `admit` or `tick`. The owner coordinates eligible member and space work. See [scheduler admission](SCHEDULING.md#hosted-execution). | Scripted Codex traverses the authenticated route, Rust loop and workerd alarms. The optional [`TASK_QUOTA` binding](SCHEDULING.md#hosted-task-quota) meters that work across the organization. Source-specific webhook verification and deployed recovery remain open. |
| [Team operations](../crates/runtime/team/src/api/backend.rs) | `snapshot`, `draft`, `copy_preview`, `revise`, `revise_reply`, `endorse`, `dismiss_action`, [private artifact inspection and downloads](DELIVERABLES.md#opaque-binary-delivery), `morning` planning, attributed space messages, [shared proposal review](SPACES.md#space-learning), [space documents](DELIVERABLES.md#space-documents) and [task decisions](TASKS.md#space-task-decisions) | [Team checks](../checks/team-contract.rs) reject peer and stale endorsements and verify `send_authorized: false`. The [Worker HTTP check](../apps/cloudflare/checks/host.ts) edits, endorses, restarts and dismisses a draft. A member can [suppress and restore](LOCAL.md#quiet-unchanged-work) a proposal through Worker HTTP. Other planning controls have portable checks. [Space agent replies](ADAPTERS.md#hosted-directory-api) run on the host Worker. |
| Private [session object](../apps/cloudflare/host/SessionObject.ts) | `conversation`, `conversation_page`, `conversation_receipt`, `conversation_recovery`, `conversation_send`, `conversation_stop` and `memory_review` for eligible foreground sessions, and `task_conversation` for [a task's thread](TASKS.md#a-tasks-thread) | Each private thread's review starts at its first message with the [default limits](REVIEW.md#private-scheduled-memory-review). The host checks exercise private continuation, pending proposals and alarm recovery. Publishing a saved copy requires separate approval. |

For a custom host, `Directory.create` offers `session_new`, `session_review`,
`session_create` and `session_open` with host-configured choices and space
management. `Api.create` can route read, send and stop to a private `Chat.create`
instance. The host Worker does not mount these as additional HTTP endpoints.

[Private history](#private-history) is installed for foreground chat.
Scripted adapters exercise four backends for history. The generic
[hand controls](ADAPTERS.md#authenticated-computation-hand) are embedding APIs. The
Worker uses a separate [development machine](MACHINES.md#development-machine) for
eligible tasks when configured. Foreground replies in private Threads and Spaces have no shell.
Pi rejects the hosted Code Mode hand at setup. See [backend coverage](BACKENDS.md#verified-integration)
before selecting a transport. Local workerd checks establish no deployed service
or real plan entitlement.

### Reads that can start work

Use [isolated fixtures](#build-and-verify) without credentials. To check
the recorded catalog on an authorized host, use [`host_health`](CATALOG.md#host-diagnostics).
It reads the saved pin without starting discovery. Opening a page can
issue several of the following commands. Confirm authority for the data
and model use first.

| Request | What can happen | Where to check |
| --- | --- | --- |
| `snapshot`, initial `space_messages` or `space_learning` | Settle eligible older conversation suggestions in personal or Space memory. Only contributors trigger this for a Space. | [Conversation memory](ORGANIZATION-MEMORY.md#remember-requests) |
| Owner `snapshot` | With a source configured, the [Worker](../apps/cloudflare/host/Worker.ts) can start bounded attention checks. Successful default series renew on alarms. This may populate an empty catalog. Explicit enable or pause replaces the default. | [Attention defaults](../apps/cloudflare/host/Attention.ts) and [grant limits](ATTENTION.md#scheduled-attention) |
| Member `snapshot` | Check for eligible accounts after catalog or grant changes. A manual sample status read starts no work. | [Connection learning](REVIEW.md#connection-learning) |
| `space_messages` | Settle an existing reply. When idle, wake the durable queue for pending posts. Completion and alarms also wake it. The Worker checks the original sender's authority. | [Space handling](../apps/cloudflare/host/SpaceAgent.ts) and [message states](SPACES.md#the-agent-in-a-space) |
| `task_conversation` | Mark a task turn interrupted if its session lost the running process. The read never replays a tool or calls the model. | [Task Threads](TASKS.md#a-tasks-thread) |
| Private conversation polling after restart | An eligible saved handoff can resume the same request under the original limits. A duplicate does not grant a fresh turn. | [Admission and recovery](ADAPTERS.md#api-admission-and-recovery) |
| `memory_review` with `command.op=read` | Apply pending personal changes from default review and reconcile alarm deadlines. An older pending task missing from the schedule can become due immediately. Existing retry times survive. | [Alarm adapter](../apps/cloudflare/src/Alarm.ts) and [session recovery](REVIEW.md#one-alarm-per-private-session) |
| Owner `attention_catalog` | Calls the configured reader's `/catalog` endpoint for a preview. Treat discovery as an external read. | [Worker](../apps/cloudflare/host/Worker.ts) and [reader contract](ATTENTION.md#connected-account-reader) |
| Owner `settings`, or owner `snapshot` and `model_roles` with ChatGPT beside Claude | A provider status check may advance pending sign-in. It does not grant model or business-action approval. | [Plan control](../apps/cloudflare/host/Settings.ts) and [configuration](#configure-a-plan) |

## Object topology

[`Host.ts`](../apps/cloudflare/host/Host.ts) selects object keys. Only
the [Worker](../apps/cloudflare/host/Worker.ts) accepts public application
traffic. The arrows below represent calls within the hosted application.
Private RPCs stay behind the Worker. Each box with an object name denotes a
class of instances. The key table below shows which calls
share storage. The diagram omits callbacks for readability.

```mermaid
flowchart TD
    Access["Member via Access"] --> W["Worker: client and API"]
    W -->|"Commands"| O["OrganizationObject"]
    W -->|"Lookup and wake"| D["DirectoryObject"]
    W -->|"Admitted binding"| S["SessionObject"]
    D -->|"Reserve or settle"| O
    D -->|"Task handoff"| S
    S -->|"Guard and tool RPC"| O
    O --> R["Rust Team API and scoped SQL"]
    S --> N["Nanocode WASM and session state"]
    N --> V["Plan vault and transport"]
    S -.->|"Scoped history"| T["Target session"]
    S -.->|"Eligible task only"| H["Remote hand via Worker"]
```

| Object key | Durable responsibility |
| --- | --- |
| `ORGANIZATIONS` by organization | Membership, scoped stores, shared knowledge, immutable bindings, task reservations and the organization wake index. Sharing an object grants no cross-member access. |
| `DIRECTORY` by organization | Owner lookup and task alarm delivery. The [directory](../apps/cloudflare/host/DirectoryObject.ts) requests a Rust scheduling decision before contacting a session. |
| `DIRECTORY` by `attention/organization` or `learning/organization/principal` | Separate instances for source sweeps and one-time connection learning. Their consent and checkpoints are independent of foreground chat. |
| `DIRECTORY` by `decision/organization` | Runs [tool-free decisions](../apps/cloudflare/host/Decision.ts) separately from chat and task scheduling. |
| `DIRECTORY` by `standing/organization/principal/assignment` | One [recurring assignment](SCHEDULING.md#standing-assignments) with an independent wake and run identity. |
| `DIRECTORY` by `machine/organization` or `github/organization` | Separate machine lifecycle and per-member push connections. A machine assignment does not select a GitHub identity. |
| `SESSIONS` by organization and session | [Session runtime](../apps/cloudflare/host/SessionObject.ts) for a private thread, space turn or task. Native gates, intake, receipts, eligible review and [one physical alarm](REVIEW.md#one-alarm-per-private-session). An authorized history query reads the target's own log. |
| `PLANS` for the organization or `chatgpt/organization/owner` | The [SDK vault](../apps/cloudflare/host/Model.ts) seals the host plan and the owner's private ChatGPT connection separately. No model credential belongs in an organization tool result. |

On [storage upgrade](ADAPTERS.md#storage-upgrades), a session updates its
stored binding and pending task identities together before admitting work.
The first wake of a former assignment forwards its alarm to the member’s
current assignment object. An existing schedule or pause takes precedence.
Rust still checks the approved assignment and due time before a run.

A transaction protects one object's storage. Across objects, reconcile by
the original request, revision and receipt. A missing reply cannot prove a
write failed. Keep [task settlement](SCHEDULING.md#hosted-execution) separate from
[publication recovery](REVIEW.md#hosted-proposal-review-api) and [writer readback](ACTIONS.md).

## Ownership

| Component | Implementation |
| --- | --- |
| Shared organization state | One organization Durable Object, using nanocode-ts `Sql.create` |
| Memory, source, learning, actions, tasks | Existing Rust `Brain` and scoped stores |
| Turn context and completion decisions | Rust `HarnessPolicy` through nanocode `LoopGuard` on every enabled backend |
| Organization tool checks | Shared `HarnessPolicy::before`, followed by existing Rust tools |
| Lifecycle ordering, failure decisions, durable receipts and interrupted-hook recovery | Nanocode Rust SDK |
| Native session, inference and hand transport | Nanocode Rust SDK |
| Callback marshaling and Cloudflare host I/O | Thin nanocode-ts bindings |

The TypeScript layer supplies synchronous SQL, the host clock and randomness.
[`Engine.bind`](../apps/cloudflare/src/Engine.ts) pairs one Rust endpoint with
nanocode-ts `Sql.create` and runs each command inside a storage transaction.
A failed command discards its WASM instance. Changing host limits refreshes both
organization and Team bindings. Private session and organization storage stay
separate. The [Rust bridge](../apps/cloudflare/bridge/src/wasm.rs) decodes each
typed command and refuses unexpected suspension without replaying the operation.

Lifecycle callback failures reach Rust unchanged. The SDK blocks failed
`UserPromptSubmit`, `PreCompact`, `Stop` and `SubagentStop` hooks. Observational
events retain diagnostics without blocking. A persisted intent without an outcome
reports uncertainty and does not repeat the callback. Completed receipts replay
without calling the host again. Application-specific memory, authorization and task
decisions remain in `HarnessPolicy` and the Rust organizational brain. These effectful lifecycle
receipts are separate from read-only loop guards, which may recheck current policy.

## Build and verify

First acquire dependencies explicitly:

```sh
scripts/bootstrap
scripts/bootstrap-cloudflare
```

Both SDK sources are tracked under `vendor/`. Bootstrap acquires locked
dependencies without replacing source. Use the [subtree update workflow](SDK.md#updating-upstream)
for upstream merges. This is a source build, not an upstream release claim.

Then build and check without dependency downloads:

```sh
SHIPPY_REMOTE_BUILD=0 scripts/check
SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

Use Node 26 for the host. The cloud check requires the repository Rust toolchain, the WASM target and
permission to open a loopback socket. It uses pinned workerd and local disk SQL.
No account token, model credential or Cloudflare resource is used. Its workerd
configuration contains no outbound network service. Generated bundles, logs and
databases stay under ignored `output/`.

Bootstrap installs the pinned wrapper's locked dependencies and links the local
package through the host's npm lockfile. `build-cloudflare` checks that link,
runs the SDK's own `build:ts`, then builds application WASM and the SDK's `front`
agent WASM with Antigravity and Pi enabled. The host imports package exports.
The [boundary check](../apps/cloudflare/checks/boundaries.mjs) verifies the package location and catches deep imports and
direct inbox driving in the application. The agent
build reads `vendor/nanocode` directly. Native and WASM builds share one Rust tree. The wrapper's
`sdk-revision.json` must match the imported baseline in `nanocode.rev`.
`scripts/verify-cloudflare-sdk` checks ancestry, metadata and actual source tree IDs.
Tracked local SDK edits are supported; stage new files before building.
Both builds are locked and offline.
The application applies stricter indexed-access and optional-property checks against
compiled dependency declarations. This is a focused source build, not a full
nanocode-ts release build. Generated agent WASM lives in `output/cloudflare-sdk/agent.wasm`.

A host can instead supply the agent module built by nanocode-ts:

```sh
NANOCODE_AGENT_WASM=/path/to/verified/nanocode_wasm.wasm SHIPPY_REMOTE_BUILD=0 scripts/check-cloudflare
```

This explicit artifact input preserves the application's compiler wrapper and avoids
rebuilding the SDK inside a host workspace. The artifact must come from the exact
imported revisions and actual working SDK trees, including local edits.
The inference checks reject an old module without the callback ABI. An adjacent `artifact.json` must record `nanocode_ts`, `nanocode_ts_tree`, `sdk`, `sdk_tree`,
`sha256` and `bytes`. The verifier checks both revisions and the artifact bytes
and both source trees before compiling or running checks. A receipt establishes
local provenance, not a signed release.
If the source build fails, preserve the compiler wrapper and inspect the
toolchain and build logs. For a supplied module, use a source path outside
`output/cloudflare-sdk/agent.wasm`. The build copies it to that destination
after verifying the adjacent receipt. An artifact check cannot establish
that the full wrapper release builds from source.

## Organizational handoff

After the Worker build, run
`(cd apps/cloudflare && node checks/host.ts --decision --handoff)`.
The [scenario](../apps/cloudflare/checks/handoff.ts) uses local workerd,
two synthetic members and the same SQL state across process restarts.
It also runs with `scripts/check-cloudflare`.

1. Correct an active request, inspect the schedule, isolate a calculation
   and delegate two excerpt checks. Require the correction in model input,
   two distinct private completions, the corrected draft and no early run.
2. Confirm the schedule through owner controls. Pass the reviewed copy to
   the [native writer fixture](../crates/remorse/examples/reviewed_delivery.rs).
   It tests refusal before approval, verifies the exact ticket and simulates
   one acceptance. A fixture-only bridge checks and imports that receipt into
   the originating draft. No production writer or external account is involved.
3. Verify readback, restart, reject a wrong reply and submit duplicate exact
   observations concurrently. Require one automatic reply update. Pause the
   schedule, restart and verify that it remains paused.
4. Extract the corrected method, refuse a bad rehearsal, approve a fresh
   result and transfer only the reviewed packet. Have another member review
   and apply it to unseen inputs. Check stale access, cancellation, delayed
   evidence, a lost child and an attempted tool call during automatic delivery.

This is the scripted recovery check. The [behavioral acceptance gate](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#organizational-handoff-gate)
counts model errors and human interventions separately.

## Release decision check

After [building the Worker](#build-and-verify), run one complete scenario
from the repository root. The full `scripts/check-cloudflare` gate includes it.

```sh
(cd apps/cloudflare && node checks/host.ts --decision)
```

The [host fixture](../apps/cloudflare/checks/host.ts) starts an isolated
local workerd, signs synthetic Access identities and simulates the provider
and source transports. The [driver](../apps/cloudflare/checks/decision.ts)
uses the Worker's normal `POST /api` commands for business operations.
The fixture's separate inspection endpoint checks for selected markers
in model requests. Positive controls confirm the intended text reached
the scripted transport. No inspection route ships in the host Worker.

| Actor | Inputs and authority | Observable result |
| --- | --- | --- |
| Leadership | Reviewed account, release procedure, own private sessions, organization write access | Existing brief and draft revised. Conflicting proposals remain private through inspection and edit. |
| Operations | Explicit organization write access | Concurrent correction adds a rollback requirement. A stale approval cannot erase it. |
| Engineering | Organization read access, owns a release space | An old thread and a new session retrieve the approved note. A member shares a separate checklist. |
| Legal | Contributor to the release space | Can update the checklist. Cannot read engineering's private artifact or the customer draft. |
| Accounts | Viewer of that space | Reads the checklist, cannot change it. Uses a reviewed excerpt and current organization memory in a private thread. The customer message stays pending. |

Eight process stops test recovery on the same local disk. Three separate
initial work from revision, a saved edit from approval and the legal update
from the customer draft. Two cover a [source correction](REVIEW.md#source-corrections)
before approval and recovery of the saved receipt afterward. Three exercise a separate task across
[writer readback](#verified-writer-results), an armed reply watch and replay
of the same receipt after settlement.
Neither release draft executes. Checks include a changed issue, denied
refresh, repeated approval, stale edits and membership withdrawal. See the
[full sequence and limits](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#first-acceptance-case).

This route exercises private sessions and explicit human contributions.
The [scripted provider](../apps/cloudflare/checks/decision-provider.ts)
controls inference decisions. The test does not run an agent in a space,
send a message, simulate an elapsed week or measure real-model quality.

## Local evaluation transport

Both evaluation modes start the actual private session and organization
objects in local workerd. Neither mode deploys the Worker. The default mode
uses scripted responses. In [live Codex mode](EVALUATION.md#live-codex-comparison)
the local test driver claims a pending model request once, after the host
rechecks authority, and returns the response to the same request ID. Login
material stays in Node. This test transport is absent from production routes.
It does not qualify Access, the production relay, PlanVault or deployment.

The interruption cases buffer a metered provider response, expose its first
text fragment, then kill workerd and reopen the same private storage. The
model has already generated the rest of that response. This measures local
receipt recovery and replay prevention, with the full generation counted.

## Host Worker

One Worker serves one organization. The deployment entry point and Durable
Object class names are stable.

| Module | Responsibility |
| --- | --- |
| [Worker.ts](../apps/cloudflare/host/Worker.ts) | Verify Access identity, enforce HTTP boundaries and route commands |
| [Host.ts](../apps/cloudflare/host/Host.ts) | Select object names, host limits and owner scope |
| [DirectoryObject.ts](../apps/cloudflare/host/DirectoryObject.ts) | Coordinate [separately keyed objects](#object-topology) for identity, alarms, model roles, decisions, learning, machines and push grants |
| [SessionObject.ts](../apps/cloudflare/host/SessionObject.ts) | Bind one session, run chat or task turns, coordinate watches and review, deliver alarms and acknowledge exact requests |
| [Organization.ts](../apps/cloudflare/src/Organization.ts) | Bind the Rust organization and Team endpoints to the organization's SQL store |

- **Sign-in:** Cloudflare Access protects the hostname. The Worker verifies the Access
  token (signature, issuer, audience, expiry) for pages, API requests, images
  and account setup. The machine and Git routes under `/hand/` use their
  [own grants](MACHINES.md#development-machine) and bypass Access. It has
  no `workers.dev` URL. The Access application must exist first.
- **Members:** the configured owner email becomes the owner on first sign-in. `members`
  in the settings maps other emails to a principal ID. The Worker admits each new member
  with read access to organization memory. A member that the owner revoked
  stays revoked. Every other email is refused.
- **Teammate sign-ins:** owner-only `teammate_sign_ins` lists each configured
  teammate with the first and last UTC day a request of theirs passed Access, and
  the day recording began. `null` means no visit since then; earlier visits are
  unknown. Configured is not the same as allowed by Access, and seen is not online.
  The directory keeps only those days, never pages, operations, times or devices.
  The owner opens it from the people button in the chat client's rail.
- **Personal settings:** any member sets their own display name with the shared
  server's `profile_set`; see [Display names](SPACES.md#display-names). The
  Worker adds the member's Access email to `snapshot.member`, and the chat
  client's Settings dialog shows it with a sign-out link to Access's logout path.
- **Controls:** authenticated JSON POST `/api` runs the existing Rust handler
  through `Organization.team()`.
- **Chat client:** the build bundles the `apps/ui` files (`host/ui.mjs`). After
  Access sign-in, GET `/` and each file name return them with `no-store` and a
  same-origin content policy. The page carries the edge-session marker, so it
  holds no token. Thread and Space links such as `/?thread=ID`, `/?space=ID` and `/?view=spaces` return
  the same page, which opens only what the member's own lists hold
  ([client links](CLIENT.md#preview-the-chat-ui)). Other pages and old
  model-form routes return 404.
- **Conversations:** a conversation session runs in its own session object, with the binding
  that the server registered.
- **Images:** `conversation_send` and `space_send` take up to four PNG, JPEG,
  GIF or WebP data URLs of at most 256 KB each (`Host.imagePolicy`). The chat
  client shrinks larger pictures before it sends them. The Worker takes the type
  from the bytes and stores each image in the thread's session object, or for a
  space in one object named for the space. Reads add the image IDs to each turn or
  message as `images`. GET `/images/chat/<session>/<id>` and
  `/images/space/<space>/<id>` return an image to a member who can read that chat.
  Every other request returns 404. A message needs text, images or both. A
  private turn passes its images to the model as image input. Private message
  admission and attachment storage share a transaction. Retrying a request
  requires the same images in the same order, even when there were none.
  A rejected turn cannot leave new readable images behind. A space reply
  takes up to four pending images, newest batch first and in message order
  within a batch. Only the selected positions are marked on admission.
  Earlier images stay pending for a later reply, including repeated images.
  Admission alone does not prove the provider received them.
  Deleting the Thread or Space erases its images.
- **Tasks** — the directory routes a single owner alarm to Rust
  [task scheduling](SCHEDULING.md#hosted-execution). The organization stores
  reservations and nanocode wake deadlines. The private session executes the
  exact inbox request. The turn budget is ten minutes from reservation.
  After twenty minutes an unconfirmed reservation can only settle. The directory
  retains no new copy of the prompt. Legacy settlement records drain through
  the same exact-request acknowledgment.
- **Memory review** starts with default limits at each private thread's first message. The authenticated
  `memory_review` operation controls review through the shared session alarm.
  Publishing a saved copy still requires explicit approval.
- **Model** — the owner manages the organization's connections and chooses the
  model for each role. The SDK vault seals credentials. Each private discussion
  keeps its [configured model](#adaptive-model-routing).
  Other library backends need their own qualified host transport.

### Configure a plan

Run `scripts/bootstrap-cloudflare` to install the vendored SDK's locked dependencies
before building.
Use Node 26 for the host. From the repository root, build both WASM modules and
prepare a private deployment file.

```sh
SHIPPY_REMOTE_BUILD=0 scripts/build-cloudflare
SHIPPY_REMOTE_BUILD=0 cargo build --release --locked --offline -p remorse-cloudflare \
  --config 'profile.release.build-override.strip=false' --target wasm32-unknown-unknown
cd apps/cloudflare
cp host/deploy.example.json host/deploy.local.json
```

The build override preserves host build tools and procedural macros on macOS.
The release WASM still uses the workspace's symbol stripping policy.

Set the Access, membership and organization fields for the deployment. For Claude,
keep `modelProvider` as `claude` and select an enabled Claude model. For OpenAI,
use these fields with an enabled GPT model and a trusted relay origin.

```json
{
  "modelProvider": "codex",
  "model": "gpt-6.2-astra",
  "relayUrl": "https://relay.example.com"
}
```

The name shown is a fixture example. The SDK checks plan family at setup.
Only the provider can confirm account entitlement. The relay handles credentials
and private model traffic, so run the SDK's `nanocode-ts/plans/relay` on a host
you control behind HTTPS. The pinned checkout includes `relay.Dockerfile` and
`src/plans/relay/main.ts`. Use its default upstream. Set the same random
`RELAY_SECRET` on the relay and in ignored `host/.secrets.json` alongside a
different `PLAN_SECRET`. Use independent random values of at least 32 printable
ASCII characters without spaces. Preserve an existing vault key. Keep secrets
out of `deploy.local.json`. A ChatGPT plan without a relay, a non-HTTPS origin, a mismatched
plan family or a stale agent receipt blocks packaging.

### Connect OpenAI beside Claude

For the owner's personal ChatGPT plan, keep `modelProvider` set to `claude`
and add `"chatgptRelay": true` to the runner's `apps/cloudflare/host/deploy.local.json`.
Omit `relayUrl`. The runner needs Docker with Linux amd64 build support, the `cf`
CLI with Containers support and permission to publish Cloudflare Containers.
The next release builds the SDK relay and binds one private container to the
Worker. It derives its own secret from the existing `PLAN_SECRET`. No API key,
new Worker secret or public relay hostname is needed. Container usage can incur charges.

Open **Model → Connect ChatGPT**, copy the device code and choose **Open ChatGPT**.
Approve the code on OpenAI's site. Back in **Model**, pick a GPT model for **Chat**.
Only the owner's new private Threads and Space replies use that selection.
Other members keep the shared model. The personal connection does not run Decision,
Hand or automatic private review. Existing sessions never switch between the
personal plan and an API key. Start a new Thread when changing connection type.

Without a relay, the owner opens **Model**,
enters an OpenAI API key and picks a GPT model for **Chat**. No new Worker
secret is required. The host checks the key against `api.openai.com/v1/models`,
seals it with the existing `PLAN_SECRET` and stores it in the directory. It
never returns the key and sends it only to `api.openai.com`.

Hosts already using an external relay retain their existing `relayUrl` and
`RELAY_SECRET` configuration and host-wide roles. Do not combine these settings
with `chatgptRelay`. The relay carries inference requests because chatgpt.com
refuses direct requests from Workers.

The Chat model applies to new private Threads and the next Space reply. Existing
private Threads keep their model. Disconnecting removes GPT from the choices
without changing saved roles or sending their work to another provider.

### Check the connection

With the `cf` CLI 1.0 or later installed, `node host/deploy.mjs --dry-run` checks the bundle
without upload. Omitting `--dry-run` deploys it. The script creates a local
secrets file with a vault key if absent. It never invents a shared relay secret.

Use authenticated, same-origin JSON POST `/api` as the owner. Commands default
to the configured plan. For OpenAI beside Claude include `"provider":"codex"`
in each command. For API key sign-in include `key` only on `settings_sign_in`.

1. Send `{"op":"settings_sign_in"}`. With ChatGPT, visit `sign_in.verification_url`
   and enter `sign_in.user_code` there. With Claude, visit `sign_in.authorization_url`
   and submit `{"op":"settings_complete","code":"code#state"}` to the host.
2. Send `{"op":"settings"}` to check the selected plan. For a pending device login
   wait `sign_in.poll_after_ms` between calls. The SDK polls and completes the
   exchange. Codex refuses manual code submission. Treat the device code as
   sensitive. Responses use `no-store` and exclude tokens and account identifiers.
   Unavailable or uncertain state returns `signed_in: null`.
3. Send `{"op":"settings_sign_out"}` to disconnect the selected provider.
   Clients cannot choose a relay or supply a provider outside the host configuration.

Chat and review adapters pass a current-authority callback to the host dispatch.
API key requests check it immediately before sending to OpenAI Responses.
For subscriptions the host uses the SDK's `Egress.send` option `beforeDispatch`.
The SDK invokes it after credential injection and before physical egress,
reusing Rust's execution and task checks. It sends at most once per
already-reserved native dispatch. The SDK's internal 401 refresh retry is explicitly
refused before another network call; a new native dispatch must reserve its own budget.
There is no cached-injection fast path, provider substitution or uncounted retry.

The Codex configuration uses Rust HTTPS Responses with full input history and
`store: false`. Each request goes through the same pre-send checks. Full history
does not resubmit a previous turn or retry its effects.

`npm run check:host` runs the Worker in local workerd. Claude status cases use a
fixture vault. Codex uses the SDK's sealed PlanVault and relay client with synthetic
device authorization and provider responses. The native turn reads reviewed
organization memory and carries it into a follow-up. The host rejects foreign
session access and deduplicates redelivery. The same Codex fixture delegates a
task, answers a durable question, resumes that session for a timed follow-up,
rejects a peer's acceptance and verifies the owner's acceptance. It also checks
that draining a task acknowledgment preserves a private review deadline.

The separate mocked
`host-tasks.mjs` contract checks lost/denied settlement, exact handoff, sent restart,
acknowledgments and withdrawal without replay. It does not run task inference.
No real Access, plan, provider-backed task turn or deployed service is established.

## Hosted conversation API

`Chat.create` belongs to one **private session Durable Object**, alongside its native
nanocode gate store. `Api.create` supplies authenticated JSON
read/send/stop HTTP transport, not static assets or a browser application. Neither adapter belongs in the shared organization object.
The Rust `bridge/src/chat.rs` contract reuses `ConversationLog`, `SessionRegistry`
and nanocode's native gate store. The SDK owns native inbox execution. Rust owns
memory policy, task admission and approval. A foreground turn's tool list and
tool calls carry its admitted message so the agent can [maintain notes](ORGANIZATION-MEMORY.md#remember-requests)
within the conversation’s audience. A background Space memory turn gets
only search, read and learning tools. Its output stays out of the conversation.

### Branch at an earlier answer

To try another approach from a previous answer, finish the active turn and
read the latest conversation revision. Choose the request ID that produced
the answer and a fresh canonical UUIDv7 for the destination.

```json
{"op":"conversation_branch","session":"<parent>","command":{"destination":"<fresh-uuidv7>","request":"first","revision":8}}
```

Check the returned `branch.transcript`, role, current catalog and preferences.
Repeat the command with `digest` inside `command` to create the branch.
Send its first new request with no predecessor. A changed conversation,
context or destination invalidates the reviewed digest. Repeat the exact
creation request to recover a lost acknowledgement while the inputs are
current. If installation in the private object fails, the child cannot start
empty. A changed source needs fresh review and a fresh destination.

The host obtains the cut from the idle source session. Rust preserves
completed text turns in order, including corrections confirmed in model
input. The last selected entry must have a substantive assistant answer.
The cut excludes later messages, tools, pending work, credentials, approval
state and files. It refuses images in the prefix, interrupted or waiting
turns, generated turns, uncertain corrections, clean-recovery sources and
oversized evidence. Pi lacks the inherited transcript path. The provider
receives the historical roles through nanocode. There is no resubmission
of the original prompts or cloning of hidden provider state.

The organization registry holds the cut's source, revision, request and
digests. The destination session holds the private transcript. Its own
conversation log starts empty. Branches also block cross-session history
lookup so the parent’s later text cannot return through that tool.
Ordinary current memory and separately authorized tools still apply.
For an oversized request, use [clean continuation](LOCAL.md#clean-continuation-after-an-oversized-request).

### Correct a running conversation

Use the running request as `after` on the authenticated Worker.
Each private message has its own request ID. Use a fresh UUID. The host
reserves generated IDs for task, machine, action and SDK completion events.

| Intent | Command | What happens |
| --- | --- | --- |
| Save a draft | [Queue `enqueue`](LOCAL.md#queued-private-messages) | Stays outside the model until explicit promotion. |
| Send after this turn | `conversation_queue` with `send_next` | Admits a new turn on successful settlement. Multiple instructions keep their order. |
| Use a saved correction now | `conversation_promote_now` | Moves exact queued text into the active turn's correction receipts. |
| Correct this turn | `conversation_steer` | Offers the correction to the active nanocode request at the next available model boundary. |

```json
{"op":"conversation_queue","session":"session-id","command":{"op":"send_next","revision":0,"request":"next","after":"running","prompt":"Summarize the unresolved decisions."}}
```

```json
{"op":"conversation_steer","session":"session-id","request":"correction","after":"running","prompt":"Use the last closed period."}
```

To move saved text into its original running turn, supply the queued
request ID and current queue revision. Omit the text. This consumes the
queue entry and records the correction in one transaction. Retry the same
command to read its receipt. Check the status before acting on the result.
A retained or uncertain correction never resubmits itself.

```json
{"op":"conversation_promote_now","session":"session-id","request":"next","after":"running","revision":1}
```

For `enqueue` or `send_next`, you can include `images` beside `command`
using the same data URLs and limits as a direct send. For an image-only
message, use an empty prompt. The private queue lists ordered image IDs.
The session stages bytes separately until the message is deleted or
admitted as a new turn. A restart preserves both. A missing image or
changed limit blocks admission without consuming the item. Images cannot
steer a running turn. Use normal promotion or send next.

Read the queue revision before changing it. A successful promotion consumes
that queue entry and appends its turn in one SQL transaction. A stop, error
or host interruption leaves pending text available for inspection. Review
the interrupted turn before explicitly acknowledging and promoting anything.
A queued human response can answer a wait. An automatic result cannot.

Read `turn.corrections` or repeat the same steering request to check its receipt.
Reusing its ID with different content or a different parent fails. One
unresolved correction is allowed at a time. Existing request and page limits
still apply. A correction cannot undo a dispatch or approve a revised draft.

| Receipt | Evidence |
| --- | --- |
| `retained` | The host kept the correction privately. The current execution could not take it. |
| `uncertain` | The host recorded the offer and has no conclusive SDK outcome. |
| `accepted` | Nanocode accepted the correction. The provider request is unconfirmed. |
| `model_input` | The complete, uniquely marked correction appeared in a recognized user input on a successful provider request. This cannot prove compliance. |

After a host restart, an `accepted` or `uncertain` correction interrupts the turn.
Inspect the partial reply and the correction before deciding how to continue.
A confirmed `model_input` allows resuming the same native request. The host
cannot start over from the original prompt alone after dispatching a correction.
A `retained` correction stays private and does not block recovery.

No receipt triggers a retry as a new instruction. After explicit acknowledgment
of an interrupted turn, the SDK can cancel a remaining queued correction only
when the parent receipt identifies it exactly and cancellation confirms removal.
Other pending work still requires review. For a successful example, use
[procedure learning](CATALOG.md#learn-from-a-private-conversation) to generalize
the corrected method.

### Isolated analysis and background research

A private foreground conversation offers three tools for selected text.
`analyze_excerpt` waits for one answer. `delegate_research` returns a child
ID after budget admission. `cancel_research` discards a pending result by ID.
Cancellation cannot recall a dispatched request. Supply `question` and
`excerpt`. Optional `fields` require an exact object of string values. Missing,
extra or malformed fields fail visibly. No attachment handles are accepted.

The child gets the source wording alongside the question. Its instructions
ask it to preserve relevant names, labels, quantities and qualifications
even if the question paraphrases them, and to separate what the source says
from independent verification. These are [model instructions](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#organizational-handoff-gate).
Rust validates the output shape and budget. It does not certify factual
accuracy or retain an extra copy of the excerpt for matching.

[Rust](../apps/cloudflare/bridge/src/chat/research.rs) binds each child to
the session, parent request, tool call, owning process and deadline.
[FirstPass](../apps/cloudflare/src/FirstPass.ts) starts a fresh nanocode
session on the configured turn model with one dispatch charged to the parent.
Only the submitted text and contract enter that call. There is no inherited
history, search, hand, connector or approval authority. The parent chooses
the excerpt, so sensitive details included in that text reach the model.

The session alarm drains explicit member input, pending action updates and
then eligible background results. A child that lost its process before
recording a result is reported as interrupted. Settled evidence survives
restart. The host never repeats a lost dispatch. A generated
`org-research-` turn cannot call tools or supply human instructions. The
provider may still see prior tool definitions in a resumed session. Execution
checks remain mandatory. These are single-request excerpt checks, with no
autonomous ability to gather new evidence from an account.

### Automatic status updates

An ordinary private thread can also [wait for a reply or its deadline](ACTIONS.md#private-conversation-reply-watches)
through the same delivery path. A trusted host adapter must attest a match.

A trusted [verified action readback](ACTIONS.md#private-action-updates) can
resume the originating private session. The existing session alarm coordinates
pending chat work, task recovery and review. On settlement the Rust controller
selects an explicit next message before a status update. One request can carry
several eligible results. Additional pages stay pending. Normal permission,
session, model and budget checks apply. A generated status turn gets no hand,
cells or host tools. It cannot dispatch a follow-up. Task waits and spaces keep
their own paths.

Archiving a private thread blocks new automatic queue, result and machine
wakes at admission. Already admitted work can settle. Pending messages
remain visible to their owner. Reopening alone leaves the queue intact.
Explicitly promote the first saved input to resume the chain.

The session rereads the canonical outstanding revisions. Delivery requires the
complete block in a successful provider request. An idle duplicate readback can
repair a missed host notification without replaying a delivered revision. The
organization commit and session notification cross two objects. If the call
fails between them, redeliver the identical trusted receipt. If admission is
blocked, `host.continuation` reports `review_required`. Inspect the queue,
turn state and permissions. The host retains the work without repeated alarm
attempts. An interruption requires human recovery.

### Adaptive model routing

The Worker uses the discussion model assigned at session creation.
There is no automatic model-selection call. Changing the chat role applies
to new sessions. The decision role still handles separate work such as
choosing whether to reply in a space. It cannot switch the chat model.
The deployment script warns about obsolete `modelRouting` settings and
omits them. The Worker ignores an old `MODEL_ROUTING` binding.

For an older session that allowed per-turn changes, Rust returns to the
configured model at the next settled turn through nanocode's native resume
API. A session that pinned its opening model keeps that model, even when it
was the alternate. Acknowledged interruption recovery still checks the
restored model before submitting new work. The receipt for a previously
routed chat records `configured_model` and `charged: false`. For a previous
selector with reasoning settings, `thinking` resets to nanocode's default
for the model actually restored, including on recovery. An existing
hand restriction or model conflict still requires a reviewed replacement.
The [restart checks](../apps/cloudflare/checks/routing.ts) and
[model transition checks](../apps/cloudflare/checks/escalation.ts) verify
one executor request, preserved history and the pending draft on both plans.

#### Isolated classification experiment

The [B23 handoff](IDEAS.md#model-classification) links to the evaluation and
rollout decision. Only the test fixture passes a routing configuration to
`Chat.create`. The deployed host passes
`routing: 'configured'`, and clients cannot choose a model, routing policy or
reasoning setting per turn.

- **Eligibility.** [Rust](../crates/core/harness/src/routing.rs) scans the prompt
  and up to 23 prior entries. It skips classification for slash commands,
  attachments and images, tasks, spaces, catalog pins, hands, recovery, a recent
  failed tool call, unsafe or incomplete context and turns with one request left.
- **Selector.** An eligible turn makes one isolated request to the alternate model
  with no tools, memory or authority, the Rust classifier instructions as system
  prompt and the current request plus up to seven earlier entries (no tool bodies).
  It shares the turn's request, byte and deadline budget. Only a valid
  `{"difficulty":"easy"}` selects the light setting; anything else keeps the base.
- **Per turn.** With `per_turn: true` each eligible turn starts from the base and
  nanocode switches executors only between settled turns, keeping the session,
  message roles, tool results and pending approvals. Omitting it pins the opening model.
- **Recovery.** After an interruption, acknowledge the request explicitly; recovery
  skips classification and never replays the old request.
- **Readback.** `host.routing` on the latest turn records the model, reason, request
  ID, whether the selector was charged and `previous_model`. The
  [routing history](../apps/cloudflare/bridge/src/chat/routing/history.rs) stores
  tool names and flags only, never transcript text.

Checks: [routing](../apps/cloudflare/checks/routing.ts) and
[switching](../apps/cloudflare/checks/escalation.ts). Results:
[routing under uncertainty](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#routing-under-uncertainty).

### Private receipts and waits

For a single request use `{"op":"conversation_receipt","session":"…","request":"…"}`.
The private session adapter calls this `{"op":"receipt","request":"…"}` and
returns the receipt under `conversation`. The server returns it directly.
The receipt identifies the request, current log revision and whether it is
`latest`. Poll only while `poll` is true. Display `state.answer` on completion,
`state.question` on a wait or `state.reason` on interruption. Earlier requests
remain addressable. A historical wait is no longer an open question.
The receipt omits submitted text, partial output and process identity.
The Worker can read it after a host model change. Sending on the old
binding keeps the original model while the plan serves it.

On the local server or host Worker, post
`{"op":"conversation_page","session":"…","window":{"limit":5}}`.
On the private session adapter use `{"op":"page","window":{"limit":5}}`
and read `conversation`. Pass the returned `next` as `window.cursor` until
it is null. The cursor identifies one session, revision and preceding request.
If the log advances, restart paging. Oversized pages fail explicitly. Paging
bounds the response. The underlying SQL conversation still has a total byte budget.

Only final private foreground answers can signal a handoff. A first line of
`[waiting:human]` or `[waiting:browser]` followed by a nonempty question produces
`{"status":"waiting","kind":"human","question":"…"}` or the browser equivalent.
The model run ends. Waiting consumes no active timer, holds no provider call
and schedules no automatic resumption. Earlier waits remain historical receipts.
Only a wait at the end of the log is pending. Stop polling that request on
`waiting` as well as `completed` or `interrupted`. Show the question and retain the handoff kind.
A marker without a question interrupts the turn as a missing final answer.
On the immediate next turn the Rust guard supplies the question as historical
context. It cannot authorize work or certify a result.

Reply with `conversation_send`, a fresh request ID and `after` set to the waiting
request ID. Existing membership, session, model, budget and approval checks still
apply. A reply can redirect the work. It grants no browser access or effect approval.
Interrupted turns still require acknowledgment. Task questions use their own tools.
Upgrade readers before enabling writers that emit `waiting` receipts.

Private and space replies may end with a line holding only `[replies]`, then
one to three replies of at most 80 characters, one per line. The log removes
the block and records `"suggestions":["Push","Keep it local"]` on the
`completed` or `waiting` state. A block with another shape stays in the text.
The app shows suggestions on the latest reply only and sends a pick as a
normal message. Task turns receive no reply guidance.

## Private history

The host Worker installs three history tools in authenticated private foreground
chat. They use the existing conversation route and private session RPC.
They add no public history endpoint, scheduled review access, task access
or space access.

### Find a conversation

When you remember the subject but not the session, call `history_find`
with `{"words":"harbor closing","limit":4}`. Use distinctive terms. The
limit counts sessions scanned per page. Keep the words unchanged and pass
`next` as `after` until null. Check `incomplete` even if there are no matches.

The [Rust search](../crates/runtime/harness/src/history/remote/find.rs)
reads the authorized private thread on its owning object. It skips
the caller, archived chats, generated turns and unsettled work. It covers
completed human prompts, confirmed corrections and assistant answers.
Each chat contributes at most 5,000 UTF-16 units, newest messages first.
`limited` marks sessions beyond that window and sessions with no available conversation yet. Inherited branch prefixes
do not enter the search. Branches cannot search other chats.

Every term must match. Ranking favors exact words and the latest visible
message preview (up to 150 UTF-16 units). Prefix and one-edit matches on
eligible terms are separate from the fallback where every term must occur
literally. A typo cannot combine with an interior substring to create a hit. Scores order one page
at a time. Each candidate gives a session, revision, originating request,
turn time, role and one short excerpt. The excerpt is a lead. Verify the
decision and check for a later change. The directory stores no search index
of transcript content. The caller can retain returned excerpts.

On the Worker, pass the candidate's session and revision to `history_query`
with a gate page. If the transcript advanced or the chat was archived,
search again. An explicit ID lookup without a revision retains the existing
historical review behavior. On a local private turn, use the native log
query tool to verify the session. Empty results cannot establish absence.

### Read a known session

1. Call `history_sessions` with `{"limit":1}`. Pass the returned `next` object
   as `after` until `next` is null. IDs are in ascending order, including the
   caller when eligible. Restart discovery after a directory change. A cursor
   belongs to one caller and directory revision. New sessions with earlier IDs
   require a new listing.
2. Pick an exact ID. For a short log, call `history_query` with
   `{"session":"earlier","query":{"sql":"SELECT prompt, response FROM nanocode_log_turns ORDER BY seq"}}`.
   Inspect the SDK truncation indicator and any `compacted_before` marker.
3. For longer logs use `{"session":"earlier","page":{"after":0,"gates":4}}`.
   Supply just one of `query` and `page`. Continue with `through` as `after`
   until it reaches `available`. Check `entries` for omitted input, and inspect
   `compacted_before` and `ends_at_turn_boundary` before drawing conclusions.
   Reduce the window on byte refusal. A single oversized gate can remain unreadable.

The registry indexes binding metadata when a session is registered or prepared.
For older registries, each discovery call indexes at most one row- and byte-bounded
batch. Repeat the same request on `incomplete`. An empty list during that migration
says nothing about prior conversations. The Worker requires the target's persisted
host setup and matching chat binding and provider. It never adopts an unbound log.

For a custom host, supply `history` to `Session.connect` to advertise `history_find`,
`history_sessions` and `history_query`. Without it, these tools and their instructions stay absent.
The manifest and query schema come from Rust, including nanocode's `log_query` arguments.

```ts
const localHistory = History.create({
  module: organizationModule, storage: ctx.storage, organization: stub,
  limits, sqlValueBytes,
})
const connection = await Session.connect({
  organization: stub, scope, session, provider, model,
  history: {
    bind: localHistory.bind,
    read: async ({ target_session, read }, signal) => {
      signal.throwIfAborted()
      const result = await privateSession(target_session).readHistory(read)
      signal.throwIfAborted()
      return result
    },
  },
})
```

For a chat-backed store, set `chat: true` on `History.create` to enable gate
pages using the persisted provider. A raw gate store supports SQL only.
The target object's private `readHistory(read)` delegates to its own
`History.create(...).read(read)`. `privateSession` is trusted organization-qualified
routing, not a model-controlled URL or HTTP endpoint. Bind each private object to
one immutable registered session before opening its nanocode runtime. Legacy objects
need an explicitly authorized binding migration before retrieval; no scanning adopts
unknown transcripts automatically.

1. Rust checks the native caller/root and current membership, then selects the exact registered target.
2. The target must match organization, member, read account and session
   class. Prepared conversations cannot read registration-only task sessions.
3. The target Rust reader verifies its locally persisted binding, preventing misrouting.
4. Private RPC rechecks the organization revision before reading the target's gate log.
5. Rust uses `SqlGates::sole`, `GateLogIndex` and `LogQueryTools`, with only that target visible.
6. The reader revalidates after reading. The caller revalidates again before returning model-visible text.

Read plans are private RPC data, not signed bearer credentials or public authorization
proofs. Keep prepare/validate/read endpoints behind trusted service bindings. The
organization receives query intent and bindings, not result text. Recalled text can
be retained in the caller's private native transcript as its tool result.
It does not become a source, candidate, memory, approval or task answer automatically.

The reader uses the existing native SQL gate format. It creates only its local binding
row and performs the SDK's normal schema initialization when opening the gate store.
Model SQL passes through nanocode's read-only projection, never directly to SQLite.
A missing native log is an error, not an empty successful search.

The host Worker allows up to 50 session IDs, SQL result rows or gates per
request. Discovery reads an indexed page plus one ID for continuation. SQL
requires the entire retained log to fit the gate budget even with `LIMIT 1`.
Rust checks the gate range, decoded payload and declared chunk lengths before
the SDK query and rejects a changed tip. Gate pages use the existing role-aware
range export. Separate 2 MiB policies bound cumulative storage values returned
by the gate reader (including rereads) and result bytes. Tool output also has
a token budget. Compaction, retention and projection can omit text.

Storage accounting happens after the SQL driver returns each batch. These limits
do not guarantee peak memory or preempt CPU work. Hosts still need RPC deadlines.
Run `scripts/check` for portable recall checks and `scripts/check-cloudflare` for
the local Worker restart and peer-denial case with synthetic identity and scripted
Codex. The separate management session list remains unpaged.

A directory change invalidates an in-flight plan conservatively. Revocation after
text already reached a provider cannot retract that text. Production provider-egress
authorization, private routing, retention policy and hosted identity remain required.
No read or remote failure automatically retries, and cancellation drops returned text.

## GitHub Issues

The optional source gives **one member** read access to issues
in one repository during private foreground chat. It starts disabled.
The host fixes the route and holds a separate read credential. Neither model
sign-in nor catalog edits can select a different repository or grant access.

**Decide whether tasks may read this account before reviewing the catalog.**
The default is foreground only. To grant read access to explicitly started
tasks too, set `"task_reads":true` inside `githubIssues`, update `configuration`
and inspect the new account label in `github_catalog`. The host and the
reviewed catalog must agree. A task pinned to required issue tools cannot
run without this grant. A changed catalog invalidates old bindings. Use
separate member scopes if tasks should have a different tool set.

The Rust bridge requires an active, reserved event for that task and session.
It rechecks the event and the catalog when releasing results. Task sessions
receive no cross-session history transport. Shared spaces and scheduled
memory reviews receive no issue tools.

1. In the [private deployment file](#configure-a-plan) copied from the
   [example](../apps/cloudflare/host/deploy.example.json), add `githubIssues` with the
   following shape. Use the actual scope, GitHub login, viewer node ID,
   canonical repository name and repository node ID. Assign a stable catalog
   account ID and change `configuration` when routing or access changes.

```json
{
  "githubIssues": {
    "scope": {"organization":"example","principal":"teammate"},
    "account": "product-issues",
    "configuration": "v1",
    "login": "example-reader",
    "viewer_id": "USER_NODE_ID",
    "repository": "example/product",
    "repository_id": "REPOSITORY_NODE_ID"
  }
}
```

2. Set `GITHUB_ISSUES_TOKEN` in the host's ignored `.secrets.json`. Use a
   dedicated credential with read access only to the intended repository
   and issues. Keep the token out of deployment variables, prompts and
   catalog JSON. The corresponding nonsecret Worker variable is
   `GITHUB_ISSUES`, the serialized object above.
3. As that member, call `POST /api` with `{"op":"github_catalog"}` to preview
   the exact account and tool schemas. This checks scope and configuration
   shape. GitHub verifies the actual identity on reads. Inspect
   `{"op":"catalog_read"}` before applying changes. For a first catalog,
   send `catalog_replace` with `expected: null` and the exact preview as
   `catalog`. For an existing catalog, preserve its other
   entries, procedures and selections, maintain sorted IDs and use its
   current revision as `expected`. Review and create a new private session.
4. Ask the agent to verify a decision against the current issue. It can
   call `github_issues_list` with `{"limit":5}`, then `github_issue_read`
   with one exact `detail_inputs` entry. Inspect detail before paging on.
   Use `{"after":"…"}` only with `next` from the latest page in this turn.
   Relist after restart or a changed issue. The [result contract](CATALOG.md#compact-source-results)
   explains gaps, failures and repair.

Omit unused list fields. Explicit nulls, positional arrays and unrecognized
fields fail before transport. Use the returned argument guidance to correct
the call. A permission failure leaves coverage incomplete. Report the gap,
continue with authorized evidence and leave any access change to the member.

The [transport](../apps/cloudflare/host/GitHub.ts) sends only fixed Rust
queries to `https://api.github.com/graphql` with redirects disabled. Tool calls
use the Worker limit of 50 and GitHub's [pagination contract](https://docs.github.com/en/graphql/guides/using-pagination-in-the-graphql-api).
Each read checks the returned viewer and repository. The organization
rechecks membership, directory revision and the catalog before release.
Raw responses stay in the private object during processing. Projected text
can reach the selected provider and persist in the caller's private tool
history. An agent can copy evidence into a work product. Existing memory
publication and action approval rules still apply. This integration has
no issue mutation, comment or automatic retry. A separate, explicitly
scheduled check can read listing metadata.

## Verified writer results

Only a trusted writer integration should call [`Host.actionReadback`](../apps/cloudflare/host/Host.ts)
for the automatic owner. Authenticate the provider and check the live account
in the adapter. Install [`TASK_WRITER_READBACK`](TASKS.md#verified-action-waits)
only for a working integration. Send `action`, accepted `revision`,
`connection_revision` from the observing connection, and `readback` with
`provider_id`, the exact observed `message` and `observed_at_ms`. Never copy
the connection identity from the model or infer it from the pending draft. Rust checks current member access and
verifies the accepted receipt against the observation. The directory schedules
a pass around the durable write and after settlement. A receipt confirms
persistence, never turn completion. Inspect the [task and its outcome](TASKS.md#verified-action-waits).

There is no public readback operation, provider webhook or bundled sender.
The [workerd check](../apps/cloudflare/checks/decision.ts) starts a real task
against a scripted provider, seeds a synthetic accepted record in the test
object, restarts and races matching callbacks. The [portable check](../checks/action-wait-contract.rs)
uses the actual writer review, claim and reconciliation methods.

## Direct reply observations

For a private thread without an attached task, use the
[conversation watch](ACTIONS.md#private-conversation-reply-watches) and
its session-specific host callback.

A trusted adapter can report a reply to the [owner's watch](TASKS.md#direct-reply-watches)
through [`Host.replyObserved(env, observation)`](../apps/cloudflare/host/Host.ts)
or `Team::observe_reply` in Rust. The Worker uses the configured
`TASK_WRITER_READBACK` route for the automatic owner. Keep that route
current on reconnection. The provider adapter must validate the upstream
event, account, direction and parent linkage before calling the host.
Supply canonical provider IDs unique within the account and connection.
A thread ID, subject match or undirected notification is insufficient.

```json
{"task":"release","session":"session-from-task","revision":6,"action":"copy","verified_revision":5,"account":"local-imports","connection_revision":"connection-v1","in_reply_to":"sent-id","provider_id":"incoming-id","received_at_ms":1893455000000}
```

Use the watch revision and the provider's receipt time. Retry with exactly
the same fields. Rust matches the current scope, binding, catalog, connection,
parent and time window. Success returns `request`, event `revision` and
`duplicate`. The private callback schedules a pass through the existing
directory alarm. There is no public `reply_observed` operation, bundled
inbox reader or webhook verifier. The [workerd exercise](../apps/cloudflare/checks/decision.ts)
uses a test-only callback and checks duplicate delivery, restart, cancellation,
foreign membership and a single reviewable continuation.

## Verification boundary

What the scripted Cloudflare checks cover, all in local workerd with scripted
providers and no outbound network:

| Check | Covers |
| --- | --- |
| `check:chat-policy` | Rust admission, identity, backend selection, budgets, stop and event filtering (WASM; native comparison only when `CHAT_POLICY_NATIVE` is set). |
| `check:chat` | The hosted HTTP server and native loop on all four backends: partial output, cancellation, continuation, drafts, timeout, budgets, revocation and SIGKILL restart without replay. Organization SQL is inspected for leaked chat text. |
| `check:hand-policy`, `check:hand` | Hand lease, binding, catalog and grant rules; the real native CLI against workerd, including expiry, reuse, restart, revocation and that bearer tokens are never stored in plaintext. |
| `checks/machine.ts` (in `check:host`) | The development machine against a local boxd stub running the real `hand-attach`: settings off, member refusal, attach, one-use grants, release, lost calls without replay. |
| `check-cloudflare` inference | Native inference: shared and private memory, questions, restart, answers, outcomes, membership revocation between submit and dispatch, and history isolation. Evidence under `output/inference-check-*`. |
| [Compaction](../apps/cloudflare/checks/compaction.ts) | Three automatic compactions per backend across restarts, preserving a scripted decision and selected guidance. See [session continuity](PROMPTS.md#session-continuity). |

Authority is rechecked in the [Rust bridge](../apps/cloudflare/bridge/src/chat.rs),
[Chat](../apps/cloudflare/src/Chat.ts) and the [session host](../apps/cloudflare/host/SessionObject.ts)
before provider egress, so an interrupted dispatch cannot replay. Not covered:
production identity, aggregate execution limits, provider-specific event transports
and live-model effectiveness.
