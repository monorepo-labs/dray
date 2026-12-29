# onboarding

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The full-window black pages before and around the app: welcome, agent and `gh` setup, the sign-in gate, then the bot's face, colour, name, agent, session import and first task.

**Commands and events.**
- Account: `account_state`, `account_sign_in_start{method}`, `account_sign_in_cancel`; event `account_changed`.
- Setup: `agent_accounts`, `agent_auth_options`, `add_agent_account`, `install_agent`, `recheck_agent`, `ensure_git`, `recheck_gh`, `install_gh`, `get_integrations`.
- Bot pages: `list_bots`, `edit_bot`, `greet_next`, `list_models`, `set_fx_provider`, `list_projects`, `add_project`, `github_repos`, `list_issues`, `pr_search`, `work_suggestions`, `import_sessions` (the folder scan is in `lib/importSessions`; I did not read it).
- Analytics: `track_sign_in_gate{step,reason}`, `track_onboarding{step,outcome,detail}`.
- App-only: `run_agent_login` (app), `install_agent_in_terminal` (app), `run_gh_login` (app), `install_gh_in_terminal` (app). Also `confirm_quit` (app) on the `quit_requested` event.

**Needs.**
- shell: window buttons and drag row on every page.
- faces: bot avatar, colours, shapes, "alive" animation.
- icons: agent and GitHub marks.
- kit: dialog, button, switch, input.
- accounts: `SignInChoice`, `AgentSignIn`, `useAgentAccounts`.
- settings: `lib/importSessions`.
- pickers: `lib/model`, `lib/starredModels`.
- bot-chat: `lib/readerName`.
- wire: local server status.
- base: `App.tsx` carries out the last page's ask (open Dray Bot, set agent and model, send the task).

**Cases to match.**
- Welcome and setup show once: only where sign-in gates, and only when neither `dray.onboarded` nor `dray.signedIn` is set.
- Welcome beats: wordmark (126x26) fades in at 100ms, light sweeps at 1600ms, turns white at 2100ms, leaves at 4600ms; "Welcome to Dray" (44px light) rises word by word from 5200ms, 120ms apart; advances itself at 9200ms.
- Music starts silent with the logo and reaches level (half the file's) at 4900ms. It plays once, to its end, even after onboarding.
- A shimmer sound is synthesized in code under the light.
- Mute button: hidden until the song has played; 20% opacity until hover or focus; mute, unmute, then "Play music again" once over.
- Setup: "Set up an agent, one is enough, and GitHub too." One 190px card per agent and a 96px GitHub CLI card. No skip. Unlike React, no agent's name breaks mid-word: the cards run to 1120px in one row, or stand in two where that is too narrow, shorter in a low window (#2806).
- Setup cards first all read "Checking…", then reveal one by one: 900ms, then 260ms apart. GitHub answers with the first.
- Card states and words: Checking…, Ready (tick), Sign in, Install, Installing… (spinner), Finish signing in (spinner), Install by hand. Failed carries its error in a tooltip.
- With one agent ready and `gh` ready, it moves on by itself after 1600ms.
- fx is not offered on Windows. On Windows, Claude Code and pi install Git first.
- Install answering `no-privilege` hands over to a terminal. The card rechecks when the window regains focus.
- An agent with more than one auth option opens "Sign in to X" (login or API key) first.
- `gh` sign-in is a terminal on Mac and an in-app dialog elsewhere. `no-brew` or `no-installer` opens cli.github.com.
- Gate: always dark. Three 220px cards (GitHub, Google, Email), 2px apart, striped 60px tiles along the bottom, headline 36px light indented 102px (0 below the large breakpoint).
- Gate words: "Welcome to Dray / Pick an account to sign in with."; revoked "You've been signed out"; required "Your agents are still running in the background / Sign in to keep using Dray."; failure in red label; offline "Check your connection, or skip for now."
- Gate: "Last used" tag on the method last used. Email card faded with "Coming in the next few days" when `emailOff`.
- Waiting view: "Finish signing in in your browser." with waiting, "Open again" and "Cancel" cards; the last two dim once the browser is back.
- Skip is a quiet link under the cards; offline it is a fourth card. It persists (`dray.signInSkipped`) until a sign-in.
- Gate over the app (Settings "Sign in" or the nudge): app stays mounted, focus is blurred, all keys outside the gate are swallowed.
- Sign-in becomes required after 3 distinct days of use plus one merged task PR, for a reader who skipped. It applies at launch or on focus after 10 minutes away. Skip returns only for errors other than `cancelled` and `timed_out`, and only for that run.
- While loading: a machine signed in last time draws the app at once; anyone else sees an empty black frame. Account state is re-read every 60s and on reconnect. The window takes focus when sign-in lands.
- Dev builds have no gate unless `VITE_DRAY_SIGN_IN=1`.
- While any of these pages is up, closing the window or Cmd+Q quits at once, no dialog.
- Bot pages: keys and focus never reach the app underneath. Key hints sit at 512px from the top on every page.
- Face page: looping carousel; middle face 200px, neighbours 112, 80, 56px with fading opacity; 500ms slide; arrows and Enter; click a side face to move to it.
- Colour page: ring of dots at 136px radius (20px, picked 36px with tick); 300ms cross-fade and a 1.06 pop; a re-pick mid-fade reverses without jumping.
- Name page: 48px input, max 40 chars, Tab cycles Max, Sky, Developer, CTO; Enter is ignored when blank; save errors show in red.
- Agent page only with two or more agents ready: arrows switch agent; provider and model segments; at most 5 models. On fx, Done waits for the provider switch.
- Import page only when sessions were found: folders all switched on, up/down, space toggles, Enter imports (spinner), Esc "Not now". Importing anything skips the first-task page.
- First task: "You were working on <repo>." with a repo switcher (20 max); up to 3 issues and 2 own open PRs, else suggestions; a last row "Or tell <name> what to do"; "Looking at …" while loading; Esc is "Not now".
- Finish: `greet_next` says "Hi <reader>, I'm <bot>…", then the app opens that chat, sets agent then model (one per render), sends the task and focuses the composer.

**Snapshots.**
- `welcome-wordmark`, `welcome-text` (frozen times).
- `setup-checking`, `setup-mixed` (ready, sign in, install, failed).
- `gate-first`, `gate-required-no-skip`, `gate-offline`, `gate-waiting`.
- `bot-face`, `bot-colour`, `bot-name`, `bot-harness`, `bot-import`, `bot-first-task`.

**Hard in a native toolkit.** The wordmark light is a CSS mask with a moving gradient. Text rises with a blur filter. The carousel uses separate timing for move and scale. Sound needs a decoded sample with a scheduled gain ramp and a synthesized shimmer with a reverb.
