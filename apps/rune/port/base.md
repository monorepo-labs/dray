# base

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The app's root: entry setup, crash screen, shortcut registry and rebinding, stored preferences, small shared formatters, and `App.tsx`, which is the glue joining every other part.

**Commands and events.**
- From `App.tsx` directly: `set_app_selection` (app), `worktree_disposition`, `session_index_item`, `list_session_index_items`, `send_msg`, `send_issue_to_bot`, `merge_pr`, `set_auto_continue`, `rename_session`, `delete_bot`, `repo_checkouts`, `add_project`, `clone_github_repo`, `start_pr_session`.
- Events listened to in `App.tsx`: `session_changed`, `notification_activated`, `clone_progress`.

**Needs.** Every part. See the job list.

**Cases to match.**
- Entry order: script error reports first; focus changes count an active day; surveys, agent update checks, island settings, zoom at launch.
- A selection copied over an `@name` chip copies the path.
- An unhandled Escape or ⌘. is swallowed so the window does not leave fullscreen. The only fallback closes drafts view, then settled view.
- A render crash shows "Dray hit an error and stopped drawing. Your sessions are still running." and a Reload button, never a blank window.
- Sign-in gate wraps the app when gated; onboarding draws over both.
- Chords come from one registry. Defaults (⌘ is Ctrl off Mac): sessions ⌘N new, ⌘⇧↑/↓ session, ⌘⌥↑/↓ project, ⌘⌥←/→ project filter, ⌘F search, ⌘W close tab or pane.
- Panels: ⌘B sidebar, ⌘E panel, ⌘⌥E panel side, ⌘⌥[ ] panel tab, ⌘⇧[ ] titlebar tab, ⌘⇧←/→ subtab, ⌘R refresh, ⌘T new browser tab, ⌘⇧T reopen tab, ⌘S save doc, ⌘↓ chat bottom, ⌘I issues, ⌘P pull requests (platform modifier only), ⌘⇧F page search.
- Composer: ⌘D dictate (platform modifier only), ⌘⌥O attach, ⇧Tab next model and `#` kind, ⌘⇧E effort, ⌘⇧F fast, ⌘⇧A agent, ⌘⇧T worktree, ⌘⇧P project, ⌘⇧S server, ⌘Enter send queued, ⌘S draft, ⌘U update agent.
- General: ⌘G open notice, ⌘⇧D delete worktree from notice, ⌘, settings, ⌘⌥T theme, ⌘⌥L light/dark, ⌘= ⌘- ⌘0 zoom.
- Digit rows: ⌥1–0 jump to session, ⌘⌥1–9 focus pane, ⌘1–9 go to tab (9 is last). A registry chord on the same accelerator and digit wins.
- Holding the jump modifier for 300ms numbers the first ten rows; a digit opens the session wearing that number; blur hides them.
- Four documented shared defaults only (`SHARED_CHORDS`). A test refuses any other duplicate.
- A disabled binding must not consume the key. Matching is exact on Shift and Alt; with Alt or a shifted punctuation key the physical key also matches.
- While Settings or the break overlay is up, only settings, theme, mode, panel side and zoom chords fire.
- Rebinding stores only overrides. Unbound is an explicit null. A moved default yields to a user's binding. The recorder refuses ⌘Q A X C V Z, ⌘⇧Z and bare printable keys.
- Keycaps: ⌘ ⌥ "Shift" (Ctrl, Alt off Mac); arrows ↑↓←→, ⏎, Esc, ⌫; pairs with the same modifiers fold into one cap.
- Times: "now" under 60s, then m, h, d under 7 days, then "Mon D". Calendar list: Today, Yesterday, date, year only if not this year. Reset time adds "tomorrow" or "on D".
- Counts "30.6k", "1.2M"; bytes decimal "1.4 KB"; truncation never splits a surrogate pair (native: never split a grapheme).
- `send_msg` carries `device` (mac, windows, linux) and `sentAt` as local RFC 3339 with offset.
- Traffic-light space is reserved only on a windowed Mac.
- Preferences survive restarts and a bad or unwritable value falls back to the default.

**App.tsx jobs, with the part that owns each.**

