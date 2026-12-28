# Backend vs UI gaps

Use this as a client inventory. [Installed Worker routes](CLOUDFLARE.md#worker-and-adapter-coverage),
[access rules](ACCESS.md) and [client code](../apps/ui) determine what an
authenticated member can do. A gap here is separate from the [transfer
ledger](IDEAS.md#transfer-decisions). Check the exact operation, subcommand
and caller before adding a control.

Missing means there is no client control. Partial means the app covers
some actions. Hidden by choice records an intentional omission. Keep the
existing numbers stable and remove an entry when all its actions ship.

| # | Feature | What it does for you | App today | Suggested home |
| --- | --- | --- | --- | --- |
| 2 | Steer a reply in progress | Correct the agent while it's still writing ("use last quarter, not this one") without stopping and starting over. | **Missing.** While a reply runs, Send turns into Stop. | Keep the message box open during a reply; a "Correct this reply" send option. |
| 3 | Queue the next message | Type your next request while a reply runs; it sends when the reply finishes. You can reorder, edit or delete queued messages. | **Missing.** Same Stop button; you have to wait. | Queued messages stacked under the running reply, each with edit and remove. |
| 6 | Give your own reason when you cancel a task | Say why you cancel a task; the reason shows on the cancelled task. | **Partial.** A [task's thread](TASKS.md#a-tasks-thread) menu has Accept and Cancel thread. Cancel records a fixed reason. | A reason field in the Cancel confirmation. |
| 7 | Create or hand off a task yourself | Write a task (title, why, details) and give it to yourself or to an agent role. | **Missing.** Only the agent creates tasks today. | "New task" button on the Activity page. |
| 8 | Edit a task, schedule a check-in | Change task text or manage a check-in. | **Partial.** A [task's thread](TASKS.md#a-tasks-thread) starts a recorded task and sends a follow-up. It cannot edit the task or manage a check-in. | The task thread's menu. |
| 9 | Review drafts before they go out | The agent prepares reply drafts (for example to email threads it watches). You can see the exact text and recipients, edit them, change reply-all/cc, approve the wording, or dismiss the draft. | **Missing.** The app receives the drafts on every load and never shows them. | A "Drafts" section, or cards in the chat or task that produced them. |
| 10 | Morning plan | Each morning: what happened, a suggested "One Thing" for the day and other priorities, built from your real tasks, drafts and follow-ups. You pick or type your focus and commit the day's plan. | **Missing.** | A "Today" page, or a card at the top of All chats in the morning. |
| 11 | Documents the agent writes | The agent can save reports and files as versioned documents. You can list, read, download and write them. | **Missing.** | A "Documents" page in the left rail. |
| 12 | Shared space documents | Copy a document into a space so contributors can read and update it. | **Missing.** | A Documents tab in each space. |
| 13 | Fork a chat | Start a new chat from a point in an existing one, keeping the history up to there. | **Missing.** | "Branch from here" on a message's menu. |
| 14 | Rescue a failed or full chat | Continue a chat that broke or got too long in a fresh chat that carries over a summary and its files. | **Partial.** After a failed reply the app offers Continue in the same chat. It cannot start the fresh chat. | "Continue in a new chat" on the failed-reply notice. |
| 15 | Follow-ups: snooze, reopen, reminders | Follow-ups can be snoozed until a time, reopened after Done, and you can add your own reminders with a due time. | **Partial.** Memories shows follow-ups from documents with Done and Dismiss only; reminders never show. | The follow-ups list in Memories, or the Today page. |
| 16 | Teach the agent a procedure from a chat | Pick the messages where the agent did something right, turn them into a reusable procedure, edit it, rehearse it on a sample and approve it. Later, refine it from new examples. | **Missing.** | "Save as procedure" on a range of messages; procedures listed in Memories. |
| 17 | Recurring assignments | Run an approved procedure on a schedule (daily, weekly, cron-style) with a budget. See runs and results, pause, revoke, pin runs, choose how much history to keep. | **Missing.** | Workflows page: a "Scheduled" section with an add button. |
| 18 | Your time zone | Confirm your time zone so schedules, reminders and the morning plan use your local time, including daylight-saving edge cases. | **Missing.** | Settings, next to your name. |
| 19 | Agent roles | The organization can have several agent roles, each with its own instructions. Members can read them, the owner can edit them, and a chat can start with any role. | **Missing.** Every new chat uses "executive". | Role picker on New chat; owner edits roles in Settings. |
| 20 | Inbox and source monitoring (owner) | Owner turns on regular checks of connected sources such as an inbox or team queue. Findings can be muted, dismissed, restored or turned into a task, and the monitor can be paused. Includes discovering which sources and GitHub Issues are available. | **Missing.** | An owner section on the Workflows page. |
| 21 | Watch for a reply (owner) | After a draft goes out, the agent watches for the answer and resumes the task when it arrives. You can cancel the watch. | **Missing.** | On the sent draft's card and in the task panel. |
| 22 | Team membership and invites (owner) | See each member's memory access (project and organization, read or write) and change it. An invite link works on the local desk only; [hosted sign-in](ACCESS.md#known-limits) uses deploy settings and Access. | **Partial.** Teammates shows sign-in dates only. | The Teammates dialog. |
| 23 | Organization work overview | One list of every member's current tasks and the latest monitoring results, for the whole organization. | **Missing.** | An "Organization" filter on Activity. |
| 24 | Import documents and chat about them | Add a document so the desk can suggest memories and follow-ups from it, remove it later, or start a chat that has selected documents attached. | **Missing.** Memories shows suggestions from imports, but you can't import. | "Add document" in Memories; "Attach documents" on New chat. |
| 25 | Remember a space message | Pick any message in a space and send it to the space's memory queue for review. | **Partial.** Only works by asking @agent to remember something. | "Remember this" on a space message's menu. |
| 26 | Search memories | Search saved notes by text. | **Partial.** Memories lists every note; there's no search box. | Search field at the top of Memories. |
| 27 | Corrections suggested from GitHub | When the agent notices that a saved note disagrees with a GitHub issue, it proposes a correction for you to recheck, edit, approve or discard. | **Missing.** | A suggestion card in Memories. |
| 28 | Space outgoing drafts | Space contributors draft a message to an outside destination, preview it and approve it together. Needs the host to configure where spaces may send. | **Missing.** | Drafts tab in a space. |
| 29 | Learn from your connected work | Start or discard a learning pass over your connected accounts, and edit or approve the work guide it writes. | **Partial.** Opening Memories can [trigger the first assignment sample](CLOUDFLARE.md#reads-that-can-start-work). You can see suggestions but cannot manually start or discard a pass or edit the guide. | Memories, next to the connected-work suggestion. |
| 30 | Restore an older procedure guide (owner) | Bring back a previous version of a starter procedure. | **Partial.** Only the newest offer shows. | "Earlier versions" on the procedure card in Memories. |
| 31 | Development machine controls (owner) | Inspect the [machine pool](CLOUDFLARE.md#development-machine) and release machines. | **Missing.** Chats no longer hold machines; tasks show no machine yet. | Task detail in Activity. |
| 32 | Chat memory review on/off and retry | Pause or resume memory suggestions from a chat, and retry after a failed review. | **Hidden by choice.** It runs by default, so the app offers no switch. | Chat menu, if people ask for it. |
| 33 | Workflow on/off switches | Turn learning from documents and follow-ups from documents on or off. | **Hidden by choice.** Workflows shows status only, on purpose. | The existing Workflows cards already carry the switch data. |
| 34 | Background task runner status (owner) | Whether the automatic runner is busy and how much of its usage window is left. | **Missing.** The owner's `snapshot` carries it as `task_worker`; the app does not read it. | A small status line on Activity. |
| 35 | Live thread cards in a space | Each thread that works in a space shows as a live card, so everyone can see who is on what as it happens. | **Missing.** No live card appears in a space. The [terminology](LOCAL-DESK.md#terminology) section describes the planned behaviour. | Cards in the space chat, each linked to its thread. |

Two of these only make sense once others exist: watching for a reply (21) depends on drafts (9), and recurring assignments (17) depend on procedures (16).

## Internal plumbing, left out of the table

These requests exist for the agent, the background workers or the person running the server, not for someone using the app: saving chat history and memory-review steps, agent-proposed memories, task delivery and event receipts, task admission and ticks, the space agent's turn steps, catalog reading and replacing, account recovery, host health, background sweeps, single-reply receipts, paged chat history and the space session index. The local desk also has CRM tools and a way to attach your own computer to a chat ("hand host"); the hosted app turns those off.
