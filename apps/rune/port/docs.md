# docs

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The panel's Docs tab: markdown files the reader opened, shown rendered or edited as plain text, with saving that notices changes on disk. Its store also routes transcript file links.

**Commands and events.** `read_doc {path}`, `save_doc {path,text,expect}` answering `saved` or `stale`, `watch_docs` with scope `docs`. Event `doc_changed`.

**Needs.** markdown (rendered view) — kit (confirm dialog, IconToggle, button) — icons — right-panel (refresh button, header slot) — files (`useOpenFiles`, close guard) — tabs (draws DocControls in the titlebar) — wire.

**Cases to match.**
- Chip row: file icon, name max 160px truncated, 6px unsaved dot (amber when stale), close X (disabled at 30% while saving). Active chip has the accent fill. Row scrolls sideways.
- In the bot pane the chip row has no bottom border and carries its own refresh.
- ⌘⇧←/→ steps docs only in view mode, with 2 or more, while active, not in a text field.
- Save button only when dirty; a spinner while saving. Read/Edit toggle (eye, pencil) per doc.
- "Reading the file…"; errors in red.
- Edit mode is a mono text area with no spellcheck. Tab moves focus. ⌘S saves.
- Closing a dirty doc: "Close without saving?" / "<name> has unsaved edits. Closing it here discards them. The file on disk is untouched." / "Keep editing", "Discard edits".
- Stale strip: "This file changed on disk since you opened it." with "Discard my edits" and "Overwrite".
- Dirty means draft differs from base. A clean doc adopts new disk text. A dirty one goes stale and keeps its base. Disk returning to base clears stale.
- Saving a stale doc is refused unless forced. Typing during a save stays dirty. A second save while saving does nothing.
- Read cap 1 MiB.
- Opening an open doc does not re-read it. A failed first read is retried on refresh. Docs re-read when the tab is shown.
- Closing the active doc picks the next one, else the previous (files does the opposite).
- State is per session, in memory only, and dropped when the session is deleted. Files view drafts use separate keys and do not mix.
- A Files tab with a dirty doc asks before closing; while saving it silently holds.
- `openPath`: markdown goes to the Docs tab, anything else to Files; a folder's trailing slash is stripped; the path is qualified with the session's server.
- Opening a doc brings the pane forward, also when already open.

**Snapshots.**
- `docs-view`: two chips, rendered markdown.
- `docs-edit-dirty`: dot and Save.
- `docs-stale`.
- `docs-close-confirm`.
- `docs-error`.

**Hard in a native toolkit.** A multiline text editor with IME, undo and selection.
