# Tasks nobody is looking at

A bot can have 80 hidden tasks on another server, all streaming: about 400 events a second. None of it is on screen, so almost none of it may cost anything (#2566).

**What only an open chat draws goes to the page once a second, together** ([page_batch.rs](../src-tauri/src/page_batch.rs)). Tauri turns each emit into a script the webview compiles and runs, so one per event was most of the app process's CPU and much of the page's. The page names the chats on screen (`set_shown_chats`, from [presence.ts](../src/lib/presence.ts)), and none while its window is hidden. For the rest, words, reasoning, tool calls and usage wait up to a second and arrive as one `server_events`, with neighbouring deltas joined. Everything else (a card, a status, a prompt, a turn's end) goes at once, after what its server said before it. Opening a chat sends on what waited. A new event kind goes at once until it is added to `drawn_in_chat`, which is the safe way round: add it only where nothing outside the transcript reads it.

**A server sends no words of a chat nobody has open** (#2603). The app names each connected server its open chats (`set_open_chats`, on every connect and change), and the server leaves out streamed words, `usage_update` and `model_request_started` for the rest. They were most of what the app read, inflated and parsed. Opening a chat mid-block brings that block's whole text first. The protocol is in [SERVE-PLAN.md](../SERVE-PLAN.md). A server from before it still sends them all, and the batch above takes those. A new event kind is left out only once `drawn_only_open` names it, and only if it is never logged: nothing brings back a logged one that was left out.

**An event for a chat not on screen must not render `App`.** A `setState` in `useSessions` renders all of it, even where the updater returns the same object once another is queued. So the listener sets `sessions` only for a loaded transcript, and the working indicator is a ref (`workingRef`) that draws only for a chat on screen. A new per-session reading that moves mid-turn wants the same.

**A covered window rests.** A Mac's webview reads as hidden under other windows, and its animation frames stop. WebKitGTK does not, so [covered.ts](../src/lib/covered.ts) says so on X11, and the orbs and the holiday scene listen.

## Measuring

Use a release build. A dev one spends its time in React's checks. Point the app at a second `dray --serve` on its own `DRAY_HOME`, whose `PATH` finds a scripted `claude` that prints stream-json forever, and read CPU from `/proc/<pid>/stat` over ten seconds or more: window in front, covered, minimised. For the bytes on the socket, read `bytes_received` of the app's own connection from `ss -tin`, twice. On a machine with no GPU, read the page's **main thread** as well as its total. Software GL redraws the window for every orb frame, and that hides everything else.
