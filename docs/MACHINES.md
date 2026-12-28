# Development machines and GitHub pushes

The Worker assigns a dedicated machine to an eligible task when configured.
[Local computation](WORKBENCH.md) and [custom hand attachment](ADAPTERS.md#authenticated-computation-hand)
have different capabilities. Keep credentials and organizational state off development machines.

## Development machine

The agent delegates shell work from a private Thread or Space to a
[tracked Thread](TASKS.md#follow-ups-from-chat). A task session has its own
virtual filesystem or an attached machine. The parent session has neither.

- **Virtual filesystem:** every thread turn without an attached hand gets the
  SDK's native `Bash`, `Read`, `Write` and `Edit` tools on a `SqlFileSystem`
  in the thread's own session storage, rooted at `/workspace`. Its shell runs
  only builtin commands (grep, sed, jq, awk and similar), with no network,
  package installs, compilers, git or repository. Files persist for the
  thread's life and are erased with its session. Foreground replies in private Threads and Spaces never
  get it. When the thread attaches its machine, the hand's tools replace it
  from the next turn.

Each machine runs the [`hand-attach` client](ADAPTERS.md#authenticated-computation-hand) and offers
`workbench_run` plus the [development shell](WORKBENCH.md#development-shell):
the host policy grants root `/home/agent`, 4 sessions, 64 KiB of output per
call and a 30 s yield. The hand stays off,
with no route, operation or tools, unless the Worker has all three of:
`BOXD_API_KEY` (a secret in `host/.secrets.json`), `BOXD_MACHINE`
(`machine` in the deploy settings: `lease_minutes` up to 1440, optional
`region`, `idle_seconds`, `template`, `max_machines` and `keep_hours`; an `id`
or `name` left from the single machine is ignored) and the `LOADER` Worker Loader binding for Code Mode cells.

| Module | Responsibility |
| --- | --- |
| [Machine.ts](../apps/cloudflare/host/Machine.ts) | The five machine calls and the attachment's lifecycle state |
| [MachineBoxd.ts](../apps/cloudflare/host/MachineBoxd.ts) | The boxd implementation, on `@boxd-sh/sdk/web` |
| [DirectoryObject.ts](../apps/cloudflare/host/DirectoryObject.ts) | Keeps each machine and the task session it belongs to in the `machine/<organization>` object's storage |
| [SessionObject.ts](../apps/cloudflare/host/SessionObject.ts) | Owns `Hand`, issues and revokes the grant, and passes the hand to task turns while it is ready |

For task creation, follow-ups and sender identity see [chat dispatch](TASKS.md#follow-ups-from-chat).
[The scheduler](SCHEDULING.md#hosted-execution) enforces concurrency and
task quotas across private Threads and Spaces.

- **Request:** owner-only server operation `development_hand` on `/api`.
  `{"op":"development_hand","action":"enable","session":"<task-session>"}` requires an
  open task with an already provisioned session. It attaches that task's
  own machine. A chat session gets 403.
  `{"op":"development_hand","action":"inspect"}` returns every machine with the task session it
  belongs to, a summary and the summary session's lease view.
  `{"op":"development_hand","action":"revoke"}` puts every machine to sleep, and each stays with its
  task. Members get 403. No reply carries the grant.
- **Attach:** the host records `Waking`, wakes the machine, records
  `Attaching`, issues the grant through the reviewed `Hand.control` path
  (owner identity, provider check, lease at most one hour), writes it to
  `/run/harness/grant.json` with mode 0600, and runs
  `sudo -n /opt/harness/hand/start wss://HOST/hand/SESSION FRAME TIMEOUT`.
  The start script detaches the hand with `systemd-run` and exits 0, or 2 for
  bad arguments, 3 when a hand already runs and 4 without a grant file. The
  state becomes `Attached` once the session accepts the hand's catalog.
- **Route:** `/hand/<session>` is handled before Access sign-in, because
  the hand sends only its grant as a bearer. Access bypasses `/hand/*`. The
  route answers 404 unless the machine is attaching or attached to that exact
  session, and the one-use grant then authenticates the connection.
- **Who:** task turns that run as the owner in their private threads, and task
  turns that run as any contributor in any space. Viewers cannot start a
  space reply. The organization admits hand commands in a space scope only
  between turns or during an admitted contributor's turn. Every machine
  bills the owner's boxd account.
- **Automatic attach:** before a task turn, a task without a machine asks
  the decision model YES or NO: does the turn need a shell, a repository, a
  build, tests or git? On YES the host makes the task's machine and attaches
  it before the turn reads its tools (about 20 to 40 seconds). A task that
  already has its machine, awake or asleep, skips the pass and wakes it. A
  failed attach leaves the turn to run without the hand.
- **Agent attach:** while no hand is attached, a task turn offers
  `dev_machine_attach` and tells the agent the machine exists, so it attaches
  the machine itself instead of refusing. A hand cannot join a running turn,
  so the turn also gets `dev_machine_exec`, which runs one bash command as
  the agent user (default directory `~/work/remorse`, five minutes per call,
  output tail of 50,000 characters with the omitted length stated). The
  task's next turn gets the full hand. A failed call is reported, never run
  again. The attached hand is named `workbench`, and its instructions say
  that it is the boxd machine and that reports of shell work name the
  machine and full paths. Both instructions tell the agent to check visual
  work on the machine itself, such as with `scripts/check-ui`, and never to ask
  a person to run anything or send screenshots. They also tell it to commit
  without asking, with an inline `Remorse agent` identity: the machine has none,
  and `github_push` remakes each commit as the App's bot with the asker as
  co-author.
- **Pool:** each task that needs a machine gets a fresh copy of the
  configured `template` snapshot and keeps it until the task ends.
  The [host](../apps/cloudflare/host/Host.ts) and `scripts/boxd-template` both
  default to `remorse-template`. For an existing pool, set `machine.template`
  and pass `--template` with its provisioned name before upgrading.
  No other task or chat uses it. A dropped or failed attachment is
  settled and started again on the same machine, and so is an attachment
  whose grant would expire within the next turn (10 minutes, or half the lease
  when that is shorter), since an expired lease refuses every hand call. At most `max_machines`
  (default 20) machines are awake at once. To make room, an idle automatic
  attachment of another task goes to sleep and keeps its disk. When every
  awake machine is busy or held, the turn runs without one and says so.
  Machines asleep do not count toward the cap. Each machine is named after the
  member and task session. The labels identify the pool, user and session. Before its
  first attach each one gets a boxd sign-in on its web address, SSH off and
  boxd auto-hibernate after 600 s, which a snapshot does not carry. Outbound
  internet stays open, and a copy that cannot be locked down is deleted.
- **End:** when a task completes, is cancelled or is archived, alone or with
  its parent Thread or Space, the host deletes its machine rather than putting it to
  sleep. The Worker sweeps after each task change and archive, a task
  session sweeps after each turn settles, and the idle alarm sweeps too. A
  machine whose task the organization no longer lists as open is deleted.
  A failed delete stays in the pool for the next sweep. boxd also deletes each
  machine by itself `keep_hours` (default 24) after its last attach, and a
  deleted one leaves the pool at the next attempt to use it.
- **Idle sleep:** each automatic attachment sleeps after `idle_seconds` (in
  `machine`, default 300) without a running turn or a process owned by
  `agent`. The Worker checks `pgrep -u agent` so that a background build
  can keep its machine awake. A failed check counts as unused. Eviction
  for another task uses the same check. The machine stays
  with its task, and the next turn wakes it. The `machine/<organization>`
  object's alarm runs the release. A failed release waits another idle
  period and never resends a lost call.
- **Turns:** while the hand is ready, the task's turns get the hand tools and
  Code Mode cells. Foreground turns in private Threads and Spaces never get them.
- **Release:** revoke the grant, run `sudo -n /opt/harness/hand/stop`,
  hibernate, then read the status and record `Hibernated`. Hibernation keeps
  processes, so when `stop` fails the machine stays awake, the state becomes
  `Uncertain` and the owner releases again. The hand also stops at grant
  expiry; boxd auto-hibernate is the backstop.
- **Lost replies:** the boxd client never retries. A call that may have
  reached the machine records `Uncertain`, and a refused start records
  `Failed`. Neither is sent again. Enable is refused until the owner releases;
  release reads the status first and records `Hibernated` without another call
  when the machine is already asleep.

## Preparing a machine

The boxd API key acts as the `boxd` user, which has passwordless sudo on the
machine, so it is effectively root there. Isolation keeps the in-machine
boxd CLI and metadata endpoint out, so the agent user cannot act on the boxd
account. [`scripts/boxd-template`](../scripts/boxd-template) refreshes the
snapshot named by `--template`. Use the same name as `machine.template`.\nIt restores an isolated copy that deletes itself within an hour,
runs `boxd-setup --rev SHA --no-warm` there, checks that no grant, hand or
credential remains and that the agent user reaches neither boxd nor the
metadata endpoint, and saves the copy as the template's next version.
`boxd snapshots promote TEMPLATE@N` rolls back. `@boxd-sh/sdk` is pinned at 0.3.11;
the bundle uses only its `web` entry, without `nodejs_compat`.
[`scripts/boxd-setup`](../scripts/boxd-setup) installs the root-owned
[`/opt/harness/hand/*`](../scripts/boxd-hand) scripts and creates
`/run/harness` with mode 0700 before the first attach.

For a separately managed machine use [`scripts/boxd-machine`](../scripts/boxd-machine)
from the operator host. Open the install allowlist with `configure --install`,
run [`scripts/boxd-setup`](../scripts/boxd-setup) inside the machine and run
`configure` again without `--install`. Confirm egress and idle behavior on
that machine before attaching. The automatic pool has its own network policy.

## GitHub pushes

The agent pushes the development machine's commits to GitHub from the
account of the member whose message asked for the push, never from a shared
token. Each member connects their own GitHub account to one GitHub App in
Settings. [GitHubPush.ts](../apps/cloudflare/host/GitHubPush.ts) keeps each
member's user token sealed in the `github/<organization>` directory object and
adds it to one push at a time. The machine holds no GitHub credential. Each
pushed commit shows on GitHub like an Amp commit: authored by the App's bot,
with the member as co-author and GitHub's Verified badge.

```mermaid
sequenceDiagram
  participant A as Agent turn
  participant W as Host Worker
  participant M as Machine
  participant G as GitHub
  A->>W: github_push
  W->>W: one-use grant for the sender
  W->>M: push script as agent (boxd exec)
  M->>W: git push HEAD to a temporary branch via /hand/git/GRANT
  W->>G: same push with the sender's token
  W->>G: remake each commit as the App's bot (installation token)
  W->>G: move master to them (sender's token), delete the branch
  W->>M: reset the checkout to the new master
  W->>W: revoke the grant
```

- **Connect:** Settings shows a GitHub row only when the host has the App.
  `GET /github/connect` sends the member to GitHub with a single-use state and
  a PKCE challenge, and `GET /github/callback` stores the token for the member
  who started it. Operations `github` and `github_disconnect` return
  `{available, login}`. Disconnect forgets the token and asks GitHub to revoke
  the authorization. The token is sealed with AES-GCM under a key that HKDF
  derives from `PLAN_SECRET`. Expiring user tokens refresh before a push, one
  refresh per member at a time.
- **Tool:** while a hand is attached and the turn has a sender, the turn offers
  `github_push`. It runs [the push script](../apps/cloudflare/host/GitHubPush.ts)
  as `agent` in `~/work/remorse` through boxd exec. The script requires a
  clean checkout whose HEAD contains `origin/master` and pushes HEAD to the
  grant's branch `remorse-agent/push-<id>`. Hooks are off, and the output never
  repeats the push URL.
- **Publish:** the host signs a JWT with the App's private key, takes an
  installation token limited to contents on the repository, and creates each
  commit of the branch again on top of master through `POST git/commits` with
  the same tree and message plus a `Co-authored-by:` trailer for the sender's
  GitHub no-reply address. GitHub records the bot as author and committer and
  signs the commit. The sender's own token then moves master with
  `force: false`, so GitHub shows the push as theirs and refuses anything but a
  fast-forward. The branch is deleted either way, and the machine's checkout is
  reset to the new master only while its HEAD is still what it pushed.
- **Exit codes:** the script stops with 10 when `~/work/remorse` is missing,
  11 for uncommitted changes, 12 when fetching `origin/master` fails, 13 when
  HEAD does not contain `origin/master`, 14 when HEAD already is
  `origin/master` (nothing to push) and 16 when GitHub rejects the push.
- **Status:** each turn's instructions say whether the sender connected GitHub and as which login, so the agent answers without pushing. A sender who is not connected is told to click Connect in Settings. The instructions also say the machine holds no credential, so the agent never tries `gh auth` or a token.
- **Tasks:** a private task runs as its member. A space task uses the
  most recent attributed start, answer or follow-up. A development machine
  requires the owner's private task or an admitted space task, a configured
  host and a reachable hand URL. A space task does not inherit the sender's
  private data connectors.
- **Spaces:** the space reply itself has no push tool. The task can use
  only its current sender's GitHub connection. If that member has no
  connection, the push is unavailable.
- **Forwarder:** `/hand/git/<grant>/<owner>/<name>.git` passes Access like the
  rest of `/hand/*`. It forwards only `info/refs` for receive-pack and one
  `git-receive-pack` that creates the grant's own branch, only for the
  configured repository. The receive-pack uses the grant up. A grant lasts
  two minutes and is revoked once the push returns.
- **Limits:** the agent runs as the same user as the push script, so it could
  read a grant during its two minutes. A grant allows only creating its own
  branch, and only the host moves master. A push holds at most 250 commits,
  the most GitHub's compare returns.

To turn pushes on:

1. Register a GitHub App with repository permission Contents read and write,
   no webhook, "Expire user authorization tokens" on and the callback URL
   `https://HOST/github/callback`.
2. The repository owner installs the App on that repository only, and adds a
   ruleset on `master` that blocks force pushes.
3. Add `githubApp` (`client_id` and `repository`) to the deploy settings, and
   put the App's client secret in `host/.secrets.json` as `GITHUB_APP_SECRET`.
   Generate a private key under the App's Credentials and put the whole PEM in
   `host/.secrets.json` as `GITHUB_APP_PRIVATE_KEY`. Connecting works without
   it; pushes do not.
4. Each member needs write access to the repository on GitHub, then connects
   GitHub in Settings.
