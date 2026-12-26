# new-task

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The new-task toolbar's project, machine, branch and worktree controls, the attach-project and delete-worktree dialogs, drafts and prewarm. `IssueStart.tsx` is issues-page UI.
**Commands and events.** `list_branches {cwd}`, `checkout_branch`, `add_project {path}`, `github_repos`, `clone_github_repo {slug}` with event `clone_progress {slug,line}`, `pick_paths` (app), `worktree_disposition {sessionId}`, `remove_session_worktree {sessionId}`, `list_drafts`, `save_draft {draft}`, `delete_draft {id}` with event `drafts_changed`, `prewarm_session`, `drop_prewarm {cwd}`, `start_cloud_machine`/`drop_cloud_machine`/`cloud_info` (app), `send_issue_to_bot`.
**Needs.** kit; composer; notices (worktree cards); cloud/servers (machines); pulls (`MissingCli`, StartBox); issues (IssueStart); sidebar (draws drafts).
**Cases to match.**
- Project trigger: 14px folder, name truncated at 160px. With no projects and no "No project" option: "Attach project" button.
- Project menu: "No project", one row per project (tooltip is the path for a single checkout), disabled with "disconnected" when no machine is up, "Attach project…". "Next project" tooltip only with more than one. Picking a project picks its last used checkout.
- Machine picker hidden for one local checkout; one remote: named but disabled. Laptop or server icon; "name · path" when two share a machine; "disconnected"; "Project not here yet".
- Cloud row first: "{org} · {n} h" or disabled "No plan on {org}"; sizes as a submenu; two orgs give an Organization submenu. Trigger shows "Cloud" plus vCPU and GB.
- Worktree: 20x12px switch with label "Worktree", tooltip "Run in a worktree" plus chord. Hidden for cloud.
- Branch picker hidden with no branches; label = pick, else current, else "detached"; 160px cap. Header "N uncommitted change(s)".
- Dirty tree switch: popover 288px: "N uncommitted file(s)", "Switching to X.", Bring/Stash explained; buttons "Stash changes" (filled), "Bring changes", "Cancel". The opening click does not close it; no autofocus.
- Worktree branch picker: "from X", 192px cap; menu 208–320px wide, 320px high; filter autofocused past 8 branches, typing not stolen by typeahead.
- Its first row is the default branch marked "latest"; groups "Local" and "On remote"; query is flat, prefix first, remote marked; "No branch matches"; names wrap two lines with a 400ms tooltip. Opening refetches. Picking the default stores null.
- Branch controls exist only before the session does. Cloud shows fixed "from {default}".
- Attach dialog: wide (`max-w-lg`), no close X, fixed 288px body, server menu in the title when remotes are connected.
- Description names the target ("clone into ~/dray, or a folder already on this Mac|server").
- Repo list: cached list at once, "Reading your repositories…", "No repository matches." / "No repositories.", error text, missing-gh state.
- Rows: slug, "Attached"/"Cloned" mark, description or clone progress line. Attached rows disabled at 50%. Click selects; the Attach button acts.
- Footer: "Select folder" (local only), "Enter path" toggling an input, "Attach" / "Cloning…". State resets on open, not on close.
- Delete worktree alert: counts of uncommitted files and commits in red, or "Nothing unsaved is in it. The task and everything it said stay."; "Keep it" and a red "Delete worktree"/"Delete anyway". Closes at once; failure comes back as a notice.
- Drafts: autosave after 400ms, writes in one queue, listed only once on disk; a removal by the CLI wins; an emptied draft is dropped on leaving; title is first line or "Empty draft".
- ⌘S works only on the chat view; from a session it makes a new draft with that project and picks; raises "Saved as draft".
- A draft stores prompt, project, harness, model, effort, stance, fast, worktree, base. Not branch.
- Prewarm only on keystroke or dictation, never on open or pick change; dropped 60s after the last one (120s for a sandbox), refreshed at most every 30s; a worktree pick only fetches.
- Issue quick actions (if kept here): spinner, "✓ Started"/"Sent to X" 2.5s, failure red 6s.
**Snapshots.**
- Toolbar with project, machine, worktree, branch.
- Machine menu with cloud sizes and a disconnected server.
- Dirty branch switch popover.
- Worktree branch menu, browse and filtered.
- Attach dialog: loading, list, cloning, missing gh.
- Delete worktree alert, both texts.
**Hard in a native toolkit.** Nothing special; menus with a text filter and submenus need care.
