# desktop

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The things that belong to the operating system or run app-wide: break reminders, dock badge, Dray Island settings, analytics, surveys and error reporting. This section also lists what only the Tauri side does today and Rune must replace.

**Commands and events.**
- App-only, this part: `idle_seconds` (app), `set_window_urgent` (app), `configure_island` (app), `island_running` (app), `set_app_selection` (app), `island_done` (app), `island_prefs` (app), `set_island_pref` (app), `island_voice_model` (app), `download_island_voice_model` (app), `delete_island_voice_model` (app), `machine_name` (app).
- Server: `track_active_day`, `track_feature{feature,target?}`, `track_render_error{code,frames}`, `track_script_error{kind,thrown,frames,command}`, `track_call_failed{command,class,remote,method,path}`, `analytics_identity`.
- Events: `notification_activated` (app), `check_update_requested`, `quit_requested`, `network_changed`, `window_covered`, `cef_key` (heard by wire, updates, holiday and browser).

**Needs.**
- base: startup calls (`main.tsx`), hotkey suspension during a break.
- kit: dialog, button, switch.
- settings: break tile and island rows live on Settings pages.
- store: statuses and pending asks for the badge (`lib/attention`).
- browser: hide the native page under the break screen.

**Cases to match.**
- Break reminder: on by default, every 60 minutes (30, 45, 60, 90), stored at `ade.breakReminder`; default off cards are Pull-ups and Push-ups.
- Active time counts in 30s ticks; idle past 5 minutes does not count; 10 minutes away resets; a tick gap over 60s counts as away.
- Idle comes from `idle_seconds`, else window focus plus input.
- A due break unminimizes, shows and focuses the window, and covers all of it (popover colour at 95%). Outside click does nothing. Focus goes to the dialog, not the button.
- "I'm back" and Escape are locked for 10 seconds.
- 60-second countdown: 60 thin bars and m:ss.
- One random enabled card (all if none): 288px, stripes every 6px, tilted, follows the pointer by up to 6 degrees; still with reduced motion.
- Settings break tiles animate only on hover.
- Scenes are SVG stick figures on a 160x110 box with two-bone IK, static under reduced motion.
- Dock badge counts sessions that are asking or completed; absent at 0. Linux marks the window urgent only when the count rises while unfocused; cleared on focus or zero. GNOME is skipped.
- Island keys: Control (default), Option, Command; labels differ off Mac. `ade.islandEnabled` defaults on and is applied every launch.
- `islandOn` for a session: any on Mac, only local sessions on Linux and Windows.
- Capture shortcut defaults to Cmd+Shift+2, or "none". Refusals: "That key can't be a shortcut.", "Hold ⌘, ⌃ or ⌥.", "macOS keeps ⌘ Shift 3, 4 and 5 for screenshots."
- Island voice model states: missing, downloading, ready, failed.
- Script errors are sent once per distinct failure per run, frames from the app bundle only, at most 8, and no message text.
- Surveys start only when `analytics_identity` answers, and restart when the analytics switch changes.
- Notifications: unfocused goes to Dray Island if running, else a desktop banner; focused but not on screen gets an in-app notice; on screen gets nothing; PR-ready cards never raise a banner.
- Banner lasts 60s; only clicking the body activates (unminimize, show, focus, open the session). Mac sound "Ping" for asking. Linux banners are silent and the app plays its own sound. Permission is asked once.
- Window: 1200x800, minimum 720x480, hidden title over content, traffic lights at x9 y20, transparent with sidebar vibrancy that follows focus (Mac). Linux and Windows remove the menu and decorations.
- Window size and position restore; a Mac opens full screen on first ever launch and after quitting full screen.
- Menus (Mac): app menu with About, Check for Updates…, Services, Hide, Hide Others, Show All, Quit Cmd+Q; Edit (undo, redo, cut, copy, paste, select all); View (full screen); Window (minimize, maximize). There is no tray icon.
- Quit: close button and Cmd+Q are refused and emit `quit_requested`; a second request while one is pending, or a failed emit, exits.
- Single instance. `dray://` links only focus the window (release builds).

**What lib.rs and main.rs do at startup that Rune must replace.**
- `--serve` runs the server with no window, before anything else.
- Linux: AppImage fd and env cleanup, IBus fallback, force X11 when `DISPLAY` is set, Pulse server adoption. Windows: hidden console.
- Install aws-lc-rs TLS provider. Arm crash reporting and the panic hook.
- Install the `dray` CLI, start the background server (launchd or child), connect to servers.
- Track `app_started` and `active_day`; flush remote turn counts.
- Mac trackpad swipe watcher. Linux and Windows report `window_covered`.
- Serve remote files over a `drayserver://` scheme with Range support; widen file access when `DRAY_HOME` moved.
- On exit: mark a clean exit, restore muted audio, save browser state, `_exit(0)` (avoids a ggml abort).
- Presence: while idle under 120s, tell every remote server the user is here (10s tick, renew 20s); tell them when the machine sleeps.
- Network: probe drayhq.com and github.com (3s timeout, recheck 2s while offline) and emit `network_changed`.

