# wire

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The connection from the app to one or many `dray-serve` servers: routing each command to the right server, events, server list, offline state, reconnect resync, and writes held for a server that is down. In React most of the connection work is delegated to Rust (`src-tauri/src/servers.rs`), which a native app has to do itself.

**Commands and events.**
- Protocol (SERVE-PLAN.md, `serve.rs`): JSON text frames. Hello `{v:1,token,counts,deflate,client:"desktop"}`. Request `{id,cmd,args}`, reply `{id,ok|err}`, event `{event,payload}`, `{cancel:id}` (reads only), `{call}`/`{reply}` (server asks the app, e.g. browser steps). Frames of 4KB or more may be binary raw deflate (inflate cap 64MB). HTTP `/file` (Range, bearer or query token) and `POST /upload?name=`.
- Server commands: `held_session_flags`, `hold_session_flags`, `hold_session_settle`, `unhold_session_flags`, `release_held_flag`, `flush_held_flags`, `set_session_flags`, `respond_permission`, `answer_questions`, `watch_docs`, `org_link_state`, `org_link_start`, `org_link_cancel`, `org_unlink`, `account_state`, `get_remote_access`, `set_remote_access`, `share_machines`, `set_share_machines`.
- App only: `network_offline` (app), `network_hint` (app), `list_servers` (app), `local_server` (app), `save_server_cache` (app), `server_caches` (app), `server_invoke` (app), `server_cancel` (app), `reconnect_servers` (app), `upload_attachment` (app), and the rest of `APP_COMMANDS` in `lib/transport.ts` (server add/remove/update, SSH, cloud, browser, dictation, island, updater, open-in). Each needs native code in its owning part.
- Events: `network_changed`, `local_server_changed`, `servers_changed`, `server_event`, `held_flags_changed`, `live_state`, `org_link_changed`, `account_changed`, `remote_access_changed`, `machines_shared`, `upload_progress`.

**Needs.** store (transcripts that resync merges into, asks and cards); sidebar (rows kept from cache); settings/servers (screens that list and add servers); `dray` core crate (`machines`, `wire`, `releases`, `relay`, `ssh` under the `serve` feature).

**What `servers.rs` does that a native app must do itself.** `servers`, `network`, `launchd` and `presence` are behind the core's `desktop` feature (Tauri), so `apps/rune` cannot link them as they are. They must be ported or ungated.
- Holds every connection. Server list in `servers.json` (`machines::Saved`), tokens in `credentials.json` under `server:<id>`.
- This Mac: reads `serve-port` (port, exe stamp, pid) and `serve-token` on every connect, starts or ensures the background server (launchd, or a child), sends `restart_when_idle` to a stale one, connects as host (`host:{browser}`) and answers `call` frames. Retries every 500ms.
- Remote: backoff 1s doubling to 10s (60s when relayed), reset when the network returns. Admit timeout 5s, ping 15s, silence 45s.
- Network moved: ping, and drop only where nothing is heard for 5s (15s with no TCP ACK visibility); heard means bytes read or ACKed (`wire::Line.heard`).
- SSH tunnel per connect with stages, fallback to the saved address, park the row on a permanent failure. trycloudflare 530 has its own "new address" message.
- Boat and cloud machines: park when asleep, repoint, resume (6 min wake budget). Relayed machines (`via`), `share_machines`, twin detection by identity hash.
- `server_invoke`: a local call waits up to 20s for the connection; refuses a vault passphrase over cleartext `ws://` to a host that is not loopback or Tailscale; a down server answers "<name> is not connected"; pending calls fail with "lost the connection to <name>"; cancel tickets, including early cancels (cap 64).
- Files: attachment LRU cache 64MB, video range block cache (1MiB x 64, TTL 120s, readahead 4), upload cap 100MB in 256KB chunks with `upload_progress {id,sent,total}`.
- Releases read hourly, `update_server`, `servers_behind`, beta switch, port forward, server cache files, analytics counting.

**Cases to match.**
- A remote path is `dray://<server>/abs`. A Windows drive or UNC path gets no leading slash.
- A command goes to: the explicit server, else the server named by its qualified path args, else This Mac for on-this-machine commands (`browser_*`, `notify_session`, `set_app_selection`, `island_done`), else the session's server.
- Two different servers in one call's args is refused: "one call names two servers".
- Only a server's own answers map a session to a server. A terminal started in a home folder does not.
- Replies and events of the listed commands (`QUALIFIED`, `QUALIFIED_EVENTS` in `transport.ts`) get their paths qualified.
- Names: This Mac is "This Mac" or "This machine". A cloud machine shows its provider (Boat, Instabox, Agent37, E2B, plugin, or "Cloud"). Same project on two machines is `name-server`.
- This Mac is always counted connected. A cloud server is never shown offline.
- Offline copy: "You're offline" when this machine is offline, else "<name> is offline". Reason: "turned off", "Reconnecting…" only while connecting, else the boat note or error, joined with " · ".
- Offline means the Rust probe says so (drayhq.com and github.com, 3s timeout, recheck every 2s while offline). The browser's online/offline events are only hints.
- Connection-failure error banners are suppressed only while offline (regex in `network.ts`).
- Server cache keeps sessions, archived, projects, bots, previews, ghLogin per server. A removed or switched-off server's rows are not drawn. Saves are ordered per server and happen only on change.
- Removing a server with unfinished work shows "N tasks here last looked unfinished — running, waiting on you, or with an unmerged PR: ... Removing clears them from this device; anything running keeps running there."
- Resync after reconnect: missed events are matched by event id, never `seq`. A replayed `user_message` retires the provisional row; consecutive `api_retry` collapses.
- A generated title never undoes a user's rename, and an unlocked title never overwrites a locked one.
- A permission or question answered while the server is unreachable closes its card at once and is sent oldest first on reconnect. A held secret value wakes a sandbox; only a decline is held.
- Settle, pin and aside for a down server are held by This Mac's server and drawn over the rows. Un-asiding restarts the 3-day clock.
- `watch_docs` is per scope and split by server, sent in order; an empty list disarms. It is re-armed when a server reconnects.
- A new listener must subscribe before its first read, or a change between them is lost.
- Org grouping: This Mac's org first, then by name, then "No organization". Addresses are masked to 4 host characters plus "••••". Org state refreshes every 60s and is remembered across launches.
- A dropped read is cancellable; writes are not.

**Snapshots.**
- `servers-mixed`: connected, reconnecting, turned off, errored and asleep rows.
- `offline-machine`: offline line, cached rows, no error banner.
- `server-offline`: one server down with its reason.
- `orgs-grouped`: two orgs and "No organization".
- `held-answer`: card closed while disconnected.
- A headless log, not a picture: connect, `live_state`, drop, reconnect against a scratch server.

**Hard in a native toolkit.** No browser pieces. The work is the port of `servers.rs` (4400 lines) and serving files and video to the UI without a custom URL scheme (`drayserver://`).
