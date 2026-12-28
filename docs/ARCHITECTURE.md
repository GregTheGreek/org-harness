# System map

**Start with the decision you need to change.** Follow one row to the Rust
owner and its host caller, then test the observable result. Use the
[module index](../crates/README.md#module-index) for a filename and the
[capability ledger](IDEAS.md#navigate-the-ledger) for a contract or exclusion.
The [Worker](../apps/cloudflare/host/Worker.ts) is the entry point for the hosted product.

## System boundaries

```mermaid
flowchart TD
    Client["Signed-in client"] --> Worker["Cloudflare Worker"]
    Worker -->|"Member commands"| Team["Rust Team"]
    Worker -->|"Bound turns"| Session["Session host"]
    Worker -->|"Schedule and provision"| Directory["Directory objects"]
    Directory -->|"Reserve work"| Team
    Directory -->|"Admitted request"| Session
    Session -.->|"Running task committed"| Directory
    Session --> Loop["Nanocode Rust loop"]
    Loop -->|"Guard and tool calls"| Brain["Rust Brain and HarnessPolicy"]
    Brain --> Org["Scoped organization SQL"]
    Team --> Org
    Loop --> Gates["Session gates and checkpoints"]
    Loop -->|"Authorized model request"| Plan["Plan transport"]
    Session -.->|"Eligible task"| Hand["Remote development hand"]
```

Arrows show calls and data access. Rust runs as WASM on the Worker.
The **organization object** executes Team commands and scoped brain calls.
A **session object** drives nanocode and retains conversation state.
Separate **directory instances** coordinate work. A transaction covers one
object. Follow the [object keys](CLOUDFLARE.md#object-topology) across RPCs.
The [local server](LOCAL.md#where-the-pieces-live) exercises the Rust
contracts with SQLite and local I/O. It has different admission and scheduling.

| Change | Put the decision here | Boundary to preserve |
| --- | --- | --- |
| Generic inference, gate log, hand protocol or lifecycle event | [Nanocode Rust](../vendor/nanocode/crates), [wrapper](../vendor/nanocode-ts/src) only for binding and transport | Check a [pinned consumer](SDK.md#existing-primitives-application-semantics) before extending the SDK. Keep one loop. |
| Record, state transition, revision or scope | [Core](../crates/core/harness/src) | Model invalid transitions explicitly. The transaction checks current authority and the expected revision. |
| Context, tool exposure or model-facing policy | [Runtime](../crates/runtime/harness/src) and [backend integration](../crates/integrations/nanocode/src) | Keep provider prompts intact. Inspect the actual request, including denial paths. |
| Member command, scheduling or review orchestration | [Team API](../crates/runtime/desk/src) | Local and hosted callers use the same decisions. The host supplies identity, resources and deadlines. |
| Wire command, key, credential or transport | [Rust bridge](../apps/cloudflare/bridge/src), [adapters](../apps/cloudflare/src), [installed host](../apps/cloudflare/host) | A library export alone creates no public route. Authenticate at the host. Check [installed surfaces](CLOUDFLARE.md#worker-and-adapter-coverage). |
| Presentation or department integration | [Client](../apps/ui), [optional workflows](../crates/workflows) | Render canonical receipts. Keep provider schemas out of shared policy. Only the local host selects the CRM example. |

## Decision map

| Question | Source of the decision | Inspect next |
| --- | --- | --- |
| Who can act here? | [Worker admission](../apps/cloudflare/host/Worker.ts) maps a verified identity. [Organization](../crates/core/harness/src/organization) and [space turns](../crates/runtime/harness/src/spaces.rs) recheck current grants and contributor identity. | [Visibility, task summaries and exceptions](ACCESS.md). An agent role is guidance. |
| Can a read start work? | [Worker](../apps/cloudflare/host/Worker.ts) handles defaults and polling. [Directory](../apps/cloudflare/host/DirectoryObject.ts) coordinates account learning. | Check [read side effects](CLOUDFLARE.md#reads-that-can-start-work) before probing a configured host. Reproduce with fixtures first. |
| What is pinned? | [Session review](../crates/runtime/desk/src/desk/sessions.rs) and [registry](../crates/core/harness/src/session.rs) bind the reviewed context. [Model](../apps/cloudflare/host/Model.ts) resolves configured roles. The [task provisioner](../apps/cloudflare/host/DirectoryObject.ts) keeps the host model when a hand attaches. | [Rebinding](LOCAL.md#session-identity-and-recovery), [task inheritance](TASKS.md#attached-tasks) and [effective catalog](CATALOG.md#compose-and-refresh). Reopening cannot silently switch a model or account. |
| What does the model see? | [Brain](../crates/runtime/harness/src/brain.rs) loads current authorized context. [HarnessPolicy](../crates/runtime/harness/src/prompt/policy.rs) implements [LoopGuard](../vendor/nanocode/crates/core/agent/src/loop_guard.rs). | [Prompt lifetimes](PROMPTS.md#lifetimes), [packs](../packs) and [final request checks](CATALOG.md#checking-what-the-model-sees). |
| Did a correction reach the model? | [Steering bridge](../apps/cloudflare/bridge/src/chat/steering.rs) and [input receipts](../crates/core/harness/src/conversation/corrections.rs) distinguish queued, dispatched and observed input. | [Correction delivery](CLOUDFLARE.md#correct-a-running-conversation). Check the request and observed input before learning. |
| Is the answer final? | [Conversation state](../crates/core/harness/src/conversation.rs) and [chat bridge](../apps/cloudflare/bridge/src/chat.rs) settle the native report. A task stop also checks its durable state. | [Stop conditions](PROMPTS.md#when-a-turn-ends). Text, a tool result and a terminal receipt have different meanings. |
| What can be recalled or learned? | [History](../crates/runtime/harness/src/history) bounds private recall. [Review](../crates/runtime/harness/src/memory/hosted.rs) selects eligible evidence. [Memory store](../crates/core/harness/src/memory/store.rs) checks publication and revisions. | [SQL memory](ORGANIZATION-MEMORY.md#sql-memory-in-the-loop), [procedure learning](CATALOG.md#learn-from-a-private-conversation) and [reuse](CATALOG.md#revise-a-procedure-after-repeated-use). |
| Should a message interrupt someone? | [Attention](../crates/runtime/desk/src/desk/team/attention) checks coverage, priority and earlier work. [SpaceAgent](../apps/cloudflare/host/SpaceAgent.ts) applies a separate tool-free first pass to ordinary posts. | [Scheduled attention](ATTENTION.md#scheduled-attention) and [space replies](SPACES.md#the-agent-in-a-space). Neither is the experimental classifier. |
| May a task start or continue? | [Task transition](../crates/core/harness/src/tasks/mod.rs) creates the event. [Team](../crates/runtime/desk/src/desk/team.rs) selects eligible scopes and the sender. [Scheduler](../crates/runtime/desk/src/task/schedule.rs) reserves work. | [Tracking vs starting](TASKS.md#tracking-work-from-an-operator-turn), [execution](SCHEDULING.md#hosted-execution) and [quota](SCHEDULING.md#hosted-task-quota). A recorded suggestion alone cannot run. |
| Can the system send or publish? | [Actions](../crates/core/harness/src/actions.rs) separate exact approval, claim and reconciliation. [Memory publication](../crates/runtime/harness/src/memory/hosted/publication.rs) and [task acceptance](TASKS.md#lifecycle) are independent. | [Copy and writer review](ACTIONS.md#review-the-right-object). A send needs a configured writer. Unknown dispatch requires readback. |
| Which data or machine can a tool reach? | [Evidence](../crates/core/harness/src/evidence), [artifact revisions](../crates/core/harness/src/artifacts), [hand policy](../apps/cloudflare/bridge/src/hand.rs) and [machine assignment](../apps/cloudflare/host/DirectoryObject.ts) check distinct resources. | [Deferred reads](CATALOG.md#deferred-reads), [research rows](DELIVERABLES.md#private-research-rows), [task machines](MACHINES.md#development-machine) and [sender grants](ACCESS.md#github-pushes). |

## State and ownership

Read the record that controls the next operation. A similar-looking display
value can have a different audience, revision or lifetime.

| Question after a change | Authoritative record | Why keep it separate? |
| --- | --- | --- |
| Which account or procedure did this session accept? | [Reviewed binding](BRAIN.md#state-and-recovery) and [catalog pin](CATALOG.md#review-a-capability-change) in organization storage | A refreshed tool list cannot retroactively authorize a different account or procedure. |
| What did a person say and what did the model receive? | Session [gates, role projection](BRAIN.md#history-composition) and [correction receipts](REVIEW.md#human-evidence) | An autonomous event can start work. It cannot become a human instruction merely by entering the conversation. |
| Which correction is current? | [Scoped note, revision, index and receipt](ORGANIZATION-MEMORY.md#sql-memory-in-the-loop) in SQL | A private proposal, search preview or pinned excerpt can be stale. Read the current body before relying on a mutable fact. |
| Which work may run next? | Organization task event and reservation, then the session's [intake receipt](TASKS.md#task-event-receipts) | A task title, group assignment or wake time establishes neither execution nor delivery to a model. |
| Did anything leave the system? | [Claim and readback](ACTIONS.md#writer-lifecycle) for the exact destination, account and approved revision | A saved draft, copy endorsement or completed task cannot establish an external result. |

## Trace a correction across members

```mermaid
sequenceDiagram
    participant A as Member A
    participant S as Session A
    participant R as Private reviewer
    participant O as Organization SQL
    participant B as Session B
    A->>S: Correct the running request
    S->>S: Match observed model input to the request
    S->>R: Authorized window and human evidence
    alt Evidence supports a change
        R-->>A: Private proposal and expected revision
        A->>S: Review exact text and shared audience
        S->>O: Check grant and commit against revision
        alt Current and authorized
            O-->>S: Publication receipt
            B->>O: Read current authorized note
            O-->>B: Reviewed copy
        else Stale evidence or grant
            O-->>S: Refuse and require review
        end
    else Insufficient or generated evidence
        R-->>S: Leave shared memory unchanged
    end
```

This is one eligible path. A correction can affect the running turn without
becoming durable guidance. Recheck the [source window](REVIEW.md#context-at-review-boundaries)
and [reviewed revision](REVIEW.md#hosted-proposal-review-api). If the
publication reply is lost, [recover the receipt](ORGANIZATION-MEMORY.md#recover-a-write).
The second session receives authorized knowledge. It cannot read the first
member's private transcript through that note.

## Trace a wake or a restart

```mermaid
flowchart TD
    Event["Start, answer, follow-up or due event"] --> Org["Organization task index"]
    Org --> Reserve{"Reservation result"}
    Reserve -->|"Wait"| Later["Keep next deadline"]
    Reserve -->|"Settle expired attempt"| Settle["Reconcile attempt without repeat dispatch"]
    Reserve -->|"Start"| Run["Task session stores exact request"]
    Run --> Alarm["Session alarm"]
    Review["Review deadline"] --> Alarm
    Watch["Reply watch"] --> Alarm
    Alarm --> Poll{"One due source"}
    Poll -->|"Admitted task"| Drive["Drive the reserved event"]
    Drive --> Settle
    Poll -->|"Review"| Proposal["Advance private review"]
    Poll -->|"Watch"| Signal["Check exact reply or expiry"]
    Settle --> Ack["Confirm task settlement before acknowledgment"]
```

The session alarm also recovers ordinary conversation work. Its
[three deadlines](REVIEW.md#one-alarm-per-private-session) are independent.
[Standing assignments](SCHEDULING.md#standing-assignments) and [attention](ATTENTION.md#scheduled-attention)
use separate directory objects. An alarm is a reminder to recheck authority.

| Interrupted operation | Find first | Safe continuation |
| --- | --- | --- |
| Chat or steer | [Session handoff](../apps/cloudflare/host/SessionObject.ts), request, process, deadline and input receipt | [Resume an eligible match](ADAPTERS.md#api-admission-and-recovery) within the original budget. Preserve the partial answer if uncertain. |
| Task | [Attempt](../crates/core/harness/src/tasks/execution.rs), event revision, sender and request | [Reconcile settlement](SCHEDULING.md#hosted-execution). A lost acknowledgment cannot create a new attempt. |
| Read or write | [Deferred read ticket](../crates/runtime/desk/src/desk/team/deferred.rs) or [writer claim](ACTIONS.md#recovery-and-continuation) | Poll the original read ticket or reconcile the original effect. A timeout proves neither failure nor permission to resend. |
| Review or learning | [Publication receipt](ORGANIZATION-MEMORY.md#recover-a-write), source cursor and target revision | Reconcile the saved copy before advancing. A stale edit needs fresh review. |

## Find the right check

Use [the root commands](../README.md#verify) after setup. Narrow probes help
locate failures. A passing portable check alone cannot establish a working
host route.

| If the change touches | First evidence to inspect |
| --- | --- |
| Context, memory or authority | [Foundation](../scripts/check-foundation), [review](../scripts/check-review) and [catalog](../scripts/check-catalog) compare portable contracts. Inspect the [actual Worker request](../apps/cloudflare/checks/inference.ts) for installed tools and context. |
| Conversation, task or hand recovery | [Steering](../apps/cloudflare/checks/steering.ts), [task handoff](../apps/cloudflare/checks/host-tasks.mjs) and [machine](../apps/cloudflare/checks/machine.ts) cover different boundaries. Use `scripts/check-cloudflare` for the assembled host. |
| A correction another member will use | Follow the [release exercise](CLOUDFLARE.md#release-decision-check) and [handoff gate](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#organizational-handoff-gate). Check the receiving request and persisted work, including what stayed private. |
| SDK, evaluation or client | Follow [subtree checks](SDK.md#updating-upstream), [frozen comparisons](EVALUATION.md#offline-nanoeval) or [client checks](CLIENT.md#test-the-ui-without-rust). Live calls and deployment require separate authorization. |

## Diagram index

| View | Follow the arrows |
| --- | --- |
| Composition | [Space and Thread](../README.md#terminology) · [System](#system-boundaries) · [Host and library dependencies](../crates/README.md#workspace-dependencies) · [Policy and approvals](FOUNDATION.md#architecture) |
| Deployment and identity | [Object keys](CLOUDFLARE.md#object-topology) · [Access](ACCESS.md#layers) · [Computation](WORKBENCH.md#where-computation-happens) · [GitHub push](MACHINES.md#github-pushes) |
| Execution | [Native loop](PROMPTS.md#inside-one-turn) · [Task lifecycle](TASKS.md#lifecycle) · [Alarms and recovery](#trace-a-wake-or-a-restart) · [Writer lifecycle](ACTIONS.md#writer-lifecycle) |
| Knowledge | [Audiences](ORGANIZATION-MEMORY.md#what-crosses-a-boundary) · [Correction across members](#trace-a-correction-across-members) |

For a change, use the [smallest applicable checks](../README.md#verify) and
the [verification map](IDEAS.md#verification-map). Trace the denial and
restart paths as well as success. Keep the decision in its owning guide.

## Check the map

Run `scripts/check-ledger` from the repository root. It compares the module
index with source roots, crate arrows with manifests and this diagram index
with the sections that contain Mermaid. It checks ledger coverage, local
links, launcher references, Cargo package examples, product terminology
and JSON syntax in fenced examples and inline objects. Use [Thread and Space](../README.md#terminology)
in prose. Put exact package, command and API identifiers in code spans. Exercise
operations on isolated hosts. A valid example can still use the wrong
revision or have a side effect.

Render the affected guide with Mermaid CLI. If Puppeteer cannot locate its browser, set `PUPPETEER_EXECUTABLE_PATH`
to an installed Chrome executable. To render every diagram together, run

```sh
mkdir -p output
views=$(mktemp -d output/diagrams-XXXXXX)
cat README.md crates/README.md docs/*.md > "$views/system.md"
mmdc -i "$views/system.md" -o "$views/view.svg" -w 1440
```

Inspect the SVGs in `$views` for ambiguous arrows, missing labels and clipping.
Keep rendered files outside version control.
