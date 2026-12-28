# Engineering principles and placement

Use the [system map](ARCHITECTURE.md#decision-map) to find the owner of a
decision. Check [SDK capabilities](SDK.md#existing-primitives-application-semantics)
and the [crate graph](../crates/README.md) before introducing a dependency.

## Engineering principles

1. **Use the smallest existing primitive.** Look up the [pinned API](SDK.md)
   and a working consumer. Use the SDK loop, logging, SQL, scheduling index
   and hand protocol directly. Keep generic improvements in the SDK.
2. **Bind once and check again.** The host supplies identity. Bind the
   session to the exact reviewed scope, model configuration and context.
   Recheck authority at use and before releasing sensitive results. A role
   describes work. It cannot grant access.
3. **Treat history as evidence.** Preserve time, source, gaps and uncertainty.
   Fetch the current revision before relying on a mutable claim. A prompt
   can guide discovery. Stored state decides whether a write may proceed.
4. **Separate audiences and decisions.** Keep raw inputs, transcripts and
   review excerpts private. Publish only a reviewed copy. Check copy
   endorsement, task acceptance, writer approval and readback independently.
5. **Recover by identity.** Persist the request and expected revision.
   On a lost reply, find the original receipt and inspect current state.
   Never infer failure from silence or repeat dispatched work on a new ID.
6. **Measure the actual path.** Exercise the Rust decision on both targets,
   then inspect the host request and resulting record. Keep scripted mechanics,
   model behavior, human judgment and deployed operation distinct.

## Architecture

Use the [system map](ARCHITECTURE.md) for object boundaries, decision owners
and a [diagram index](ARCHITECTURE.md#diagram-index). This view follows the
policy inside one bound session.

Follow one private session through the [local host](LOCAL.md#choose-a-mode)
or the [Worker](CLOUDFLARE.md#worker-and-adapter-coverage). Both use the
same Rust decisions. The local process supplies SQLite and native transport.
The Worker uses separate objects for organization records and private execution.

```mermaid
flowchart TD
    H["Host authenticates identity and selects resources"] --> T["Team reviews role, catalog and preferences"]
    T --> B["Immutable session binding"]
    B --> L["Nanocode native loop and recovery"]
    L -->|"Guard"| G["Rust HarnessPolicy"]
    L -->|"Tool call"| U["Scoped Rust tools"]
    G --> R["Current membership, records and task state"]
    U --> R
    L --> P["Bound provider through authorized transport"]
    L --> Q["Private gates and inbox"]
    U -.->|"Draft"| D["Draft revision"]
    D --> A["Separate writer approval and account check"]
    A --> W["Claim dispatch and reconcile readback"]
    Q -.->|"Eligible evidence"| E["Private learning proposal"]
    E --> C["Review audience, evidence and revision"]
    C --> M["Canonical memory"]
```

The approval arrows are distinct operations. A member may endorse wording
without any writer being installed. A model can propose a correction without
being able to publish it. See [writer states](ACTIONS.md#writer-lifecycle)
and [memory publication](ORGANIZATION-MEMORY.md#review-and-retention).

## Adding a capability

Start with the [SDK contracts](SDK.md#existing-primitives-application-semantics)
and [crate map](../crates/README.md). For example, to add a read-only source,
follow this path from consent to evidence.

| Step | Place the change | Demonstrate |
| --- | --- | --- |
| Identify the account and supported operation | [Catalog](CATALOG.md#admit-a-catalog) and authenticated host adapter | The reviewed identity, route revision and installed schema match. A disconnected account fails closed. |
| Check the source response | [Portable evidence](../crates/core/harness/src/evidence.rs) and [runtime reader](../crates/runtime/harness/src/evidence) | A partial page, empty success, stale detail and lost access stay distinguishable. |
| Expose a tool | [Brain](BRAIN.md#compose) and [installed guidance](PROMPTS.md#effective-catalogs) | The actual SDK request has the right tool and scoped instructions. Old bindings cannot silently switch accounts. |
| Decide what persists | [Memory](ORGANIZATION-MEMORY.md), [artifacts](DELIVERABLES.md) or [tasks](TASKS.md) | Inspect the record after restart and try the same request as a different member. Reading grants no permission to publish or send. |
| Integrate and document | [Host coverage](CLOUDFLARE.md#worker-and-adapter-coverage) and [verification map](IDEAS.md#verification-map) | Exercise both targets and the actual route. Document any adapter-only behavior, denial, recovery and live acceptance limits. |

A connector with department-specific procedures belongs in an optional
[workflow](#optional-workflows). A generic API that no installed primitive
can express belongs upstream. Keep [evaluation](EVALUATION.md#offline-nanoeval)
out of production dependencies.

## Ephemeral evidence

`evidence::media` defines a format, caller policy, attachment and strict complete
extraction parser. No peer ID, account name, day window, vendor, backend name or
business destination is required. Attachments deliberately implement neither
`Debug` nor `Serialize` to avoid incidental logging or durable serialization.
This is an API boundary, not an OS-memory erasure guarantee.

`evidence::extract` validates bytes, checks the caller's current authority before
processing and before releasing text, decodes UTF-8 locally, and invokes a
host-supplied bounded model future for binary content. Errors release no partial
text or raw provider failure. No automatic retry, tool execution, source fetch,
file write, memory save or action dispatch occurs here. Hosts compose the existing
nanocode ephemeral runtime and inline image/file inputs, and enforce exact model,
request, time and output budgets and supported format capabilities.

`file_bytes` bounds each decoded attachment. `total_bytes` is the caller's
collection budget; collection adapters must account for the whole selection
before extraction. Neither is a peak-memory bound: encoded data, reads and model
requests can coexist. Content must remain untrusted after extraction. A complete
model response is not independently verified OCR/ASR accuracy. Provider retention
is separate from local storage policy. Publication needs its own review.

## Optional workflows

The [workflow crates](../crates/workflows) live outside the shared runtime.
The local example app depends on them explicitly. Foundation crates and the
Cloudflare bridge do not. Existing workflow receipts, approvals, schemas and
stored state are unchanged; the adapter translates its day budget and media
metadata into the generic evidence contract.

See the [local CRM example](CRM.md) for the source-to-proposal workflow.
The shared runtime owns the evidence and review contracts. The local
adapter owns source configuration and translates provider-specific input.

For the runtime path see [one turn](PROMPTS.md#inside-one-turn) and
[review and retention](ORGANIZATION-MEMORY.md#review-and-retention).
