# bot-chat

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The bot's chat as a messenger (bubbles, task and bot lines, reactions, replies, learned lines), the "Waiting on you" and "Subtasks" cards, and the merge and issue cards posted into chats. It also holds the two app-wide loops that post merge cards and judge stalled tasks.

**Commands and events.** Commands: `react_to_message`, `bot_learned_diff`, `bot_undo_learned`, `bot_task_reply`, `nudge_bot`, `auto_merge_card`, `approve_issue`, `merge_pr`, `send_msg`, `session_index_item`, `set_bot_auto_merge` (via `lib/bots`), `merge_access`, `get_integrations`, `list_issue_filters` (bot `#` menu), `dismiss_question` (card X), `bot_stalls` (via `lib/serverStalls`), `island_done` (app). Events: `agent_event` (kinds `user_message`, `assistant_text`, `task_started`, `reaction`, `learned`, `learned_undone`, `merge_card`, `issue_card`, `issue_approved`, `turn_completed`, `error`, `notice`, `secret_answered`), `bot_stalls_changed`, `live_state` (`stalls`, `questions`), `questions_changed`.

**Needs.**
- transcript: `Chat.tsx` hosts the chat (scroll, window, paging, focus jump); `UserMessage`, `AssistantMessage`, `EventRow`, `OrbLine`; `lib/transcript` (`drawsFailure`, `drawsSecretAnswer`).
- markdown: reply text, question context, task replies, `openLink`.
- code: `DiffView` under a learned line. tools: `toolLabel`, `toolArgument`, `streamingCall`.
- faces: `BotAvatar`, `faceOf`, `Orb`, `MachineMark`. icons: PR, GitHub, GitLab, tracker icons.
- kit: Button, DropdownMenu, Switch, Tooltip, Kbd, Spinner.
- right-panel: `MergeControl` (TasksPanel.tsx), `lib/crew` rows. pulls: `lib/pr` verdicts, `ChecksRunningIcon`, `TONE_TEXT`, PR marks.
- handoff: `useFixAsks`. cards: `lib/questions`, `QuestionGlyph`. sidebar: `lib/bots`. issues: `IssueLabelChip`, `openIssue`.
- store: `useStreamingBlock`, `useChatSession`, `serverStalls`, `heldFlags`, `presence`. notices: `postOS`. desktop: `islandOn`.
- base: `App.tsx` wires `MergeCardHost`, `openTask`, `mergeRow`/`mergeVia`, `StalledTasks`, `Subtasks`.

