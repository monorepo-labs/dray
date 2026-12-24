# issues

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The Issues page (list, filters, search, paging, keys), the issue detail shown in the right pane (description, comments, status and priority writes), and connecting trackers (Linear, GitHub, GitLab, plugins). Settings > Integrations draws this part's `TrackerSettings`.

**Commands and events.**
- Lists and detail: `list_issues_page`, `list_issues` (fallback for old servers), `list_issue_filters`, `get_issue`, `update_issue`, `create_issue`, `comment_issue`, `fetch_issue_asset`, `github_repo` (composer picker).
- Trackers: `get_integrations`, `set_issue_tracker`, `recheck_gh`, `connect_linear`, `disconnect_linear`, `connect_tracker`, `disconnect_tracker`.
- Event: `plugins_changed`. Plugin install and remove go through `lib/pluginMarket` (sandboxes part).
- No `(app)` commands.

**Needs.**
- kit: dropdown, dialog, input, button, spinner, tooltip, Segmented, ListGroup and RepoMenu, PageSearch, ShortcutKeys.
- icons: IssueStateIcon and `PRIORITY_LABEL`, TrackerIcon.
- faces: Avatar. markdown: `Markdown` for description and comments. media: ImageLightbox.
- new-task: `IssueStart` (row quick actions, task chip, pane's IssueTasks and IssueComposer).
- right-panel: the pane frame (heading "Details") and RefreshButton.
- settings: SettingsCard, CardRow, IconTile, CancelOrConfirm. onboarding: InstallCount.
- notices: `pushNotice` for a failed write. theme: label colour depends on light or dark. store/wire: server routing.

**Cases to match.**
- One tracker at a time, never a merged list. The pick is stored (`ade.issueTracker`) and shared with the composer `#` menu. An unknown stored value reads as Linear. A plugin id is kept until the plugin list has loaded.
- Before integrations load, draw nothing. A load failure shows "Couldn't read your issue trackers.", the error, and Retry.
- No tracker on the page: centred "Pick your issue tracker" (max width 448px) with the offers list.
- Signed-out tracker: tracker switch, "<Name> is signed out.", "Connect it again".
- Header wraps and no control shrinks. Left: tracker dropdown, scope chips, Open/Closed segmented (GitHub and GitLab). Right: repo/project/type/label menus or Linear's sliders menu, Refresh, "New issue". A zero-basis spacer puts the right group right on line one and left when wrapped. "issue" hides on a narrow header.
- Scopes: Linear Assigned to me/Created; GitHub Assigned/All; GitHub with no repo Involves me/Assigned (default Involves me); GitLab Assigned/Created/All; plugin from its `scopes` (default assigned, all). One scope means no chips.
- Picking a GitHub repo clears label and type and resets scope. Repo persists (`ade.issueRepo`). Null repo means all repositories.
- Linear's Filters menu offers Team and Project only when there is more than one. The trigger is lit while narrowed. No options, no button.
- Narrow menus: nothing drawn with no options; re-picking the on row clears it; max height 384px, width 224px.
- Search: 44px row, no border or fill. Debounce 300ms only when text is non-empty. Cmd+Shift+F selects it. Esc clears first and does not blur. Kbd shows Esc when focused with text, else the chord.
- Linear and plugin groups in order In Progress, Triage, Todo, Backlog, Done, Cancelled, Other; empty ones dropped. GitHub and GitLab draw flat rows with no headings.
- Done and Cancelled headings (non GitHub/GitLab) always show, start closed, and fetch nothing until first opened. Count blank until read. "Reading…", "Nothing here.", "Load 100 more".
- First read shows only "Reading…", not even the settled headings. Empty text depends on question: "No issue matches that.", "Nothing assigned to you.", "Nothing open involves you.", and so on (`emptyText`).
- Failed refresh keeps the rows and adds a red line under the header; `unauthorized` adds "Connect it again". `missing` reasons draw as grey lines.
- Cache: 60s fresh, 12 lists, 24 details. Cached rows paint at once. Switching tracker drops rows in the same frame. Refresh (button or Cmd+R) forces a read; in the pane, Cmd+R refreshes the open issue instead.
- Paging is by hand, 100 a page. A 44px footer shows "N loaded" or "N issues", "Loading more", or the error with Retry. A refresh reads back as deep as before. Dedupe by identifier; Linear re-sorts by priority, GitLab by newest.
- Row, in order: priority glyph (Linear, or plugin with priority; always drawn, "none" included), number (width 40px GitHub/GitLab, 64px Linear, 72px plugin), status glyph (not GitHub/GitLab), repo name column 96px when all repos, title truncates, quick actions, author (GitHub/GitLab), type dot, up to 3 labels, project chip, task chip, PR chip (`#12` or `3 PRs`), assignee (hidden under "Assigned to me"), created date 64px.
- Columns drop by the list's width, not the window's (container breakpoints), so an open pane hides them.
- Quick actions show on hover, focus, while busy or menu open, with width reserved (opacity). On a narrow list they take no width until shown.
- Click opens the pane; Cmd/Ctrl-click opens the tracker in the browser. Cmd+E toggles the pane on the last row. Up/Down step drawn rows (skipping folded groups), Return opens; only from the body or list. An open pane follows the cursor.
- Status and priority are glyph menus 208px wide with no chevron. Keys 1-9 pick; rows show the digit, the current one a check. A click in the menu must not open the row. Shortcuts must still work after the menu closes. No team states, no menu.
- Writes paint at once over the cache, queue per issue, and a failure reverts and raises a "Could not update" notice with the tracker's words. A landed status moves the row between open and settled.
- Pane: header row (priority, short id, status, title, open-in-browser, hover Unlink when linked). Body: "X opened this", assignee, type, project, "Updated 3d ago", labels, markdown description or "No description.", comments, comment box.
- Label colours are darkened in light mode until luminance is at most 0.3, hue kept (`readableStateColor`).
- Linear uploads (host exactly `uploads.linear.app`) are fetched through the server: 96px pulse while loading, image opens a lightbox, else a file card (name, size, hover download, "Unavailable"). Cache 32MB; failures cached until reconnect or Refresh.
- Comment box: one line growing to 240px; Cmd/Ctrl+Return posts; button only with text. Draft and posting state survive leaving the issue. A dropped or offline answer says it may have been posted.
- New issue dialog (max 576px): tracker pill, place pill, borderless Title and Description, Type/Priority/Labels pills (Labels stays open). Cmd+Return submits. Draft survives dismiss and failure; Cancel discards. No dismiss while creating. Last place remembered per tracker. Error offers "Open <tracker>".
- Connect dialog: maker line with source link; "Add and continue" for an unlisted plugin; CLI trackers show the `gh auth login` sentence and "Check again"; others a field form with "Get it" links that stay disabled until the field they depend on is filled. First empty field takes focus. No dismiss while busy.
- Offers: built-ins (GitHub, Linear, GitLab) then plugins, 3 plugins before "Show N more", Use (already signed in) or Connect, then "Copy prompt to build a tracker integration".
- Settings > Integrations trackers: "On the Issues page" rows with Disconnect (in-row confirm) and a plugin ... menu (Update plugin, Remove plugin); then "Add a tracker". GitHub and GitLab keep their sign-in on disconnect.
- A server too old for a command says "Dray is still finishing its update. Try again once no agent is working.", not "unknown command". While GitLab is still reading, re-ask after 5s.

**Snapshots.**
- `issues-first-run`: no tracker, offers list with two plugins and Show more.
- `issues-linear`: grouped list, Done closed, one row hovered, long title truncated.
- `issues-github-all-repos`: flat rows, repo column, Open/Closed, labels, PR chip.
- `issues-pane-open`: narrow list beside detail with image, file card, comments, comment box.
- `issues-errors`: unauthorized banner over kept rows, footer with failed Load more.
- `issues-status-menu`: status menu with digits and a check.
- `issues-new`: New issue dialog with a failed-create message.
- `issues-connect`: plugin sign-in form with a refusal.
- `issues-settings`: Integrations tracker cards, one asking Disconnect.

**Hard in a native toolkit.** Markdown with custom image and link handling. Auto-growing multiline fields. Container-width breakpoints per row. The webview's download anchor (needs a save-file path). The rest is ordinary.
