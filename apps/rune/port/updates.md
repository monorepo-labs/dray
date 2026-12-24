# updates

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The update footer in the sidebar, the servers-behind dialog, What's New (card and full page), the quit dialog and the star card.

**Commands and events.**
- App-only: `check_update{channel}` (app), `install_update` (app), `confirm_quit{stopSessions}` (app), `dismiss_quit` (app), `servers_behind{beta}` (app), `update_server{server}` (app), `note_merge_for_star` (app), `star_dray` (app).
- Server: `get_remote_access` (This Mac, for a conditional highlight).
- Events (all from the app): `update_status` (`downloading{version,percent?}` or `ready{version,notes?}`), `check_update_requested` (menu item), `quit_requested`.
- HTTP: `https://www.drayhq.com/changelog.json` (the `www` host, since the apex redirects).

**Needs.**
- kit: alert dialog, button, tooltip, spinner, rail popover.
- sidebar: hosts `UpdateRow`, icon rail form.
- settings: draws its own update row, beta switch and changelog tab; `useUpdater` has one owner and is passed down.
- wire: server list and names.
- markdown: `changelogText`.
- faces: `BotFacesArt` live art in highlight cards.
- onboarding: `GateHeading`, window buttons pattern.
- theme: `Stripes` (kit).

**Cases to match.**
- Check on launch, every hour, and on focus when 15 minutes have passed since the last check (failed ones count). One check in flight at a time; a channel flipped mid-check re-checks after.
- Channel stored as `ade.updateChannel`, default `stable`.
- Scheduled checks are silent. A menu or Settings check says "Checking for updates…", then "Up to date" or "Couldn't check for updates" for 4000ms.
- A failed check removes a half-done download bar but keeps a ready update.
- Sidebar row draws only when there is something to say. Downloading shows version and percent (omitted when unknown).
- Ready: ghost button "Restart to update" with the version on the right. Icon rail: icon only with tooltips.
- Blocked while a turn runs on a local session (not remote ones, not background tasks): dimmed with `aria-disabled` semantics, still hoverable, tooltip "Waiting for the turn running on this machine to finish."
- Install failure lines sit above the button and stay: "Couldn't install the update." or "Update installed. Quit and open Dray again." Chosen by the error's `stage`, not its text.
- Settings row is one button whose label is the state. Beta switch does not move until Confirm.
- Restart with servers behind asks "N servers have an update too": "App only" or "Update app and servers" (focused by default). Waits at most 120s; failures list per server with "Restart anyway".
- `ServerUpdateLine`: "<Server> needs an update" with Update on remote servers only; "Updating…"; tick and "is up to date" once reconnected on a new release; "No newer release yet".
- A server that says no release (This Mac, dev) is never called old. `unknown command` becomes this line.
- What's New: once per launch, never on an onboarding run. Highlights get the full page, else the newest unseen `notify` release gets the card.
- Seen (`ade.changelogSeen`) is written on dismiss, not on show. A fresh install (empty storage) records its own version at startup so nothing shows.
- Never announce a release newer than the running build. Betas only on the beta channel.
- Card: 256px bottom left, first image or video (16:9, looping, muted), 3 titles with truncation, "+N more changes", Dismiss and View all. No timer. In the rail it is a popover behind a sparkle button.
- Full page: blue `#1612F8`, black stripes, "New in Dray." or "N new things in Dray.", two columns of white cards, title clamped to 2 lines, media pinned to the card foot.
- Required highlights come first, span the row, "Action needed", 3-line title, filled button.
- Continue fills the last grid slot (bordered card) or its own 96px row. Page, not Continue, takes first focus. Escape closes.
- Action targets: `new-task`, `new-bot`, `settings/<tab>`, `https://…`; unknown ones draw no link.
- Quit dialog on every quit: "Quit Dray?", Quit focused (Cmd+Q then Enter), Cancel, and a quiet "Quit completely" on the far left. Any close calls `dismiss_quit`, or the next Cmd+Q exits unasked.
- Star card: after the 1st and 10th in-app merge (app decides). "Liking Dray so far? A star would help us." Not now, Star ("Starring…"), thanks for 1800ms; on failure open the repo page. Hidden while What's New is up.

**Snapshots.**
- `update-row-states`: checking, up to date, downloading 42%, ready, blocked, install failed.
- `update-row-rail`.
- `servers-behind-dialog` and its failed form.
- `server-update-line`.
- `whats-new-card`.
- `whats-new-page` with one required and three features.
- `quit-dialog`.
- `star-card`.

**Hard in a native toolkit.** Video and animated art inside cards. The changelog feed's media are remote URLs.

**Not done in Rune.**
- Downloading and installing: no Rune release feed yet (see PARTS.md). Every state of the row is drawn and reached through `updater::report`.
- The server list, names, `servers_behind` and `update_server` are the machines job's. `server_update::set_servers` takes the list, and the calls go out under React's names.
- `RailPop` and the row's rail form draw, and wait for the shell to have a rail (`in_rail`).
- `BotFacesArt` stands still: live faces are the faces job's.
- Pictures and videos load through a small loader of the part's own (`media.rs`), until the pictures job's takes over.
- What's New on an onboarding run is not held back until onboarding says it is one.
- The page's scroll bar overlays the page where React's takes 8px.
- A focused button shows its ring; Continue's arrow slides on hover alone.
- Nothing calls `star::note_merge` until the PR panel does, nor `updater::check(app, true)` until the Mac menu and Settings do.
- Dock > Quit asks on a Mac, where React's quits unasked (its own known issue): Rune can't tell the two apart.
