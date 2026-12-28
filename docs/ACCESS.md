# Access control

The [Worker](../apps/cloudflare/host/Worker.ts) authenticates requests and
gates host controls. Rust checks current membership, scope and grants on
organization records. Each operation enforces its own boundary. Before
inspecting a live account, check [which reads can start work](CLOUDFLARE.md#reads-that-can-start-work).

## Layers

```mermaid
flowchart TD
    A["Cloudflare Access sign-in"] --> W["Worker verifies the Access token"]
    W --> M{"Owner email or configured member?"}
    M -->|"No"| X["Refused"]
    M -->|"Yes"| R{"Current Rust membership and scope?"}
    R -->|"Revoked or denied"| X
    R -->|"Allowed"| P["Principal and project"]
    P --> C["Private threads, personal memory, drafts"]
    P --> S["Spaces the member belongs to"]
    P --> O["Organization memory and work summaries"]
    S -->|"Contributor sends"| SA["Space session and authorized shared notes"]
```

1. **Sign-in.** Cloudflare Access protects the hostname, and the Worker
   verifies the token for the client, API, image and account routes. Machine
   connections and Git forwarding use separate grants under `/hand/`. See
   [Host Worker](CLOUDFLARE.md#host-worker).
2. **Membership.** One Worker serves one organization. The configured owner
   email becomes the owner on first sign-in. `members` in the deploy
   settings maps other emails to a principal and a project; every other email
   is refused. A member the owner revoked stays revoked.
3. **Scope.** Every command runs in a scope of organization, principal and
   project. The host derives identity from sign-in. A turn uses its reviewed
   binding. Dedicated controls such as `model_roles` and `catalog_replace`
   configure future selections. Distinguish the [installed Worker routes](CLOUDFLARE.md#worker-and-adapter-coverage)
   from the [directory adapter](ADAPTERS.md#hosted-directory-api).

## Roles

| Role | Where it applies | What it allows |
| --- | --- | --- |
| Organization owner | The whole organization | Everything a member can do, plus team membership (`team`, `team_set`), roles, settings, the model plan, the connected-account catalog, teammate sign-in history, procedure upgrades and the development machine controls. Manages and deletes any space. Cannot be changed or revoked through the API. |
| Member | Their own scope | Private threads, personal memory, their project memory, read access to organization memory, and creating spaces. A member the Worker admits from `members` gets project write and organization read; the owner changes grants with `team_set`. |
| Space owner | One space | The member who created it, always a contributor and never removable. Adds and removes people, archives, reopens and deletes the space. |
| Space contributor | One space | Posts, mentions `@agent`, stops a reply, approves the space's drafts, starts, follows up, answers, edits, accepts or cancels its tasks and publishes reviewed copies under their own grant. |
| Space viewer | One space | Reads messages, sessions and documents. Cannot post, direct a reply or manage. Reading can wake work for a contributor. |

Agent role instructions (`executive`, `business-development`) are a
separate concept: they set how the agent operates, not what a person may do.
Only the owner edits them. See [Roles](LOCAL.md#roles).

## Member scopes and Spaces

[Scope](../crates/core/harness/src/context.rs) identifies an organization,
principal and project. `is_member()` recognizes a member-shaped scope.
`space_id()` requires a matching reserved pair. Neither establishes access.
The directory checks current membership and grants before a command runs.

A project groups memory by project ID. Two members can share project notes
without sharing Threads or belonging to the same Space. Inviting someone to
a Space grants no access to the inviter's project notes.

- **Member scope.** Each member's private Threads, personal memory, imports,
  drafts and task details stay in their own scope. Active members can see
  [organization work](TASKS.md#organization-work) summaries, including new
  task titles and progress. That visibility grants no right to direct the task. See
  [Membership and shared learning](ORGANIZATION-MEMORY.md).
- **Spaces** are invite-only shared chats. Nobody discovers a space they
  are not in. Each post rechecks current space and organization membership,
  so removed or revoked members lose the history at once. A refused space
  operation answers 409 without saying whether the space exists. See
  [Spaces](SPACES.md#spaces) and [Shared spaces](ORGANIZATION-MEMORY.md#shared-spaces).
- **Space scope.** The reserved [principal and project](../crates/core/harness/src/identity.rs)
  are `space:<id>`. The [account](../crates/runtime/team/src/api/spaces.rs)
  is `space-<id>`. Each space has its own drafts, tasks, documents, imports,
  learning queue and notes.

## Memory audiences

[`Audience::resolve`](../crates/core/harness/src/memory/types.rs) turns an
audience and the caller's scope into one `MemoryScope`. The serialized
`space` field on a memory is that storage key, including its visibility.
Only the reserved project of a Space holds that Space's shared notes.

| Audience | Who reads | Who writes |
| --- | --- | --- |
| Personal | The member | The member and their private threads |
| Project (or space notes) | Members of that project or space | Members with a project write grant, space contributors and their space agent for that space’s own notes |
| Organization | Every active member | Members with an organization write grant, through explicit review |

[Conversation memory](ORGANIZATION-MEMORY.md#remember-requests) updates
automatically within the existing audience. Sharing a personal note or
publishing a space note to the organization requires a member to review
the exact text, evidence, uncertainty and audience.

## The agent in a space

- Runs in the space's own session with the space's account, organization
  memory and the space's notes. It never reads any member's personal
  memory, preferences, private transcripts or connectors, because every
  space member can read its transcript.
- A [space read](CLOUDFLARE.md#reads-that-can-start-work) can pick up a
  queued mention or pending post. The original contributor remains the
  sender. Before each model request and tool call in the reply, the harness
  rechecks that sender's membership and contributor access to the open space.
- Space work cannot use a member's private connected account to approve or
  send. Draft approval needs a host grant to the space's scope.
- A space task runs in its own admitted session. The scheduler rechecks
  [the contributor who directed it](SCHEDULING.md#hosted-execution). Private thread
  review and members' private source connections stay outside this session.

## Development machine

- The owner controls attach, inspect and revoke (`development_hand`).
  Other members get 403. Attach requires an open task whose session the
  host has already provisioned. Chat sessions are ineligible.
- Each attached machine is dedicated to one thread (a task in the API). The
  agent starts or follows up a task Thread to work on the machine.
- A thread without a machine works in its own virtual filesystem, stored in
  its session with no network, programs or credentials. Nobody else's turn
  reaches it, and it is erased with the session.
- Machines go to the owner's private tasks and to tasks in any space. In a
  space, any contributor can start or follow up a task; viewers cannot.
  Every machine bills the owner's boxd account.
- A machine is deleted when its task completes, is cancelled or is archived.
- The hand connects with a one-use grant on `/hand/<session>`, which
  Access bypasses; the route answers 404 unless the machine is attaching or
  attached to that exact session. See [Development machine](MACHINES.md#development-machine).

## GitHub pushes

- Each member connects their own GitHub account in Settings. Tokens are
  sealed in the host; the machine holds no GitHub credential.
- `github_push` pushes to `master` as the member who sent the current
  message, through a two-minute, one-push grant. A sender who has not
  connected gets no push, and no other member's token is used instead.
- A private task runs as its member. A space task uses the latest attributed
  start, answer or follow-up. Only an eligible task machine can push.
- Commits are signed by the Remorse Harness bot, with the member as
  co-author, and show GitHub's Verified badge. A GitHub ruleset blocks force pushes. See [GitHub pushes](MACHINES.md#github-pushes).

## Model plan and connected accounts

- The owner connects one Claude or ChatGPT plan. Member, space and task
  turns use it. The SDK vault seals it.
- Connected accounts come from a trusted read-only reader the operator
  configures. The owner can review and pin the catalog. [Default reads](CLOUDFLARE.md#reads-that-can-start-work)
  for attention or connection learning can populate an empty catalog. A catalog entry
  alone grants no authority to read or send. See the [reader contract](ATTENTION.md#connected-account-reader).

## Known limits

- The owner is a single bootstrap principal. There is no co-owner or admin
  role.
- Hosted sign-in requires deploy settings and Access. A local `team_invite` bearer cannot authenticate to the Worker.
- In a space the agent runs as the space, so any contributor can direct
  an eligible task on the development machine, which bills the owner.
- The agent runs as the same Unix user as the push script and could read
  a push grant during its two minutes.
