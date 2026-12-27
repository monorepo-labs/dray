# notices

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** In-app cards at top left, the state line or box above the composer that explains why something waits, sounds and desktop banners, and Boat stop warnings (currently switched off).
**Commands and events.** `notify_session` (app), event `notification_activated`, `island_done` (app), `viewed_elsewhere`, `set_viewing`, `mark_session_read`, `set_auto_continue {sessionId,on}`, `acp_agent_sign_in`, `open_login_terminal` (app), `run_server_login` (app), `set_server_on` (app), `resume_boat` (app), `extend_boat` (app).
**Needs.** kit (alert, tooltip, shortcut caps, orb); base (`announce` gate in `useSessions`, focus, spaces); composer (notice slot); pickers (agent availability); servers/cloud; terminal; pulls (`lib/pr` ready transitions); island.
**Cases to match.**
- Stack: fixed top left, under the titlebar, 12px in, 8px gaps, z above panels, oldest on top, each card hugs its text.
- Card: verb only ("Done", "Needs permission", "Ready to merge"); worktree cards add the task title muted (cut, full on hover) and a detail line, text max 256px.
- Buttons by kind: View (done, draft saved, worktree failed), Answer, Delete (red), Review, Dismiss (issue failed). No X.
- Times: done 10s, asking 15s, worktree 15s, pr 10s, worktree failed 15s, issue failed 15s, draft saved 4s.
- A 2px bottom bar drains and is the timer. Hover pauses both. Bar colours: green (done, pr), yellow (asking), red (worktree and failures), grey (draft).
- One card per subject and kind; a newer one replaces.
- ⌘G takes the oldest unanswered card; on a worktree card it skips. ⌘⇧D deletes. Key tooltips only on the top card. One press acts on one card.
- Worktree card: "Skip" and red delete; after delete shows "✓ Deleted" for 800ms, ignores clicks, no Skip.
- Opening a session clears done, asking, worktree and worktree-failed, not pr.
- One channel per event: unfocused = island or desktop banner; focused and off screen = card plus sound; on screen = nothing. An ask already shown in the crew strip gets sound only.
- Muted entirely: other spaces; a hidden task's done and ready-to-merge.
- Held if another client is viewing the chat (card stays, silent).
- PR ready fires on a change only, never on first sight or unknown state, even when focused.
- Banner: title = label, body = session title; click raises the window and selects. Linux plays the app sound.
- Composer notices are one at a time in App's priority order; missing agent, sign-in and offline block Send, sleeping sandbox and auto-continue do not.
- Agent missing: server's sentence; "Copy command" ("Copied") and "Install guide" only when given. Bordered, no fill, `rounded-xl`.
- Login expired: "{agent} isn't logged in" plus hint; "Copy command" and "Log in"; either clears it; a failed launch keeps it, red, with error tooltip for 4s. Cloud bot signs in in-app.
- ACP sign-in: "{agent} isn't signed in", "Sign in" (terminal or login icon), "Dismiss" when no method.
- Server offline: orb while reconnecting; else icon, subject · reason, "Try again" or "Turn on". 28px row.
- **A sandbox that was connected and lost its link while still running wears it too**, where React says nothing. A stop ends the connection just as a cut link does, so it waits for the first try to connect again to fail: the provider is asked before each one. It does not block Send. A sandbox reached through another server wears it while that server is out of reach as well, or, for a Boat, once it has twice given that server no answer: Boat answers at once for a stopped one. A Dray Cloud machine never does: nothing here can say in time that it is not stopped.
- Sandbox: "X is stopped · Sending a message resumes it." plus "Resume"; "Resuming X · This can take a few minutes…".
- Cloud: "Starting a cloud machine", "Cloning onto its …"; failure in red with Retry and X; "not set up for Cloud" with "Start anyway" and "Set up".
- Auto-continue: "Continues automatically at {time}" with "Cancel"; cancelled: "Continue when limit resets". 28px bottom margin so handoff hover does not cover it.
- Boat warning (behind `BOAT_STOP_WARNINGS = false`): 224px card bottom left, 10 minutes ahead, live countdown, red in the last 2, Extend stepped by 30 minutes, dismiss per deadline; folds into the icon rail. Auto-extend (30 min, busy only) still runs with cards off. Keep it off.
- Sounds: notification, celebration (preloaded), dictation start/stop.
**Snapshots.**
- Stack of done, asking and worktree cards.
- Worktree card "Deleted", worktree failed.
- Each composer notice on one page.
- Login expired with failed launch.
- Boat warning with extend (kept off by default).
**Hard in a native toolkit.** Desktop banners with click-through (the Tauri app does this in its own Rust), pausable countdowns.