**App-only commands, grouped by the part that needs them.** Rust files are under `apps/desktop/src-tauri/src`, with line counts.

| Part | Commands | Rust file (lines) |
|---|---|---|
| wire, servers | `list_servers`, `local_server`, `add_server`, `remove_server`, `server_unfinished`, `save_server_cache`, `server_caches`, `reconnect_servers`, `server_invoke`, `server_cancel`, `terminal_events`, `rename_server`, `set_server_address`, `set_server_on`, `trust_host_key`, `survey_server`, `install_on_server`, `add_ssh_server`, `cancel_add_server`, `forward_port`, `run_server_login` | servers.rs (4452) |
| wire | `network_offline`, `network_hint` | network.rs (153) |
| holiday | `draws_in_software` | platform.rs (796) |
| updates | `update_server`, `servers_behind`, `check_server_update` | servers.rs (4452) |
| servers (settings rows) | `restart_server_now`, `set_server_beta`, `ignore_server_update`, `latest_dray` | servers.rs (4452) |
| updates | `check_update`, `install_update` | updater.rs (499) |
| updates | `confirm_quit`, `dismiss_quit` | quit.rs (169) |
| updates | `note_merge_for_star`, `star_dray` | star.rs (145) |
| sandboxes | `resume_boat`, `extend_boat`, `cloud_info`, `cloud_bot_size`, `set_cloud_bot_size`, `start_cloud_machine`, `drop_cloud_machine` | servers.rs (4452); also boat.rs (489), cloud.rs (125) |
| store | `save_cloud_transcript`, `cloud_transcript` | servers.rs (4452) |
| bots | `carry_bot` | servers.rs (4452) |
| composer | `upload_attachment` | servers.rs (4452) |
| composer | `paste_attachments` | attachments.rs (1003) |
| composer | `pick_paths` (Linux only; others use the dialog plugin) | file_picker.rs (78) |
| files, media | `read_file` | files.rs (797) |
| files | `list_open_apps`, `open_in_app` | apps.rs (1467), apps/linux.rs (961) |
| notices | `notify_session` | notifications.rs (300) |
| desktop | `set_window_urgent` | notifications.rs (300) |
| desktop | `configure_island`, `island_running`, `set_app_selection`, `island_done`, `island_prefs`, `set_island_pref`, `idle_seconds`, `machine_name` | apps.rs (1467), island.rs (258), idle.rs (697), presence.rs (123) |
| dictation, desktop | `island_voice_model`, `download_island_voice_model`, `delete_island_voice_model` | apps.rs (1467) |
| accounts, onboarding | `open_login_terminal` | apps.rs (1467) |
| accounts, onboarding | `run_agent_login` | accounts.rs (2596) |
| accounts, onboarding | `update_agent_in_terminal`, `install_agent_in_terminal` | agent_updates.rs (1033) |
| accounts, onboarding | `install_gh_in_terminal`, `run_gh_login` | github.rs (2862), servers.rs (4452) |
| dictation | `transcription_status`, `download_transcription_model`, `cancel_transcription_download`, `delete_transcription_model`, `select_transcription_model`, `select_transcription_device`, `set_transcription_mute`, `set_transcribe_on`, `start_transcription`, `transcription_level`, `stop_transcription`, `retry_transcription`, `discard_recording`, `cancel_transcription` | transcription/ recorder.rs (913), audio.rs (999), engine.rs (561), transcription.rs (508), recordings.rs (399), download.rs (392), catalog.rs (304), live.rs (221), vad.rs (213) |
| browser | `browser_open`, `browser_tabs`, `browser_history`, `browser_activate`, `browser_close`, `browser_move`, `browser_nav`, `browser_layout`, `browser_pins`, `browser_shutter_ready`, `browser_devtools`, `browser_pick`, `browser_snapshot`, `browser_profiles`, `browser_profile_create`, `browser_profile_rename`, `browser_profile_delete`, `browser_profile_per_task`, `browser_profile_pick`, `browser_profile_space`, `browser_profile_space_rename`, `browser_session_spaces` | cef/cef.rs (3129), cef/history.rs (237), cef/libcef.rs (265), cef/x11.rs (396), cef/win.rs (189), browser/profiles.rs (387), browser/automation.rs (1815), headless/headless.rs (967), headless/download.rs (266), recording.rs (869) |
| browser | `chromium_status`, `chromium_download`, `chromium_remove` | chromium.rs (590) |

The command-to-file mapping is from grep and the module layout; I did not open every body. Routing rule to keep: `browser_*`, `notify_session`, `set_app_selection` and `island_done` always run on this machine, even for a remote session.

**Snapshots.**
- `break-overlay-locked`, `break-overlay-ready`.
- `break-tiles`.
- `dock-badge-count` (a unit test more than a picture).
- `island-settings-rows`.

**Hard in a native toolkit.** Vibrancy, traffic-light placement, Mac notifications (need a signed bundle; none in dev), dock badge, global idle time, the SVG stick figures and 3D card tilt. Surveys use the posthog-js SDK, which draws its own popup; there is no native equivalent, so surveys need a decision (rebuild the popup on PostHog's API, or drop them).
