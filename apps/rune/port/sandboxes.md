# sandboxes

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The Settings pages for running tasks on cloud sandboxes (Boat, Instabox, Agent37, E2B, plugins): accounts, sign-ins, per-project base images, the plugin marketplace, and the Dray Cloud page for bots. Also the libs that place a task on a machine.

**Commands and events.**
- To a chosen server (non-Boat providers add a `provider` argument): `boat_account`, `boat_connect{key}`, `boat_disconnect`, `boat_sign_ins`, `boat_sign_in_start{agent}`, `boat_sign_in_key{agent,auth,keyProvider,key}`, `boat_sign_in_progress`, `boat_sign_in_code{code}`, `boat_sign_in_cancel`, `boat_github_repos`, `boat_bases`, `boat_base_save_setup{repo,setup}`, `boat_base_reveal`, `boat_base_build{repo,current}`, `boat_base_cancel`, `boat_base_log{repo,step}`, `boat_base_delete`, `boat_sizes`, `boat_set_size{size}`, `boat_base_update_dray{repo,channel,atLeast}`, `boat_base_set_auto{repo,auto}`, `boat_home`, `boat_home_update_dray`, `boat_base_update_agents`, `boat_home_update_agents`, `boat_home_connect`, `boat_home_disconnect`, `boat_home_acp_begin`, `boat_home_acp_finish`, `boat_drop`, `sandbox_accounts`, `sandbox_add{key,provider}`, `sandbox_plugins`, `plugin_listings{fresh}`, `plugin_add{source:"name@commit"}`, `plugin_remove{id}`, `acp_agents`, `acp_agent_sign_in{id,row,home,n}`, `terminal_close`, `detect_cloud_setup{path}`, `detect_cloud_setup_github{repo}`, `clone_github_repo`, `note_woken{brief}`. Acp sign-in on a sandbox also uses `boat_home_acp_finish{agent}`.
- To This Mac's server: `cloud_api{method,path,body}`.
- Cloud bots also call `create_bot`, `list_session_index_items`, `list_models`, `drop_bot_export`.
- App-only: `resume_boat` (app), `extend_boat` (app), `cloud_info` (app), `cloud_bot_size` (app), `set_cloud_bot_size` (app), `start_cloud_machine` (app), `drop_cloud_machine` (app), `carry_bot` (app), `latest_dray` (app).
- Events: `boat_bases_changed`, `plugins_changed`, `cloud_changed`, `account_changed`.

**Needs.**
- kit: dialogs, menus, rows, switches, confirm.
- settings: page frame, `SettingRow`, `SettingsCard`, in-row confirm.
- accounts: `SignInChoice`, `AcpAgents`, `AddAgentMenu`, `lib/auth`.
- terminal: ACP sign-in runs in a terminal inside the dialog.
- updates: `ServerUpdateLine`, `FailureLine`, `lib/serverUpdate` version gates.
- wire: server list, per-server invoke.
- icons: provider and agent marks.
- onboarding: `InstallCount`.

