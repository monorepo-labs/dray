# sidebar

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The left column: New Task / Issues / Pull requests / New bot buttons, the bot inbox rows, the project filter, and the task list (live, settled or drafts view), with a 56px icon-rail form. It also holds the logic for spaces, project grouping and bots.

**Commands and events.** `Sidebar.tsx` invokes nothing itself; it calls handlers from `App`. Those reach: `set_session_flags` (pin, aside, settle), `fork_session`, `delete_session`, `detach_session`, `attach_session`, `mark_session_read` (`read:false` = mark unread), `delete_bot`, `rename_session` (header), `retag_space`, `set_project_space`. `lib/bots.ts`: `list_bots`, `set_bot_order`, `bot_previews`, `set_bot_auto_merge`; listens `bots_changed`, `account_changed`. List updates arrive by `session_created`, `session_changed`, `session_deleted`, `drafts_changed` (held by store/new-task). `lib/swipe.ts` listens `trackpad_swipe` (app-native, Mac only). `save_server_cache` (app) and `server_caches` (app) keep offline rows.

**Needs.** kit (buttons, context menu, dropdown, tooltip, kbd, ShortcutKeys, RailPop, useDragReorder, confetti, useClock) — icons (strip glyphs, PrStateIcon, SubtaskSpinner) — faces (BotAvatar, Orb, DotTrack) — shell (useResizable) — tabs (`startSessionDrag` in `lib/dragSession.ts`) — updates (UpdateRow, at the foot) — store (session list, statuses, asking set, hover prefetch) — wire (offline state, server names) — new-task (Draft, draftTitle) — base (shortcuts, digitChords jump badges, `relativeTime`) — pulls (PR marks `prFor`, `sessionBranch`) — right-panel (`lib/crew.ts` Kids) — issues/pulls pages (only open callbacks) — bots (New bot dialog).

