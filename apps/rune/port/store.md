# store

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The app's session state: index rows, loaded transcripts, live streaming text, send and queue, per-session flags, read/unread, eviction and paging. Mostly `hooks/useSessions.ts` (4501 lines). It draws nothing.

**Commands and events.**
- Projects: `list_projects`, `remove_project`, `set_project_space`, `set_project_runs_on`, `move_project`, `retag_space`, `set_last_selected_project`, `checkout_branch`, `list_branches`, `new_scratch_dir`, `clone_github_repo`.
- Sessions: `list_session_index_items`, `session_index_item`, `get_session_by_id`, `get_session_page`, `get_session_since`, `get_session_calls`, `send_msg`, `switch_agent`, `cancel_queued`, `read_attachments`, `interrupt_session`, `stop_task`, `fork_session`, `delete_session`, `session_keeps_children`, `set_session_flags`, `detach_session`, `attach_session`, `remove_session_worktree`, `unlink_issue`, `mark_session_read`, `set_viewing`, `viewed_elsewhere`, `reachable_sessions`, `bot_stalls`.
- Cards and models: `respond_permission`, `answer_questions`, `list_models`, `refresh_models`.
- App only: `island_done` (app), `drop_cloud_machine` (app), `save_cloud_transcript` (app), `cloud_transcript` (app), `reconnect_servers` (app), `server_caches` (app).
- Events: `agent_event`, `queue_changed`, `session_status`, `session_serving`, `session_created`, `session_changed`, `session_deleted`, `session_title`, `session_model_changed`, `projects_changed`, `models_changed`, `bot_permission_changed`, `issues_changed`, `live_state`, `bot_stalls_changed`.

**Needs.** wire (all calls, resync, held writes); notices (announce, sound, banner); composer (drafts, attachments, reply, prefs); pickers (models, permission, fast); transcript (builder that reads the events); browser, terminal, files, docs (cleared on delete).

**Cases to match.**
- A send shows a provisional user row at once, `in_progress`, and a title of the first 60 characters with newlines as spaces.
- Sends to one session are ordered. A queued outcome removes the provisional row and adds a pending row (dedupe memory 32).
- A failed send sets status idle unless the server says `in_progress`; a new session's shell is removed and the selection cleared.
- Switching agent mid-turn is refused: "Wait for this turn to finish before switching to X." With no project: "Attach a project first."
- Cancelling queued prompts goes newest first and restores their attachments. A `null` answer means the flush won: clear the rows.
- Deltas never re-render the app. Streaming text is published at most once per frame; open and retire are immediate (#305, #2405).
- A committed event retires its preview in the same render. Subagent deltas are ignored.
- `block_start` of thinking shows 0 tokens, any other clears the working row; fx keeps it for the whole turn.
- `usage_update`, `repo_changed` and deltas are not stored in the transcript.
- `session_status` for a deleted session is ignored. Leaving `in_progress` clears working and, with no tasks, open asks.
- `completed` means unread. It clears on view, and on window focus for on-screen sessions. A manual "mark unread" survives the focus.
- Events for a session with no transcript are held (200 per session, 32 sessions), read not taken, and drained once the transcript lands. Otherwise a permission card is lost.
- Selecting claims the selection synchronously. A missing id rolls back and shows "Session not found." Offline-server errors are not shown.
- One transcript read per session, shared by hover and click. Hover prefetch after 100ms, 2 in flight, 3000ms grace once pressed.
- Stepping with ⌘⇧↑/↓ warms neighbours, skipping `in_progress` ones.
- Eviction: idle 10 min, cap 8 loaded, sweep every 60s. Never the selected, on-screen, running or card-holding one. An evicted remote transcript becomes a held copy.
- **Held copies, which React does not have beyond the evicted ones**: every remote server's active sessions are read `lite` once its list lands, running and unread first, then newest, 3 at a time and 40 at most over all of them together, never while the reader waits on a read. Held deflated, tool bodies cut, a bot's `dray … new|send` calls whole. Then, where that is fewer than 3 turns, the turns above, so little lands over them in view. 8MiB in all, no more read ahead past 6. No provisional rows.
- **A first read asks for `part`, which React does not.** A server that knows it sends the newest stretch of a turn too long for one frame, beginning inside it with `olderBefore` set. The rest is read at once behind it, and until it lands the turn's count is not drawn. An older server sends the turn whole.
- A copy takes in every logged event. Past 64KB it is read again as its next turn opens.
- A link that drops leaves a copy *behind*. Back up, it is taken as current if the session was idle with no background task and its `modified` is unmoved, and opening it still asks from before that drop. Otherwise a long turn asks for what it missed where that is less than the turn itself (about 400 bytes a second), and any other is read again. A click on one still behind waits for that and never draws it as it was; with the machine out of reach it is drawn, under the composer's own notice.
- A copy over the whole 8MiB is not read again until the next connection. One still being read again is drawn as it is.
- **A cloud machine's chat opens on a `lite` read like any other server's**, where React reads it whole. The whole copy it opens from while its machine is stopped is made apart, 4s after the chat rests, one at a time, never while the reader waits on a read or the chat is still being caught up. It asks only for what the copy on disk lacks. A settle does not wait for it: the copies go with the machine, and one left running costs money.
- A stopped cloud machine's chat opens from the copy on disk with what the held one saw since on the end of it. A cut row there takes its body from the disk copy, and so does a scroll back past what is held, all of it at once.
- A remote transcript already loaded is caught up when selected or brought on screen.
- Older pages: 16 turns, 3 retries (1s, doubling), prepended in log order. Older-writes lookback: up to 16 pages.
- `get_session_calls` is batched over 16ms. A `_cut` body asks for its call when needed.
- `live_state` replaces only that server's cards, tasks, serving, queues and statuses, guards against a late reply for 30s, then rereads lists and catches up held transcripts.
- `background_tasks_changed` replaces the task set; an empty one after the turn clears asks.
- Announce: skip other spaces and children left to the parent; unfocused window gets island or OS banner; on screen nothing; otherwise sound plus card. Labels: "Needs an answer", "Needs permission", "Needs a secret", "Vault locked".
- Settle is refused on a down non-cloud server with "<name> isn't connected, so this task can't be settled there. To clear its tasks from here, remove <name> in Settings → Servers."
- Delete marks deleted first, then clears transcript, docs, open files, closed tabs, browser tabs and terminals.
- Worktree removal is fire and forget, one per session; failure raises "Worktree cleanup failed".
- Context ring: `context_compacted.postTokens`, else `turn_completed.usage` used/max. Compacting and API-retry flags are read from the log only while busy.
- Presence: `set_viewing` per server, idle after 2 min, renewed every 20s; `viewed_elsewhere` gives up after 1.5s.
- Dock badge count is asking or completed sessions. Composer defaults change only from the new-task composer; default effort is "high".

**Snapshots.**
- `store-send`: provisional row, then committed.
- `store-streaming`: half a reply and a tool header from a fixture.
- `store-queued`: two queued rows during a turn.
- `store-card-before-load`: permission event before its transcript.
- `store-resync`: replayed tail after a drop, no duplicates.
- `store-eviction`: 10 loaded trimmed to 8 with the protected ones left.
These are state dumps from a headless command; the store draws nothing itself.

**Hard in a native toolkit.** Nothing special in the browser sense. `liveChunks.ts` (32-row chunks) is a WebKit workaround; check whether it is needed at all. The hard part is keeping the race guards (navigation generation, selection ref, early-event hold, read-before-listen).
