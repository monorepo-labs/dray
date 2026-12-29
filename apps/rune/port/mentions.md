# mentions

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The menus over the composer for `/` commands, `@` files or bots, `&` tasks and `#` issues and PRs.
**Commands and events.** `list_slash_commands {cwd, harness}`, `warm_file_index {cwd}`, `search_files {cwd, query, limit:25}`, `reachable_sessions`, `github_repo {cwd}`, `list_issue_filters`; issue and PR search come from the issues and pulls hooks.
**Needs.** kit (`components/composer/PickerMenu.tsx` is mapped there but is the heart of this part; `lib/list`); markdown (`lib/mention`, `sessionTag`, `MentionRepoPicker`); issues (search, icons); pulls (PR list, icons); composer (editor, caret); bot-chat (avatars).
**Cases to match.**
- Menu spans the card width, above it (below on new task, with no fill or border there). `rounded-xl`, picker fill, blur.
- Rows 32px, `rounded-lg`, at most 7 visible, no scrollbar; only the menu's own scroller moves to keep the active row in.
- The list never takes focus. Hover moves the selection only on real pointer movement.
- Active row resets to the first on a new query.
- Hint row "↑↓ navigate", "⏎ select", on `#` also "⌘⏎ add another" (hidden over skeletons), on the side away from the input.
- Loading: 3 pulsing skeleton rows of widths 176, 112, 144px. Empty note is one row with status role.
- Slash opens at start or after whitespace; not inside a word or a path with a second "/". Reopens when the caret returns to the token.
- Slash mid-text: only Claude Code user/project/plugin commands, prefix or alias match.
- Ranking: prefix, alias, namespaced bare name, contains, description.
- Browsing: groups "Recently used" (max 4), the harness, installed (moved, not repeated). Search is flat.
- Row: "/name", muted argument hint, truncated muted description. Pick writes "/name " with the caret after.
- "This agent publishes no slash commands" only after the probe answered; a failed probe never opens the menu.
- `clear`, `fast`, `model`, `rename` are withheld by the server.
- Recent commands: local storage, 20, recorded on send, inline ones too.
- `@`: file icon, name, muted truncated folder; bare `@` lists; no empty state. 60ms debounce only after the first result; stale replies dropped; a failure keeps the list.
- `@` ignores emails. Paths with spaces or odd endings are written `@"..."`; a pick leaves exactly one space.
- Bot chat `@`: bots with 16px avatar, contains match, "No other bots". No file search.
- `&`: excludes self and settled tasks, title substring; branch name at right only for duplicate titles; faces in bot chat; "No other tasks in this project"; writes "&Title (uuid)". List refreshed on open; a remote session can tag only reachable ones.
- `#`: header segmented Issues | PRs with the chord (⇧Tab), which flips even with no rows and must not also cycle the model.
- Bot chat `#`: repo chip and menu (keeps focus, remembered per bot, "Choose a repository").
- Several trackers: tracker chips on Issues.
- Issue row: state icon, short id in tabular figures, muted title, priority icon, check if already tagged (slot held once any is). PR row: state icon, #n, title.
- Picking a tagged item removes it. ⌘-click or ⌘Enter adds and keeps the list open.
- Notes: "No GitHub repository here.", "No issue matches that.", "No open issues in this repository.", "Nothing assigned to you.", "No open issues.", "No attached project is on GitHub."
- Issue search 200ms debounce, 25 results; old rows stay while typing but clear on tracker or repo change. PR list polls every 30s while open.
- Esc closes the menu only (see composer).
**Snapshots.**
- Slash browse with groups.
- Slash search, and mid-sentence.
- `@` file results.
- `&` list with duplicate titles.
- `#` issues with tracker chips and a tagged row.
- `#` PRs in a bot chat with repo chip.
- `#` skeleton and empty note.
**Hard in a native toolkit.** Menu keys and pointer input while the editor keeps focus and caret.
