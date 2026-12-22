# Carried nanocode patches

`scripts/bootstrap` applies these patches, in name order, on top of `nanocode.rev`.
`scripts/verify-sdk` accepts the SDK checkout only when its tree equals
`nanocode.rev` plus exactly these patches. Each patch is a change that should land
in nanocode itself. When it does, bump `nanocode.rev` past it and delete the patch.

## 0001-guard-request-turn-id.patch

Passes the host's request ID as `GuardInvocation.turn_id` on every backend. Claude and
Antigravity already did this. Codex passed an execution step ID (`<operation>:<n>`) to
its pre-tool guard, and Pi always passed its own generated turn ID. Only the guard's
turn ID changes: tool contexts, events and durable records keep their IDs, and
`GuardInvocation` keeps its shape.

Org-harness needs this so its loop guard can key decisions on the host turn rather
than the session, for example to check who sent the turn in a shared space.

The patch does not close these gaps:

- No guard runs when nanocode reads a steer into a turn. A guard learns about a steer
  only from the host, so a steer whose sender lost access can still reach the model
  once before the next tool call is blocked.
- A turn without a host request ID still gets a backend-generated ID.
- No nanocode simulator invariant covers this yet.
- The Cloudflare agent WASM is built from the unpatched `.deps/nanocodex` checkout.
  It uses only the Claude backend, which already passes the request ID.

Upstream status: not yet in nanocode. nanocode takes changes only as direct pushes to
`master`, so a maintainer has to apply it there.
