# Procedures and effective capability context

The Rust harness composes nanocode SQL, structured tools and native loop guards.
It has no connector installer, credential store, policy engine or parallel model
loop. A catalog describes **host-reviewed, already installed** capabilities; it
cannot create an account grant, approve an action or publish memory.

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

## Compose and refresh

1. Read the current catalog for the authenticated scope/account.
2. Select the member's personal preference snapshot, then call
   `CatalogStore::prepare(context, max_bytes)` or `context.with_catalog(record,
   max_bytes)`. This pins selected procedures, explicit writing references and a
   digest of the complete catalog. No catalog preserves legacy unconfigured use.
3. Review/register the resulting immutable `SessionBinding`. The local desk's
   new-session dialog displays the complete reviewed catalog and preference copy;
   changed review digests are rejected. Existing sessions show catalog drift.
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
discovery handles. Selected procedure bodies stay in bound instructions; other
procedure bodies are retrieved only when relevant. Model guidance keeps source
advice subordinate to user intent and explicit approvals. No model tool writes the
catalog, changes membership, approves an effect or publishes shared memory.

## Host controls

The local desk's authenticated `/api` accepts:

```json
{"op":"catalog_read"}
```

and `{"op":"catalog_replace","expected":null,"catalog":{...}}` for initial
admission, or the current revision for replacement. The Rust host chooses the
member scope and `local-imports` namespace; requests cannot choose another member.
There is no catalog-editing form yet. The existing session-review UI displays the
admitted catalog. An API client must satisfy the normal bearer and origin checks.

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
Legacy imported-source tools keep their existing document response shape. A real
installed source adapter consuming this compact contract remains an integration
gate; the portable fixture is not that acceptance.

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
quality. The remaining source-adapter and useful-foreground acceptance gates stay
visible in `docs/IDEAS.md`.
