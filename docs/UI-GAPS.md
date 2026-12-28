# Client coverage limits

Check [the client](CLIENT.md), [Worker routes](CLOUDFLARE.md#worker-and-adapter-coverage)
and [access rules](ACCESS.md) before adding a control. A Rust operation can
require a trusted host, a different role or a separate review.

These IDs identify client gaps. Keep existing numbers stable and remove
an entry when all its actions ship. The [transfer ledger](IDEAS.md) tracks
backend contracts separately. See [Thread and Space](../README.md#terminology).

| ID | Surface | Limit in the shipped client |
| --- | --- | --- |
| 2 | [Steering](CLOUDFLARE.md#correct-a-running-conversation) | Stop is available. A member cannot correct a running reply in place. |
| 3 | [Message queue](LOCAL.md#queued-private-messages) | No control for adding, editing, removing or reordering queued input. |
| 6 | [Cancellation](TASKS.md#a-tasks-thread) | Cancel records a fixed reason. The Thread menu also supports Accept. |
| 7 | [Delegation](SCHEDULING.md#atomic-quick-delegation) | Members can ask the agent to create work. There is no manual creation form. |
| 8 | [Task changes](TASKS.md#follow-ups-from-chat) | Members can start, answer and follow up in a Thread. Editing task details and scheduling check-ins require other controls. |
| 9 | [Drafts](ACTIONS.md) | No draft review or approval view. |
| 10 | [Morning plan](LOCAL.md#planning-and-durable-delegation) | No planning view. |
| 11 | [Deliverables](DELIVERABLES.md) | No document library or revision editor. |
| 12 | [Space documents](DELIVERABLES.md#space-documents) | No shared document controls. |
| 13 | [Branching](CLOUDFLARE.md#branch-at-an-earlier-answer) | No branch from an earlier answer. |
| 14 | [Recovery](LOCAL.md#clean-continuation-after-an-oversized-request) | Continue can resume the same Thread. It cannot create a reviewed replacement. |
| 15 | [Follow-ups](LOCAL.md#quiet-unchanged-work) | Imported follow-ups have Done and Dismiss. No snooze, reopen or reminder view. |
| 16 | [Procedure capture](CATALOG.md#learn-from-a-private-conversation) | No direct procedure editor for a Thread. |
| 17 | [Standing assignments](SCHEDULING.md#standing-assignments) | No recurring schedule management. |
| 18 | [Time zone](PROMPTS.md) | No manual clock confirmation. |
| 19 | [Roles](LOCAL.md#roles) | New private Threads use `executive`. No role picker. |
| 20 | [Attention](ATTENTION.md) | [Heartbeat](CLIENT.md#schedule-checks) supports installed sources, interval schedules, private Thread selection, reviewed rules and pause. Source installation, calendar schedules, advanced grants and creating a tracked Thread from a finding still need the API. |
| 21 | [Reply watches](ACTIONS.md#private-conversation-reply-watches) | No owner controls for watching a sent draft. |
| 22 | [Organization membership](ACCESS.md#roles) | Teammates shows sign-in dates. No grant editing or invites. Space membership is separate. |
| 23 | [Organization work](TASKS.md#organization-work) | [Heartbeat](CLIENT.md#heartbeat) shows shared check results. There is no organization-wide Thread list. |
| 24 | [Imports](LOCAL.md#select-private-documents) | Memories can show suggestions from existing imports. No import or selection control. |
| 25 | [Space learning](SPACES.md#space-learning) | A contributor can ask `@agent` to remember something. No direct message-to-note control. |
| 26 | [Recall](ORGANIZATION-MEMORY.md) | Memories lists notes without a search box. |
| 27 | [Source corrections](REVIEW.md#source-corrections) | No dedicated review of changes from GitHub. |
| 28 | [Space drafts](SPACES.md#space-writers) | No Space draft approval view. |
| 29 | [Connection learning](REVIEW.md#connection-learning) | Opening Memories can start a sample. No manual start, sample discard or guide editor. |
| 30 | [Starter procedures](ORGANIZATION-MEMORY.md#starter-procedures) | Only the newest offer appears. No older version picker. |
| 31 | [Machine controls](MACHINES.md) | No owner control for attaching a machine to a task. |
| 32 | [Private review](REVIEW.md#private-scheduled-memory-review) | Runs by default. The client intentionally omits pause and retry controls. |
| 33 | [Workflows](CLIENT.md#workflows) | Status only by design. |
| 34 | [Task worker](SCHEDULING.md) | The owner's `snapshot.task_worker` has no status view. |
| 35 | [Space Threads](../apps/ui/app.js) | Threads appear in the side panel. Tracked tasks have no live card under the originating Space message. |

Keep internal ticks, receipts, transport and catalog management with their
owners. Local CRM and hand controls are absent from the hosted client.