**Cases to match.**
- Page title "Sandboxes" with an "Add sandbox" menu. Menu order: copy plugin prompt, separator, Boat, Instabox, Agent37, E2B, installed plugins.
- Subtitle: "Run tasks in the cloud, so they keep going while your Mac is off."
- No account: a Boat block, a connect row per other provider, and a plugin prompt row.
- One overview block per account. Accounts are named by org, else login, else provider; repeats are numbered. The composer says "Boat · Acme" only when two share a provider.
- Account row states: spinner while loading, error in red, "name · login · key on <Server>", menu with Replace key and Remove.
- A server too old for a call shows `ServerUpdateLine` in its place. Version gates are in `lib/serverUpdate` `SINCE` (boat 0.24.0, providers 0.30.0, several accounts 0.30.2, agent upkeep 0.35.4).
- Connect dialog: a "choose" step ("Open X" opens the key page, or "I have a key"), then a password "API key" field and a "Keep the key on" server menu. Only connected non-cloud servers are listed, old ones marked "Needs update".
- A provider with no key page skips straight to the key step. Key pages: boat.dev/dashboard?tab=api-keys, dashboard.instabox.sh/api-keys, agent37.com/dashboard, e2b.dev/dashboard?tab=keys, or the plugin's `keyUrl`.
- Sign-in rows: Claude, Codex, GitHub, then added ones (Grok, fx, pi, omp, OpenCode, Antigravity) and ACP agents. Buttons read "Sign in" or "Change". A chip shows the version or "Update agents".
- Sign-in dialog: choose method or API key, "Starting sign-in", "Open sign-in page", a read-only code with copy, or a password "Code" field with Done.
- Sign-in dialog timing: polls every 1500ms while waiting and 1000ms otherwise; closes 600ms after done; no close button while checking; closing cancels the sign-in.
- Sign-in failure: "Try again", or "Start again" when expired ("The sign-in ended. Start it again.").
- ACP sign-in steps: waking, adding, starting, terminal, saving.
- Project bases are locked with a lock line until GitHub and at least one agent are signed in. Rows sort by repo name.
- Base row states: "Set up" (primary only on the first unset row), Building or Updating (spinner button), a Failed link, "Ready · date" with "Build cancelled", "N app(s) failed" and a schedule icon, and "Up to date" for 4000ms after an update.
- Base row menu: Edit, Update agents, Auto rebuild (Off, Daily, Weekly; Day; At by hour). Default 03:00 Monday, stored in UTC and shown local (test includes Kathmandu's 45-minute offset).
- "Update all" shows when two or more bases are behind. "Add from GitHub" is the last row.
- Bases poll every 2000ms while one is building, else every 30000ms when any is scheduled.
- Repo dialog "Base from GitHub": search field takes focus, rows 48px, check mark on repos with a base, click selects, double-click picks, empty "No repos", loading "Reading GitHub repos", "Set up" button.
- Build dialog: "<name> base" with provider badge, 40px step rows with a mark each, step error capped at 160px, a Log button, Cancel or "Run in background". The close button shows only when failed.
- Log dialog is wide (720px), scrolled to the end, with Copy; "Empty" when there is no log.
- Base setup page: env names with masked values, eye reveals one, pasting a `.env` fills rows, runtime, install and app fields with "Detected" marks. I did not read this page's body closely.
- Marketplace: draws nothing without a listing. Server picker when there are two or more. "Couldn't load the marketplace" with Retry (which passes `fresh`).
- Marketplace install asks first and shows author, repo and commit, then sends `name@<sha>`. The server refuses if the listing moved.
- Install count reads "12" or "1.2K" and is absent at 0.
- Cloud page: "Signed out" card with Sign in; error with Retry; with no plan an intro (This Mac asleep against Cloud awake, a comparison table, "Bots $12 a month + tax", 2 vCPU 4 GB 20 GB). Subscribe is disabled without payments or an org. After checkout it polls for up to 15 minutes.
- Cloud page with a plan: "Name · $X a month", renew or end date, Manage, a 6px usage bar, "Buy hours" menu, machine sign-in rows. A sleeping machine shows the last-read values and is never woken by looking.
- Cloud setup with no bot: machine row (spinner or Retry), step 1 agent, step 2 GitHub (Skip is remembered under `dray.cloudSetup.ghSkipped`), step 3 a three-column bot picker, then "Create Cloud Bot" or "Move X" and open its chat.
- Trap: Cloud tasks are switched off (`CLOUD_TASKS = false` in `lib/cloud.ts`). Cloud runs bots only.
- Trap: the default page in `CloudSettings.tsx` is mounted nowhere. Only `AppRow`, `Field`, `Heading`, `MachineSizeRow`, `MASK` and `PasteEnv` are imported, by `SandboxesSettings`. Do not port the rest.
- Placement (`lib/cloud.ts`, `lib/byoBoat.ts`): a new machine per task, delete it if the clone fails, refuse a project with no GitHub remote. A warm machine is dropped 2 minutes after the last keystroke.

**Snapshots.**
- `sandboxes-empty`: no account.
- `sandboxes-two-accounts`: two Boat accounts, one loading, one with an error.
- `sandboxes-bases`: rows in every state plus "Update all".
- `sandboxes-build-failed`: build dialog with a failed step.
- `sandboxes-signin-code`: device code dialog.
- `sandboxes-base-setup`: env rows masked, detected marks.
- `sandboxes-market`: rows installed, updatable and new.
- `cloud-intro`, `cloud-plan`, `cloud-setup`.

**Hard in a native toolkit.** Nothing special. The one wrinkle is a terminal inside a dialog.
