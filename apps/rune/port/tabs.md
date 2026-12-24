# tabs

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The titlebar's browser-like tab strip (chat, diff, browser pages, files, terminals, bot task/pick tabs, subagents), split cards made by dragging a tab into the main view, and the session split grid made by dragging sidebar rows onto the chat.

**Commands and events.** `rename_session`, `machine_name` (app). Through other parts' stores: browser tab calls `browser_*` (app), terminal open/close. No events of its own.

**Needs.** kit (menus, tooltip, ShortcutKeys, useDragReorder with "leave" drop) — faces (Orb, BotAvatar) — icons (FileIcon, GlobeFilled) — shell (Sheet, CHAT_MIN, BranchButton) — browser (page tabs, blank tabs, TabMenu, Favicon, AgentBeam, activate/close) — files (open files store, FileViewer) — terminal (tab store) — docs (DocTabIcon, DocControls) — transcript (Chat in panes, TranscriptSkeleton) — store (paneState, hover prefetch) — composer (`useHasDraft`) — base (hotkeys) — wire (server names).

**Cases to match.**
- Default row: chat first; Diff and Files are not there until added by + or reached; Browser has no stand-in. + opens: Diff, Files (only if not already in row and no file open), Terminal, Browser.
- Chat tab label `project / title`; just title under a project filter; "Group n" over a grid; icon is a chat bubble, an orb when working and another view is shown.
- Tabs never scroll. Height 34 (runs to the strip floor), basis 176; the active one holds 176; others shrink to 24 (icon), text-only to 100. Close and machine icon hide under 100px, label under 40px. Diff, Files stand-in and terminals are sized by their label.
- Cut labels fade with a 20px gradient, no ellipsis.
- Cross shows on hover or focus only, lit tab included. Middle-click closes. No cross on chat, or on a page being recorded.
- Lit tab: sheet-colour fill, 10px top radius, concave 10px flare at each foot, hairline round it; page tabs take the page's colour. Unlit hover = inset pill at half accent.
- First tab, when row lines up with the sheet: no left flare and the sheet's corner squares; dragging it grows both over 18px (corner to 8, flare to 10).
- Drag to reorder along x, 4px dead zone, others glide; order kept per session in memory; a new page takes the blank's slot, closing the last file leaves Files in that slot (`reconcile`).
- Closing the lit tab selects the left neighbour, else right; the last file hands the view to the Files stand-in.
- cmd-1..8 by position, cmd-9 last; cmd-shift-[ ] wrap; cmd-w closes lit tab, falling through if not closable; cmd-t new browser tab from anywhere; cmd-shift-t reopens (cap 25 per session, pages return unloaded in their slot).
- Unlit browser view (its tab closed by agent) moves to the neighbour before painting.
- Rename: click the already-active chat tab twice within 400ms, or Enter on it; field sized to the text, caret at end; Enter/blur save, Esc cancels, empty or unchanged saves nothing; keys do not reach app chords. No rename for bot chats or grids.
- Terminal entry: "Terminal" or "Terminal on <server>"; with other machines or task tabs it is a submenu (click opens own, hover lists "Default", each task, each machine). Focus goes to the new terminal, not back to +.
- Task tabs show the task face or orb, machine icon if remote; pick tabs for bot Diff/Files can be added repeatedly, Diff disabled with no tasks.
- Far end: tab prev/next keycaps at 50% (dropped whole if no room), remote machine name, branch button.
- New task page row: "New task" tab, its pages, terminals, + with Browser and Terminal ▸ machines.
- Split a tab: drag below the strip onto the main view; side = half under the pointer; preview card says "Split left/right"; no preview or drop without room (panes 320, chat/task 360, gaps 6). Only page (where `SPLITS_PAGES`), diff, file, task, pick tabs.
- A split group is one outlined tab (basis 176 x n, members icon-only under 64px, member cross on hover, alt-drag reorders cards). Reaching a member another way pops it out. Group of one dissolves.
- Split cards: equal widths until a 6px gap (14px hit area) is dragged; min 200; hidden groups stay mounted; reorder must not remount. Card header 32px with icon, label, close (none for pages).
- Session grid: columns of stacked panes, no cap. Pane header 32px `project / title`, branch, X; focused has accent fill, a 2px left bar and bold title. Click or keyboard focus focuses; X does not.
- While the focused pane's composer has text, other transcripts drop to 35% opacity (150ms).
- Holding cmd swaps X for the pane's focus chord (first 9, numbered row by row).
- Sidebar drag: 6px threshold, ghost chip at pointer +12, following click swallowed; zones = outer 25% edges, else centre; labels Open above/below/on the left/right, Replace (Move…/Swap for a pane already there); nothing drawn when the drop would do nothing; centre on a lone view does nothing; left/right preview spans the whole column.
- Dropped group member moves rather than duplicates; a session is in one group; groups are per space, persisted in `ade.splitGroups`, pruned when members are archived or deleted.
- Task tabs survive a bot's agent switch; deleted tasks leave rows and closed lists.
- `panelMove`: leaving chat for browser/diff/files hides an open panel and restores it on return, not on a session switch.

**Snapshots.**
- `strip-mixed`: chat lit, diff, page, two files, terminal, +.
- `strip-crowded`: 20 tabs, icons only.
- `strip-group`: a split group tab and its two cards.
- `grid-2x2`: focused header, one dimmed.
- `drop-zones`: ghost over a pane with "Open on the right".
- `plus-menu` with terminal submenu; `rename`.

**Hard in a native toolkit.** Flared tab shape with gradient hairline and drop shadow; container-width rules per tab; mask fades; native browser views cannot be overlapped or torn down on reorder; drop hit testing across views; OS file drop must coexist with in-app drag.
