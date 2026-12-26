# bots

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The New/Edit bot dialog, the bot side panel's Library, Routines and subagent history sections, and the Auto merge settings rows. The bot chat and sidebar rows are not here.

**Commands and events.** Commands: `create_bot`, `start_bot`, `edit_bot`, `list_bots`, `set_bot_auto_merge`, `list_library`, `set_library_pinned`, `remove_library_item`, `read_doc`, `list_routines`, `set_routine_paused`, `update_routine`, `delete_routine`, `list_subagents`, `stop_task`. A move uses `begin_bot_move`, `keep_bot_move`, `carry_bot` (app), `receive_bot_move`, `leave_bot_move`, `finish_bot_move` and `drop_bot_move` (in `lib/botMove`). Events: `library_changed`, `routines_changed`, `bots_changed`.

**Needs.**
- faces: `BotAvatar`, `BotFace` swatches, `botAvatar` shapes and colours.
- pickers: ModelSelector, PermissionSelector, `stanceFor`. accounts: AgentSignIn.
- sandboxes: `cloudBots`, subscribe. `cloud`: `moveBot`. updates: `FailureLine`. servers list.
- right-panel: `MorePanel.tsx` hosts Library and Routines; `RunRow`, `RunHeading`, `RunSection` from SubagentPanel.
- docs: DocEditing, `useDocs`. markdown: `MarkdownDoc`, `openLink`. files: `openInFiles`, `FileIcon`.
- sidebar: `lib/bots` (botAt, refresh, previews). kit: Dialog, menus, Switch, Input, Spinner, Tooltip.
- base: `App.tsx` opens the dialog, shares the composer's picker, and handles delete.

**Cases to match.**
- Dialog max 384px: "New bot"/"Edit bot", 96px animated face, centred name field with autofocus, Enter submits.
- Shapes: 5 columns, 48px round targets with 36px face. Colours: 6 columns, 28px swatches with inset edge, ring when picked, flat white draws `#1f1f1f` in light.
- Server picker hidden with no remotes and no Cloud; disconnected servers disabled and labelled; locked after the bot is made.
- New bot opens on Auto; first the app moves to the new-task page because the model picker is the composer's.
- Fields fill once per opening; later index updates do not reset them.
- Edit sends `permissionMode` only if moved.
- Button: "Create", "Save", "Move", or "Subscribe · $12/mo". Disabled for blank name or busy, with spinner.
- Cannot close while busy. A retry after a failed chat start reuses the made bot and Cloud machine.
- A move to Cloud without the agent's sign-in opens AgentSignIn before closing.
- Library: drawn only if non-empty. Heading with count and filter name; pins first in pin order, then newest.
- Search and Filter appear only above 10 entries (filter also needs 2+ groups). 10 rows, "Load more", "Show less"; page size per chat.
- Search: every word in name or location; Escape clears and closes; blur on empty closes; button keeps focus. "Nothing matches."
- Row: 24px tile with kind icon, name never truncated by the location, location shows on hover or focus, pin mark. Right-click Pin/Unpin, Copy link/path, Remove (filed items only).
- Click: link opens; markdown opens in the tab; Cmd-click or other files open in Files.
- Library doc view: Back, name, Save, Read/Edit, Reload, stale strip, spinner, error; re-read when the entry's time changes; drafts survive. List state survives underneath.
- Routines: cards with clock, name, "Every 2h · Next in 34m" ("Paused", "Due now", "Not scheduled", "Weekdays at 09:00"); switch does not open the card; right-click "Delete routine".
- Active above paused, ranked once per mount, so a toggle never moves the row.
- Routine details replace the tab: Back, Name, Instructions (auto-grow, 112px to 60% of window), read-only schedule, "Save changes" only when changed and non-blank, "Discard". Untouched fields follow server changes. Ctrl+Enter does not save. A deleted routine falls back to the list.
- Library and routines re-read on their event, each minute, and (library) at turn end; a late reply for the previous bot is dropped. Failures show "Couldn't pause it: …".
- BotRuns: "Subagents" with running rows always shown and finished folded (closed by default), count "10+" while more remain, "Load more" by byte cursor, rows with times; log-only rows do not open. "Background tasks" only running or selected, with stop.
- A log run with no end is done unless its task is still live. History load retries 5 times with doubling delay.
- Settings Auto merge lists only bots with `autoMerge` defined; section hidden when none; error under the row.

**Snapshots.**
- `newbot-dialog` and `editbot-dialog` with server picker.
- `library-small` and `library-big` with search and filter.
- `library-doc`.
- `routines-list` and `routine-details` dirty.
- `bot-runs` folded and open.
- `settings-automerge`.

**Hard in a native toolkit.**
- Animated SVG faces (owned by faces).
- Markdown doc reader and editor (owned by docs and markdown).
- Auto-growing multiline input.
