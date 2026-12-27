# Access control

This guide summarizes who can see and do what in a hosted Remorse
organization today. It links to the detailed guides rather than repeating
them. There is no general role-to-permission matrix: each boundary is checked
where it is used, in Rust, against current membership.

## Layers

```mermaid
flowchart TD
    A["Cloudflare Access sign-in"] --> W["Worker verifies the Access token"]
    W --> M{"Owner email or configured member?"}
    M -->|"No, or revoked"| X["Refused"]
    M -->|"Yes"| P["Principal and project"]
    P --> C["Private chats, personal memory, drafts"]
    P --> S["Spaces the member belongs to"]
    P --> O["Organization memory (read)"]
    S --> SA["Space agent: space account and notes only"]
```

1. **Sign-in.** Cloudflare Access protects the hostname, and the Worker
   verifies the Access token itself on every request. See
   [Host Worker](CLOUDFLARE.md#host-worker).
2. **Membership.** One Worker serves one organization. The configured owner
   email becomes the owner on first sign-in. `members` in the deploy
   settings maps other emails to a principal and a project; every other email
   is refused. A member the owner revoked stays revoked.
3. **Scope.** Every command runs in a scope of organization, principal and
   project. The host chooses it from the verified identity; client commands
   cannot supply scope, account, policy, model or catalog. See
   [Hosted workspace API](CLOUDFLARE.md#hosted-workspace-api).

## Roles

| Role | Where it applies | What it allows |
| --- | --- | --- |
| Organization owner | The whole organization | Everything a member can do, plus team membership and invites (`team`, `team_set`, `team_invite`), roles, settings, the model plan, the connected-account catalog, teammate sign-in history, procedure upgrades and the development machine controls. Manages and deletes any space. Cannot be changed or revoked through the API. |
| Member | Their own scope | Private chats, personal memory, their project memory, read access to organization memory, and creating spaces. A member the Worker admits from `members` gets project write and organization read; the owner changes grants with `team_set`. |
| Space owner | One space | The member who created it, always a contributor and never removable. Adds and removes people, archives, reopens and deletes the space. |
| Space contributor | One space | Posts, mentions `@agent`, stops a reply, approves the space's drafts, starts, answers, edits, accepts or cancels its tasks and publishes reviewed copies under their own grant. |
| Space viewer | One space | Reads messages, sessions and documents. Cannot post, start a reply or manage. |

Agent role instructions (`executive`, `business-development`) are a
separate concept: they set how the agent operates, not what a person may do.
Only the owner edits them. See [Roles](LOCAL-DESK.md#roles).

## Workspaces and spaces

- **Private workspace.** Each member's chats, personal memory, imports,
  drafts and tasks stay in their own scope. Other members, the owner
  included, cannot read them through the product. See
  [Membership and shared learning](ORGANIZATION-MEMORY.md).
- **Spaces** are invite-only shared chats. Nobody discovers a space they
  are not in. Each post rechecks current space and organization membership,
  so removed or revoked members lose the history at once. A refused space
  operation answers 409 without saying whether the space exists. See
  [Spaces](LOCAL-DESK.md#spaces) and [Shared spaces](ORGANIZATION-MEMORY.md#shared-spaces).
- **Space scope.** A space has its own reserved `space-<id>` principal,
  project and account, so it gets its own drafts, tasks, documents, imports,
  learning queue and notes.

## Memory audiences

| Audience | Who reads | Who writes |
| --- | --- | --- |
| Personal | The member | The member |
| Project (or space notes) | Members of that project or space | Members with a project write grant; space contributors through review |
| Organization | Every active member | Members with an organization write grant, through explicit review |

Learning never publishes by itself. A proposal waits for a member to review
the exact text, evidence, uncertainty and audience. A personal note is never
silently turned into a shared one.

## The agent in a space

- Runs in the space's own session with the space's account, organization
  memory and the space's notes. It never reads any member's personal
  memory, preferences, private transcripts or connectors, because every
  space member can read its transcript.
- Only contributors start a reply. Before every model request and tool
  call, the harness rechecks that the sender is still an active member and
  a contributor of the open space.
- Space work cannot use a member's private connected account to approve or
  send. Draft approval needs a host grant to the space's scope.
- Hands, memory review, task turns and source reads are refused in a space
  scope, except a space task's development machine during a contributor's
  admitted turn.

## Development machine

- The owner controls attach, inspect and revoke (`development_hand`).
  Members get 403. Attach takes an open task's session, never a chat's.
- Each task gets its own machine, which no other task or chat uses. A chat
  or space holds none: its agent starts or follows up a task instead.
- Machines go to the owner's private tasks and to tasks in any space. In a
  space, any contributor can start or follow up a task; viewers cannot.
  Every machine bills the owner's boxd account.
- A machine is deleted when its task completes, is cancelled or is archived.
- The hand connects with a one-use grant on `/hand/<session>`, which
  Access bypasses; the route answers 404 unless the machine is attaching or
  attached to that exact session. See [Development machine](CLOUDFLARE.md#development-machine).

## GitHub pushes

- Each member connects their own GitHub account in Settings. Tokens are
  sealed in the host; the machine holds no GitHub credential.
- `github_push` pushes to `master` as the member who sent the current
  message, through a two-minute, one-push grant. A sender who has not
  connected gets no push, and no other member's token is used instead.
- A task turn pushes as the member who started the task (`started_by`), or
  as the member whose follow-up it runs (`followed_by`).
- Commits are signed by the Remorse Harness bot, with the member as
  co-author, and show GitHub's Verified badge. A GitHub ruleset blocks force pushes. See [GitHub pushes](CLOUDFLARE.md#github-pushes).

## Model plan and connected accounts

- The owner connects one Claude or ChatGPT plan. Member, space and task
  turns use it. The SDK vault seals it.
- Connected accounts come from a trusted read-only reader the operator
  configures. The owner reviews and pins the catalog. A catalog entry grants
  no authority to read or send. See
  [Connected account reader](CLOUDFLARE.md#connected-account-reader).

## Known limits

- The owner is a single bootstrap principal. There is no co-owner or admin
  role.
- Members come from deploy settings, not a self-service invite.
- In a space the agent runs as the space, so any contributor can direct
  the development machine, which bills the owner.
- The agent runs as the same Unix user as the push script and could read
  a push grant during its two minutes.
