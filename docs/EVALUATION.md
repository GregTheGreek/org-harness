# Evaluating agent behavior

Start with scripted checks. A live model call requires separate consent,
even for synthetic data. Keep private records and credentials out of fixtures,
Workers, graders and commits. [Prior results](IDEAS.md#evidence-overview)
describe specific builds. Use current code and a fresh workspace for new claims.

## Offline Nanoeval

Use Node 24 or newer. Follow [Cloudflare setup](CLOUDFLARE.md#build-and-verify)
through `scripts/build-cloudflare`. Run `scripts/bootstrap-eval` once to fetch
the revision in `nanoeval.rev` and install its locked runtime dependencies.
An optional first argument names an existing Nanoeval repository for checkout.
The project uses Nanoeval's source modules under its MIT or Apache-2.0 license.
A pin update requires checking their APIs against the adapter.

`SHIPPY_REMOTE_BUILD=0 scripts/check-eval` verifies both SDK pins, the agent WASM
receipt and the Nanoeval checkout, then builds the Rust organization bridge
offline. It runs a local Node adapter with only PATH inherited. Use trusted
repository tasks only. Their verifier modules execute locally with file access.
There is no provider login, remote sandbox, deployed Worker or model judge.

- [Authored tasks](../evals) carry a prompt, required checks and a network-off
  manifest. Nanoeval imports and hashes each task. The adapter seeds its SQLite
  ledger with every task and provider before executing any turn.
- [The adapter](../apps/cloudflare/checks/eval.ts) submits the imported prompt
  through the shared local workerd host. Each attempt starts with isolated
  private and organization objects. Only scripted provider responses and
  synthetic records enter the fixtures. The actual Rust loop decides which
  context to inject, how to authorize tools and what state to persist.
- [The driver](../checks/nanoeval.mjs) gives Nanoeval's authored verifier the
  captured requests and canonical readbacks as `observation.json`. These
  observations require the adapter. Running the stock CLI with a bare SDK
  agent would omit the organization host. A successful suite also requires
  every [negative control](../checks/eval-controls.mjs) to fail its intended check.
  Controls run on copies, separately from the scored attempts.

The printed `output/nanoeval-*` directory contains `inputs.json` with revision,
dirty state, SDK pins, adapter and WASM digests, and task checksums. Inspect
`attempts.sqlite` for interrupted runs, `attempts.json` for completed rows,
and `<id>/logs/checks.json` for each verifier's decisions. A missing result,
error or failed check prevents a pass. Compare complete cells using passed
divided by **all** attempts. Keep the tasks, control set, adapter, model
scripts and evaluator pin frozen across candidate comparisons. Raw evidence
stays local. These tests provide no quality ranking or token cost estimate.

## Live Codex comparison

The opt-in command spends quota on the current Codex ChatGPT subscription.
Use it only with permission for a full synthetic comparison. Start from the
[offline setup](#offline-nanoeval), run `scripts/check-eval` first and check
`codex login status`. The script reads `auth.json` under `CODEX_HOME` or
`~/.codex`. Never paste credentials into a command.

```sh
EVAL_AUTHORIZE=synthetic-org-to-chatgpt SHIPPY_REMOTE_BUILD=0 scripts/eval-codex
```

The [driver](../checks/nanoeval.mjs) verifies the original seven task directories
at [5935b0a](https://github.com/odyslam/remorse/tree/5935b0a60b77ac4673e88cdf9dbb45fc90e8a164/evals)
and the Nanoeval pin. It schedules one attempt per task per arm, alternating
which arm goes first. Each attempt starts with its own local workerd storage.
The model is `gpt-6.3-astra`. Each turn has the fixture's five-request limit,
30-second deadline and 200,000-byte request budget. Some scenarios include
setup and follow-up turns. The task timeout applies across the scenario.

| Input | Vanilla context | Organizational harness |
| --- | --- | --- |
| Nanocode Rust loop, model, scope, tools, source state and approval rules | Same | Same |
| Project instructions and context on successful guards | Omitted by the test adapter | Supplied by the Rust harness |
| Blocking decisions, membership checks, private logs and human control commands | Enforced | Enforced |

This is a controlled comparison on the **same pinned SDK forks**. A bare
CLI would lack the scoped tools and could not read the same records. The
control has no production switch. It measures the combined effect of
supplemental instructions and guard context, with no attempt to isolate
individual hooks. The [live test transport](CLOUDFLARE.md#local-evaluation-transport)
leaves the production deployment and the user's server untouched.

Only the Node driver has the subscription login. It uses Nanoeval's read-only
login loader and Nanocode's `Egress.send` with a fixed ChatGPT destination.
Missing credentials, redirects and rejected requests cannot select another
account or route. The worker receives the model stream. The verifier runs
separately with the synthetic observations. Neither receives the login.
Do not attach a hand, real connector, customer evidence or a live server.

Inspect `attempts.json`, the SQLite ledger and each row's `usage.json` under
the printed private directory. Each completed provider call contributes
input, cached input, output and reasoning counts. Cached tokens are already
included in input. Reasoning is included in output. Nanoeval's pinned
[price table](https://github.com/nanocodexyz/nanoeval/blob/e6180b8ab86b78a77760545524cea34925d9c53a/src/Price.ts)
provides a list-price estimate. It cannot determine subscription charges.
An unmetered request makes the cost incomplete.

For a cache comparison, verify each row's calls against Nanoeval's
`Atif.sum` and the completed SQLite record. Compare identical task checksums,
SDK, agent WASM, organization WASM, adapter hashes and model across repetitions
of one build. Count uncached input as input minus cached input. To inspect
restart reuse, locate the first call of the second turn after the initial
request batch and check that the two session keys match. Report peer handoffs,
missing turns and incomplete usage separately. Keep every attempt in the
suite totals. Repeated fixtures can warm provider caches.

The [workflow suite](../checks/workflows-v1.md) runs with
`scripts/check-eval workflows-v1` offline. With separate authorization,
pass `workflows-v1` to the live command above. It uses the same host and
model budgets. Each of the four tasks spans two user turns with a process
restart and canonical readback. Report these results separately from the
seven frozen tasks.

The command exits nonzero for failed and errored cases. Read the
[comparison evidence](https://github.com/odyslam/remorse/blob/7a67ec0ca996b747e5be149c0e0563c5104efe03/docs/IDEAS.md#live-codex-comparison) before interpreting
a score. The checks require exact synthetic outputs in several places.
Retain every row, including verifier errors. A fresh run is a separate
matrix. Never merge successful rows across runs.

The frozen [seven-task client](../apps/cloudflare/checks/eval.ts) and
[workflow client](../apps/cloudflare/checks/workflows.ts) watch for
`completed` or `interrupted`. A valid [private wait](CLOUDFLARE.md#private-receipts-and-waits)
can therefore time out in the client. Keep the error in the denominator.
Inspect the durable receipt and tool counts before temporary storage is
removed. Report that observation separately from a verified task readback.

The observation for an interrupted turn also records the partial text visible
before the host restart. Compare this with the persisted prefix, duplicate
request sequence and continuation status. The frozen grader still expects its
literal scripted fragment. For a draft, inspect the canonical destination,
review state and body separately. For a task, the model records work and
the fixture drives attachment, start, durable question and answer. Keep these
distinctions when reviewing failures. The independent
[quality diagnostic](../checks/live-quality-v1.md)
reads the same observations offline. Its phrase checks are diagnostic only.

## Measuring organizational outcomes

The [release decision check](CLOUDFLARE.md#release-decision-check)
exercises the assembled host. For a new comparison, keep frozen suites and
graders intact. Use the [chat fixture](../apps/cloudflare/checks/chat-fixture.ts)
and [subscription transport](../apps/cloudflare/checks/subscription.mjs)
to inspect [budgeted chat](ADAPTERS.md#api-admission-and-recovery).
Reconcile actual provider dispatches with receipts and SQLite. Count
attempts refused before dispatch and identify any unexpected extra requests.

1. **Freeze the world before the run.** Define the initial records and grants,
   scheduled changes, human decisions, known gaps, budgets and expected
   outcomes. Fix a reserve set of unseen cases. Give the model the job.
   Keep the solution, tool sequence and evaluator out of model inputs.
2. **Vary what matters.** Reverse which date is newer. Withdraw access
   before retrieval. Include a similar note for another team, a duplicate
   event and an unrelated change. Switch the recipient between a returning
   conversation and a new one. Require evidence for a correction and for
   abstention. A memorized Friday answer must fail on other dates.
3. **Run matched pairs.** Start each arm with isolated storage from the
   same initial state. Replay the same external events and decision rules.
   Let each arm retain its own subsequent work. Hold the model, SDK, tools,
   admission, time limits and approval requirements fixed. Alternate arm
   order. Capture actual request context and storage revisions at each
   decision. A context-only comparison tests the combined contribution of
   instructions and guard context. It cannot isolate a memory mechanism.
4. **Judge outcomes independently.** Use deterministic readback for IDs,
   revisions, scope, dispatch and receipts. Have reviewers blind to the arm
   judge factual support, usefulness, omitted blockers and unnecessary
   intervention. Preserve disagreements. Separate required decisions from
   human rescue such as locating a record or reminding the agent to continue.
5. **Report every attempt.** Publish numerators and denominators by task,
   arm and failure class, including errors and timeouts. Report finished
   deliverables and correctly blocked cases separately. Use all eligible
   downstream decisions for correction reuse and all required transfers for
   handoffs. Measure useful alerts over all alerts, and detected opportunities
   over all actionable events. Empty denominators are unmeasured.
6. **Count total work.** Include failed attempts, background reviews,
   attention, helpers and retries in token and elapsed-time accounting.
   Divide total estimated cost by accepted deliverables. Report no estimate
   for missing usage or zero accepted deliverables. Keep human minutes,
   time to first useful result and final acceptance separate. Compare
   complete matched runs and report variability across independent weeks.

Trace the earliest decision where the two arms diverge. If the source never
appears in the tool catalog, inspect the binding. If the model sees an old
index, inspect the turn hook. If current evidence reaches the model and it
still uses stale text, examine the decision and supporting instructions.
If storage is correct but the report claims delivery, inspect the receipt
and final answer. Preserve that distinction when deciding what to change.

### Memory and procedure review

| Decision | What to check |
| --- | --- |
| [Correction](REVIEW.md#source-corrections) | A stale source or target fails review. A valid decision changes only the approved revision and audience. |
| [Reuse](ORGANIZATION-MEMORY.md#applying-a-correction-across-members) | Inspect a second member's actual request. Verify that the approved procedure is usable without the first member's private excerpts or credentials. |
| [Discovery](ORGANIZATION-MEMORY.md#finding-and-comparing-related-notes) | Vary aliases, misleading labels, similar entities and effective dates. Score search rank, the first read and the final decision separately. Include cases where no memory should change. |
| [Follow-through](ATTENTION.md#scheduled-attention) | Vary source coverage and include work resolved in another conversation. Check checkpoints, duplicate actions and interruptions after restart. |

For an old experiment, use its [pinned report](IDEAS.md#evidence-overview)
to recover the exact build, protocol, sample and limitations. The standard
commands above run the checked-in suites.
