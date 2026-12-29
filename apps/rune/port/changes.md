# changes

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The panel's view of what the latest turn changed, and the "Diff" main view with Uncommitted, Branch and History.

**Commands and events.** `changes_since {cwd,baseline,head}`, `file_change {cwd,base,head,path,oldPath}`, `head_tree {cwd}`, `log_commits` and `log_branch_commits {cwd,limit:50,skip}`. No app commands. It listens to nothing; refresh is derived from `agent_event` (a tool finishing, a turn ending).

**Needs.** code (diff view and highlighting) — kit (IconToggle, tooltip, key caps) — icons (FileIcon) — faces (commit author Avatar) — shell, tabs (the view it sits in) — store (session events).

**Cases to match.**
- The turn diff is between the prompt's `baseline` tree and the turn's frozen `head`. The newest turn that changed something wins; `head == baseline` is skipped. A running turn has head null.
- While the current turn has no changes, the previous turn's diff stays up.
- A live diff re-reads only when a tool finishes, debounced 300ms, at most once per 15s while busy. Turn end reads at once. Trap: keying on event count re-reads dozens of times a turn.
- A frozen head is never re-read except by manual refresh. Only the newest request commits. Same base and head keeps the old object, so rows do not redraw.
- A hidden panel reads nothing and always re-reads on reopen. The turn end must not flash a loading state.
- Caches: 12 change sets; file versions 32 MiB by bytes (the server caps each side at 1 MB).
- No baseline: "No snapshot for this session. This panel needs a git repository."
- Error with no data: red, centred. Loading: "Reading the working tree…".
- No files: compare icon, "No files changed this turn.", outline button "Open Diff view".
- Header: "Latest changes · N file(s) · +a −r".
- Rows start collapsed. Chevron (hidden for binary), file icon, muted dir plus name, "← oldname" for renames, counts or "binary". Padding 10px by 12px. Open state is per path and survives a refresh. File contents are fetched only when expanded.
- Expanded diff runs full width with a top border. "Loading…", "Not UTF-8 text — no diff to show.", "File is too large to diff here."
- Counts: mono, green `+n`, red `−n` with U+2212, zero omitted.
- Diff view: left column 288px. Sub-tabs 36px: "Uncommitted" (count), "Branch", "History". ⌘⇧←/→ steps them, clamped, only when active and not in a text field.
- The default sub-tab is decided once, after both reads answer (Branch if the tree is clean and the branch has commits), and reset when cwd changes. History is read only while its tab is up.
- Branch always has a commit open (newest by default). History opens none until clicked, and a second click closes it.
- A commit diffs against its parent; a root commit against the empty tree `4b825dc642cb6eb9a060e54bf8d69288fbee4904`.
- The first file is selected automatically. Each sub-tab remembers its own selected path.
- "No uncommitted changes." Not a repo: "This session is not in a git repository." centred.
- Diff pane header 36px: icon, name (never shrinks), truncating dir, counts, split/unified toggle ("Split view", "Unified view"; `ade.diffStyle`, default split). Split scrolls in sync; unified wraps.
- Empty pane: "Open a commit to see what it changed.", "This branch has no commits of its own yet.", "Select a file to see what changed."
- Commit message: subject plus 7-char sha; body keeps newlines, clamped to 2 lines, "Show more" only when it really is clipped.
- History row: truncated subject, 14px avatar, author and relative time; no chevron. Open commit's files are indented beneath. "Load more" when a page came back with 50; it dedupes by sha.
- History states: "Reading the history…", "No commits yet.". An error replaces the list only when it is empty.
- File list: name first and never shrinks, dir truncates, tooltip is the full path.

**Snapshots.**
- `changes-list`: modified, renamed, binary, one expanded.
- `changes-empty` and `changes-no-repo`.
- `diff-view-uncommitted-split`.
- `diff-view-history`: an open commit with a long body clamped.
- `diff-too-large`.

**Hard in a native toolkit.** The diff renderer (split and unified, syntax highlight, synced scroll), which belongs to code. Line-clamp detection.