| Job | Owner |
| --- | --- |
| Drafts: open draft, autosave text and picks, discard empty, ⌘S save, "Changes auto-saved" nudge, send from draft, restore on failure | new-task (composer for the send wrapper) |
| Send failure puts text, attachments and reply back | composer |
| Retry after a failed cloud step; cloud setup, boat and offline notices above composer; "next message goes to X" line | notices / sandboxes |
| Agent missing, logged out, ACP sign-in notice choice; updating agent holds Send; refresh models after update; auto update agents; never default to a switched-off agent | pickers / accounts |
| Boat busy tracking for auto-extend | sandboxes |
| Sidebar collapsed, search field and filtering, sidebar items, drafts and settled views, handlers | sidebar |
| Space storage, declare, rename, move, remove; keep screen inside the space (before paint); move notices and groups with it | sidebar (spaces screen in settings) |
| Project filter with per-filter remembered selection, 150ms debounce, follow on send and on notice | sidebar |
| Session order, ⌘⇧ walk, group walk, neighbour warming on modifier hold, jump badges | sidebar |
| Open from notice or banner; hidden task opens its parent; every navigation leaves pages and settings | base (notices raise it) |
| Hidden-session breadcrumb and title of the titlebar row | tabs |
| Shell layout: header, sidebar toggle, space switcher and gear over sidebar, traffic-light lead, centred empty page, page sheets | shell |
| Keeping views mounted but hidden (pages, chat, diff, files, browser, terminal) | shell |
| View tab per session, subagent tabs, bot task tabs, Diff/Files picks and their bodies, split panes, ⌘W chain | tabs |
| Split groups: stored groups, prune, drop zones, pane focus, close pane, eviction of members | tabs |
| Right panel open and tab per session/group/row, default tab, step, refresh button, open on a new todo list, side preference | right-panel |
| Browser view hides the panel and restores it; link opener to browser tab; element pick into draft; new-task browser and terminal | browser (terminal for the latter) |
| Crew column beside or stacked, subtasks cards, on-screen set, crew seen for notices | right-panel |
| Bots: list, previews, open, welcome chat, launch on first bot, after delete or move, new/edit/delete dialogs, earlier sessions, open task or subtask | bots / bot-chat |
| Stalled tasks, questions, merge cards, merge task then settle, merge through another machine | bot-chat |
| Secret parties context | secrets |
| PR marks repo set, ready notice, auto merge cards, PR tab data, refresh on turn end and `repo_changed`, sign-in nudge on merge | pulls |
| Pull requests page: filters, search, rows, offline plan, picked pane, checkout/clone/attach, start PR task, open PR session | pulls |
| Issues page: picked issue pane, tracker switching from a tag, card issue in panel, start issue task, send to bot, base fix | issues (base fix: sandboxes) |
| Changes: baseline/head, previous turn fallback, older writes, write and turn revisions | changes |
| Docs and Files: open counters bring view forward, re-read on show, save chords | docs / files |
| Handoff row, work status, built-ins | handoff |
| Plan tab, todos, subagent runs, attachments grid, library, routines | right-panel / bots / media |
| Composer target name in a split, `&` session list, `@` bot list, slash commands, image-capable warning, context ring, toolbar wiring, model/effort/fast/harness/worktree/project/server chords | composer / pickers / mentions / new-task |
| Dictation recorder wiring and ⌘D | dictation |
| Settled task: celebrate, worktree notice or dialog, leave or follow the row | notices / new-task (`WorktreeDialog`) |
| Settings page mount (warm on idle), hide shell once ready, initial tab, new-space field | settings |
| Updates, server updates dialog, What's New, star card, quit and link dialogs | updates / markdown (LinkDialog) |
| Break overlay, drag ghost, boat warnings, notice stack, holiday backdrop, onboarding Dray Bot ask | desktop / tabs / notices / holiday / onboarding |
| Theme and Shiki warm-up, diff worker pool, fullscreen glass, zoom chords | theme / code |

**Snapshots.**
- `app-empty`: first run, no project.
- `app-session`: sidebar, header tabs, transcript, composer, panel.
- `app-crash`: crash screen.
- `app-jump-badges`: rows numbered.
- `app-settings-over`: settings covering the shell.
- `app-narrow`: crew stacked, sidebar rail.

**Hard in a native toolkit.** `App.tsx` relies on React effects ordering (layout effects before paint, refs written during render, lazy mounts). Keyboard capture order (digit rows before plain chords, Escape last) and held-modifier detection need the toolkit's raw key events. Fullscreen state comes from resize events.
