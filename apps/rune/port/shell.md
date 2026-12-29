# shell

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The window frame: a 36px header over everything, the sidebar on the frame colour, rounded "sheet" cards for main, side panel and split panes, window buttons off Mac, the branch button, and the drag-to-resize engine.

**Commands and events.** No server commands. Native window calls only: minimize, toggleMaximize, close, isMaximized, onResized, window dragging (app).

**Needs.** kit (Button, Tooltip, useCopied, TruncatedText) — tabs (ViewTabs/NewTaskTabs in the header, SplitPanes beside, `DROP_ATTR`, SPLIT_HOST/CARD) — sidebar (SidebarToggle, SpaceSwitcher, SettingsButton, the column) — theme (surface tokens, glass) — holiday (backdrop, foot) — right-panel (panel, crew slot, PanelToggle) — base (`App.tsx` lines ~4554–4900 wire the header and AppShell props; fullscreen, platform).

**Cases to match.**
- Window 1200x800, min 720x480. Mac: overlay titlebar, traffic lights at (9,20), transparent with vibrancy. Linux: opaque, no decorations, app draws the buttons.
- Header 36px, padding 12px, gap 8; windowed Mac pads left 78px for traffic lights; fullscreen does not.
- Whole header drags the window, labels included; buttons, tabs and inputs do not. Double-click maximizes.
- Header order: sidebar toggle, (space switcher + settings gear placed over the sidebar's right end), parent breadcrumb `title /` (max 160px), tab row, panel actions, PR tab or panel toggle.
- Gear and switcher hide when the sidebar is collapsed or rail, or when the breadcrumb shows.
- Tabs lead = 114px (Mac lights) or 48px. The tab row starts at the sheet's left edge when the sidebar is wider than the lead, otherwise right after the toggle.
- With lights off and the rail up, the toggle shifts 2px to centre over the rail.
- Frame: header and sidebar one fill; 8px strips right of and below the sheet; 8px strip at left when the sidebar is shut.
- Sheet: 8px radius, 1px hairline ring (light adds soft shadows), contents clipped, frame colour painted outside each corner.
- 6px gap between main sheet and panel; panel can sit left or right; a shut panel stays mounted but hidden.
- "Tall" pages (issues, pulls, bot with nothing) raise the sheet to 8px from the top with contents still below the header; 125ms ease-in up, 200ms ease-out down.
- Tall page with sidebar shut, or with drawn window buttons (Linux/Windows), instead keeps the sheet down and draws one lit "page tab" notched around the header ends; dropped if the card is too narrow (<28px tab).
- Centered state (new task): composer starts at 13% of window height, grows downward; no transcript; the whole area is a drop target meaning "Open".
- Main column: transcript flexes and clips, optional stacked crew, composer fixed; min width 0 so wide code cannot push the sidebar.
- Light mode sidebar uses a stronger selected fill (12% foreground, or theme `--sidebar-selected`) and stronger keycaps.
- Window buttons: Linux three 28px round-ghost, 2px apart; Windows 44x36 flush, Close hover #e81123 with white. Maximize icon swaps to restore. Close goes through the quit dialog. Trail reserved 108px Linux / 140px Windows.
- Branch button: git-branch or folder-git icon (worktree = path holds `/.claude/worktrees/`), `worktree-` prefix stripped, truncates and shrinks first. Click copies the full cwd, icon turns to a check. Tooltip after 500ms (never skipped): "Branch|Worktree · click to copy the working directory"; full name added only if cut; "Copied" after click.
- Resize handle: 10px wide straddling the edge, col-resize cursor everywhere while dragging, no hover fill, focus fill only.
- Handle keys: arrows move 16px, Home and double-click reset to default; one arrow press crosses floor ↔ rail.
- A press with no move changes nothing; cancel or lost capture ends the drag; width saved only on release.
- Bounds: pane max = window − other panes − chat floor (360, plus crew width; 0 in split). Sidebar has priority over panel. Pane min gives way to the max.
- Narrowing the window shrinks panes without rewriting the stored width.
- Detent at default: snaps within 12px at rest; a drag sticks within 40px and stretches at most 10px (tanh); release inside settles on default; once broken free it follows the pointer.
- Spring: critically damped, stiffness 520, 240Hz steps, never passes the target; off under reduced motion.
- A pane reads its stored width in the same frame its storage key changes (panel is per session).

**Snapshots.**
- `frame-default`: sidebar 240, sheet, panel right.
- `frame-collapsed` and `frame-rail`.
- `linux-window-buttons` with a tall page and page tab.
- `centered-new-task`.
- `panel-left-split`: left panel, main, one split card.
- `branch-button`: long worktree name, cut, tooltip.

**Hard in a native toolkit.** macOS vibrancy and painting frame-around-glass corners; custom titlebar drag regions and traffic-light placement; client-side decorations and resize edges on Linux; multi-layer soft shadows; animated padding/height; embedded browser views must follow sheet geometry and clip.
