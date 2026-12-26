# files

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The Files main view (file list, tree, viewer, open-file tabs) and the "Open in" button that opens folders and files in other apps.

**Commands and events.** `list_dir {cwd,dir}`, `read_file {path}` (app; the server answers it for remote sessions), `search_files {cwd,query,limit}`, `watch_docs {scope,paths}`, `list_open_apps` (app), `open_in_app {appPath,path}` (app). Event `doc_changed` (a path). Reveal-in-folder and open-URL are Tauri opener calls and need native code.

**Needs.** code (virtualized file viewer) — markdown (rendered `.md`) — docs (editing controls, draft store) — mentions (`useFileSearch`) — icons — kit — shell (list resize) — tabs (they draw the file tabs; split panes) — wire (which server a path is on).

**Cases to match.**
- List column: right side by default (`ade.filesListSide`), width 288, minimum 180 (`ade.filesListWidth`), viewer keeps at least 360. Width is written on drag release.
- Hidden list leaves a 36px strip with only the show button.
- Filter box 36px "Search files". Buttons "Move list to the left/right" and hide/show with tooltips. Arriving focuses the box.
- Esc clears the filter and focuses the tree. Up/Down clamp. Enter opens. Hover sets the highlight. "No files match."
- The tree is hidden, not unmounted, while filtering.
- Tree: depth indent 12px on an 8px base, chevrons on dirs, ignored entries dimmed not hidden, selected fill, 1px inset ring for the keyboard cursor, full-path tooltip.
- Tree is one tab stop. Right expands or steps in; Left collapses or goes to the parent.
- Dirs list once and are cached; all expanded ones re-list at turn end while active. An unreadable dir keeps its old list.
- Opening a file expands to it, also on a repeat open of the same file. It scrolls to it only while the tree has focus. It never steals focus from the composer.
- Server rules: dirs first, then case-insensitive; `.git .svn .hg .DS_Store Thumbs.db` dropped. A symlinked dir expands.
- Tree states: "Reading the directory…", "This directory is empty."
- Open-file tabs: labels add " — parent" for equal names; active tab always shows its close cross, others on hover; tooltip "Close" (⌘W on the active one); middle-click closes; drag reorders; active scrolls into view.
- ⌘⇧←/→ steps file tabs, clamped, skipping split panes and text fields.
- A file clicked in a bot's task opens over the task, with no tab. **Not ported, on purpose**: ours opens a tab in the bot's row.
- Closing the active tab picks the left neighbour, else right. ⌘⇧T reopens without bringing Files forward.
- Open paths and the active one persist per session (`ade.openFiles` in localStorage). The doc file says memory only; the code persists.
- Files are read lazily, re-read on turn end and on becoming active; stale reads are dropped by sequence.
- No file: "Pick a file to read it."
- Viewer: virtualized, scrolls both ways, no wrap, no header; plain text until the grammar loads.
- A line link highlights the line (18% primary) and centres it once per reveal. Out of range marks nothing.
- Limits: 4 MiB text, "Not text" for a NUL in the first 8000 bytes, images up to their own cap, videos streamed whatever their size.
- Images centred on a 16px checkerboard, capped at natural size. Video failure: re-read to show why, else "This video's format can't be played here."
- A folder shows a flat clickable listing (not clickable in a split pane), "Empty folder."
- Markdown up to 1 MiB renders, links resolved against its folder, 768px column; edit and save via docs. A deleted file with a dirty draft shows "{error} Your unsaved edits are kept below." Closing a dirty tab asks first.
- Open in: nothing for a remote server's paths or with no apps. Split button 24px: app icon 16px plus "Open", tooltip "Open in X" below.
- A launch failure shows a red triangle and forces the tooltip open with the error for 4s.
- Menu: separators between app kinds, check on the pick. Picking does not open. Opening the menu refreshes the list.
- Three separate picks: folders (`ade.openWith`), files (`ade.openFileWith`, fallback Finder, never just the first editor; Finder reveals), terminal (`ade.runInTerminal`).
- Line numbers go by editor URL for vscode, cursor, windsurf, zed, mvim, bbedit on Mac only, each path segment encoded.

**Snapshots.**
- `files-tree`: nested, ignored dimmed, selected file, three tabs with a duplicate name.
- `files-filter`: matches and no-match.
- `files-viewer-line`: a highlighted line.
- `files-markdown-dirty`.
- `files-image-and-folder`.
- `open-in-menu` and `open-in-error`.
- `files-list-hidden`.

**Hard in a native toolkit.** A virtualized highlighted code viewer, video playback, image decoding with SVG, reading app icons and launching apps per OS (call the core's Rust for that).
