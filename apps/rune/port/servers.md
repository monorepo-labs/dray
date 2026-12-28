# servers

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Settings > Servers: This Mac and every remote server grouped by organization, with remote access, linking, updates, rename, remove, and the flows to add and set up a server.

**Commands and events.**
- App-only: `list_servers (app)`, `local_server (app)`, `add_server (app)`, `add_ssh_server (app)`, `cancel_add_server (app)`, `trust_host_key (app)`, `survey_server (app)`, `install_on_server (app)`, `set_server_on (app)`, `set_server_address (app)`, `rename_server (app)`, `remove_server (app)`, `server_unfinished (app)`, `check_server_update (app)`, `update_server (app)`, `restart_server_now (app)`, `set_server_beta (app)`, `ignore_server_update (app)`, `resume_boat (app)`.
- Per server: `org_link_state`, `org_link_start`, `org_link_cancel`, `org_unlink`, `update_agents`, `get_remote_access`, `set_remote_access`, `share_machines`, `set_share_machines`, `remote_access_qr`, `remote_access_token`, `remote_access_fix`.
- Events: `servers_changed`, `local_server_changed`, `server_adding`, `server_installing`, `org_link_changed`, `remote_access_changed`, `machines_shared`.

**Needs.** settings (cards, rows, CommandChip, CancelOrConfirm, header action, ToggleChip, SpaceNameField). kit (menu, submenu, dialog, alert-dialog, popover, switch, Segmented). accounts (AssistantsSettings; AccountsSettings inside the setup dialog). secrets (`useVault`, `UnlockVaultForm`). wire (`useServerOrgs`, `useRemoteAccess`, `useSharing`, `lib/servers`). updates (`olderThan`, `agentRunsSaid` from pickers). sandboxes (`lib/boat`). icons (ServerIcons).

**Cases to match.**
- Cards per org: This Mac's org first, others by name, "No organization" last; empty orgs draw nothing. Heading badge: 16px square with the initial, colour hashed from the org id; "N" for none.
- A server keeps its last seen org while offline (stored). Orgs are re-read every 60s and on the event.
- Header: org filter ("All organizations", each org, "No organization", "New organization") and "Add server". A vanished filtered org falls back to all.
- Task cloud machines and relayed machines are not rows; bot cloud machines are.
- This Mac: green, yellow or red dot; no switch, Rename or Remove; down shows the error. The ... menu (Move to, Unlink) only when connected.
- Remote row: name, "SSH · root@203.••••" / "Relay · wss://m7q2••••" / "Boat sandbox". Host always masked to four characters, including inside errors. "could not reach …" reads "Not reachable".
- State suffix: Connecting…, Finding the server…, Starting the server…, Resuming…, Stopped · note, "Stops in N min". Never "On" or "Off".
- Off row is dimmed with no dot.
- Fixes under the row: copyable command; "Check the host key"; new-address field that accepts a pasted `url token` line.
- Controls in order: Cancel (pending link, detail shows "Waiting for approval in the browser · CODE"), update chip with version, Resume, Retry, "Vault locked", Share servers, Remote, QR, ..., switch.
- ... menu: Rename, Move to (submenu, current checked and disabled; "Pick on drayhq.com…" with no orgs), Unlink from X, Check for updates, Update agents, Join/Leave beta, Remove (red). Focus does not return to the trigger.
- Rename draws a field over the row without changing its height; empty restores the default name.
- Remove and Unlink ask in the row. Remove's button stays disabled until unfinished tasks are read, then warns with their titles.
- Remote is off until a way is chosen: Cancel, Tailscale (with info and copy-prompt buttons inside the same outline), Dray relay. Servers too old for Tailscale offer relay only.
- Switching ways after it was used asks in a dialog. Turning off asks in place ("Turn off Remote Access"; adds "This drops Dray's connection to it." when reached through its relay); Esc or an outside click keeps it on.
- Turning on opens the QR popover once the address lands; a restart does not.
- QR popover 240px: 216px white box whatever the theme, spinner or error, masked address with copy, dotted token with copy. QR fetched on open and dropped on close; token fetched only on Copy.
- "Starting remote access. The first time takes about 30 seconds." (relay). Tailscale needs: install, start, sign_in, https, operator, taken, each with its line, guide button and action or command.
- Share servers chip only while Remote is on; green when on, tooltip explains.
- Update line: "Checking for updates…", "Up to date." (clears after 4s), agent results (8s), "Updated. Restarts once its agents finish." with Restart now then "Stops running agents."; another Mac's app says "vX is out · update Dray on that Mac" with Ignore. A row with nothing to say keeps its height.
- Four notes: shared servers, end-to-end encrypted, ask your bot, Tailscale setup guide. React draws the Assistants section after them; here it is the MCP tab.
- Add dialog: Organization (segmented for two, menu for more; last one remembered), SSH line or address plus token (masked), optional Name. Pasting a full connect line fills the token. Button: Add, stage text, Try again.
- Cancel during an add calls `cancel_add_server` and a late answer is ignored. Not dismissible by outside click once started.
- A missing-Dray failure closes it and opens setup. A host-key failure opens "Is this the right server?" with fingerprint, `ssh-keygen -lf` command, "Trust and connect", then retries.
- Setup dialog: Looking, pick tools (git preselected; a sudo command with "Look again" where needed), install log (last 400 lines, auto-scroll), connecting, then agent sign-in for that server with Done hidden while a form is open. Non-Linux: "X can't run Dray", Close only. Missing picks offer "Continue without" and "Try again". Closing is locked mid-install.
- Tailscale guide: 5 numbered steps with per-platform links and "Copy agent prompt". Copy prompts name a docs page, never steps (a test).

**Snapshots.**
- `servers-orgs`: two orgs plus none, connected, connecting, failed, off and stopped rows.
- `servers-remote-picking`, `servers-remote-on` with QR popover.
- `servers-confirm-remove` with unfinished warning.
- `servers-update`: chip and restart line.
- `servers-add-dialog` with a failure.
- `servers-host-key`.
- `servers-setup-installing` and `servers-setup-picking`.
- `servers-tailscale-need`.

**Hard in a native toolkit.** Rendering the server's QR SVG. Menus with submenus and no focus return. Capturing Esc and outside clicks ahead of the page. Delayed clipboard write is a webview quirk and not needed natively.
