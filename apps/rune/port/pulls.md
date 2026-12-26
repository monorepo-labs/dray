# pulls

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The PR data layer (reads, caches, polls), the PR tab in the right panel, and the Pull requests page with its detail pane and "start an agent on this PR" box.

**Commands and events.** `prs_for_branch {cwd,branch}`, `pr_marks {cwd,listing}` (cwd may be `github:owner/name` or `gitlab:host/path`), `pr_search {owner,org,filter}` and `repo_checkouts {paths,repos}` (both sent to This Mac), `pr_detail {cwd,number}`, `merge_pr {cwd,number,method}`, `reopen_pr`, `mark_pr_ready`, `delete_branch`, `recheck_gh`, `recheck_glab`, `start_pr_session`, `clone_github_repo`, `add_project`, `session_index_item`, `list_session_index_items`, `list_models`, `refresh_models`. `note_merge_for_star` (app). Events `clone_progress`, and `agent_event` `repo_changed` (through App). Open-URL is a native call.

**Needs.** markdown — kit (list groups, page search, segmented, menus) — icons (PrStateIcon) — faces (Avatar, BotAvatar) — sidebar (task chip) — composer (send button, draft, prefs) — pickers (model selector) — new-task (machine selector) — issues (label chip) — files (OpenInButton) — changes (Counts) — right-panel (refresh) — bots — updates (star prompt) — wire — store.

**Cases to match.**
- PR tab states: "This session is not on a branch, so it has no pull request.", "Looking for a pull request…", "No pull request for <branch>.".
- Errors: gh or glab missing, not logged in, no GitHub remote. An error with rows sits above them and keeps them.
- Missing CLI card: lead sentence, command chip with copy, "Open in <terminal>" (local only), "Recheck"/"Looking…", "Still no gh/glab — Dray looks where your login shell looks."
- PR tab is shown when the CLI is missing or there is at least one PR.
- Several PRs: open and newest first, first expanded. A single PR has no chevron. Header: state icon, `#n`, truncated title, counts, "Open on GitHub".
- Readiness order: merged, closed, conflict, draft, unknown ("Checking…"), behind, blocked (changes requested / review required / check), checks not passing, ready. Hidden for merged.
- Tones: ready green, blocked and pending accent, conflict red, rest muted.
- Merge split button named by method, default squash (merge if GitLab does not squash). Not ready: 60% opacity but clickable, tooltip "This pull request is not ready to merge". Two steps: "Confirm squash and merge" and Cancel.
- While acting, everything is disabled and only the pressed PR shows "Merging…", "Reopening…", "Marking ready…" or "Deleting…".
- Closed shows Reopen; draft shows Ready for review.
- Delete branch only when not open, the head ref exists and it is not a fork; asks to confirm.
- Checks: "N failing · N running · N passed", "No checks on this branch.". Row: state icon (running one spins in 3s), 16px avatar, name, muted workflow; click opens the URL; no hover fill.
- Comments: "Nothing left on it yet.". Collapsed row: chevron, avatar, author, verdict word, file basename, "resolved", one-line preview, "N replies", time. Open: markdown with indented threads. Bot comment markers are stripped.
- The PR tab has no body, no close and no comment writing.
- Branch choice (`sessionBranch`): the observed HEAD wins except for removed or archived in-place worktrees.
- Panel poll: 15s while settling, 60s when open, only while active and focused; 30s cache per cwd and branch; stale replies dropped by sequence.
- Marks: fresh 120s, open repos every 29s while focused, bot repos every 5min in background, retry 15s doubling to 10min (never for missing CLI or remote). One read per repo across all keys. A failed read changes nothing. A write invalidates older reads.
- Mark priority: open over draft over merged. Trap: GitHub's GraphQL budget is charged on query shape; do not poll more.
- Page header: pills All, Involving me, Mine, Review requested; menus for space, owner, repository; refresh. Search matches a number whole (`#12` is number only). Picks persist (`ade.pullsPeople/Scope/Owner/Repo`).
- Page empty texts: no project with a remote, "Reading…", "No pull request matches “q”.", "…matches these filters.", "No open pull requests …" by filter. Offline server line says some may be missing. Per-repo errors are rows.
- Sections: Needs you, Ready to merge, Checks running, Waiting on review, Drafts, each with a count. Deduped by key, sorted by update time.
- Row: icon, `#n` 48px, truncated title, repo (max 128px), "Read only" for forks, check spinner, comments, counts, task chip, avatar, time. Columns drop by container width, not window width.
- Row click toggles the detail pane; ⌘/Ctrl-click opens GitHub. No read on hover. ⌘E toggles the pane.
- Search polls 60s while focused.
- Detail: task link ("Bot · title", "· Settled", "N earlier" menu), then state, "X opened this", file count, updated time, base ← head, labels, reviewers with state, description ("No description.", "Reading the description…"). Title clamps at 3 lines.
- Comment pick boxes (14px, partial shows a minus), "Select unresolved", "N selected · Clear".
- Footer: "Read only. This branch lives in a fork, so an agent here can't push to it." or "New worktree on <branch>, the PR's own branch".
- Start box: textarea 56 to 192px, "What should the agent do with this pull request?", ⌘/Ctrl+Enter. Bot or Task switch (`dray.prStartMode`, default bot), model and machine pickers on Task. Stance is always auto. Button titles "Start task", "Start task in X", "Starting…", "Cloning…".
- Clone progress line "Cloning owner/name · …". Draft kept per PR url and cleared only on success. Prompt format and comment flattening: see `prInbox.test.ts`.
- `pr.test.ts` and `prInbox.test.ts` are the exact cases for readiness, branch choice, marks, grouping, search and prompt.

**Snapshots.**
- `pr-panel-ready`, `pr-panel-conflict`, `pr-panel-checks-running`.
- `pr-panel-no-gh`.
- `pr-panel-merged-delete-branch`.
- `pulls-page-groups` with an offline line.
- `pulls-page-narrow`.
- `pull-detail-start-box` with two comments picked.

**Hard in a native toolkit.** GitHub comment bodies are markdown with raw HTML and images. Container-width responsive rows. An auto-growing textarea.
