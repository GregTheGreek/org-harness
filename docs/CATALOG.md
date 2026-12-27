# Procedures and effective capability context

The Rust harness composes nanocode SQL, structured tools and native loop guards.
It has no connector installer, credential store, policy engine or parallel model
loop. A catalog describes **host-reviewed, already installed** capabilities; it
cannot create an account grant, approve an action or publish memory.

## Which record answers the question?

| Question | Read | Check before proceeding |
| --- | --- | --- |
| What did the host install? | [Host health](#host-diagnostics), `catalog_read` and the actual [tool manifest](CLOUDFLARE.md#behavioral-endpoints) | Compare account configuration, tool definitions and provider/model with the binding. A recorded account may be unavailable. |
| What guidance is active? | [Selected procedures](#compose-and-refresh), [server guidance](#server-guidance) and [reviewed guides](#reviewed-connection-guides) | Inspect the exact revision in the model request. Discovery can return unselected metadata. |
| Is a fact current? | [Source detail](#compact-source-results) on the exact account | Verify identity, observation time, omissions and coverage. A catalog listing cannot answer this. |
| Did the account change? | [Recovery](#account-recovery) and [session review](LOCAL-DESK.md#session-identity-and-recovery) | Preserve prior work, replace the catalog against its revision and review a new binding. Never migrate credentials or approvals. |

## Admit a catalog

A `catalog::CatalogStore` is keyed by the exact organization/member/project
`Scope` and the session's `read_account` namespace. It stores:

- `execution`: exact provider and model, not a default or fallback;
- `accounts`: stable account ID, service, label, self identity, opaque connection
  configuration revision and available/unavailable health with a redacted reason;
- `capabilities`: stable ID, exact account, and the installed function tool's name,
  description and JSON parameters. Use `ToolContract::from_definition` instead of
  maintaining a second schema;
- `procedures`: versioned `Procedure` records with required capability IDs;
- `selected`: procedures whose bodies belong in the immutable session context;
- optional `writing`: platform plus IDs of explicitly selected **personal
  preference** memories. Their existing revisions/bodies remain in the preference
  snapshot; there is no second voice store or implicit organizational sharing.

Identity lists and reference lists must be unique and sorted. Missing accounts,
ambiguous tool names, missing procedure dependencies and invalid schemas are
errors, not filtered entries. State, context and tool results obey caller-provided
byte/page budgets; an oversized record errors rather than silently truncating.
Accounts need not have capabilities, but they must not be advertised as usable
verbs without installed, account-bound tools.

The authenticated host supplies truthful metadata, authentic implementations,
account-specific routing, grants, timeouts and secrets. Do not include tokens,
connection URLs containing secrets or private transcripts in the catalog.
Configuration revisions must change when effective routing/configuration changes;
renaming a wrapper while retaining a stale implementation is not refresh.

`replace(expected, catalog)` creates with `None`, or compares the current revision
before replacing with `Some(revision)`. It reads back the committed result. A lost
reply or conflicting readback can leave a committed change: read current state
and review it; do not blindly retry or assume no write occurred.

## Server guidance

A host can select the reviewed text from Nanocode MCP
`InitializeResult.instructions` for a connected account. Include this optional
field **inside** the catalog supplied to `catalog_replace` on either host.

```json
{
  "server_instructions": [
    {"account":"team-calendar","configuration":"v3","instructions":"Check the event time zone before comparing availability."}
  ]
}
```

Use the exact account ID and configuration revision. Rust callers can use
`Catalog::with_server_instructions`. Admission converts each selection to a
versioned procedure with the reserved ID `org-server-guidance-v1.<account>`
and the exact set of capability IDs for that account. Duplicate selections,
unknown or unavailable accounts, absent capabilities and stale revisions fail.
The usual installation check still verifies each actual tool contract.

Catalog readback contains the resulting procedures and selected IDs. When
replacing guidance, remove the old generated procedure and selection before
supplying the new field. Reusing stale generated guidance after changing the
account configuration fails. Review a new session after replacement. Never
pass raw server output, credentials or unreviewed instructions through this
path. Guidance cannot authorize actions or substitute for live evidence.

## Reviewed connection guides

The [connection review](CLOUDFLARE.md#connection-learning) can propose one
procedure per account. Inspect the cited issues, uncertainty and previous
procedure before editing a complete replacement. The reviewer chooses
whether to select it. Saving without selection leaves it discoverable
and removes any previous selection for this ID.

Rust derives `org-connection-guide-v1.<account>` and the required tools from
the installed read adapter. The revision covers the account, service,
label, viewer identity, configuration, exact tool definitions and reviewed
text. The catalog rejects mismatched revisions. Remove stale guidance and
its selection before replacing a route. A digest detects drift and conveys
no credential or permission.

Approval compares the current catalog pin and previous procedure, preserves
unrelated entries and returns the saved procedure and new pin. Use a new
reviewed session to pick it up. Evidence references stay in the private
review until discard. The procedure supplies instructions only. Verify
current facts using the authorized source.

## Learn from a private conversation

The hosted desk exposes `procedure_learning` on the authenticated API.
The [Rust review](../crates/core/harness/src/conversation/procedure.rs)
keeps one versioned draft per private session in SQL. The host uses the
session's provider and model for two separate tool-free passes. Each pass
allows one request under the host review byte and time limits. There is
no background extraction, connector access or scheduling in this flow.

1. Pick the first and last request IDs of a successful example from
   `conversation`. Use its current revision inside `window`. The outer
   revision comes from the procedure review, initially zero.

   ```json
   {"op":"procedure_learning","session":"session-id","command":{"op":"extract","revision":0,"window":{"revision":4,"first":"first-request","last":"corrected-result"}}}
   ```

   Rust selects a contiguous, bounded range ending in a completed answer.
   It rejects running, interrupted, automatic and textless examples. The
   model gets private prompts, responses and corrections confirmed in
   model input. It must cite the final turn and each confirmed correction.
   For sessions with a pinned catalog, [tool observations](../crates/core/harness/src/conversation/procedure/method.rs)
   pair calls with results by fingerprint. Only a completed call matching
   a currently available capability can supply top-level field names and
   JSON types. A failure, explicit error, clipped result, unknown field or
   unmatched call supplies no example. The observation stores fingerprints
   and types, leaving argument values and result bodies out. A turn can
   contribute up to twice the host page limit in observations, one each
   for a call and result. A larger window needs a narrower selection.
   Earlier sessions can lack these observations. Check the proposed
   method against the working result since completion cannot prove data quality.

2. Keep the same envelope and replace `command` in each subsequent call.
   Use `{"op":"read"}` to recover the current revision. Inspect
   `proposal.evidence`, answer the two scope questions by editing the copy,
   and submit the full generalized method. Remove identifiers, examples,
   secrets and personal details. The copy checks catch direct echoes and
   some obvious identifiers. Human review remains necessary.

   ```json
   {"op":"edit","revision":2,"copy":{"id":"period-report","title":"Closed period report","description":"Report the last closed period","inputs":{"period":"Closed period","account":"Account to review"},"required":[],"steps":["Check the period has closed before reporting."],"output":"Account, period and total","checks":["Compare the total to the closed ledger."]}}
   ```

   Choose a fresh ID and sorted, unique, available capability IDs. Separate
   the reusable method from incidental work. Say which result needs each
   input, when optional steps apply and what the corrected output must
   exclude. Review `review.procedure`. The revision binds the copy and
   rendered instructions. Editing again invalidates prior rehearsal.
   Already installed versions stay pinned. If an older pending review no
   longer matches the rendered instructions, edit and rehearse it again
   before approving the new copy.

3. Rehearse with fresh values for every variable and new sample facts.
   The model gets the title, description, method, required capabilities,
   sample inputs and facts. The catalog ID, revision, expected text and
   forbidden text stay out of the request. Rust compares exact substrings.

   ```json
   {"op":"rehearse","revision":3,"sample":{"inputs":{"period":"Q3","account":"Beta"},"facts":"Beta closed Q3 at 90.","contains":["Beta","Q3","90"],"excludes":["Q4"]}}
   ```

   A failed check returns `edited` and `rehearsal_failed`. The response lists
   zero-based indices into `contains` and `excludes` in `checks.missing` and
   `checks.excluded`. `empty` and `source_overlap` flag other failures. No
   rejected output or approval proof is returned. If the method mentions
   material the person excluded, inspect every section, revise the rule and
   try a fresh example. Inspect the successful `ready` output before approval.
   A passing example provides
   no guarantee of behavior on other inputs.

4. Send `{"op":"approve","revision":5,"proof":"returned-proof"}` with the
   exact values from that review. Approval saves only the reviewed
   procedure in the member's catalog, unselected. With no previous catalog
   it creates an empty one for that execution profile and adds the method.
   There are no new accounts, tools, standing grants or writer approvals.
   Review a fresh session to [invoke it](#invoking-a-procedure).

After a lost response, read the review. `approved` records consent.
`catalog_status: present` confirms the exact copy in a current catalog
read. For `unconfirmed`, inspect `catalog_read` and reconcile changes before
starting another review. Never replay an uncertain installation. A changed
conversation or catalog blocks an older review from proceeding. Read and
`{"op":"discard","revision":5}` remain available after catalog drift.
Discard clears the review without removing installed procedures or
cancelling an already admitted write. Discard a stranded extraction or
rehearsal before starting over.

The [portable check](../checks/procedure-contract.rs) covers correction
evidence, negative examples, stale tests and catalog admission. The
[hosted check](../apps/cloudflare/checks/procedure.ts) exercises the private
review across restart and invokes the result in a new chat.

## Revise a procedure after repeated use

Use this when separate conversations exposed the same problem with an existing
method. A member chooses the examples. No scheduled scan reads other chats.
The review changes the instructions of one procedure in the member's catalog.
Its ID, title, description, required capabilities and selection stay fixed.
Reserved server and connection guidance have their own review paths.

1. In each private hosted conversation, page through confirmed invocations with
   the same authenticated `procedure_learning` envelope as above.

   ```json
   {"op":"procedure_learning","session":"current-chat","command":{"op":"uses","window":{"limit":10}}}
   ```

   The result gives the conversation revision, `uses` with request, ID and
   procedure revision, and `next` for `window.cursor`. An empty page can have
   another page. The SQL observation stores a fingerprint of the invocation.
   Rust checks the human slash command and the matching catalog context in a
   successful provider request, then requires a completed answer. Earlier
   chats without a receipt, generated turns and interrupted work do not count.
   This confirms delivery. Read the result to judge whether the method worked.

2. Choose two or three distinct chats with the same current catalog pin.
   Each window starts with one verified use of that procedure and ends
   with a completed result. Include the human follow-up, or use a single
   turn with a correction confirmed in model input. Use actual receipt IDs
   and revisions. The combined windows must fit the host page and byte limits.

   ```json
   {"op":"procedure_learning","session":"current-chat","command":{"op":"refine","revision":0,"id":"period-report","expected":"procedure-revision","window":{"revision":7,"first":"use-b","last":"repair-b"},"prior":[{"session":"earlier-chat","window":{"revision":5,"first":"use-a","last":"repair-a"}}]}}
   ```

   The host reads each window from its owning session. The model compares
   the current method with the selected examples in isolation. A follow-up
   alone does not establish a correction. Temporary, conflicting, uncertain
   or already covered requests should produce `kept` with a reason. That
   state cannot be installed. Discard it to start a new review.

3. For `proposed`, inspect `change.why`, both questions, the current catalog
   and the proposed instructions. The evidence labels number the prior
   chats in order, then the current chat. Check for contrary examples,
   harmful omissions or copied details. Use `edit` with the complete copy.
   Rehearse on two fresh samples. Exercise an existing requirement first,
   then vary the inputs and facts to test the repair. Set meaningful
   `contains` and `excludes` checks for each. The host rejects repeated
   inputs or facts after case and whitespace normalization.

4. The first pass stays `edited` with its output in `change.regression`.
   A failed check gives no approval proof. Editing resets both tests.
   Inspect both outputs before using the second pass's `ready` proof
   with `approve`. Approval replaces the exact catalog revision. Verify
   `catalog_status`, review a fresh session and invoke the same slash command.

The review keeps source references and a digest. It rechecks selected
conversations before inference, on return, and before accepting approval.
Changes require a fresh review. These reads span session objects and are
not one distributed transaction. Catalog installation compares the current
revision and preserves unrelated entries. Recovery follows the same
readback rules as a new procedure. No conversation, receipt, sample, prior
action consent or rehearsal output is installed alongside the method.

## Transfer one procedure

Use the authenticated Team API on either host. Start with a reviewed
catalog on each side. The source and destination members each use the
`catalog.pin` from their own `host_health`. Each command operates on the
caller's catalog only.

1. Export the exact method. The result contains only `procedure` with its ID,
   revision, title, description, required capability IDs and instructions.
   Review all of that text before sharing it. Free text may contain names
   or examples. No transcript, catalog, connection configuration, credential,
   approval, rehearsal record or schedule is attached by the transfer.
2. At the destination, preview the original procedure. Review the final ID,
   method text and the local capability, tool and account routes in `targets`.
   Compare their meaning with the source method. Matching IDs alone cannot
   prove that two tools behave alike.
3. Approve using the **original** procedure and the proof from this preview.
   Check the returned ID and new pin. A stale target pin or changed method
   requires a new preview. If the reply was lost, check `catalog_read`
   before considering another import.

```js
const { procedure } = await source({
  op: 'procedure_transfer', pin: sourcePin,
  command: { op: 'export', id: 'weekly-brief', expected: 'v3' }
})
const target = { op: 'procedure_transfer', pin: targetPin }
const preview = await destination({ ...target, command: { op: 'preview', procedure } })
// The receiving member reviews preview.procedure and preview.targets.
const receipt = await destination({
  ...target, command: { op: 'approve', procedure, proof: preview.proof }
})
```

[Import](../crates/runtime/desk/src/desk/team/transfer.rs) adds one procedure
and verifies readback. A case-insensitive name collision gets the first
free suffix starting with `-2`. Reserved `org-` names, `compact`, missing
capabilities and recorded unhealthy dependencies are refused. The copy
starts unselected. Existing procedures, selections and grants stay intact.
A changed pin requires [session review](#review-a-capability-change).
The import authorizes neither tool access nor scheduled execution.

## Compose and refresh

1. Read the current catalog for the authenticated scope/account.
2. Select the member's personal preference snapshot, then call
   `CatalogStore::prepare(context, max_bytes)` or `context.with_catalog(record,
   max_bytes)`. This pins selected procedures, explicit writing references and a
   digest of the complete catalog. No catalog preserves legacy unconfigured use.
3. Review/register the resulting immutable `SessionBinding`. The [Team API](../crates/runtime/desk/src/desk/sessions.rs)
   returns the complete catalog and preference copy for review. A changed
   digest prevents creation. `sessions` reports `catalog_drift` on existing bindings.
4. Compose using the Rust harness and authentic installed tools. The composer
   checks the exact provider/model and every available catalog capability's
   description/schema. An unavailable account's advertised tool cannot remain
   installed. A catalog is a reviewed subset of installed tools, not an allowlist
   replacing existing tool-specific grants or approvals.
5. Use `Brain` authorization at native guards **and provider dispatch**. The local
   operator and hosted chat do so. Custom embeddings use `authorize_requests` or
   an equivalent current-authority dispatch boundary; `Session.connect` alone is
   not a complete transport authorization layer.
6. After catalog change, review a **new session**. Old sessions and derived tasks
   stop at their next checked boundary; they are never silently rebound. Local
   model-created tasks inherit the parent's reviewed context. Explicit new task
   creation selects current context, without starting execution or granting an
   external action. There is no automatic stale-task migration.

There is no hot-swap API here. Native next-call fixtures verify replacement
context rather than merely rebuilding wrapper objects. SDK tool mode, effort,
transport and secret refresh remain host/SDK settings; expose a new setting only
with its own effective-change check. Historical prompts/transcripts are not erased
when a catalog or preference changes.

## Review a capability change

1. Read `host_health` for the current catalog pin. After replacing a catalog,
   call `{"op":"catalog_refresh","pin":{"revision":2,"digest":"<current>"}}`.
   Optional `from` selects a specific old pin. Optional `exclude` omits the
   initiating session from the review list. These filters never exempt a
   stale session from the existing execution guards.
2. Inspect `review` and `expected_tools`. The authenticated desk selects
   active-list operator sessions on this member, project and read account
   whose catalog differs. The full catalog is the unit of review. The
   response contains no account labels, prompts, tool descriptions or
   credentials. No session changes during inspection. Check symptoms such
   as sign-in failure separately through [host diagnostics](#host-diagnostics).
3. Use the chosen entry's `previous` and `role` when reviewing a replacement
   session. Check its new catalog and digest before creation. The next
   private foreground turn constructs its host tools again. A changed
   runtime connection can affect that turn without granting new permission.
4. Read `{"op":"conversation_receipt","session":"<session>","request":"<id>"}`
   from the hosted desk. Compare `inputs.catalog` to the selected pin, then
   compare `expected_tools` to `inputs.declared`. A configured name in
   `unconfirmed` lacks a matching declaration. Recheck host health and the
   installed tool shape before relying on a change.

The [projection](../crates/runtime/harness/src/prompt/inputs.rs) examines
the first observed successful root request at the SDK dispatch boundary.
It records role revision, configured tool names seen or unconfirmed,
context kinds, HTTP status and application-level attachment metadata.
`bound_files` counts pinned documents. For inline images, `bytes` and
`mime` describe the admitted image. `unchanged_in_request` requires an
exact match in the corresponding input. The host has no evidence of edits
made before upload. An unconfirmed image could be absent or transformed.
No prompt, image, tool arguments, attachment names or context text enter
the metadata record.

A receipt describes the SDK request and transport status. A relay may
change it. It cannot prove the model used a tool, read a document or
completed an external action. The metadata is private and optional.
An older, interrupted or oversized turn can lack it. This check covers
private hosted foreground turns. Space, task and autonomous turns retain
their own receipts.

## Invoking a procedure

Start a private desk message with `/procedure-id` and optional arguments.
For example, `/weekly-review Check this week's handoffs` uses the reviewed
`weekly-review` procedure for this turn. The ID must be the whole leading
token. Matching ignores ASCII case. A collision requires a catalog correction.
Inline mentions, unknown commands, `/compact` and sessions with selected
attachments get no procedure expansion. The original message stays intact.

A bare invocation requests the full method. A narrower request selects the
work to do this turn. For example, `/weekly-review List only overdue handoffs`
uses the relevant evidence and exclusions. It should skip drafting messages
and asking for recipients when those steps serve a different output. Ask
only for information essential to the requested result.

Rust checks the bound catalog and required capabilities. For a selected
procedure, `catalog.invoked` identifies the existing body by ID and revision.
For any other matching procedure in that same catalog it supplies the body
directly, including matches beyond the discovery page. The rendered context
still has to fit its byte budget. No session pin, model, tool grant or approval
changes. Later turns can retain prior context in history. The host only
injects the invocation on the requested turn.

## Discovery in the native loop

All brain manifests expose three read-only structured tools:

| Tool | Arguments | Result |
| --- | --- | --- |
| `org_catalog_list` | `kind`: `accounts`, `capabilities` or `procedures`; optional `after` stable ID | Bounded metadata page with catalog pin and `next` |
| `org_procedure_read` | `id`, exact `revision` | Approved procedure body and required capabilities |
| `org_capability_read` | `id` | Exact tool descriptor, account health and configuration revision |

Unconfigured discovery is **unavailable**, not an empty list of connected
accounts. Exhausting a catalog page says nothing about source-data coverage.
Discovery does not dynamically install schemas: a returned capability must already
match the tool surface used by the native runtime. Unknown cursors, stale versions,
foreign scopes, missing capabilities and changed catalog pins fail explicitly.

The turn context carries account/self metadata, catalog identity, selected IDs and
a bounded first page of metadata for unselected procedures. Continue with
`org_catalog_list` using `kind: procedures` and the supplied cursor. With an exact catalog pin, the brain also puts account IDs and
self identities in the [bound prompt](PROMPTS.md#session-continuity). This preserves
identity through compaction while guards recheck the current catalog. Selected procedure bodies stay in bound instructions; other
procedure bodies are retrieved only when relevant. Model guidance keeps source
advice subordinate to user intent and explicit approvals. No model tool writes the
catalog, changes membership, approves an effect or publishes shared memory.

## Host diagnostics

Post `{"op":"host_health"}` to the authenticated Team API on either host.
This member-scoped read requires host authentication. It needs no active
session, provider credential or external call. It reads the recorded
catalog without triggering default attention. Check [read side effects](CLOUDFLARE.md#reads-that-can-start-work)
before using a hosted owner snapshot or the owner-only `settings` command.

`catalog.status` is `unconfigured` or `recorded`. A recorded catalog includes
its exact pin, account IDs, configuration revisions, recorded status, capability
IDs with their account and the available subset. The Worker can install
the first catalog during [attention or connection learning](CLOUDFLARE.md#reads-that-can-start-work).
Actual installation checks and current connector authorization still apply.
Free-form failure text, labels, self identities and schemas stay out of this
response. A report that exceeds the host byte policy fails explicitly.

`hand.status` describes the local desk transport. The host Worker reports
`unsupported` here. Use its separate [development hand controls](CLOUDFLARE.md#development-machine)
for eligible task sessions. `detached` means no local attachment. `attachment` includes its ID, session, read account,
catalog pin if any, limits, expiry and connection phase. A stopped transport
reports a fixed recovery hint without exposing the endpoint, bearer or full
session binding. A connected transport alone cannot authorize computation.

## Account recovery

1. Read `host_health`. Submit the exact account, configuration and catalog pin
   to the same authenticated Team endpoint. Include `session` to diagnose a
   private foreground binding. Omit it when startup failed before creation.

   ```json
   {"op":"account_recovery","account":"issues","configuration":"v2","pin":{"revision":3,"digest":"…"},"session":"…"}
   ```

2. Follow `next`. For `repair_connector`, inspect that account through the
   trusted host. Keep model sign-in separate. After checking the connector,
   review the updated catalog and use the existing `catalog_replace` operation
   with the expected revision. No repair command changes credentials or grants.
3. Read `host_health` again and repeat the diagnostic using the current identifiers.
   Stale pins and configurations are refused. For `review_replacement`, review
   and create a new session. Preserve the old conversation and any pending drafts.
   For `verify_installation`, run the host's normal tool and account checks.

The response lists affected capability IDs. `live_verified` is always false.
The diagnostic reads scoped records without starting inference, contacting a
connector, editing memory, accepting a task or retrying an action.

## Host controls

Both [Team hosts](CLOUDFLARE.md#worker-and-adapter-coverage) accept this
read through `POST /api`.

```json
{"op":"catalog_read"}
```

Send `catalog_replace` with the complete `catalog`. Set `expected` to `null` for
initial admission or the current revision for replacement. The Rust host chooses the
member scope and `local-imports` namespace; requests cannot choose another member.
There is no catalog-editing form. Session-review commands return the admitted
catalog. Authenticate with the local bearer or Worker Access identity and
meet the corresponding origin checks.

Cloudflare's internal organization RPC accepts `catalog_read`, `catalog_replace`
with authenticated `scope` and `account`, and `context_review` with `scope` plus
an unpinned context. The host authenticates these commands and chooses their
scope; do not expose the RPC as an unauthenticated public endpoint. Model tool
calls cannot invoke these commands. Rust `installation` checks the descriptors
assembled by the thin TS session wrapper before native runtime startup. A
configured catalog requires explicit `provider` and `model` in `Session.connect`.

## Compact source results

`evidence::CompactRecord` carries stable ID, useful summary, provenance, explicit
omissions and either an exact account-qualified capability/detail ID or an
unavailable reason. It fits inside existing `SourcePage`/`SourceReader` coverage:
partial, unavailable and checked-empty remain different states.

An adapter calls `validate_compact_page(catalog, page)` before exposing a page,
then feeds it through the existing coverage accumulator. Validation checks account
configuration, health, identity, provenance and detail routing; it neither
summarizes nor fetches data. A summary is still untrusted content, not authority.
Legacy imported-source tools keep their existing document response shape.

For a paged [`SourceReader`](../crates/core/harness/src/evidence.rs), verify
the account, connection revision, requested cursor and cursor progression
on every page. Keep observed records labelled incomplete after an error.
A final page timestamp describes the end of observation. A complete traversal
cannot rule out late arrivals or prove a consistent provider snapshot.

The [Worker GitHub Issues source](CLOUDFLARE.md#github-issues) installs this
contract for a reviewed account. The [Rust adapter](../crates/runtime/harness/src/evidence/github.rs)
compares the scope, account, configuration, viewer, repository and both tool
contracts with the session's pinned catalog. It checks response identity
on every page and detail read. The desk's `local-imports` catalog namespace
is separate from the source account in each result. [Scheduled attention](CLOUDFLARE.md#scheduled-attention)
uses the same Rust query and decoder. It requires the full page chain before
advancing a checkpoint. The separate `task_reads` host choice is visible in
the reviewed account label and changes the pin.

- A listing carries the account, configuration, repository, observation
  time, issue node IDs, state, titles, URLs, update times and omitted fields.
  `detail_inputs` binds the issue number, node ID and update time. Model text
  cannot provide an arbitrary cursor or number for a network request.
- For a single tool call a complete listing fits in one page, including a verified empty listing.
  A page with more results is incomplete. A suffix is incomplete even at
  the last cursor because it excludes earlier pages. Sorting by update time
  allows entries to move between calls. Use fresh detail for a decision.
- A detail result covers one issue. Its summary includes the body and
  identifies the omitted comments and linked content. Changed identity or
  update time withholds the body and requires a new listing.
- HTTP and GraphQL errors withhold partial data and return incomplete
  coverage with repair guidance. Check account access, wait for rate limits
  or refresh the listing as indicated. Scope and catalog changes can stop
  the session outright. A byte refusal requires a smaller page, and one
  oversized issue can remain unreadable.

## Deferred reads

A trusted adapter can use [`Team::deferred_read`](../crates/runtime/desk/src/desk/team/deferred.rs)
when a provider accepts a lookup and finishes later. It must admit only
read operations, validate arguments, bind the real provider ticket to
that query and recheck credentials before transport. There is no model
tool for reporting provider outcomes.

1. Supply a claimed foreground session and a stable request ID with the
   exact reviewed account, capability and arguments. Only a fresh
   `Step::Claim` returning `Claimed` permits the adapter's first lookup.
   After a lost response, use `Step::Read`. `Unconfirmed` requires
   reconciliation. Never infer permission to relaunch from elapsed time.
2. Use `Step::Report` with the receipt revision and `Waiting` plus the
   ticket, or `Rejected` with an explicit reason. Poll that ticket through
   the same adapter. Submit compact pages against the latest revision.
3. Inspect coverage separately from job status. An incomplete page or
   failed lookup proves no absence. A complete empty result covers only
   the bound request. Changed account, configuration, catalog, session or
   query invalidates reuse. Deleting the session removes its receipts.

SQL retains a request digest, ticket and compact evidence. Keep credentials
and raw bodies out of all fields. The host supplies polling and transport.

## Inspect observed JSON

Use `org_inspect_shape` in Code Mode on a result already obtained under
the current grant (`{sample: {value: result}}`) or an exact private JSON
revision (`{artifact: {id, revision}}`). Supply one input. A reference read
includes the artifact digest. The tool makes no provider request and
never promotes a sample into a trusted schema.

Read `candidate_collections` and `scalar_paths`. A path such as
`["items",null,"account.id"]` means each element of `items` has a
possible key named `account.id`. Keys can themselves be sensitive.
Array sizes describe the observed arrays. `stats.visited` counts nodes
actually inspected. `truncated` signals the host path budget was reached.
Check the requested fields and filters inside the computation. Return
only the requested result. The host enforces a separate result byte bound.

## Resolve conversation members

An adapter supplies complete per-thread rosters of canonical identities to
[`SourceReader<ThreadRoster>`](../crates/core/harness/src/evidence/roster.rs).
Call `find_thread` with the available account and exact participant IDs
after the last page. The resolver excludes the account itself, collapses
duplicates and compares whole sets. A larger group cannot stand in for
a direct conversation. Keep `Missing`, `Unique` and `Ambiguous` separate.
Incomplete coverage, conflicting rosters and account changes are errors.
A unique match still requires a current parent message, reviewed recipients
and the ordinary [action approvals](ACTIONS.md).

## Checking what the model sees

The [procedure-context task](../evals/procedure-context) installs two procedure
records and selects one through the reviewed workspace flow. Its verifier
checks the first provider request for the selected body and account identity,
and for absence of the unrelated body. The synthetic recall cases store a
reference note instead. A missing catalog and an empty memory search are
different results. The Rust policy checks the immutable catalog pin when
selecting guidance. Without a pin it advises skipping unavailable lookups.
With a pin it directs the model to reuse selected bodies and account metadata.
The model can still request missing records or check fresh evidence. A
selected procedure never bypasses installation, drift or approval checks.

## Verification

- `scripts/check-catalog`: identical native/WASM SQL contract results, including
  explicit personal writing references, stale pins, CAS, bounded discovery,
  current model/schema checks and scope/root isolation.
- `scripts/check`: local desk review/replacement, task context inheritance,
  actual native backend requests and existing memory/approval regressions.
- `scripts/check-cloudflare`: all four supported native loops in local workerd,
  procedure/account discovery, effective replacement and restart, hostile recalled
  advice with denied foreign-scope arguments, mid-tool drift and current egress
  authorization, plus existing private review/chat/hand checks.

These are credential-free scripted checks, not live connector health, semantic
usefulness, prompt-injection immunity, cloud deployment or comparative model
quality. [Source checks](../checks/github-contract.rs) compare native and
WASM requests, results and failures. [Worker checks](../apps/cloudflare/checks/host.ts)
cover account preview, invalid inputs, unavailable tools, stale detail,
refreshed evidence, denied reads without retry, private brief readback,
catalog drift and approved guidance in a fresh conversation.
[Connection checks](../checks/learning-contract.rs) cover private review,
independent approvals, concurrent corrections and stale procedure revisions.
Live access and human assessment remain separate gates in [the ledger](IDEAS.md).
