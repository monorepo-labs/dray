# accounts

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Settings > Agents (who each agent CLI is signed in as, on any machine), the Dray account card atop Settings, the assistants (remote MCP) section, and the shared agent sign-in dialog.

**Commands and events.**
- Agents: `agent_accounts`, `agent_auth_options`, `add_agent_account`, `sign_out_agent`, `run_agent_login (app)`, `run_server_login (app)`, `recheck_gh`, `get_integrations`, `run_gh_login (app)`, `agent_sign_in_choices`.
- ACP: `acp_registry`, `acp_agent_add`, `acp_agent_add_custom`, `acp_agent_remove`.
- Sign-in dialog: `agent_login_start`, `agent_login_finish`, `agent_login_wait`, `agent_login_again`, `agent_login_cancel`, `agent_availability`, `install_agent`, `add_agent_account`.
- Account card: `account_state`, `account_sign_out`, `org_link_state`; events `account_changed`, `org_link_changed`, `local_server_changed`.
- Assistants: `mcp_assistants`, `mcp_set_servers`, `mcp_sign_out`.

**Needs.** settings (cards, rows, header action, CommandChip, CancelOrConfirm). kit. icons (AgentIcon, GitHubIcon, DrayIcons). pickers (`useAgentAvailability`, `useEnabledAgents`, `useAgentUpdates`, `lib/model` labels). bots (BotAutoMerge; `lib/bots`). sandboxes (`lib/cloudBots` for `agentLogin` and labels, `lib/boat` to wake a machine). wire (`useDrayAccount`, `useOrgLink`, server list). onboarding (`askSignIn`, `markSignOut`, `gatesSignIn`). updates (`ServerUpdateLine`'s FailureLine, `olderThan`).

**Cases to match.**
- First read shows a spinner "Loading accounts…", never empty rows. Last answer per server and directory is redrawn while a fresh one reads.
- A failed refresh keeps the rows and shows the error above. The newest-issued read wins.
- Re-reads on window focus, on the form's back arrow and on Refresh. No polling.
- Probes run in the selected session's directory on the session's machine; another server is asked in its home. The server picker appears only with remote servers.
- Picking a sleeping Cloud machine wakes it once: "Starting" or a Start button.
- "Update agents automatically" switch, then Auto merge (only bots that support it).
- One section per agent, with its icon, name and a switch for the model picker. Off folds the accounts and dims the heading. The last one on is disabled, with a tooltip saying why.
- Account row: tile with key or person icon, green dot signed in, none signed out, yellow "couldn't tell". Subtext is "auth type · identity"; signed out shows the reason.
- Signed out row has a Sign in button. Signed in has a ... menu (min 192px): "Change sign-in method" or "Reauthorize", and Sign out only if supported. Sign out asks in the row; one question at a time.
- A provider from a pi extension (`signsInElsewhere`) has no control.
- "Add an account" row only for pi, omp and OpenCode.
- No accounts: "No account signed in" or the agent's error.
- Not installed: "Not installed" or the reason, "Copy install" (becomes "Copied"), Guide link.
- The sign-in form replaces the list, with the back arrow leading the page title and Refresh hidden.
- Form: Provider picker (with "Custom…" opening a name field where free-form), Method radios with hints and "· in use" (only with 2+ options), masked Key with autofill off, or a command chip plus "Run in Terminal". Single option is preselected. The method in use is preselected and the button reads "Reauthorize".
- A refused key stays in the field and the form stays open. Run failure shows under the command.
- Claude's key placeholder is "Saved to Dray's Vault".
- GitHub section: account row with no sign out; "not installed" row with `brew install gh` on This Mac only.
- ACP: "Add agent" menu with "Add custom" and the registry (spinner, error, icons tinted by text colour, already-added hidden). Custom dialog takes a command. Each added agent has Remove, a switch, and its command or version, "Not found" if missing.
- Account card: avatar (initials fallback: first and last letters) or name and email; menu says "Signed in with GitHub and Google" (email if neither) and "Sign out…". Confirm dialog adds "This <machine> stays linked." when linked.
- Signed out: a "Sign in / Not signed in" row, only in builds that have the gate.
- Assistants, on a tab of their own here (MCP) and last on Servers in React: signed out or with no list, React draws nothing, and the tab here offers Sign in, or says why with Retry ("MCP isn't available" with no MCP service). React heads it "Assistants on <email>" with Connect; here Connect is beside the title, and an empty list shows the dialog's two rows instead. Rows: brand mark or bot icon, "Used 3h ago" ("Read only ·" first), a servers menu that stays open while ticking, Sign out with in-row confirm. Empty, in React: "No assistants connected".
- Assistant writes go one at a time and paint at once; a failure reverts to the last saved value with a red line. A late read must not undo a tick.
- Connect dialog: the URL with copy, and "Copy prompt" which becomes "Copied".
- Sign-in dialog: wakes the machine, installs a missing agent ("Installing X"), then starts. Claude and Antigravity: Open button plus pasted Code. Others: a large device code with copy and Open, waiting until done. Closing cancels the login on the machine. A rejected code gets a fresh link.
- Where a key is allowed, the dialog first offers login or API key.
- The turn-auth-failed helper (`lib/auth`) names the newest completed turn only, so it clears itself.

**Snapshots.**
- `agents-list`: signed in, signed out, unknown, not installed, one switched off.
- `agents-form-pi`: custom provider and method radios.
- `agents-form-command`: command chip with Run.
- `agents-loading-asleep`: Start button.
- `account-card-menu`.
- `assistants-menu`: "Only selected servers" ticked.
- `agent-signin-device-code`.

**Hard in a native toolkit.** Nothing special. Masked inputs, clipboard, opening URLs, SVG masks for registry icons, remote avatar images.
