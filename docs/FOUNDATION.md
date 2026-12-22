# Portable organizational harness

The foundation is an organizational overlay on nanocode, not a connector or a
particular business workflow. Use `org-harness` for native-loop composition, or
`org-harness-core` and `org-harness-runtime` for the contracts and orchestration.
All three build natively and for WASM without the CRM workflow or a local daemon.

## Ownership

- Nanocode owns inference, native prompts, lifecycle hooks, gates, storage,
  backend drivers and brain/hand execution. The harness uses these primitives;
  it does not implement another inference loop.
- The Rust harness owns scoped organizational memory, review, prompt context,
  task continuity, attention and explicit approval boundaries.
- Hosts own identity, authenticated resource admission, model configuration,
  scheduling and transport. A host must reject unsupported capabilities.
- Optional workflow crates own vendor schemas, source protocols and business
  procedures. They cannot grant memory publication or external-action authority.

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

`org-harness-crm-core` and `org-harness-crm` live under `crates/workflows/`.
The local example app depends on them explicitly. Foundation crates and the
Cloudflare bridge do not. Existing workflow receipts, approvals, schemas and
stored state are unchanged; the adapter translates its day budget and media
metadata into the generic evidence contract.

Rust consumers of the former `org_harness::crm` or
`org_harness_runtime::crm` module should add `org-harness-crm` and use
`use org_harness_crm as crm`. Contract-only consumers use `org-harness-crm-core`.
No storage migration is required. No SDK fork change is needed for this split.

`scripts/check-foundation` verifies the dependency boundary and exercises the
same ephemeral extraction decisions natively and in WASM, including invalid
content, denied admission, revocation before release, partial output and redacted
provider failure. The workflow's own parity and integration checks remain
separate; none establish live model effectiveness.