**Cases to match.**
- Tool calls draw no row. While busy, one orb line names the newest unanswered tool call ("label argument"), else "Working". While a block streams it says "Thinking" or "label target +N".
- Only streaming reply text becomes a bubble. Streaming inside a `Review:` turn never does.
- Bot bubble: left, max 85%, rounded-xl, px-3 py-2, muted/50 fill (default light theme `#efefef`). Consecutive replies with no time label sit 10px closer. Column max-w-3xl, px-6, 16px gap.
- A reply of only whitespace or zero-width characters draws nothing (`hasText`).
- Time label (12px, centred) on the first row and after any 15 minute pause: "Today 18:44", "Yesterday 18:44", "Tuesday 18:44", "Tue, Nov 10 18:21", year added when not this one. 24h clock.
- "NEW" divider before the first bot reply after the reader's last message, only if the chat was unread when opened. It waits until a reader message (or the whole log) is loaded, and never moves for later replies.
- A dray review turn and a `kickoff` prompt draw nothing.
- "Started a new task [face] title" comes from `task_started`. Old logs fall back to the id printed by `dray session new`. Never both. The title survives a settle via the merge card's title.
- `dray session send` / `dray send` / `dray bot send` in a shell command become "Messaged" lines. The parser must handle quotes, heredocs, `--machine`, `--ask`, chains, and ignore sends spelled inside strings (long list in `botTranscript.test.ts`). A failed call draws none.
- A run of task messages folds into one line ("Messaged [faces] 2 tasks"), opening to railed rows. One task sent-to opens the task on click; several expand.
- Task report-backs are filtered out entirely (`report` items); their code path is kept but unused.
- Bot to bot: "Message from" (right) with the text beneath, "Messaged" (left), "Reply from". A reply answering an `--ask` draws only "Replied to X". These never fold. A renamed bot resolves by id; a deleted one shows the sent name and does not open.
- Party chip: 20px faces, up to 3 stacked with -8px overlap, hover wash and ink from the face's hue, machine mark for a remote task. Cmd-click (Ctrl) opens the task alone.
- Failed turn: red row replaces an identical last reply, never duplicates it.
- Learned line: grey kind (Rule, New skill, Removed memory, Lesson for unknown) plus truncated summary. Click loads `bot_learned_diff` once and shows the diff with ghost "Undo". Undone rows are struck through at 60% and say "Undone". Errors in 12px red.
- Not in React (#2847): a run of learned lines folds into "Memory 3 updates" ("Learned" where kinds mix), and a run of started tasks into "Started [faces] 3 tasks". Both open to railed rows. One alone stays as it is.
- Bot reaction: 32px round badge on the reader's bubble, 12px emoji centred by its ink, 3px ring in the pane colour (`--reaction`, opaque), zoom-in 200ms. Newest wins. Nothing moves when it lands.
- Reader reaction: hover shows a 28px React button and Reply. Menu is one row of 32px items, fixed set: U+1F44D, U+1F44E, U+2764, U+1F602, U+1F389, U+2705, U+1F440, U+1F622. Picking the current one does nothing. Badge sits 24px right of the bubble's bottom corner; the buttons shift 28px by transform, not margin. Off in settled chats and for subagent messages.
- Reply puts a strip in the composer (32px, question triangle or task face, text, need, X). Per session, not persisted. The sent quote jumps to the original, centres it and rings it (1.5px, foreground 32%, 1s, fades 500ms). Above the window it pages back; inside a folded turn it does nothing.
- Swipe right (two fingers) on a message or card row replies: axis locks after 8px, needs 2:1 horizontal, fires once at 70px travel, slides 44px, springs back 320ms; 150ms gap ends a gesture. Sideways scrollers (diffs, tables) keep the swipe.
- Task chats get Reply riding 36px right of a message, 24px when the pane is under 49.5rem, or it causes an overflow scrollbar.
- Waiting on you card: only ready PRs and waiting tasks that have a need line, plus open questions (newest first, above tasks). Header count only above 1. Header X dismisses all, questions included, for good.
- Task row: 32px face, title truncates, PR glyph and `#n` in status tone, age ("45m", "2h", "3d", floor 1m), need line under. 5 rows then "Show N more"/"Show less".
- Row hover or focus: Reply, a half-strength Cmd+click keycap pair and "Open task". Click expands the bot's reply (skeleton, 8s timeout); with none it opens the task. Cmd-click opens the task. Enter toggles.
- Merge on a ready row: split button with method menu and a Confirm/Cancel step. "Checking…" in its place while GitHub recomputes. Errors read "Failed" with a tooltip. Clicks never open the row.
- Offline task: signal-slash glyph replaces the age, nothing to open, Merge only if `mergeBlock` allows, reason in the tooltip.
- Question row: two-line clamp, expands to context markdown at 52px indent; Reply and X on hover.
- Subtasks card (task chats only, not bot chats or splits): same shell, 24px header, 24px orb working or blinking, 5 then more.
- Stall rules (`stalled.ts`, port the tests): 2 minute wait; fixable PR states nudge at once on a fresh mark; draft failing checks count as waiting; sub-tasks never "waiting"; a parent with a working child is held.
- Client judges stalls only for servers that do not. Nudges hold 60s after launch, one per stall key, keys kept across launches (cap 400); `false` retries next minute. Dismissed keys cap 200.
- One notice per bot when new card rows land while unfocused, silent on the first read; Island if on, else banner.
- Merge card: max 512px, 14px padding, 28px face, title, `#n` (opens link), verdict words and tones ("Behind base", "Blocked", "Checking mergeability…", "Reading status…", "Can't merge from here"), running-checks icon, background-work orb with name or count (tooltip and focus list the names). Conflict shows "Fix conflicts" then "Sending…", "Asked the task".
- Card collapses to one line when merged, gone from GitHub, or after 3 reader messages (never removed while unmerged).
- Merging from a card in a bot chat settles the task and deletes the worktree, but not if the task is mid-turn or moved off the branch.
- Auto-merge strip under an open card in a bot chat: switch, three label states, "Don't show again"; gone for good once enabled or hidden; absent when `autoMerge` is undefined.
- `useAutoMergeCards`: never mid-turn or on a read older than the turn end; tip must be 60s old, up to 10 min for missing checks; retry 3 min.
- Issue card: tracker header, one tile per issue (identifier, title, up to 4 label dots), closed number purple `#8250df`/`#a371f7`, 80px action slot: play, spinner, "Started". Nothing in a settled chat. Row opens the side panel, Cmd-click the web.
- Offline merge guard: login mismatch or no write access blocks, with the exact sentences in `blockReason`. The code caches 2 min (1 min unknown); `bots.md` says ten.
- Bot welcome (no session yet): greeting bubbles in the same column so nothing shifts on first send.
- Bot chat window (in `Chat.tsx`): last 24-ish turns, +16 near the top, anchor kept when a page lands, pinned-to-bottom rules; a picked task lights its reply block (accent-command 12%, 1.6s) and pages back 64 turns at a time.

**Snapshots.**
- `bot-chat-basic`: time labels, user and bot bubbles, task line, orb line.
- `bot-chat-talk`: folded and open message runs, bot-to-bot lines, NEW divider.
- `bot-chat-reactions-learned`: both badges, hover buttons, learned line open with diff and one undone.
- `waiting-card`: 7 rows with ready, waiting, checking, offline, a question, one expanded.
- `subtasks-card`: 6 rows, mixed working and idle.
- `merge-cards`: ready, confirm, conflict, blocked, running, compact merged, with auto-merge strip.
- `issue-card`: open, started, closed rows.
- `bot-welcome`.

**Hard in a native toolkit.**
- Trackpad swipe with natural-scroll detection (WebKit-only flag today).
- Variable-height list with anchor-preserving prepend and stick-to-bottom.
- Color emoji centred by ink; text selection across bubbles.
- `color-mix`, `oklch` hue washes, line clamp, container-width rule for Reply.
- Zoom-in, spring and fade animations.
