# settings

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The full-window Settings page: a 240px tab list where the sidebar stands, and a centred column of cards. This part owns the shell, the shared card and row controls, and the tabs Appearance, Spaces, Projects, Import, Shortcuts, Island, Labs, Composer (top), Breaks, Changelog and About.

**Commands and events.**
- About: `analytics_setting`, `set_analytics_enabled`.
- Composer: `prompt_suggestions`, `set_prompt_suggestions`; events `prompt_suggestion`, `prompt_suggestions_changed`, `live_state`, `session_status` (`lib/promptSuggestions`, composer part).
- Island and Labs: `island_prefs (app)`, `set_island_pref (app)`, `configure_island (app)`, `island_voice_model (app)`, `download_island_voice_model (app)`, `delete_island_voice_model (app)`.
- Integrations rows: `list_open_apps (app)`; Chromium status, download and remove via `lib/browser` (`chromium_status (app)`, `chromium_download (app)`, `chromium_remove (app)`).
- Import: `import_scan`, `import_known`, `import_pack`, `import_read`, `import_receive`, `import_unpack`, `import_sessions`.
- Spaces and Projects (callbacks into the store): `remove_project`, `set_project_space`, `set_project_runs_on`, `move_project`, `retag_space`; `browser_profile_space (app)`, `browser_profile_space_rename (app)`.

**Tabs** (sidebar order; `lib/settingsTabs.ts`). "Draws" names the part that owns the content.

