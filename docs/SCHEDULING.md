# Hosted task scheduling

Start with [task creation](TASKS.md#tracking-work-from-an-operator-turn).
The Worker can run independent tasks in parallel. A reserved attempt is
evidence of admission. Inspect the result and review state separately.
The [local worker](TASKS.md#local-task-api) uses a different launcher and budget.

## Hosted execution

[Scheduled attention](ATTENTION.md#scheduled-attention) can create a
`recorded` task. Review its evidence and start the current revision explicitly.
A task using GitHub needs [task reads](CLOUDFLARE.md#github-issues) in its
pinned account. Every hosted dispatch rechecks the catalog before charging
quota. A catalog replacement during a turn also prevents a late success at
settlement, even if the same account reconnects before restart. Reconcile
any uncertain effect separately.

The [host Worker](CLOUDFLARE.md#host-worker) runs eligible member and space
tasks without an open client. An admitted start, delegation,
answer, matching one-shot notification or follow-up produces the event that can
authorize a new turn.

When `create_task` or `follow_up_task` succeeds with a running task, the
[Rust bridge](../apps/cloudflare/bridge/src/service.rs) tags the tool reply
with `task_ready`. The [session](../apps/cloudflare/host/SessionObject.ts)
wakes the directory after the write commits, while the parent conversation
can still be dispatching work. The end of the chat turn wakes it again in
case a notification was lost. Both wakes use the same reservation checks.

1. The directory arms a retry before calling `Team::task_pass_parallel` with
   the host's limit. Without a development machine pool, two independent
   tasks can run at once. With a pool, the limit is its `max_machines`.
   These slots are shared across private threads and spaces. Rust checks the
   configured owner and current membership. The local and hosted workers use
   the same revision check to select runnable work. The hosted pass commits the
   reservation, outbox acknowledgment and nanocode `WakeIndex` changes together
   in the organization's SQL transaction. Each organization owns a dedicated
   index. An idle pass indexes waiting sessions by follow-up time or reply deadline. Each
   reservation indexes the deadline for its request. While a slot is free, the
   pass reserves the next runnable task that has no reservation, and the
   directory runs another pass at once after each start.
2. Only a `start` reply permits a handoff. Rust builds the same stable request,
   event and prompt as the local inbox. The private session records the exact
   handoff, marks it sent before inference and drives the SDK inbox. The host
   accepts no manual inbox ticks or admissions. A successful pass replaces the
   retry alarm with the indexed deadline, preserving an earlier concurrent wake.
3. At the guard, tool and provider boundaries, Rust checks current membership,
   binding, nonterminal state, latest event and the exact reserved revision.
   The execution timeout starts at reservation. Reopening a session cannot
   grant another full timeout. A follow-up or an answer can acknowledge an
   interruption. A timer alone cannot.
4. `Team::task_finish` accepts an identical retry of the original reservation
   and outcome. The private session retains its settlement until confirmed and
   then acknowledges the exact request. A cancelled or late turn cannot count
   as successful. Human acceptance remains separate from a reviewable result.
5. If a running Thread reaches 10 minutes or 200 model requests, the
   [session](../apps/cloudflare/host/SessionObject.ts) saves a pending continuation
   after settlement. While its machine lease holds, it checks for processes
   running as `agent` about once a minute without spending model calls. Once
   clear, or with no attached machine, Rust checks the same revision and limit
   and queues a `host_continuation` event for the interrupted request. It asks
   the agent to verify earlier results before continuing. It adds no message
   from a person. Each new turn rechecks the sender and quota. A newer message,
   saved outcome, question, cancellation or archive supersedes the pending event.
   After six consecutive continuations the Thread needs a new instruction.
   Other failures, including oversized requests, do not trigger a continuation.

If the directory loses the admission reply, the next pass sees the existing
reservation. It returns `waiting` until the saved deadline, then `settle` with
the original event from the outbox. Even a newer follow-up cannot replace that
event during recovery. The session fences delayed startup and retries only
settlement. Inspect drafts, native history and effect receipts before starting
a new follow-up on an uncertain attempt. Expiry never proves an effect failed.

The local workerd check runs the Codex path with synthetic provider responses
through delegation, a durable question, an authenticated answer, a timed
follow-up, a reviewable outcome and owner acceptance. A separate authenticated
notification resumes an armed task once and returns a reviewable result.
Another signed request cancels a running task after its tool read, during the
second provider dispatch. The late response leaves the task cancelled and
the attempt failed. No further request is charged.

The [portable schedule check](../checks/team-contract.rs) advances time past
three simultaneous deadlines and reopens the Worker twice. A task cancelled
before admission stays cancelled. Cancellation after reservation allows only
settlement of that handoff. The surviving task runs once, and the wake index
returns to idle. This covers one-shot schedules in native and WASM fixtures.
The separate standing assignment below starts a fresh session for each run.
Recovery on a deployed host remains unverified.

## Standing assignments

In an ordinary private thread, ask for a recurring report by name, procedure,
local time and number of runs. The model can inspect the member's schedule
with `standing_list` and use `standing_propose` to prepare a revision-checked
preview. Listing defaults to the policy page size. A smaller `limit` and an
`after` cursor are optional. A proposal binds two revisions.

- `assignment` identifies the schedule. Use its current `revision` from
  `standing_list` or zero for a new assignment.
- `procedure` identifies a tool-free catalog entry. Copy that procedure's
  revision into `expected`. Describe the work in `instruction`.

Supply a five-field cron, a run count and any approved source accounts.
The host supplies the confirmed clock, catalog pin and per-run bounds.
A nonexistent local time is skipped and the earlier occurrence wins on a
repeated hour.

Select **Review schedule** in the [private Thread](CLIENT.md#drafts-and-schedules).
Check upcoming local dates, accounts, model and per-run limits. Approve the
displayed revision or decline it. Settings also lists scheduled and paused
reports. After a clock change refresh the preview to obtain a new proof.
The model gets dates, budget and warnings. Only the authenticated member can
submit the approval proof. Pause active work before requesting a revision.
`standing_retire` checks the proposed target and revision and leaves the
assignment unchanged until the owner revokes it. No helper, task turn or
space can use these chat controls.

A member can schedule a private, read-only report from an approved catalog
procedure. Use authenticated `POST /api` with the same `assignment` name
throughout. The name belongs to the signed-in member and project. The host
supplies the identity, execution profile and source reader. Each run starts a
fresh nanocode session. It inherits no conversation, tools or permission to
propose, send, approve or change anything. Procedures requiring tools and
reserved organization procedures are refused.

1. Confirm the [member clock](PROMPTS.md#confirmed-member-time) with `member_clock`. Read the
   procedure with `catalog_read` and the current `catalog.pin` with
   `host_health`. Inspect the model, version and instructions.
2. Read the assignment with `{"op":"standing","assignment":"weekly","control":{"op":"read"}}`.
   A new assignment starts at revision zero. Submit a preview with the
   returned revision. The following JavaScript object uses `pin` from step 1
   and the confirmed zone and clock revision.

```js
{
  op: 'standing', assignment: 'weekly',
  control: {
    op: 'preview', revision: 0,
    assignment: {
      procedure: 'brief', expected: 'v1', pin,
      instruction: 'Summarize open commitments and flag missing evidence.',
      schedule: { revision: 1, zone: 'America/New_York', cron: '0 8 * * 1',
                  gap: 'skip', fold: 'earlier' },
      accounts: ['work'], memory: [{ id: 'reporting-rule', revision: 2 }],
      budget: { runs: 4, timeout_ms: 60000, request_bytes: 120000,
                max_tokens: 1024, pages: 2, page_items: 10 }
    }
  }
}
```

3. Review `review.local` and `review.dates` for the first three slots in
   local time and UTC milliseconds. The first interval triggers a
   `high_frequency` warning under four hours and `frequent` under one day.
   Preview spends no model requests. Approve only that preview using
   `control: { op: 'approve', revision: preview.revision, proof: preview.review.proof }`.
   A stale preview, including one whose first slot has passed, needs a new
   review.
4. Read `status`, `runs`, `alarm_ms` and the remaining grant with `read`.
   Use `control: { op: 'run', number: 1 }` for the first occurrence. A
   terminal receipt records the scheduled slot, admission and end times,
   isolated session, approval proof, input references, dispatch stage and
   result. Completed results include private text and any reported usage.
5. Use `control: { op: 'pause', revision }` to stop a scheduled or running
   grant. Recheck and approve a new preview to resume, change inputs or
   replenish an exhausted grant. `revoke` at the current revision retires
   that name permanently. Both stop further admission and reject late
   results. A request already in flight may still incur usage.

To discover assignments, call
`{"op":"standing_list","page":{"limit":5}}` and pass `next` as `page.after`
until it is null. Results contain only your assignment names, revisions,
statuses, run counts, next slots and last terminal state with its timestamp.
Inspect individual assignments or receipts separately to read instructions
or results.

The [calendar](../crates/core/harness/src/records/store/clock/recurrence.rs)
takes five numeric cron fields, from minutes through weekdays. Use stars,
lists, ranges and steps on stars or ranges. Sunday is 0 or 7. Leave either
day of month or weekday unrestricted. Missing local times are skipped. For
a repeated minute choose `earlier` or `later` once. The current minute can
qualify on first approval. After downtime the alarm admits only the latest
due occurrence. Runs never overlap. A completed run advances past its end
time. If slots fell during execution, the completed receipt's `overlap`
holds their first and last times. A duplicate wake cannot readmit an occurrence.

Sort account IDs and memory pins by ID and omit duplicates. Accounts require
the [generic reader](ATTENTION.md#connected-account-reader). The run first
[checks the current catalog](ATTENTION.md#unattended-account-checks). A
refusal consumes the admitted occurrence, blocks this grant and records
`result.status: "declined"` and `result.catalog` without a page or model
request. Inspect the receipt, resolve the cause and review a new preview.
A successful check lets the run read fresh pages within the page allowance. Set `pages` to
zero with `accounts: []`. Only the selected, reviewed organization notes at
the specified revisions enter the prompt. Use `memory: []` to omit them.
The request byte limit covers each model request, including its envelope.
Each admitted run consumes one run from this assignment's budget and permits
one model request with the configured output limit. This budget is separate
from the organization task quota.

The [Rust scheduler](../crates/runtime/team/src/api/team/standing.rs)
rechecks the catalog, selected inputs, member clock and authority at admission,
dispatch and result acceptance. A changed membership directory requires
renewed approval for a non-owner. A failed check, expired deadline or
uncertain dispatch blocks automatic continuation. Inspect the receipt before
issuing a new grant. No uncertain request is replayed. A failed check before
admission has no occurrence receipt. The
[portable contract](../checks/standing-contract.rs) covers calendar changes,
missed slots, duplicate wakes, source and memory drift and interrupted
dispatch. The [host check](../apps/cloudflare/checks/standing.ts) exercises
the authenticated alarm, native inference with a scripted provider, restart
and private receipt lookup.

### Generated run retention

Each member can keep the newest completed reports in view independently for
each assignment. The default shows all closed runs. The [Rust history
query](../crates/runtime/team/src/api/team/standing/retention.rs) separates
older reports into a reversible archive. It never deletes receipts or
reduces stored bytes. It leaves the schedule, grant and budget untouched.

Use the authenticated `standing` operation with a retention control.

```json
{"op":"standing","assignment":"weekly","control":{"op":"retention","command":{"op":"history","archived":false,"limit":5}}}
```

Send each of the following objects as `control.command`.

1. Use `{"op":"preview","policy":{"mode":"latest","keep":3}}` to inspect
   how many closed runs would remain visible, become archived and stay
   protected. The protected count is included in the visible count.
   Choose a positive count. Use `{"mode":"all"}` to restore all reports.
2. Approve with `{"op":"apply","policy":{"mode":"latest","keep":3},"proof":"<proof>"}`.
   Any change to the assignment, directory, policy or pins invalidates the
   preview. Read and review again if the proof has gone stale.
3. Use `{"op":"pin","number":7,"pinned":true,"revision":1}` with the
   retention revision from `history` to protect or restore a completed run.
   Set `pinned` to false to release it. Pinned, stopped and interrupted
   receipts stay visible without consuming a slot. Active work remains
   under `read` until it closes.
4. Set `archived` to true to page through older headings. Pass `next`
   as `before` on the next page. If either `assignment_revision` or the
   retention `revision` changes, restart from the first page. Fetch the
   unchanged report with the usual `run` control and its number.

The archive updates as new runs close. Newer occurrence numbers sort first
even if the clock moves backwards. Other assignments and the shared
organization attention feed stay outside this rule. The
[portable checks](../checks/standing-contract.rs) exercise pinning between
preview and approval, automatic rollover, recovery and restoration.

## Hosted task quota

Set the Worker's `TASK_QUOTA` binding to a JSON string such as
`{"window_ms":3600000,"turns":4,"requests":12}`. Each field must be a positive
32-bit unsigned integer. Pick limits for the workload. The first reservation
starts a fixed window shared by eligible member and space tasks. The
[reservation and dispatch checks](../crates/runtime/team/src/api/team.rs)
both charge the host policy scope. The owner sees limits, charges and `reset_at_ms` in
`snapshot.task_worker.quota`. An expired window stays visible until the next
charge. Foreground chat and memory review keep their independent limits.

A reservation consumes one turn. Each provider dispatch requires another check
of the current event, original start time and reservation. A request charge
survives a lost reply or withdrawal before transport. It measures admission,
not billed usage. Exhaustion before admission leaves the task queued until the
reset alarm. Exhaustion during a turn stops inference and settles the attempt
without retrying it. Cancellation or a newer event before settlement prevents a
late success from completing the old attempt. A request already sent cannot
be recalled.

An unset binding retains per-turn limits alone for a previously unmetered
caller. After metering begins, removal fails closed. Change the limits at a
window boundary. Invalid or changed policy blocks new charges while settlement
and acknowledgment recovery continue.

Each session's [shared alarm](REVIEW.md#one-alarm-per-private-session)
keeps task retries due when review pauses and restores the review deadline after
a task acknowledgment drains. Task prompts remain ineligible as human evidence.
[Space task decisions](TASKS.md#space-task-decisions) require space admission
and space-owned grants.

## Atomic quick delegation

On both the local and [hosted Team API](CLOUDFLARE.md#worker-and-adapter-coverage),
`tasks` with `delegate` takes the same `id`, `role` and `details` as `create`
and explicitly starts the task. The [hosted scheduler](#hosted-execution)
reserves eligible member and space work under the configured owner. `ScopedTasks::delegate`
commits the original `TaskDelegation`, running task and start outbox event in one
SQL transaction. Use a stable ID across ambiguous responses. `delegated` verifies
the original intent and reads current state; a retry never restarts terminal work
or replaces the originally pinned session. This intake deduplication does not
permit replaying dispatched model or external-effect work.
