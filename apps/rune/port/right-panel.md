# right-panel

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The panel beside the chat: tabs for Changes, Tasks, More, PR, Issue, Docs and Plan. It also holds the subagent and background-task list, the attachments list, the bot's task list and the cards from tasks that need an answer.

**Commands and events.** `list_attachments {sessionId,before,limit}`, fallback `get_session_page {turns:16}`; `fx_subagent_events {sessionId,agent}`; `stop_task`. Session actions (settle, fork, delete, detach, pin, merge) go through `App` handlers. Data arrives as `agent_event` through the store. `trackpad_swipe` (app event, Mac only) steps tabs in the bot pane.

**Needs.** kit (buttons, tooltip, menus, resize) — icons (PrStateIcon, FileIcon) — faces (BotAvatar, Orb, DotTrack) — shell (`useResizable`, swipe, tick) — tabs (opening task and subagent tabs) — sidebar (RowMenu, RowAction, LineageRails) — transcript (EventRow, UserMessage, OrbLine, `buildTranscript`) — tools (TodoList, shell-run detection) — markdown — cards (PermissionRequest, QuestionRequest) — secrets (SecretCard, VaultUnlock) — media (lightbox, thumbnails) — bots (LibrarySection, RoutinesSection, BotRuns) — pulls (`lib/pr.ts`, merge styles) — files (OpenInButton) — changes, docs, issues (bodies it frames) — handoff (fix asks) — notices.

**Cases to match.**
- Tab order: bot gets `tasks`; else `pr, changes` if there is a PR, else `changes`. Then `docs`, `issue`, `plan`, and `more` always last.
- Default tab: `pr` if an open PR (draft counts), else `changes`; bot gets `tasks`. An explicit pick wins while its tab is drawn and is not overwritten by the fallback.
- The pick and open state are per row. A bot chat and its task tabs share one. A split group uses `group:<id>`. Default is closed.
- Width: stored per session (`ade.rightPanelWidth.<id>`), initial 512, minimum 320. Side is right by default, left optional (`ade.panelSide`, ⌘⌥E). The drag edge faces the chat.
- Closing hides, never unmounts. Each tab body stays mounted once visited, so scroll and open rows survive.
- Header strip 34px, draggable as window chrome. Tabs show only when there are two or more. Key caps ⌘⌥[ ⌘⌥] wrap out of sight first; the tab row then scrolls sideways.
- Stepping tabs with the chord wraps. On a closed panel the chord opens it on the first tab.
- Right of the strip: tab actions, doc controls (markdown file open in Files), Refresh (12px icon, spins, ⌘R), Open in. Refresh exists only for changes, pr, issue and docs.
- Toggle button: tooltip on the left "Toggle Panel" with ⌘E. No close button.
- Leaving the Chat view hides the panel and returning restores it (`ade.autoHidePanelInBrowser`, default true). A manual toggle drops that claim. Pages hide it.
- PR tab: when the panel is not marking the PR and count is 1 or less, the tab is named `#n` with the PR state icon, or a 3s spinning dashed circle while checks run. The tab count is live unmerged PRs, only above 1. Where exactly App draws this label was not read closely.
- Bot pane (`switcher` mode): no header strip. A 30px bottom band with a dot track over a gradient. Click, Enter or Space steps and wraps; a swipe steps once; a tick sounds. Tooltip after 400ms. No refresh. Views pad their bottom by the band height.
- More tab order: todos (no scroller of its own), subagents, library (bot), attachments, routines. One scroller. Empty sections draw nothing. The tab exists if any of todos, tasks, attachments (older history included) or bot routines/library.
- A routine's details replace the whole panel. A library doc overlays it while sections stay mounted but hidden.
- Plan: "No plan yet." centred, else read-only markdown, 16px sides.
- Attachments: newest first, 10 per page, "Load more" row with a spinner, "Couldn't load more. Try again". Filters All/You/AI only when both sides are present. Count only when everything is loaded and above 1. Empty: "None yet." or "None in recent messages."
- Attachment row: 24px thumb (radius 4), row radius 8, name without extension (UUID names become "Image" or "Recording"), "You · time" on the right. Thumb pulses until drawn and stops on failure. Videos get a 16px play badge. The lightbox opens by src, not index. Changing filter closes it.
- Subagents and Background tasks are two sections. Finished shells are dropped. Count only above 1. "Stop all" appears only with 2 or more stoppable.
- Run row: 20px mark (terminal glyph, working orb, check). Title is description, else label, else "Background task"/"Subagent". Running titles or status lines shimmer. Done rows are muted and tighter.
- A running run with a task id shows an always-visible filled Stop square. fx runs never do. Trap: stop takes `taskId`, not the tool call id, and a wrong id answers success.
- A shell row expands to a `$ command` mono block. A subagent row that opens a tab shows an arrow on hover and is disabled until it can open. A selected run scrolls into view.
- Subagent tab view: max 768px, brief drawn as a user message unless the events already hold one. A `SubagentHandback` call draws as assistant text. fx events are re-read when the spawning call's result changes.
- Tasks empty: "Nothing handed off yet. Work this bot starts shows up here."
- Task groups in order: Pinned, then "Needs you", "Ready to merge", "Almost ready", "Idle", "Working", then set-aside (no label, 50% opacity). 16px between groups. Ready wins over working.
- Task row 32px (subtask 28px), lineage rails (x 18, step 20). Mark: working orb, background spiral, or bot face seeded by id. An asking title takes the accent colour. Click opens a tab; ⌘-click switches to the task alone.
- Task hover: More and Settle float over the title's tail with a fade mask; nothing shifts. Settle only when the PR is merged and the task is not busy, with confetti. More opens the same menu as right-click: fork (disabled if busy), delete, detach, settle, set aside, pin.
- Status words only for states the icon does not already say. Conflicts get a red dot and tooltip. `:port` shows for a serving task.
- Merge control: green split button, menu of 3 methods, a confirm step ("Confirm squash and merge"), "Merging…", red "Failed". Its state lives outside the component so a remount keeps it. Clicks do not open the task.
- Crew cards: stacked above the composer (`CREW_BESIDE = false`), at most 70% height. One card at a time, "1/3" with wrapping chevrons. The pick is held by id, so a newer ask changes the count, not the card.
- Crew card: never takes focus on mount. Before events load: "Loading the request…" with Open. Loaded with no ask: nothing. Not drawn in split, on pages or off the Chat view.
- `lib/crew.ts`: depth-first rows, newest first per level, archived dropped with its subtree, routine runs excluded, cycle safe, asking outranks busy. `crewSeen` must take all rows drawn, not only the asking ones, since notices read it.

**Snapshots.**
- `panel-tabs`: PR, Changes, Docs, Plan, More with counts and Refresh.
- `panel-narrow`: 320px with tabs overflowing.
- `panel-more`: todos, a running subagent, two shells with Stop all, attachments.
- `panel-tasks`: every group, a pinned one, a subtask with rails, one hovered.
- `panel-bot`: switcher band and dot track.
- `crew-cards`: a permission card with "1/3".
- `attachments-empty-and-loading`.

**Hard in a native toolkit.** Gradient fade masks over text, shimmer text, confetti, canvas thumbnails, video first frames, the hidden-not-unmounted tab model, and phase-based trackpad swipes.