| Tab (id, label) | Rows and sections | Draws |
|---|---|---|
| servers, Servers | Header: org filter, Add server. A card per org and "No organization" with a row per server; four notes | servers; vault unlock by secrets |
| sandboxes, Sandboxes | Provider account card (Connect, Replace key, Remove, Default size), Sign-ins, Project bases, Add from GitHub, plugin marketplace | sandboxes |
| projects, Projects | One row per project: name, repo slug, "Bot tasks" machine menu, update line | settings |
| mcp, MCP | Header: Connect. A row per assistant. With none, no Connect: the dialog's own two rows, read again every 5s until one connects. Signed out, Sign in; unread, why and Retry. Rune only: in React it is a section, last on Servers | assistants |
| import, Import | Header: Import / Import N. From (machines with counts), Projects (checkable, agent icons), Onto | settings |
| accounts, Agents | Header: server picker, Add agent, Refresh. "Update agents automatically", Auto merge, a section per agent, ACP agents, GitHub, two notes | accounts; Auto merge by bots |
| cloud, Cloud | Signed out, or Set up steps, Plan, Extra hours, Machine and sign-ins | sandboxes (CloudBots*) |
| secrets, Vault | Header: Add secret. A card per machine: vault state, Unlock/Set/Change passphrase, secret rows | secrets |
| transcription, Transcription | Transcribe on, Model(s), Input (Microphone, Mute while recording), notes | dictation |
| appearance, Appearance | Theme swatches; Mode, Zoom, Holiday mode; Auto-hide side panel outside Chat, Panel side | settings; swatches by theme |
| spaces, Spaces | Spaces list (New space); Projects list (space menu, remove); notes | settings |
| integrations, Integrations | "Open files with", "Browser" (Chromium); On the Issues page; Add a tracker | settings (first two rows); issues (trackers) |
| browser, Browser | "New fresh profile per task"; Profiles (New profile, copy from, rename, delete) | browser |
| shortcuts, Shortcuts | Search, "Reset all to defaults", a card per group, note to Island | settings |
| island, Island | Dray Island switch; Shortcut, Open with (Mac), Hold to talk, Screenshot key (Mac); Position; Layout, Messages; notes | settings |
| labs, Labs | Feed card (not in React: the Feed's switch, on every platform, its words left of a picture the Feed draws), Voice replies card, Message bubbles card | settings |
| composer, Composer | "Prompt suggestions"; handoff preview, Buttons list, Add button, notes | settings (first row); handoff |
| breaks, Breaks | Break reminders (Preview), Remind every, Cards grid (3 columns), note | settings; BreakTile and scenes by desktop |
| changelog, Changelog | Releases with New, Improved, Fixed | settings; fetch and parse by updates |
| about, About | Updates, Beta updates, What's new, Share usage analytics; Support; Feedback; two notes | settings; updater state by updates |

The account card above the tabs is drawn by accounts. `CloudSettings.tsx` is not reachable as a tab; SandboxesSettings imports helpers from it.

**Needs.** theme (swatches, mode, zoom). kit (switch, button, dropdown, alert-dialog, input, kbd, ShortcutKeys, TabButton, useDragReorder). icons (DrayIcons, AppIcon, AgentIcon). shell (AppShell, WindowControls). base (shortcut registry and hotkeys, platform flags). holiday (`useHolidayMode`). desktop (BreakTile, breaks, island, analytics). updates (useUpdater, changelog). faces (BotFace in Labs). markdown (`changelogText`). wire (servers). Every part in the table above.

**Cases to match.**
- Not a dialog. The app shell is hidden, not destroyed, so transcripts, scroll and drafts stay. Any session navigation closes Settings.
- While open, only settings, next theme, mode toggle, panel side and the zoom chords fire. A due break also suspends hotkeys.
- Opens on Servers by default. Routes: Spaces (with the new-space field up), Transcription (no model), Changelog, Integrations, Cloud. Pick resets to Servers on close. Tab bodies mount only when shown.
- Sidebar 240px, scrolls at the 480px minimum window. Tab rows 28px, 14px icon, 6px gap. Arrows move between tabs; focus lands on the picked tab on open.
- Back arrow in the titlebar at the list's right end, tooltip "Back Esc". Esc leaves from anywhere unless a child already handled it (menu, recorder, name field, search text).
- Column max 640px, centred, 32px side padding, 64px bottom, 16px gaps. Title 32px tall with a header-action slot at its end; Projects draws its own title.
- Card: filled, borderless, 12px radius, rows split by the page colour. Row min 48px, 8px padding, 32px icon tile with 16px icon, 12px gap; connection dot 8px (green, yellow, red). Label truncates.
- Note lines are 12px with 12px icons under the cards.
- Platform gating: no Island tab without an island; Labs only in the desktop app; Transcription only with dictation; MCP only with `REMOTE_MCP`.
- Mode is System/Light/Dark from the chosen mode, not the resolved one. A dark-only theme removes the control and its chord and says "This theme is dark only."
- Zoom row shows only the chords; holiday row exists only on holiday dates.
- Segmented radios: arrows move and pick, only the picked one is a tab stop.
- Shortcuts: click the caps to record; Esc cancels; bare Backspace or Delete removes ("Not set"); reserved and already-used chords are refused by name, including digit rows. Reset button only on changed rows. The recorded key must not fire its current action.
- Digit rows record modifiers only, committed when the last key comes up; refuse shift alone; warn about Cmd+Shift+3/4/5 on a Mac.
- Shortcut search filters by label or group; "No shortcut matches.".
- Spaces: one name field open at a time; Enter or button commits, Esc or Cancel drops, blur does neither; empty disables. Remove asks in the row (Confirm, X). Empty: "No spaces yet", "No projects attached yet".
- Drag reorder by row with a grip; arrows on the grip move one step. The held row lifts, others glide 150ms.
- Project rows show machine name and path under the name. Per-space browser profile menu: Browser setting, profiles, One per task.
- Projects tab: "No projects"; "Needs update" on a machine too old for bot tasks.
- Open files with: disabled while apps load or with no editor, with the reason under it; menu re-reads on open; separator between editors and the file manager.
- Chromium row: percent while downloading, Retry on failure, Remove asks in the row and shows a refusal in red.
- Updates button label is the state: Check for updates, Checking…, Up to date, Couldn't check, Downloading N%, Restart to update (vX). Blocked install is dimmed but hoverable with a tooltip.
- Beta switch never moves until Confirm; Cancel is focused first.
- Analytics switch disabled until read, and when `DRAY_NO_ANALYTICS` locks it (says so).
- Island prefs are re-read every 3s while the window is focused; a local save must not be undone by a read started earlier. Screenshot key records like shortcuts and shows "Another app already uses this shortcut."
- Labs: turning voice on downloads the model, progress polled each second; failure turns it off. Voice menu stays open on pick and plays a sample. Delete asks in a dialog.
- Breaks: intervals are segmented; off cards are greyed at 35%; the last on card cannot be turned off.
- Import: "Onto" follows "From" until picked. Rows toggle by click, Space or Enter. A kept scan (10 minutes) shows at once with a spinner beside it. Unpicked projects stay unpicked across rescans; new ones arrive picked. "Needs update" for an old server; "Not on X: …" for missing agents; check mark for 2s after import. Cross-machine import streams chunks until empty.
- Changelog: spinner, or "Couldn't load the changelog." with Try again; beta channel shows betas; releases with no sections are skipped.

**Snapshots.**
- `settings-appearance` (dark), `settings-appearance-dark-only`.
- `settings-shortcuts`: one row recording with a refusal.
- `settings-spaces`: rename field open, one remove confirm.
- `settings-import`: two machines, one needing update.
- `settings-island`: position and layout pictures.
- `settings-breaks`: one card off.
- `settings-about`: blocked update and beta confirm.
- `settings-integrations`: no editor installed.

**Hard in a native toolkit.** Chord recording with raw key and modifier up events. Drag reorder with animation. Audio sample playback and video in the changelog. Gradient and blur pictures in Labs and Island. The header-action portal becomes a per-tab callback.