**Cases to match.**
- Width: floor and default 240, rail 56, key `ade.sidebarWidth`. Under 148px (halfway) a drag snaps to the rail; a drag out of the rail stops at 240 for that drag. ⌘F opens the rail to 240 without changing the stored width. Collapsed draws nothing.
- Strip order: New Task, Issues, Pull requests, New bot. Each looks like a session row (13px text at 80% foreground, hover fill at half accent), with its shortcut at the right (New bot has none). Issues/PRs are lit while their page is open, and no session row is lit then.
- Rail: icons only, tooltips on the right, search/drafts/settled toggles gone, bots as faces, tasks as 8px dots in 32px boxes, filter as a folder or the project initial; foot holds the RailPop slot, the space switcher (by initial, stack icon for All) and Settings. Rail right-click on empty space does nothing.
- Session row: min 28px, no vertical padding. Left 8px slot holds a 2x6px mark: yellow = asking, green = `completed` (unread); asking wins. Slot is kept when empty so titles never shift.
- Title is one truncated line. PR glyph (stroke 1.5) and subtask spinner sit before it and take no room when absent. PR glyph tooltip is `Pull request #n · state`.
- Trailing slot priority: offline signal-slash (tooltip = reason) > checks running (yellow dashed circle, 3s spin) > working orb (20px) > relative time (`now`, `5m`, `3h`, `2d`, then `Mar 4`). Time redraws on its own clock; a row with nothing changed must not redraw.
- Hover, open menu or key focus: More (⋯) and Settle (check) float over the slot; the title fades under them with a gradient mask (24→40px, or 48→64px on a live row). Time hides; orb/spinner/offline mark stay, buttons sit left of them.
- No Settle while `in_progress`. Settle fires confetti on click. Settled rows show Unsettle (undo arrow). Button clicks never select the row; Enter on a button does not select it. Their tooltips wait 600ms.
- Enter/Space selects a focused row. The active row scrolls into view (`nearest`).
- Opacity: set-aside 30%, older-than-today in settled or offline server 50%; full on hover/focus/menu, never dimmed when active.
- Right-click menu (w-40): Fork ▸ (disabled mid-turn; "Fork in new worktree" 1, "Fork here" 2, digits work as soon as the submenu shows), Pin/Unpin, Set aside/Bring back (not on settled), Mark unread (only idle, not archived, no `forkFrom`), Detach from parent (only if the parent is listed), Attach to <bot> (one bot named inline, w-56/w-64; several = submenu), Delete.
- Delete swaps the same menu to "Are you sure?" with Cancel / Delete; reopening starts unarmed. Draft menu is the same with Delete only. More opens this menu below the button.
- Attach targets: none for settled rows or a bot's own chat; only bots that have a chat; same-server bots first; other-server bots show the machine name.
- Set aside also unpins. Pinning an aside row clears aside. A row under a pinned ancestor offers no Pin unless it holds its own.
- Live list order: split groups, Pinned, then stages with no headings: asking, completed, idle, unread+open PR, open/draft PR, checks running, merged, aside. 16px gap between runs (must not shrink when the list overflows).
- A nest takes its strongest row's stage. Merged beats unread and working. Mid-turn is not a stage. Fewer than 3 rows = one run. Neighbouring single-row stages share a run within (asking, completed) and (the four PR stages).
- Aside = flagged, or untouched 3 days (unless something under it is still moving); re-evaluates as time passes with no write.
- Nesting: depth-first, newest first, any depth, cycles and missing parents drawn as roots. Rails: first at x=12, 12px per level, elbow 10px (5px horizontal), 1px, opaque colour so joints do not brighten; a line closes at the last child.
- Settled view: one run per project with headings in project order, no pins, no aside, no live state; draws 40 rows and adds 40 when within 240px of the bottom or when the window is not filled; resets and scrolls to top on toggle, search, filter or space change. cmd-shift-arrows past the window grows it.
- The toggle glyph changes on press (settled: double check → undo; drafts: dashed circle → undo), before the rows arrive; the list changes only when they do.
- Drafts view: rows with title and created time, grouped by project, no marks or hover buttons; turning drafts on turns settled off and back.
- Project heading: min 24px, muted 70%, `name-server` with the suffix dimmer, "disconnected" when all checkouts are gone; plus icon on hover; click starts a task there. Headings are hidden under a project filter. Pinned and "Group n" are plain.
- Search: borderless 28px input opened by the toggle or ⌘F; case-insensitive title substring; applied before grouping; Esc closes and clears; an `Esc` keycap shows while focused with a query; blur closes only when empty, and only after pointer-up (so the pressed row is not moved away).
- Empty texts, exact: "No tasks yet." / "Nothing settled yet." / "No drafts yet." plus "in this project", "in <space>", and `No tasks matching "q".` With no project attached the filter row and empty text are hidden.
- Hint rows at the list end (only with >1 row, not in drafts, not while more to load): session prev/next keys (next alone with nothing selected) and jump digits; "Switch groups" when a split exists; "Drag a task onto the chat to open in split view" until a group was ever made.
- Project filter: label over a DotTrack (dots on hover, or 1.2s after a change); click steps and wraps with a tick sound; taps inside 1s count from the pending one. 3+ projects: hover 600ms opens a radio menu (closes 200ms after leaving, never takes focus, a click holds hover-open off until leave). Under 3: tooltip after 400ms with the chords. A detached stored path reads as All.
- One git remote = one project across machines; no remote = per path; all scratch folders = "No project".
- Spaces: stored in `ade.space` / `ade.spaces`; order is the declared list then tag-only names sorted; filtering happens in one place upstream; switcher appears only once a space exists; 4+ spaces add the hover menu. An unattributable session is never announced under a space.
- Bot rows: 44px, 32px face, name (medium weight when unread), time, one line of last reply at 70%. Badge in a hole masked out of the face (glass, so no ring): 10px yellow dot asking; 16px count; 10px dot when unread with no count. Offline: 50% and signal-slash. Menu: Edit…, Delete bot….
- Bot rows drag to reorder (4px dead zone, others glide 150ms, held row filled with shadow, the release click swallowed); order is written to each bot's server.
- Face state: working = typing dots; asking = alive pace 0.5; unread = alive pace 0; else still.
- Jump badges: holding cmd+alt for 300ms puts keycaps 1–9,0 over the time (face in the rail) without moving layout; digits open the numbered row even if order changed.
- Hover 100ms on a row or bot prefetches its transcript; never for an offline bot.
- Offline rows are kept and muted, never show orb or checks; a removed or turned-off server's rows go.
- Horizontal two-finger swipe steps the filter once per swipe at 30px travel (Mac only; not over a sideways scroller).
- Rail task dot: yellow asking, green unread, muted otherwise; a light band sweeps it while working (2s); draft dots have no status.
- Dev build only: a 10px mono "Dev · <worktree>" badge and "Faces: gradient/flat" switch at the foot.

**Snapshots.**
- `live-stages`: one row in each stage, a nested family, a pinned run, hints.
- `row-states`: working, asking, unread, checks, offline, aside, long title, hovered row with buttons.
- `bots-inbox`: still, working, asking, count 3, unread dot, offline.
- `settled` and `drafts`: project headings, older rows faded.
- `rail`: faces, dots, filter initial, foot.
- `menu`: row context menu, fork submenu, delete confirm.
- `filter-space`: filter menu with dots, space switcher menu.
- `empty-search`: search open, no matches.

**Hard in a native toolkit.** Glass sidebar (no fill behind; macOS vibrancy) so fades and badge holes must be masks, not fills; gradient text mask under hover buttons; SVG-mask badge cut-out; spring rail fold that clips 240px content while icons move by frame; keeping row identity when rows move between runs; variable-height scroll list; trackpad swipe phases need AppKit.
