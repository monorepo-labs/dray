# Changelog

What each release changed, newest first, in terms of what you'd notice using it.
The release job reads the matching section into the GitHub release notes, and
drayhq.com/changelog and the app's Settings → Changelog are built from this
file, so it is what a release says about itself — not a second description of
it. GitHub's generated commit list is appended below it.

Format, which the site's parser ([changelog.ts](../web/src/lib/changelog.ts))
reads:

- `## <version> · <date> · notify` — date is `YYYY-MM-DD`. `notify` raises a
  card in the app for people who update to it; leave it off and the release is
  listed quietly.
- A version ending in `-beta.N` shows in the app to readers on Beta alone, and
  never on drayhq.com/changelog. `1.0.0-beta.N` is the desktop app being
  rebuilt, whose first stable version is 0.53.0: they come right before it, and
  above every `0.52.x`.
- `### New`, `### Improved`, `### Fixed`. Any other heading reaches GitHub
  only.
- `- **Title.** Description.` or a plain one-liner.
- An image or video goes on its own line, indented under its item:
  `![](changelog/servers.mp4)`. The file lives in `apps/web/public/changelog/`
  and is served by drayhq.com.
- A bigger feature can be a highlight: a page of its own in a dialog the app
  opens after an update, with the item's first image or video, its title and
  its text. Mark it with a comment under the item, which GitHub and the site
  hide: `<!-- highlight: desktop, ios, android -->`, naming the apps it is for.
  Add `· action: Label → target` for a button on its page, where target is
  `new-task`, `new-bot`, `settings/<tab>` or an `https://` link. Add
  `· required` for something the reader must do, such as pairing again: the
  desktop draws it first, across the page, marked Action needed, and leaves it
  out of the heading's count. `· required if remote-access · otherwise: Title`
  asks it only of a reader whose machine has Remote access on, read off its
  own server as the page opens; anyone else gets a plain card under that
  title, with no action, and `· otherwise image: changelog/<file>` gives that
  card a picture of its own. Keep the text
  to a line or two. A release with no highlights for an app gets the small
  card there instead, when it carries `notify`.

## 0.54.4 · 2027-01-01

### Improved

- **More videos play on a Mac.** WebM, MKV, AVI, AV1 and VP9 videos now play in
  a chat, in the full view and in a file's tab.
- **Sign-in cards copy the code for you.** Pressing Open copies the code, says
  so, then opens the browser.
- **The in-app browser uses less memory.** When it passes 2 GB, hidden pages
  that agents left unused for 5 minutes go to sleep, even while the agent works.
- **Extensions are always one press away.** Their icon shows in the browser bar
  before you have any, and opens the store. The bar has new icons too.
- **A Dray server limits connections that haven't signed in.**

### Fixed

- Sound-only MP4, MOV and WebM files play, and a file that can't be played says
  so in place of a black box.
- Opening a folded step or group in a chat no longer jumps to the bottom.

## 0.54.3 · 2026-12-31

### Improved

- **A bot's chat says when a routine didn't run.** A row shows when one was
  missed, stopped at its time limit or failed. Click it to open the routine.
- **New bot installs a missing agent.** Pick one the server doesn't have, and
  Dray installs it and signs you in first.

### Fixed

- **Pictures keep loading while a turn runs.** In a long turn, the later ones
  stayed grey.
- **A crashed page in Dray's browser says so, with a Reload button.** It used
  to freeze on its last picture.

## 0.54.2 · 2026-12-30 · notify

### New

- **Chrome extensions in Dray's browser.** Password managers, ad blockers and
  more, from the Chrome Web Store. Agents can't use them, and can't see a page
  your password manager filled until the form is sent and the page has moved
  on.
  ![Three extensions, each switched on: uBlock Origin Lite, Bitwarden and Dark Reader](changelog/browser-extensions.png)
  <!-- highlight: desktop · action: Add one → settings/browser -->
- **Put your bots in spaces.** Settings → Spaces lists them above your
  projects. A bot in no space now shows under All Spaces only.
  ![Two spaces, Work and Home, with three bots' faces in each](changelog/bot-spaces.png)
  <!-- highlight: desktop · action: Open Spaces → settings/spaces -->
- **TinyASR: 35 MB, fast dictation model in 75 languages by Telegram.** One
  language at a time. The fastest model here, but it makes more mistakes than
  Parakeet.
  ![The TinyASR model with its language menu open: English, Hindi, Spanish](changelog/tinyasr.png)
  <!-- highlight: desktop · action: Get it → settings/transcription -->

### Fixed

- **A finished routine no longer notifies your phone by itself.** Only its
  bot's message does.
- **Antigravity can run `dray` commands in Auto on a Mac.**

## 0.54.1 · 2026-12-29

### Improved

- **Mark as read on every message in the Feed.** One that ends in a question
  has it too: the question closes, and its bot or task is told nothing.
- **What's New has real buttons.** They were small grey links.

## 0.54.0 · 2026-12-29 · notify

### New

- **Feed: everything that needs you, in one place.** Questions, permission
  prompts and finished work from your bots and tasks. Off until you turn it on
  in Settings → Labs.
  ![Two posts in the Feed: the CEO's December numbers, liked, and the Developer asking whether pricing opens on annual or monthly](changelog/feed-posts.png)
  <!-- highlight: desktop · action: Turn it on → settings/labs -->
- **New bot shows who is signed out.** Pick a signed-out agent and you sign it
  in there. OpenCode's free models need no sign-in.

### Improved

- **Dray takes about a third less disk space.**
- **Browser pages free their memory sooner.** One only an agent used sleeps 5
  minutes after its task ends, one you looked at after 15.
- **Lessons and started tasks fold together.** Several in a row show as one
  line in a bot's chat, and open at a click.
- **Dray Island's message bubbles leave after 10 seconds**, whatever their
  length. One being read aloud stays until it is done.

### Fixed

- **Dray Island no longer keeps every picture in memory.** Twenty screenshots
  left it at 632 MB, and now 177 MB.
- **Phones know your computer runs the app.** Its row names it right and says
  when an update is out.
- Words typed while a bot's routine saves are kept.

## 0.53.1 · 2026-12-28 · notify

### New

- **A glow while you dictate a new task.** It rises with your voice, and your
  words arrive on a wave of light.

### Improved

- **Dictated words arrive sooner on Mac.** About a quarter of a second faster.

## 0.53.0 · 2026-12-28 · notify

### New

- **Less memory, more speed (Rewritten in Rune).**
  ![Memory 785 to 157 MB, Open remote task 226 to 91 ms, Open app 1.06 to 0.5 s, Open long task 169 to 92 ms](changelog/less-memory.png)
  <!-- highlight: desktop -->
- **MCP has its own page in Settings.** See which assistants are connected to
  your account, and connect another.

### Improved

- **Tasks on other machines open at once.** Their chat shows as you click,
  even with a long turn running.
- **Long lists of subtasks fold.** A bot's Tasks tab shows a task's first
  three, and the rest at a click.

### Fixed

- **Updates finish on Windows.** Restart to update no longer closes Dray and
  leaves it on the old version.
- **A sandbox checks your key.** One its vendor refuses is no longer saved as
  signed in.

## 1.0.0-beta.4 · 2026-12-28 · notify

### New

- **MCP has its own page in Settings.** See which assistants are connected to
  your account, and connect another. It was at the foot of Servers.

### Improved

- **Long lists of subtasks fold.** A bot's Tasks tab shows a task's first
  three, and the rest at a click.

### Fixed

- **Settings carry over on every Windows machine.** On some, none came along
  from the old app.
- **A sandbox checks your key.** One its vendor refuses is no longer saved as
  signed in.
- Agent names stay in one piece when you first set Dray up.

## 1.0.0-beta.3 · 2026-12-27 · notify

### Improved

- **Tasks on other machines open at once.** Their chat shows as you click,
  even with a long turn running.
- **Dray uses far less memory.** Pictures and videos you've scrolled past no
  longer pile up.
- **Working bots use less CPU.** Several at work cost little more than one.

### Fixed

- **Question cards stay clear.** The composer no longer covers a tall one, and
  a long question opens at its start.
- A chat says when the connection to its sandbox is lost, and Try again works
  for a machine reached through another.
- In a stopped sandbox's chat, you can scroll back to the first message.
- The microphone closes when Dray Island goes away.

## 1.0.0-beta.2 · 2026-12-26 · notify

### Fixed

- **Dray Island shows every machine.** Your bots and tasks from all your
  machines are back, and you can dictate from it.
- **Browser is smooth again.** Scrolling and anything else that moves on a
  page no longer stutters.
- **Agents browse in your tabs.** You can watch an agent work in its task's
  own browser tab again.
- **Debug window closes.** On a Mac, the DevTools window can be closed,
  moved, resized and typed in. So can the ones for printing and for picking
  a file or a colour.
- **Pictures show in every chat.** Pictures and videos on another machine
  show in a bot's chat and in tasks.
- Videos on another machine play when you open them.
- Phone alerts wait while you're at your computer.
- Signing in to an agent opens your browser again, with no code to type.
- On Linux with no graphics driver, web pages show instead of a blank tab.

### Improved

- GitHub sign-in gets a fresh code by itself when the old one lapses or the
  connection drops.
- On Ubuntu 24.04, Dray installed from the .deb runs its browser in
  Chromium's sandbox.

## 0.52.3 · 2026-12-26

### Fixed

- Double-clicking **Restart to update** on Linux no longer leaves an
  AppImage that can't start.
- On Linux, Dray no longer opens as if it were new when you reopen it right
  after it was killed.
- On Windows, Dray installed from the MSI and set to Beta keeps getting
  updates from Stable.

## 0.52.2 · 2026-12-25

### New

- **Quit with Ctrl+Q on Linux.** It opens the same dialog as the close
  button, and you can change it in Settings › Shortcuts. In the terminal,
  Ctrl+Q still goes to your shell.

### Improved

- Very long replies no longer freeze the chat while they stream, even with
  thousands of lines and no blank line.
- An agent update still running after 5 minutes is stopped and undone, so
  the agent keeps working as before.
- Quitting in the middle of a reply keeps the text written so far, marked
  as cut off.
- In Dray's browser, Ctrl+click, ⌘+click or middle-click opens a link in a
  new tab. Add Shift to go straight to it.
- Italic text is now slanted, and bold, italic and code inside each other
  show right in messages you send.

### Fixed

- Scrolled up in a chat, you stay exactly where you are when a reply lands
  and the work above it folds.
- Dragging a pane's edge no longer ends in the crash screen.
- A follow-up sent while its machine is down is kept in that chat's
  composer, and is never sent twice.
- A connection that is fine is no longer dropped after your computer
  freezes for a few seconds.
- The `@` file menu no longer stays blank on a big project's first scan.
- Cancel on a page's "Leave site?" keeps the tab and what you typed, and
  closing a tab while its page asks something no longer quits Dray.
- A bot's waiting tasks and Tasks tab stay filled while the sidebar shows
  settled tasks.
- Closing an agent's sign-in while its code is checked ends that sign-in.
- Remote access, API keys, sign-outs and model downloads say why when they
  fail.
- A pull request says its checks are still running instead of "something
  is red" or "Ready to merge", and a failed merge keeps its error on
  screen.
- The changes panel no longer misses an edit made in the same second a file
  was staged.
- A new worktree task no longer starts from an old commit when another one
  is being made.
- Text you select in a reply stays selected as the reply grows and lands,
  and select all in a chat selects only that chat.
- Clicking a quote of an older message goes to that message.
- Old terminal output shown again no longer types into your shell.
- On Linux, an open browser page no longer keeps a CPU core busy, page
  dropdowns stay open, "Leave site?" stays on top, and typing in the
  address bar no longer goes to the page.
- On GNOME, Dray no longer ignores clicks made while another app's window
  is in use.

## 0.52.1 · 2026-12-24

### Improved

- Dray uses far less CPU in the background while many tasks are busy, and
  far less network when they run on another machine.
- A message whose agent fails to start stays in the chat, with the reason
  under it.
- Deleting a worktree also counts ignored files like `.env` and every
  commit it would take, and says so when it couldn't check. Merging from a
  PR card asks first when the worktree holds unsaved work.
- Start task works on GitLab issues, and clones the project if you don't
  have it.
- When the connection drops while you create an issue or post a comment,
  Dray says it may have gone through, so you can look before trying again.
- A bot can't be moved to another machine while it or one of its routines
  is working, and a move that gets cut off never leaves two of it running.
- Dray's MCP has a shorter address, https://mcp.drayhq.com. The old one
  keeps working.
- On Linux, a missing `gh` links to GitHub's install guide.
- `dray --machine <name>` works with `transcription`.

### Fixed

- Passphrase and secret fields keep focus while you try one and after.
- Buttons in the notices above the composer no longer send what you typed.
- Sending again after the link to another machine drops no longer sends
  the message twice.
- Chats, cards and the sidebar stay right when a machine drops and
  reconnects.
- Messages queued behind a running turn are no longer lost when Dray stops.
  They show in the chat as not sent.
- A full disk no longer loses replies.
- A task no longer stays running for good after you press Stop, and its
  permission card goes away.
- Sending while Dray updates an agent waits for the update instead of
  failing.
- Switching branch and then project no longer shows or changes the wrong
  project's branch.
- Routines keep their time across clock changes and time zones, and no
  longer run twice.
- "Continue when the limit resets" still runs after your computer sleeps
  through the reset.
- Editing a sandbox base before its page loads no longer wipes its saved
  setup.
- Sandboxes are no longer left running after a cancelled or failed build,
  and a task can start while its base is being rebuilt.
- A status you pick on an issue no longer jumps back, a comment no longer
  posts twice or disappears, and the New issue form keeps its text.
- `dray terminal run` waits for the command's output, and works on Windows
  with no terminal tab open.
- Fork in new worktree no longer shows on agents that can't do it.
- An update whose download is cut off no longer stays stuck at its last
  percentage.
- On Linux, opening Settings › Agents no longer asks for your keyring
  password, and clicking a notification opens the chat with dunst.

## 0.52.0 · 2026-12-23 · notify

### New

- **Use Dray from any agent with its MCP.** Add
  https://mcp.drayhq.com/mcp to Claude, ChatGPT, Grok Bot or any agent
  that takes MCP servers, and start tasks, check on them and pass on
  your answers from there.
  ![Claude, ChatGPT and Grok Bot, side by side on one address: mcp.drayhq.com/mcp](changelog/mcp-address.png)
  <!-- highlight: desktop · action: Open Servers settings → settings/servers -->
- **Connect Jira, Trello or any issue tracker.** Add Jira or Trello as a
  plugin, or build one for any other tracker, and work from its issues
  in Dray.
  ![Jira, Trello and an open slot named Any](changelog/trackers.png)
  <!-- highlight: desktop · action: Open Integrations settings → settings/integrations -->
- **A winter scene for Christmas.** Snow, lit trees and two snowmen on the
  New task page from December 24 to January 3. Turn it off with the
  snowflake, or in Settings › Appearance.
- **Make issues from Dray.** Create an issue or comment on one without
  leaving the app, on Linear, GitHub, GitLab and plugins that allow it.

### Improved

- The Issues page switches between your trackers from its title, and long
  lists load as you go.
- Agents on your servers and sandbox bases keep themselves up to date.
  Update agents, in a server's or base's menu, checks right away.
- Typing, opening chats and the sidebar stay quick with many tasks, and
  Dray uses less CPU when idle.
- Sending is much faster in projects with many or very large untracked
  files.
- New worktree tasks start sooner on Claude Code and Codex.
- Machines reconnect within seconds when your network changes or your
  computer wakes, and their replies arrive more evenly.
- A sleeping machine no longer slows down every `dray` command.
- Files you attach on the New task page stay when you switch project.
- On Windows, onboarding can install agents and tools on more PCs, says why
  when it can't, and installs omp in seconds.
- Dray Island on Linux and Windows shows the chat's last messages, saves a
  draft with Ctrl+S, reorders queued rows by dragging, changes a new task's
  agent, model, effort, project and worktree from the keyboard, and opens
  sooner.
- A skill a bot saves is one Learned row, and View diff and Undo take the
  whole skill.
- `dray bot new` takes `--harness`, `--model` and `--effort` for the bot's
  first chat.

### Fixed

- Long running turns no longer freeze the window.
- A running turn no longer jumps back and rolls down again, or moves the
  chat while you're scrolled up.
- Files with spaces or symbols in their name open from the message, reach
  the agent, and can be picked with `@`.
- An attached file you've since edited is sent as it is when you attach it,
  not as an older copy.
- Messages sent while a task is starting are no longer lost, and no longer
  start a second agent.
- A task working on its own Boat sandbox is no longer stopped mid-work.
- Agent37 bases clone private repos you can read, and large repos get more
  time.
- A secret card you've answered no longer comes back, and its machine
  picker no longer covers the switch beside it.
- A pi task started while signed out says why, and works once you sign in.
- pi waits for your answer to a question instead of failing after 30
  seconds.
- A new task's PR tab no longer opens an old task's merged pull request.
- A draft that fails to start no longer leaves a second task behind.
- A bot no longer posts a tool's name as its reply.
- Question cards keep the keyboard when you open their task.
- "Continue when the limit resets" only runs when the limit stopped a turn.
- A machine that doesn't answer behind another server says so, instead of
  blaming Tailscale.

## 0.51.3 · 2026-12-21

### Improved

- Agent and bot replies preview any picture or video path they name, with
  or without `@`, from any folder.
- The dictation beam follows your voice clearly, even a soft one, and
  fades out when you stop.
- When a Tailscale machine doesn't answer, Dray says which side is down:
  Tailscale off here, the machine offline, or Dray not answering on it.
- Dray Island shows one picture per bubble, with a stack under it when a
  reply names more.
- A bot's reply to another bot shows as its "Replied to" line alone in
  Dray Island and on iPhone too.
- Sign-in requests draw their own card on iPhone, with Open and Done, a
  device code to copy, or a code to paste back. On Android the card shows
  the whole address.

### Fixed

- A bot no longer gets nudged about a stalled task it already settled.

## 0.51.2 · 2026-12-19

### Improved

- Dictating shows a red dot and a timer, with a beam along the composer's
  bottom edge that follows your voice. Press Esc once to arm Discard, and
  again to throw the recording away.
- Once a week, each bot with routines checks them for runs that keep
  finding nothing, fixes what it safely can and asks about the rest.

### Fixed

- When a bot answers another bot's question, its own chat shows a
  "Replied to" line instead of the whole reply again.

## 0.51.1 · 2026-12-19

### Improved

- Import brings in Antigravity conversations too, and they resume in
  Antigravity with their old context, model and effort.
- The secret card's key menu lets you pick any saved secret, on any
  machine, whatever name the task asked for.
- An omp or pi task started without picking a model shows the model omp
  actually runs, and keeps it when a model list comes back short.
- Settings › Import keeps its last scan, so coming back shows the lists at
  once while a fresh scan runs.
- `dray terminal` reaches a chat's terminal tabs on other machines.
- Island bubbles draw the images a bot's reply names, and the voice no
  longer reads file paths aloud.

### Fixed

- omp no longer hangs at startup on Boat sandboxes.
- Antigravity's Auto stance works again on agy 1.6.
- `dray session settle --delete-worktree` settles a task with no worktree
  of its own instead of refusing it.

## 0.51.0 · 2026-12-19 · notify

### New

- **Import your existing sessions into Dray.** Import sessions from Claude
  Code, Codex, pi, omp, OpenCode, Grok and fx, and carry on any of them
  here.
  ![Claude Code, Codex, pi, omp, OpenCode, Grok and fx, flowing into Dray](changelog/import-sessions.png)
  <!-- highlight: desktop · action: Open Import settings → settings/import -->
- **Keep your API keys in an encrypted vault.** Save the keys your agents
  ask for, encrypted on the machine you pick, and use them from your
  others.
  ![OPENAI_API_KEY, its value hidden as dots, a blue lock beside it](changelog/vault-key.png)
  <!-- highlight: desktop · action: Open Vault settings → settings/secrets -->
- **omp is built in.** Pick it like any agent, with its models, plans and
  questions. No command to add.
  ![omp's logo, a π in its pink-to-cyan gradient](changelog/omp-logo.png)
  <!-- highlight: desktop · action: Open Agents settings → settings/accounts -->

### Improved

- Imported sessions resume in their own agent with their old context,
  model and effort. Import works from one machine onto another, and
  onboarding offers it once.
- A server's vault locks after a restart. The secret card asks for the
  passphrase right there. Settings › Vault shows a card per machine, with
  Lock, Change passphrase and Reset vault.
- Save to Vault names the machine it saves to. A bot's task can save to
  its own machine or the bot's.
- omp signs in and runs on Boat sandboxes and Dray Cloud, and its
  subagents show in the subagent panel with Stop.
- The new tab's Terminal card has a menu: open a terminal in the task,
  in any task tab open in a bot's row, or on any other connected machine.
- When a bot answers another bot's question, its chat marks the answer
  "Replied to" with that bot's name. On iPhone and Android too.
- `dray session new --machine boat --project owner/repo` starts a task on
  a sandbox with no checkout on your machine.

### Fixed

- Dray no longer spikes the CPU while it retries machines that are
  stopped or gone.
- Bot onboarding no longer freezes when What's New opens under it after
  an update.
- A draft's autosave is no longer lost to a reload.
- Queued messages no longer show stale or swapped.
- Permission cards are no longer dropped, or brought back after you
  answered them.
- The Changes panel no longer misses a turn's last write.
- A hung `gh` no longer freezes the sidebar's PR marks until restart.
- `dray login` during a browser sign-in no longer leaves a second server
  row.
- A run of calls to one MCP tool reads "MCP Computer Click", not the
  tool's raw name.

## 0.50.0 · 2026-12-18 · notify

### New

- **Run any agent that speaks ACP, even your own.** Add one from the ACP
  registry or as your own command, like omp, and give it tasks like any
  other agent.
  ![The logos of the 44 ACP agents Dray runs, from Amp, Cursor and Gemini CLI to OpenCode, Grok Build and fx](changelog/acp-agent-logos.png)
  <!-- highlight: desktop · action: Open Agents settings → settings/accounts -->
- **Plug in any sandbox provider.** A plugin brings a provider in beside
  Boat, and tasks run on it the same way. Cubicle is the first.
  ![Boat, Instabox, Agent37 and E2B, Cubicle plugged in, and an empty slot for yours](changelog/sandbox-plugins.png)
  <!-- highlight: desktop · action: Open Sandboxes settings → settings/sandboxes -->
- **Browser profiles keep you signed in.** Select different profiles per
  workspace.
  ![Three browser profiles, each with its own face: Default for every task, Work for a space, Personal](changelog/browser-profiles.png)
  <!-- highlight: desktop · action: Open Browser settings → settings/browser -->
- **Hear your bot, see its messages on any screen you're on.** Turn on
  Labs to hear bot replies read aloud and see them pop up as message
  bubbles. Hold the island's key to talk, let go to send.
  ![A bot's face with its replies beside it in blue message bubbles, and Hold to talk and Read aloud under them](changelog/island-labs.png)
  <!-- highlight: desktop · action: Open Labs settings → settings/labs -->
- **A task can ask you to sign in.** It shows a link to open, a device
  code to copy, or a box to paste a code back into, instead of a secret
  card you type "done" into. On Android too.
- **A plugin marketplace.** Settings › Sandboxes lists plugins to install,
  update and remove, and `dray plugin add <name>` installs one from the
  command line.

### Improved

- Agents added through ACP list their own commands in the `/` menu, can
  be forked, take a message mid-turn where the agent allows it, and ask
  their questions and plan approvals on the question card.
- The machine picker lists every machine for a GitHub project. Pick one
  without the project and Dray clones it there when you send. On iPhone
  and Android too.
- iPhone lists every connected sandbox account in Settings and New task,
  two on one provider included.
- Dray Island on Linux and Windows gets Labs too: voice replies, message
  bubbles and hold to talk. It draws bot faces as the Mac island does.
- In a bot's row, + → Terminal lists the bot's open task tabs, so you can
  open a terminal on any of them.
- A bot whose `AGENTS.md` grows past its limit tidies it itself instead
  of asking. Each change shows as a Learned row you can undo.
- Screenshots and videos from a bot's task on another machine are copied
  into the bot's chat, so they play at once and outlast the sandbox.
- Videos in chat seek faster, and Linux recordings run at a steady 30 fps.
- A sandbox base build that runs out of memory moves up a size and runs
  the step again. A Rust project's base also compiles its tests, so a
  task's first `cargo test` starts warm.

### Fixed

- Clicking a link in a terminal opens it in Dray's browser, with no
  dialog. ⌘-click (Ctrl-click on Linux and Windows) opens your own browser.
- A terminal for a bot's task runs on the task's machine, in its worktree,
  not in the bot's folder.
- A bot's task on another machine keeps reporting after that machine
  comes back on a new address.
- A bot's reply no longer goes missing from a turn opened by a subagent
  reporting back.
- Sandbox base builds longer than 30 minutes are no longer stopped
  halfway.
- A Boat sign-in stays up while it waits for your code. One that can't
  finish says it expired and offers Start again.
- Starting a task on Boat no longer fails after six minutes with "wrong
  token".
- A fresh Boat sandbox no longer comes up on a login screen.
- Signing in an ACP agent run through a command like `node agent.js`
  works from the terminal.

## 0.49.2 · 2026-12-16

### Fixed

- GitLab issue tags on a host with capitals, or on a long group path, link
  and open. Tags saved by an older build still open, and an issue lists
  the tasks linked under either spelling.
- Signing Codex in on a remote server shows a code to enter in your own
  browser, instead of a sign-in link that only worked on that server.
- Settling a task on a Boat sandbox answers as soon as the sandbox is gone,
  instead of waiting two minutes and reporting a failure.

## 0.49.1 · 2026-12-16

### Improved

- The `/` menu opens after a space anywhere in your message, not only at
  the start. Mid-message it lists the skills and commands Claude Code can
  run there.
- Picking Terminal always opens a new tab. Agents use an idle terminal, or
  open a new one, and never type into a busy one. Settling a task closes
  all of its terminals.
- Long branch and worktree names show in full on hover, in the new-task
  branch picker and the titlebar.
- `dray sandbox` connects Instabox, Agent37 and E2B as well as Boat, and
  lists every account.
- Onboarding's bot faces slide steadily from one to the next, without a
  blink on each switch.

### Fixed

- A command picked after blank lines in the composer is coloured like one
  at the start.
- Tasks on a Boat sandbox branch in the base's checkout again instead of
  each getting a worktree and a fresh build.

## 0.49.0 · 2026-12-15 · notify

### New

- **Make your bot during setup.** After onboarding's setup, pick Dray
  Bot's face, colour, name and agent, then start its first task from your
  issues, pull requests or repos. Picking a colour fades the face to it.
- A task's + menu opens a terminal on any machine you're connected to, not
  only the one running the task.
- Signing an agent in, from onboarding, a new bot, a sandbox base, cloud
  bots or an expired login, now asks whether to use the agent's own sign-in
  or an API key. Claude Code takes an Anthropic API key.
- In Dray Island, dictating to a bot shows that bot's face in the orb's
  place, listening as you speak.

### Improved

- Clicking an issue on a chat's issue card opens it in the chat's side
  panel instead of the Issues page.
- The Subtasks card shows an orb on every row, blinking while a subtask is
  idle.
- On Windows, agent installs no longer stop at five minutes on a slow
  connection. They stop only when the download stalls.
- The Attachments panel uses far less memory on chats full of large
  screenshots.

### Fixed

- A bot no longer posts the same reply twice when Claude Code nudges it
  after a silent last step.
- A bot's task on another machine reports again after it is settled and
  unsettled.
- No grey scrollbar above the composer in a task chat with a side panel
  open.
- Opening a terminal on another machine no longer moves the session there.
- Antigravity's sign-in now reads as done on Windows.
- gh sign-ins ask for the workflow scope, so tasks can push changes to
  GitHub Actions workflows.

## 0.48.1 · 2026-12-14

### Fixed

- On Windows without winget, setup installs Git, gh and Node.js from their
  own official installers instead of stopping at "Install by hand".

## 0.48.0 · 2026-12-13 · notify

### New

- When an MCP server asks Claude Code to confirm something, Dray shows
  Accept and Decline instead of refusing it.
- On Windows and Linux, setup installs gh, Git, Node and your agents for
  you, and each agent signs in from your own terminal.
- `dray session new --size 8cpu-16gb` picks a bigger sandbox machine for
  one task, for builds that run out of memory on the default size.

### Improved

- Your own messages stop at three lines, with the rest behind Show more.
  In task chats they take the same fill as in a bot's chat.
- A bot's Tasks tab nests subtasks under the task that started them.
  Subtasks no longer appear in Waiting on you.
- Chats full of screenshots use less memory: pictures far off screen wait
  as placeholders until you scroll near them.
- Bot faces and the idle orb stop redrawing a chat at rest.
- The setup song plays quieter.

### Fixed

- A subtask working on its parent's branch no longer shows a second PR
  mark or Merge button, or posts its parent's merge card.

## 0.47.0 · 2026-12-13 · notify

### New

- **Several sandbox accounts per provider.** Settings › Sandboxes holds as
  many as you like, two on Boat included, each with its own sign-ins and
  bases. Add sandbox sits beside the page title, and New task's machine
  menu lists every account.
- A new sign-in on a sandbox account reaches every base it already has,
  not only bases built after it. A base reads Updating while it takes it.
- `dray sandbox` works with every sandbox account on a server: `ls` lists
  them all, and each command takes `--account`.

### Fixed

- Messages queued while an agent works reach it in the order you sent
  them.
- Settling a task no longer stops a turn a message has just started.
- A message sent to a settled task is refused with a note to unsettle it,
  instead of running an agent nobody sees.
- A message queued behind an agent that died shows as failed, not pending
  forever.
- A sandbox task machine that fails to start, or whose server stops while
  it starts, no longer keeps running on your sandbox account.
- Waking a task on Instabox, Agent37 or E2B no longer hangs for six
  minutes.

## 0.46.1 · 2026-12-12

### New

- Start a task with **No project**. It runs in a fresh scratch folder on
  the machine you pick, from the composer, a bot or
  `dray session new --no-project`.

### Improved

- The Issues page lists GitHub issues that involve you across all your
  repos, even with no project attached.
- A message one agent sends another shows as one line in the chat, with
  Show more.
- A new bot gets a white face unless you pick a colour.
- Bot faces draw dark eyes on every colour in the dark theme.
- A failed sandbox base step shows its error instead of the install
  command, and a Log button opens its full output. Android projects are
  detected too.
- Codex asks before running an MCP tool instead of refusing it.

### Fixed

- A secret card from a task whose sandbox has stopped can be closed, and
  answering it wakes the sandbox.
- A Files tab added in a bot's chat opens the bot's folder, not its
  newest task's.
- A bot whose turn ended on a reaction alone shows a small unread dot,
  not an empty red badge.
- Two machines sharing a sandbox account no longer delete each other's
  base.
- When a Grok hook blocks your prompt, the chat says so instead of
  showing nothing.

## 0.46.0 · 2026-12-11 · notify

### New

- **Your bots got plastic surgery.** Pick from ten shapes and twelve
  colours, and see at a glance when a bot is working.
  ![Three bots, Developer, Designer and CTO, each a different shape and colour, Developer working](changelog/bot-faces.png)
  <!-- highlight: desktop -->
- **A terminal in every task.** Open one beside the chat, and your agent
  can use it too.
  ![A Terminal tab picked beside Chat, a dev server running in it](changelog/terminal-tab.png)
  <!-- highlight: desktop -->
- **Use your own Instabox, Agent37 or E2B.** Connect your account, and
  tasks run in its sandboxes, as they do on Boat.
  ![Boat, Instabox, Agent37 and E2B listed, Instabox picked](changelog/sandbox-accounts.png)
  <!-- highlight: desktop · action: Open Sandboxes settings → settings/sandboxes -->
- **Sandbox bases set themselves up.** Dray finds what your project needs,
  builds the base, and fixes what fails.
  ![A project's base, its build steps done, Auto fix among them](changelog/base-build.png)
  <!-- highlight: desktop · action: Open Sandboxes settings → settings/sandboxes -->
- **Dray works with GitLab.** Your GitLab issues and merge requests, with
  merge requests on the Pull requests page.
  ![GitLab, with its merge requests and issues side by side](changelog/gitlab-requests.png)
  <!-- highlight: desktop -->

### Improved

- A task that starts subtasks shows them: an asterisk marks each one in a
  bot's Tasks tab, and a Subtasks card above the composer opens them.
- The `&` task picker in a bot's chat shows each task's face.
- A pull request with conflicts shows as a red dot on its mark in the Tasks
  tab.
- pi and OpenCode write titles and run background checks on a cheap model
  from the provider you are signed in to.
- Replying to a message hands the agent its id instead of a long quote.
- Dray's window refuses scripts that do not come from the app itself.

### Fixed

- A message that does not answer an open question no longer takes it off
  Waiting on you.
- A stopped Boat or Cloud task machine no longer shows a red error on the
  Pull requests page.

## 0.45.0 · 2026-12-10 · notify

### Improved

- **Share links run through Dray's own relay.** A link carries its own key,
  so only someone you send it to can open it, and sharing again keeps the
  same address. A link shared before this update ends; share again for a
  new one.
- The sidebar's icon rail has Settle, and Unsettle on a settled session, in
  a session's right-click menu.
- Waiting on you skips a task while its own tester is still working, and
  shows a row only once it says what it needs.
- Dray's connections now offer post-quantum key exchange.

### Fixed

- Browser tabs on Linux close again, with Ctrl+W, ×, or when idle.
- A Boat task started through another server keeps its chat after a
  restart, while its sandbox sleeps.
- Right-clicking a bot no longer selects sidebar text.

## 0.44.0 · 2026-12-09 · notify

### Improved

- **Boat tasks start in about 2 seconds.** With Boat picked in New task,
  the machine, the clone and the agent start while you type, so a sent
  task answers in about 2s instead of 15 to 20.
- A sleeping Cloud bot's chats show from cache, even after a restart, and
  sending wakes the machine and delivers your message.
- Sidebar and panel edges are easier to grab, and the resize cursor stays
  put while you drag.

### Fixed

- Open questions no longer pin to Waiting on you while the question is
  still on screen, or after you've replied or the bot asked it again.
- Long dictations keep every word, and a recording is kept with
  Transcribe again until its text is sent or discarded.
- Update checks no longer fail on GitHub's rate limit.

## 0.43.0 · 2026-12-09 · notify

### New

- **Rebuild and update project bases.** In Settings → Sandboxes each ready
  base has Rebuild, and Update Dray when its Dray is behind, with Update
  all once two or more are. Auto rebuild in a base's ⋯ menu rebuilds it
  daily or weekly.
- **Bots read other bots' memory.** When a bot's own memory has nothing,
  it looks through the other bots' memory on its machine, and on your
  other machines linked to the same org. It asks you about what it finds
  before acting on it or saving it.

### Improved

- The Cloud bots machine updates itself to the newest Dray when idle,
  never mid-turn or mid-task.
- Settings → Agents with Cloud picked wakes a sleeping Cloud machine and
  shows its accounts.

### Fixed

- Boat shows in the composer's machine picker when the Boat key is kept
  on another server, and the task starts there.
- A project whose GitHub remote is an SSH host alias, or isn't named
  `origin`, counts as GitHub.
- Onboarding's agent cards wrap long names like Claude Code instead of
  cutting them off, now that Antigravity is listed there too.

## 0.42.0 · 2026-12-09 · notify

### New

- **Reply to a message.** Reply sits beside React on a bot's messages and
  a task's. The quote rides above what you send, and a click on it jumps
  back to the original. A two-finger swipe right on a message replies too.
- **Open questions in Waiting on you.** A question an agent asked and you
  haven't answered shows there, in bot chats and tasks. Reply to it or
  dismiss it.
- **Pick a Boat task's machine size**, in the composer's Boat row and in
  Settings → Sandboxes, as for Cloud.

### Improved

- A task on a Boat task machine branches in the machine's checkout instead
  of a new worktree, so it keeps the base's install and build and gets
  going sooner.

### Fixed

- Boat tasks no longer fail with a 401: Claude's sign-in saved a broken
  token.
- Signing in on a sleeping Cloud machine wakes it first, instead of saying
  Cloud is not connected. Moving a bot onto or off it wakes it too.
- A bot's task machine that is down when Dray starts still lists its
  tasks.
- A task set aside while its machine is down stays set aside, and Waiting
  on you no longer lists it.
- A bot no longer repeats a secret or sign-in card's link and steps in
  chat.

## 0.41.0 · 2026-12-09 · notify

### New

- **Google Antigravity, now in Dray.**
  ![The Antigravity logo](changelog/antigravity.png)
  <!-- highlight: desktop -->
- **Settings → Cloud walks you through setup after you buy the Bots plan.**
  The machine starts at once. Sign in an agent there, connect GitHub or
  skip it, then create a Cloud bot or move one of yours. Any agent can be
  signed in, and one the machine lacks is installed first.

### Improved

- Restart to update waits only on turns running on this machine, not on
  remote servers, Boat sandboxes or Cloud.

### Fixed

- Deleting a Cloud bot no longer deletes the Cloud machine and every
  sign-in on it.
- Signing in to GitHub from Settings → Cloud shows as signed in once it
  finishes.

## 0.40.1 · 2026-12-08

### Improved

- Boat sandbox sign-ins show the step they're on, and a failed one says
  which step and what the agent's CLI said. Grok, fx, pi and OpenCode can
  be signed in there too.
- A Boat project base stays locked until GitHub and an agent are signed
  in, and says what's missing. Add from GitHub lists every repo your
  GitHub account reaches.
- A server too old for something you tried says so, with an Update
  button, instead of an `unknown command` error.

### Fixed

- Signing in to Claude on a Boat sandbox no longer hangs after the code
  is pasted.
- The server gives memory back to the system once it's done with it, so
  it holds far less after opening long chats.

## 0.40.0 · 2026-12-08 · notify

### New

- **Run tasks in your own Boat sandboxes.** Connect Boat once in
  Settings, and each task gets a sandbox of its own.
  ![The composer's machine menu with Boat picked, over a focused input and a New task button](changelog/boat-menu.png)
  <!-- highlight: desktop · action: Open Sandboxes settings → settings/sandboxes -->
- **Claude Code suggests your next prompt.** It waits in the empty
  composer after each turn. Press Tab to use it. Can be turned off from
  Settings.
  ![Claude Code's reply, and under it the empty composer holding Open a pull request in grey, with Tab to take it](changelog/prompt-suggestion.png)
  <!-- highlight: desktop -->

### Improved

- A bot's Tasks tab labels each group: Needs you, Ready to merge, Almost
  ready, Idle and Working.

### Fixed

- Pictures in a chat stay put when you switch tasks and come back,
  instead of going blank and reloading.
- Switching from a chat to its Browser, Files or Diff tab and back keeps
  your place in the chat.
- A bot's task on another machine keeps reporting to the bot after the
  bot's chat is settled and brought back.
- Settling a bot's routine run no longer settles the bot's own chat.

## 0.39.0 · 2026-12-07 · notify

### New

- **Run your bots on Dray Cloud, so they stay available when your computer
  is off.** Pick Cloud when you create or edit a bot. $12 a month.
  ![A phone reaching two bots, Developer and CTO, on Dray Cloud while the computer is off](changelog/cloud-bots.png)
  <!-- highlight: desktop · action: Open Cloud settings → settings/cloud -->
- **Agents ask for several secrets in one card.** Paste each value in its
  own row and share them all at once. Each still lands in its own file.
  ![One secret card with three named rows and a single Share button](changelog/secrets-card.png)
  <!-- highlight: desktop -->
- **Settings → Cloud.** Your plan, usage and credit, and the machine your
  bots run on. Edit bot moves a bot between servers, with its data, and
  Claude Code, Codex and `gh` sign in on the Cloud machine itself.
- Videos with H.264 or AAC, such as those on X, play with sound in the
  in-app browser.
- `dray://` links open Dray and bring it to the front.

### Improved

- **Faster and lighter: new tasks answer sooner, and Dray uses less CPU
  and fewer tokens.** A new task in your project starts on an agent Dray
  warms up while you type: Claude Code's first word comes in 1.3s, down
  from 2.6s. Idle CPU drops from 11.8% to 4.9%, and a new thread spends
  fewer tokens.
  ![First word 2.6s to 1.3s, idle CPU 11.8% to 4.9%, tokens to answer hi 36.2K to 19.4K](changelog/faster-lighter.png)
  <!-- highlight: desktop -->
- A long reply streams more smoothly and uses less memory while it does.
- Turning Remote access on opens the pairing code by itself, so a phone
  can scan it straight away. Turning it off, or switching between Dray
  relay and Tailscale, asks first.
- A bot's stance is set in New bot and Edit bot, so its chat no longer
  shows the permission picker.
- A fresh install opens in Dray's own theme, dark.
- Signing in to the app lasts 90 days. drayhq.com's account page lists
  your signed-in devices, each with its own Sign out. A server linked
  with `dray login` stays linked while it is in use.

### Fixed

- Switching between sessions keeps where you had scrolled to in each.
- A task whose pull request came from a branch it named itself gets its
  merge card, and its bot hears of the merge.
- Moving a bot to Bypass in Edit bot applies from its next turn.
- Connecting over SSH starts a stopped server on Linux machines without
  systemd.
- OpenCode's question and permission cards close when you press Stop.
- In a bot's Library, the search icon hides the field again, Show less
  goes back after Load more, and a filter pick no longer leaves a
  tooltip open.

## 0.38.1 · 2026-12-02

### Fixed

- Remote access over Tailscale works with Tailscale's Mac app, which Dray
  read as not running.

## 0.38.0 · 2026-12-02 · notify

### New

- **Tailscale for Remote access.** Turning Remote on for a server now
  asks how: Dray relay or Tailscale. On Tailscale the server is reachable
  only on your tailnet. A setup guide walks you through it, from the
  Tailscale choice or the foot of Settings → Servers, and the row says
  what's missing, with a fix where Dray can make one. From a terminal,
  `dray server tunnel on --via tailscale` or `--via relay`.
- **Auto merge with 👍.** A 👍 on a bot's message is a yes to what it
  asked or proposed. Turn on Auto merge for a Claude Code bot, under an
  open pull request's merge card or in Settings → Agents, and a 👍 lets
  it merge the task's work itself.

### Improved

- A bot's Library lists only documents, images and videos from `docs/`,
  leaving out code, fonts and licences.
- Ask an agent for something Dray can't do, and it offers to file a
  feature request for it.
- A bot's message to one of its tasks shows the bot's own avatar.

### Fixed

- After an update, Dray reopens in its pinned Dock icon, not a second one.
- The main view's top-left corner is round again beside the sidebar rail
  on a windowed Mac.

## 0.37.1 · 2026-12-01

### Improved

- Settings uses Dray's own filled icons, in its sidebar and on each row.
- A bot's Library rows no longer show a date, leaving the title and the
  pin mark.

## 0.37.0 · 2026-11-30 · notify

### New

- **A Library for each bot.** A bot's More tab lists its `docs/` files
  and the links and files it filed, with pins, search and a filter.
  Markdown docs open in place to read or edit. Bots add to it with
  `dray bot library add`. On Android it sits in the bot's Tasks sheet.
- **Transcribe on any server.** A server run by the `dray` CLI can
  transcribe now. Settings → Transcription has a Transcribe on picker
  and manages each server's models, and `dray transcription` does the
  same over SSH. Phones and other Macs can dictate through a server that
  has a model.
- Remote access can be turned on for any server, not only This Mac.

### Improved

- **Settings is redesigned.** Servers come first, grouped by
  organization, with Connect a device, Move to and Unlink on each row.
  Every page uses the same cards and sits centred.

### Fixed

- Detaching a task from a bot on another machine no longer loses its
  pictures or breaks sending to it.
- Attach to bot lists bots on every server, and attaching to a bot on
  another machine works.
- Dray Island no longer shows a bot's internal messages, such as task
  reports and Dray's own review prompts.
- Issue cards and the issues page work with older `gh` versions, such as
  Ubuntu's 2.46.
- Phones run GitHub search and issue trackers on your Mac, not on a
  server that happens to transcribe.

## 0.36.7 · 2026-11-29 · notify

### New

- **Reconnect your phone and other Macs. Remote access is now more reliable and faster.**
  Each server has a new address. Scan its pairing code again on your phone,
  and add it again on your other Macs.
  ![](changelog/relay-reconnect.png)
  <!-- highlight: desktop · required if remote-access · otherwise: Remote access is now more reliable and faster · otherwise image: changelog/relay-faster.png · action: Open Servers settings → settings/servers -->

### Improved

- A bot's chat compacts itself once it has sat idle with a long
  context, so your next message doesn't re-read it all at full cost.
  `/compact` now works on Codex and pi too.
- A routine with a `--check` can run as often as every minute.
- A task that is only waiting on you no longer wakes its bot to say so.

### Fixed

- Your phone no longer gets pushes while you're using your computer, in
  any app, and each phone gets one push, not several.

## 0.36.6 · 2026-11-28

### New

- **Bots get the permission picker.** A bot's chat has the same Bypass,
  Ask every time, Plan and Auto picker as a task. Routines and a bot's
  tasks always start on Auto, and a task can't start looser than the
  session that starts it. `dray session new` and `dray draft new` take
  `--permission-mode`.
- `dray secret cancel` lets an agent withdraw a secret request it made.

### Improved

- Reorder bots in the sidebar with a plain click and drag, no hold.
- Clicking an image in an agent's reply opens the viewer with all of
  that reply's images and videos.
- The # menu shows the Shift Tab shortcut beside the Issues/PRs switch,
  and you can change it in Settings → Shortcuts.

### Fixed

- Servers say "You're offline" when your own network is down, and
  reconnect at once when it's back.
- Reports from tasks on other machines arrive within about 30 seconds
  after a dropped link, and exactly once.

## 0.36.5 · 2026-11-28

### New

- **Reorder your bots.** Hold a bot in the sidebar and drag it to a new
  place. The order syncs to your other devices.

### Improved

- A bot's chat panel switches views with dots at its foot and has no
  title strip. Attachments are a compact list with their file names, and
  routines are tidier: active ones first, paused ones looking like the
  rest.
- Sent images have a hairline border and square thumbnails, and no
  longer flash blank or jump on send. Click an attachment in the
  composer to open it full screen.
- A bot's tasks on its server's machines show in the app and open there.
- Servers logged in to Claude with a token list versioned Claude model
  names.
- An agent installed while Dray runs shows up without a restart.
- OpenCode's background server stops once nothing uses it.
- Dray checks for updates every hour and when its window regains focus.

### Fixed

- Your phone no longer gets a push for a chat you're reading on the
  desktop.
- No desktop banner for a chat you have open on another device.
- On Linux, clicks in the in-app browser land where you aim while it
  records.

## 0.36.4 · 2026-11-28

### Improved

- Click a routine in a bot's More tab to see it, and edit its name and
  instructions there.

### Fixed

- A bot's chat shows the Messaged row for a message to a task on
  another machine.

## 0.36.3 · 2026-11-28

### New

- **Turn off usage analytics.** Settings → About has a Share usage
  analytics switch. Off stops every event and error report from the
  app and its server, and it stays off across restarts.

### Improved

- The in-app browser runs on Chromium 158, with its security fixes.
- OpenCode lists every model you have, OpenCode Go included.
- Adding a server over SSH works on a Linux box whose login has no
  systemd user session. Where the box has no systemd at all, the server
  still starts, and the dialog says it won't come back after a reboot.

### Fixed

- Browser recordings keep filming after the page navigates, instead of
  stopping at the first navigation.
- Machines added or removed with `dray machine` show up in the app, so a
  bot's tasks on a new machine appear in its Tasks tab.
- `dray session new --base origin/<branch>` works for a branch this
  clone has not fetched yet.

## 0.36.2 · 2026-11-27

### Improved

- **OpenCode 2 support.** Dray runs the newest OpenCode installed on
  your machine and reads OpenCode 2's models, sign-ins and updates.
  OpenCode 1 still works.
- Settings → Agents → OpenCode can add an account for any provider and
  sign out of one.

### Fixed

- On OpenCode 2, question cards and subagents work, a message sent
  mid-turn joins the running turn, and subagents' permission cards
  show.

## 0.36.1 · 2026-11-26

### Improved

- **Saved secrets are now called the Vault.** The secret card's switch
  reads Save to Vault, and Settings → Vault lists what is saved on each
  machine.
- Picking a different saved secret on the secret card opens a dialog
  listing them, with search once there are more than a few.

### Fixed

- Messaging a task on another machine no longer fails with "no session"
  when that machine's connection went stale.

## 0.36.0 · 2026-11-26 · notify

### New

- **Agents ask for secrets through a private card.** When an agent needs
  a token or password, it asks with a card in the chat instead of in
  the conversation. The value goes to a private file on the task's
  machine, never into the chat, logs or the model's context. Save one to
  reuse it with a click, or let agents use it without asking. Settings →
  Secrets lists what is saved on each machine.
- **Sign-in is optional for now.** Skip it at launch and keep using
  Dray; Settings has a Sign in row for later. Once you have used Dray
  for a few days and merged a task's PR, it asks you to sign in.

### Improved

- On Linux and Windows, the sheet's top-right corner curves round the
  window buttons on New Task, Issues, Pull requests, bot pages and
  Settings.
- Settings → Servers no longer shows Link or Unlink from org.

### Fixed

- A bot's routine run no longer stops the bot's chat mid-turn.
- `dray draft ls` lists every draft, including from a bot's chat.

## 0.35.0 · 2026-11-26 · notify

### New

- **Switch a task's harness mid-session.** Pick another harness in the
  composer and your next message moves the task there, with everything
  said so far.
  ![A chat Claude Code answered, Codex picked in the composer for the next message](changelog/harness.png)
  <!-- highlight: desktop -->
- **Your agents, in your pocket. Dray is on iPhone and Android.** The
  iPhone app is on the App Store. Android is in beta: message
  @yogesharc on X or email support@drayhq.com to join. Every task on
  every machine, with questions to answer, permissions to allow and
  alerts when one is ready to merge.
  ![Dray's bot chat on an iPhone, beside a QR code for the App Store](changelog/iphone.png)
  <!-- highlight: desktop -->
- **Dray on Windows (beta).** Windows 10 and 11 on x64: download
  `Dray_x64-setup.exe`, or `Dray_x64.msi` for machines managed per
  machine. It updates itself like the Mac app. The installer is not
  signed yet, so SmartScreen may warn. Sessions keep running after you
  quit and come back at sign-in, and `irm https://www.drayhq.com/install.ps1 | iex`
  installs the `dray` CLI and server.

### Fixed

- The model picker is wide enough for every agent, so the switch-agent
  shortcut no longer runs past its edge.
## 0.34.3 · 2026-11-25

### Improved

- **Onboarding has its own song.** "Welcome to Dray" starts with the
  logo, reaches full volume a few seconds in and plays to its end, even
  past sign-in. A speaker button at the top right of the Dray Bot step
  and the sign-in page mutes it, and plays it again once it ends. The
  logo's shimmer is louder too.

## 0.34.2 · 2026-11-25

### Improved

- A bot's routine rows show the name, schedule and next run, without
  the last-run line.

### Fixed

- Remote access comes back about a second after the network returns or
  the computer wakes, instead of your phone showing "Can't reach" for up
  to half a minute.

## 0.34.1 · 2026-11-24 · notify

### New

- **Switch a task's harness mid-session.** Pick another harness in the
  composer and your next message moves the task there, with everything
  said so far.
  ![A chat Claude Code answered, Codex picked in the composer for the next message](changelog/harness.png)
  <!-- highlight: desktop -->
- **Your agents, in your pocket. Dray is now on iPhone.** Every task on
  every machine, with questions to answer, permissions to allow and
  alerts when one is ready to merge.
  ![Dray's bot chat on an iPhone, beside a QR code for the App Store](changelog/iphone.png)
  <!-- highlight: desktop -->
- **OpenCode is now in Dray.** Pick OpenCode in the composer and run it
  like any other agent, with your own models and providers.
  ![OpenCode](changelog/opencode.png)
  <!-- highlight: desktop -->
- **Onboarding.** A first launch opens on a short welcome, sets up an
  agent and the GitHub CLI, installing them if they are missing, and
  introduces Dray Bot, all before you sign in.
- **Issue cards in bot chat.** Bots can show GitHub issues as cards in
  their chat; click one to open it on the Issues page.
- **Start work from the Issues page.** Start a task on an issue, or
  send it to a bot, without leaving the page. Issue and PR rows show
  which tasks are working on them.
- **👎 reaction** on a bot's messages, right after 👍.

### Improved

- The Mac app opens in full screen on its first launch; later launches
  restore the window as you left it.
- **Pull requests page.** The details pane shows the PR itself: state,
  author, branches, labels, reviewers and description. A search box
  finds PRs by title, number, author or branch, ⌘E opens and closes
  the pane, and filters are kept across restarts. A stopped machine no
  longer shows errors, and "Read only" marks fork PRs alone.
- Pinning, settling, deleting and other task actions on your phone
  show in the desktop sidebar at once. Deleting a task answers at once.
- A bot's row shows your own last message, or the bot's reaction to it.
- Sending to a task on a stopped Boat machine resumes the machine, and
  your message shows waiting until it is delivered.
- New Codex sessions start on GPT-6.2 Sol, and a Codex subagent shows
  its model and effort.

### Fixed

- Right-clicking a task in the folded sidebar opens its menu.
- Images in a chat no longer fill the whole message: they sit in a
  compact row and open full size on click.
- A bot's chat no longer flickers at the bottom.
- A browser tab over a stopped dev server keeps the theme's colour.
- Paths inside inline code show as written.
- An fx subagent that was stopped no longer spins forever.

## 0.33.0 · 2026-11-22 · notify

### New

- **Browser-style tabs.** A task's tabs look like a browser's: the open
  tab is part of the page below it, the others sit flat until you hover
  them. In light themes the window frame takes the page's colour, so
  the whole window reads as one sheet.
- **React to a bot's messages.** Hover a bot's message and pick an
  emoji. The bot sees your reaction and may answer it.
- **Attach a task to a bot.** Right-click a task in the sidebar and
  pick Attach to. It moves under that bot's Tasks and reports to it
  after every turn; Detach brings it back.
  `dray session attach <id> --bot <name>` does the same.
- **Markdown files render in Files.** A `.md` file opens rendered, with
  working links and images. Switch to Edit to change it and ⌘S to save.

### Improved

- With the sidebar shut, New Task, Issues, Pull requests and bot pages
  line up under the header the way a task does.
- Bots keep documents they write for you in a `docs/` folder, sorted by
  topic, instead of the Desktop or `/tmp`.
- Keyboard focus on Settings and panel rows shows a grey ring.

## 0.32.1 · 2026-11-21 · notify

### Improved

- **A fuller sidebar rail.** With the sidebar folded, the rail shows
  your tasks as status dots, plus the project and space switchers.
  Hovering a switcher opens a list of projects or spaces to pick from, in the
  full sidebar too.
- **⌘P opens Pull requests**, and its sidebar icon is lighter.

### Fixed

- A new task on the default branch starts from the remote's newest
  commit, not an out-of-date copy, so changes already upstream no longer
  show up as the task's own work.

## 0.32.0 · 2026-11-21 · notify

### New

- **Pull requests page.** Every open PR involving you across GitHub,
  filtered by owner and repository. Start a task right from a PR, and
  see every task it has had.
- **Mention PRs with `#`.** The composer's `#` menu lists pull requests
  beside issues; ⇧⇥ switches between them. In a bot's chat, pick which
  repo it lists.
- **Start a worktree on any branch.** With Worktree on, the new-task
  composer picks the branch the task starts from.
  `dray session new --base <branch>` does the same.
- **Bots can hand you a task.** `dray session detach` moves a bot's task
  out of its Tasks and into your sidebar. In a bot's Tasks list the menu
  item reads Detach from bot.

### Improved

- The sign-in page marks the method you used last.
- Hovering a tab or a bot row starts loading its chat before you click.
- Bots stay quiet when there is nothing to say: no stray text after a
  reaction, no status filler, no announcing tasks or AI review progress.

## 0.31.0 · 2026-11-20 · notify

### New

- **Sign in to Dray.** Sign in with GitHub, Google or email in your
  browser, and it brings you straight back to the app. Settings opens
  with your account card, where you can sign out.
- **Bot routines.** A bot can schedule its own checks, every few hours
  or at set times. They show in the bot's More tab, where you can turn
  one off or delete it.
- **Bots work together.** Each bot knows the others and their roles,
  checks with the owner before starting work in a project another bot
  has tasks in, and can ask another bot and get its reply. A runaway
  back-and-forth between bots stops by itself.
- **Push alerts on iPhone.** Done, permission requests, questions and
  Ready to merge reach your iPhone. Allow, deny or answer right from the
  alert.
- **Linux packages.** A `.deb` and an AppImage for x64 and arm64, each
  updating itself.

### Improved

- Bots hear about every merge and settle of their tasks within seconds,
  wherever it happened, so they no longer ask you to merge a PR that
  already merged.
- Bots greet you by your account's name instead of asking.
- The light theme uses neutral greys and clearer surfaces, and Search
  sits beside Drafts in the sidebar.
- A merge card shows background work the task still has running, and
  waits for the task's turn to end before it appears.
- A bot's composer counts tasks with checks running on their own, and
  shows an idle count when every task is idle.
- Island alerts show the bot's face beside the pill, on Mac and Linux.
- Messages queued in a bot chat sit above the Waiting on you card.

### Fixed

- `dray browser` loads pages on Linux servers again instead of timing
  out.

## 0.30.14 · 2026-11-18

### New

- A bot's composer shows its tasks at a glance: how many are working, how
  many are ready to merge. Click to open its Tasks tab.
- A link to a folder in the chat opens its listing in the Files view.

### Improved

- The in-app browser runs on Chromium 156.
- Sessions on other machines open faster, and hovering a task starts loading
  its chat before you click.
- Waiting on you shows the same tasks on desktop and iPhone.
- Settings → Servers mentions that an agent can add servers for you.
- Video thumbnails show for recordings that start after a short gap.

### Fixed

- Passkeys in the browser no longer crash the app when they ask for
  Bluetooth.
- ⌘. no longer takes a fullscreen window out of fullscreen.
- pi accepts models from provider plugins, and its Accounts row works again.
- A Claude Code session no longer stays working after a subagent's notice.

## 0.30.12 · 2026-11-17

### Improved

- The sidebar stops at its normal width before snapping to the icon rail,
  and the snap is smooth.
- A task that finished and left a dev server running shows in Waiting on
  you instead of reading as still working.
- A bot's Tasks tab shows how many tasks it has.

## 0.30.11 · 2026-11-17

### Improved

- Opening a row in Waiting on you shows the bot's reply about that task,
  not the task's own report to the bot.

### Fixed

- Installing or updating the `dray` CLI picks the newest release again.

## 0.30.10 · 2026-11-17

### New

- Drag the sidebar narrow and it snaps to an icon rail.
- A bot's Tasks tab lists its subagents and background tasks under the
  tasks.

### Improved

- Clicking a row in Waiting on you opens the task's last message right
  under it.
- Attachments has Load more for older pictures.
- A bot task on a machine that's offline stays in Waiting on you, and you
  can still merge its PR.
- Long links in your messages wrap in place instead of jumping to their
  own line.

### Fixed

- A damaged line in a session's log no longer blocks the chat from
  opening.
- "Started a new task" shows in a bot chat however the bot started it.
- Bots no longer nudge you to fix failing checks on a draft PR.

## 0.30.9 · 2026-11-17

### Improved

- Long task chats open at once on their latest turns and load older ones
  as you scroll up. The checkpoint rail is gone.

## 0.30.8 · 2026-11-16

### Improved

- Bots hand long work to a background helper or a task, so their chat
  stays free while it runs.
- `dray session new --no-worktree` starts a task in the folder as it is,
  repo or not.

## 0.30.7 · 2026-11-15

### Improved

- The server you install on other machines is 60% smaller and answers
  faster.
- Your messages sit in a darker blue bubble that's easier to read.
- fx subagents show as running until they actually finish.

### Fixed

- A Claude Code turn that ends in an error no longer leaves the session
  stuck as working.
- Every session a bot's task starts stays hidden, on any machine.
- A merge card waits for checks to start before it appears.
- A "Waiting on you" row no longer sits on a loading placeholder.

## 0.30.6 · 2026-11-15

### New

- **Subagents open in a tab.** Click an agent row in the chat or the
  More tab to read its whole conversation beside the session.
- **Dev servers in the bot's browser.** A bot's new tab lists its tasks'
  dev servers. A stopped one shows which task ran it, where, and a
  button to ask for a restart.
- **`dray session model`** switches a session's model and effort from
  the terminal.

### Improved

- The More tab splits Background tasks from Subagents.
- Links in a bot's task open as tabs in the bot's row.
- Bots keep their instructions in AGENTS.md, which every agent reads
  on its own.
- Merging or settling a bot task deletes its worktree without asking.
- Removing a machine warns about its unfinished tasks first.
- fx shows a countdown while it retries a failed request.
- Idle agent browsers on servers close after 5 minutes, not 30.

### Fixed

- Images an agent links by local path now show in the chat.
- "Waiting on you" rows stay put while GitHub rechecks PRs after a
  merge.

## 0.30.5 · 2026-11-14

### New

- **Edit a bot.** Edit… in a bot's menu changes its name and face.
- **Split groups.** Split panes form a group you can close and resize,
  and the tab row draws the group as one tab.

### Improved

- Dray opens on your first bot.
- A bot's Tasks tab puts what needs you first, then PRs ready to merge.
- A task's own sub-tasks keep running after it settles, and report to
  the nearest task or bot still open.
- Bots react less: 👍 for an ok, 👀 only when looking into something.

### Fixed

- PR status that failed to load, often on a spent GitHub rate limit,
  now retries, so a new PR always shows up.

## 0.30.4 · 2026-11-14 · notify

### New

- **Split panes.** Drag a tab from a session's tab row into the main
  view to open it beside the chat. Pages, Diff, Files and bot tasks all
  split.
- **Video proof from tasks.** A bot's task ends visible work with a
  short recording, and the bot passes it on so it plays in its chat.
- **Bots react.** A bot with nothing to say puts 👀, ✅ or 🎉 on your
  message instead of replying.
- **Waiting cards in the Island.** Hover a bot's "waiting on you" pill
  to see each task's card, and merge a ready PR from there.

### Improved

- A bot task waiting on you shows after 2 minutes, not 5.
- Clicking a "Waiting on you" row scrolls to the task's last reply;
  ⌘-click opens the task.
- The background tasks list shows only tasks still running.
- The sidebar remembers which bot you had open under each project
  filter, and hides the filter row when no project is attached.
- Esc leaves Settled or Drafts for the active list.
- A task whose server is offline can still be set aside.
- I'm back unlocks after 10 seconds, not 30.

### Fixed

- Scrolling a page sideways in the browser no longer switches tabs.
- Hidden tasks stay hidden under a project filter.

## 0.30.3 · 2026-11-13

### New

- **Bots learn from corrections.** When you correct a bot or a task
  fails, it writes the lesson where it will be used next time: a rule,
  a skill or a memory. Each lesson shows in the chat with View diff and
  Undo.
- **Bots hear what you did.** A bot is told which of its tasks you
  merged, settled, stopped or deleted since its last turn.
- New tab page has Diff and Files cards.

### Improved

- Long-open bot chats stay fast by keeping only recent turns drawn.
- Bots stay quiet on task progress and can answer with lists and
  tables.
- A bot can end a turn without a reply, and blank replies no longer
  draw.
- Links in a bot's chat open as tabs in the bot's row.
- Stalled tasks on another machine now reach their bot.
- Merging goes straight to the merged row with no flash.
- Boat sandbox stop warnings are off.

## 0.30.2 · 2026-11-13

### New

- **Tasks on another machine report back.** A bot that starts a task on
  a remote server now hears from it when it finishes, like any other
  task. Update the server too.
- **Merge cards post themselves.** Once a task's PR can merge and its
  review is clean, a merge card shows in the chat that started it.

### Improved

- Large bot chats open at once and load older messages as you scroll.
- A task's failing checks or merge conflict reach its bot right away,
  and a task waiting on you shows in the bot's chat after 5 minutes,
  not 15.
- The Tasks tab says what a task is fixing on its PR, and for how long.
- Tasks running on another machine carry a server mark on their row and
  tab.
- A ready-to-merge row says what to check first when the task asked
  you to try something before merging.
- Bots stay quiet on task reports that need nothing from you, so no
  empty Done or unread mark.
- Settle shows on a task row only once its PR is merged; it stays in
  the row's menu otherwise.

### Fixed

- Sending a message always scrolls the chat to the bottom.
- In a bot's chat, a queued message draws above the card waiting on
  you.
- Holding the jump key no longer shifts sidebar rows.

## 0.30.1 · 2026-11-13 · notify

### New

- **Bots on any server.** Make a bot on a remote server and its tasks run
  there too.
- **Merge from the chat.** A bot's chat shows a card for each task's PR,
  with Merge when it's ready and Fix conflicts when it isn't.
- **Stalled tasks.** A task that sits idle for 15 minutes shows in its
  bot's chat with what it needs from you.
- **Squats break card.** Settings → Breaks picks which cards a break
  shows, and I'm back waits 30 seconds.
- In a bot's chat, @ lists other bots.

### Improved

- Bot rows in the sidebar read like an inbox, with an unread count.
- The Tasks tab shows each task's PR state and groups tasks by status.
- Each task gets its own browser, and a recording locks only its tab.
- Bots keep replies short and stick to what you asked.
- Hidden tasks no longer raise Done and ready-to-merge alerts.
- A row with a background task still running no longer reads as done.
- The Island draws bots with their face.

### Fixed

- The chat stays pinned to the bottom after scrolling an image or menu.
- The browser's recording timer survives a tab switch.
- A task's brief that quotes `dray session send` no longer draws a
  message that was never sent.

## 0.30.0 · 2026-11-12 · notify

### New

- **Bots.** A bot is one long-running chat with its own instructions
  and memory. It starts tasks for you and hears back when each one
  finishes. Find them at the top of the sidebar, starting with Dray Bot.
- **Tasks open as tabs.** Click a task in a bot's Tasks list and it
  opens as a tab beside the bot's chat. Add Diff and Files tabs with +.
- **Switch a bot's agent.** Pick another agent mid-chat and the
  conversation carries over.
- **Bots message each other.** `dray bot send` reaches another bot by
  name, and `dray bot new|ls|rename|rm` manage them from the terminal.
- A bot's folder keeps its own git history, so lost notes can come back.

### Improved

- A server that drops keeps its sessions in the sidebar, faded, with
  the reason on hover.
- Idle agents stop after 15 minutes to free memory, and pick up where
  they left off on your next message.
- pi signs in and out from Settings → Accounts without opening its TUI.

### Fixed

- Break reminders count time spent outside Dray, and the window comes
  forward when one is due.
- Recordings from a remote server play at once instead of sitting at
  0:00.

## 0.29.19 · 2026-11-09 · notify

### New

- **Break reminders.** After an hour of active use, Dray asks you to
  stand up and stretch. Set the interval or turn it off in Settings →
  Breaks.

  ![](changelog/break-reminder.png)

- **Crew shows only what needs you.** When a session you started waits on
  a permission or a question, its card shows above your composer. Arrows
  step through several; number keys answer.
- ⌘⇧S picks the next machine on a new task.

### Improved

- The Island stacks waiting cards, and lists them all from the header.
  Dismiss hides them until the next new ask.
- A remote session's machine name sits beside its branch in the header.
- Dictation works in remote chats.

### Fixed

- A Mac running Dray as a server now says when it's behind.
- Extending a boat sandbox clears the Island's warning at once.
- `dray` keeps working after its socket file is deleted or replaced.
- Pressing Escape or Tab in the browser no longer opens About Dray.

## 0.29.18 · 2026-11-08

### New

- **Agent CLIs update themselves.** When Claude Code or another agent is
  behind, Dray updates it in the background. Turn it off in Settings →
  Accounts to get the Update button back.
- **Projects grouped across machines.** A repo cloned on several machines
  is one project, and new tasks get a dropdown to pick which machine runs
  them.
- **Videos play in the chat.** Any video an agent makes with
  `dray video add` plays inline, on any machine.
- **boat sandboxes.** A stopped sandbox shows Resume, sending to it wakes
  it, and a warning with Extend shows before it auto-stops.

### Improved

- The Island shows sessions on every connected machine and can start
  tasks on them.
- `&` in the composer lists the project's tasks on other machines too.
- Dev servers on a server added by address open without SSH.

### Fixed

- Opening a running session no longer replays its rows sliding by.
- Settling, pinning or setting aside a task shows up on every Mac
  connected to that server.
- A remote chat that fell behind catches up when you open it.
- A server with a saved tunnel keeps retrying after its host key changes,
  instead of failing for good.

## 0.29.17 · 2026-11-03

### New

- **The `dray` CLI comes with the app.** Dray keeps `~/.local/bin/dray` up
  to date on every launch, so there's nothing to install or update by hand.
- fx sessions can be forked.

### Improved

- ⌘U updates the agent's CLI from the new-task composer when an update is
  available.
- fx shell commands show their whole output.

### Fixed

- Fast mode is off for Opus 4.8, where Claude Code has retired it.
- Session titles no longer run to the sidebar's edge with overlay
  scrollbars.

## 0.29.16 · 2026-11-02

### Improved

- Every Dray server reaches other machines on its own, so
  `dray --machine` works from a Linux server and with the app closed.
- The Island uses far less CPU: it stops animating at rest and when it's
  out of sight.

## 0.29.15 · 2026-11-01

### New

- **Sessions on other machines.** Agents can reach sessions on servers you
  added with `dray --machine <name>`, and `dray session ls --machine all`
  lists them all.

### Improved

- The agent keeps its own browser tab, so clicking or duplicating tabs no
  longer moves its work into yours.
- Prompts queued from the Island or `dray session send` show up in the chat
  right away.
- Double-click selects a whole bit of inline code in the chat.
- Esc dismisses the Island's done pill.
- The Island's lens is a grey smoked glass, expanded is its default layout,
  and its card has a thin outline so it shows on black.

## 0.29.14 · 2026-10-30

### Improved

- Images in a session show up in the Island's transcript.

## 0.29.13 · 2026-10-30

### New

- **Transcript in the Island.** The Island shows the pinned session's latest
  turns above the input. Scroll up for more, or pinch to hide it.

### Improved

- Remote sessions open much faster on slow links: transcripts and
  screenshots are compressed, kept and fetched only when new.
- The Island's recording orb grows in place and looks like glass.
- A newer update is still found after one is ready to install.

## 0.29.12 · 2026-10-28

### Improved

- Browser and Files tabs come back after quitting Dray or installing an
  update. Browser tabs load when you open them.

### Fixed

- Settings no longer flashes a blank window the first time it opens.
- Clicks pass through the open Island again after a screenshot.
- Shortcuts the Island doesn't use reach the app underneath on the first
  press.

## 0.29.11 · 2026-10-27

### Improved

- Claude Code's model picker lists previous model generations, each with its
  own effort levels and fast mode.
- A PR opened or a commit pushed mid-turn shows up in the PR tab and sidebar
  right away.

### Fixed

- Keyboard shortcuts work again after closing a browser tab, without a click.
- Shift-to-draw keeps drawing over the browser after the first stroke.
- The Island comes back after the Mac wakes, even over a fullscreen app.
- ↑ and ↓ in the Island only open the session list from the main input.

## 0.29.10 · 2026-10-27

### New

- **Fork Codex sessions.** Codex sessions now fork like Claude Code ones.
- Codex and Grok take images in your prompts.

### Improved

- GPT-6.1 Sol is the default Codex model. Haiku 5.5 and Sonnet 5.5 join
  the Claude Code list.
- Changing a Codex session's model, effort, mode or fast mode takes effect
  on the next turn without restarting the agent.
- fx fast mode is set per session and can change mid-session. Dray no
  longer writes it into your fx settings.
- Stop now ends Grok background tasks and subagents.
- When Claude Code switches to a fallback model, the transcript says so
  and the model picker follows.

### Fixed

- fx sessions open again on fx 0.0.14.
- Stop no longer leaves a Claude Code turn stuck in progress, and neither
  does an agent that quits mid-turn.
- pi commands like `/mcp` no longer leave the session working forever.
- The Island stays on every desktop after switching Spaces.

## 0.29.9 · 2026-10-26

### Improved

- **Edit the buttons behind the composer.** Settings → Composer lets you
  rename them, change their prompts, and add your own.
- Usage analytics now also count browser pages you open (local or a
  website, never the address), Island use, and sessions on remote
  machines.

## 0.29.8 · 2026-10-26

### Improved

- **Reopen a closed tab with ⌘⇧T.** It works for browser pages, files and
  the Diff view.
- Settings no longer has an analytics switch, and a choice saved there is
  no longer read. Set `DRAY_NO_ANALYTICS` before starting Dray to turn
  usage reporting off.

### Fixed

- The Island shows over fullscreen apps again.

## 0.29.7 · 2026-10-23

### Fixed

- The Island no longer crashes when it closes right after a send.
- A message sent from the Island is no longer followed by an old
  "done" alert for that session.

## 0.29.6 · 2026-10-23

### Fixed

- The Island shows on every desktop and over fullscreen apps again,
  instead of sometimes staying on one desktop.

## 0.29.5 · 2026-10-23

### Improved

- **Duplicate a browser tab.** It's in the tab's right-click menu.
- The Chat tab shows the working orb while you're on another view.
- A link opened in the browser shows its address straight away, with a
  load line under the toolbar while the page loads.
- Sending from the Island says Sent at once, and answering a card plays
  the send sound.

## 0.29.4 · 2026-10-22

### Fixed

- After an update, the Island restarts on the new version when Dray opens,
  instead of running the old one until you quit it.

## 0.29.3 · 2026-10-22

### Improved

- **The Island opens on the session you're looking at in Dray.** Click its
  title for the task list; ⌘⏎ opens a finished session.
- **Answering a card in the Island says what happened.** It shows
  Allowed, Denied or Sent, and a send plays a soft sound.
- The first share link on a machine no longer waits minutes to set up.

### Fixed

- Dray no longer quits when the Mac goes to sleep.
- Esc no longer takes the window out of fullscreen.
- A question from a stacked crew session shows whole, not in a tiny scroll.
- Dictation's start tone plays before the sound mutes.
- The pair dialog's QR code stays inside its box.

## 0.29.2 · 2026-10-21

### Improved

- **The Island tells you when a session is done**, in place of Dray's
  banner. Alerts wait while you're typing in it, and ⌘S saves a draft.

### Fixed

- Dictation closes the mic when the Mac sleeps, so other apps can
  still record. A recording cut short by sleep offers Retry.
- Queuing a prompt no longer folds away a tool that is still running.
- Arrow keys keep switching Settings tabs past Shortcuts.

## 0.29.1 · 2026-10-21 · notify

### New

- **Dray Island.** A composer that floats over every app. Tap Control
  to open it, tap again to dictate. Change the key or turn it off in
  Settings → Island.

  ![](changelog/dray-island.png)
- **Screenshots in the Island.** ⌘⇧2 grabs part of the screen into
  your prompt. Hold Shift while dictating to draw on the screen.

### Improved

- **Dictation is faster.** Pauses are trimmed before the model reads
  the audio, and streaming models (Parakeet Unified, Nemotron)
  transcribe while you talk, so stopping takes a fraction of a second.
- **Jump to session is ⌥ + digit**, so tapping Control no longer
  flashes the badges.

## 0.28.1 · 2026-10-16

### Improved

- **Public addresses stay the same across restarts.** Remote access and
  share links now run through OpenTunnel, so a server keeps its address
  when it restarts, and the relay sees only encrypted traffic. Pairs
  with CLI 0.12.1.
- **Issues page fits its rows to the list.** Opening the details pane no
  longer crushes titles. ↑/↓ step through issues, Return opens one, and
  ⌘E toggles the pane.
- **Sessions on a merged PR stay under Merged** unless they need you.

### Fixed

- Shared Next.js dev servers load their JavaScript.
- Switching projects quickly with the swipe or the chords no longer
  lags.

## 0.28.0 · 2026-10-16 · notify

### New

- **Sessions keep running when Dray quits.** They run in a background
  server on this Mac now. Quit offers Quit, or Quit and stop sessions.
  macOS shows a "Background item added" notice once; it is Dray's
  server, listed under Login Items.
- **Run sessions on your own servers.** Settings → Servers adds one from
  an SSH line, or by address and token. Its projects join the sidebar
  and its sessions run there, with a browser of their own. Dray can
  install itself on the server, clone a GitHub repo there, and reach it
  without SSH through `dray server tunnel on`. A Mac with no Dray app
  can be a server too, and Remote access shares this Mac with another.
- **Update servers from the app.** A server row says "Update available"
  when a newer release is out on its channel. Update installs it, and
  the server restarts once its agents finish. Join beta in the row's ⋯
  menu. A server on a CLI older than 0.12 needs one `dray update` by
  hand first. Pairs with CLI 0.12.0.
- **The sidebar groups sessions by stage.** Needs you, unread and idle
  first, then open PRs, running checks and merged, across every
  project.
- **Jump to a session with ⌃ and a digit.** Hold ⌃ and the first ten
  rows show 1–0. Settings → Shortcuts changes the modifier and now has
  a search field.
- **Swipe to switch projects.** A two-finger swipe over the sidebar
  steps the project filter. Over the side panel it steps the tabs.
- **Tabs in the titlebar.** Chat, Diff, Files, browser pages and open
  files are one draggable tab row: ⌘1–⌘9 by position, ⌘T new tab, ⌘W
  closes.
- **Save a task without starting it.** ⌘S on a new task saves it as a
  draft, in a sidebar view of its own. Agents can make them with
  `dray draft`.
- **Set sessions aside.** Row menu → Set aside; rows untouched for three
  days go on their own. Any message brings one back.
- **A session continues when its usage limit resets.** A Claude Code
  turn stopped by the limit sends `continue` a minute after the reset.
  The notice above the composer says when, and Cancel turns it off.
- **Links in a transcript open in Dray's browser.** ⌘-click still leaves
  for the system browser.
- **Browser history.** Each session remembers the pages its browser
  visited: the empty tab lists them and the address bar suggests
  matches.
- **See when the agent drives a browser tab.** The tab glows and its
  icon says what the agent is doing.
- **GitHub sign-in from the app.** Settings → Accounts has a GitHub row
  for this Mac and every server.
- **The CLI reads noun-verb now.** `dray session new|ls|send`,
  `dray server install|start|tunnel`, `dray machine add|ls|rm`,
  `dray share start|stop|ls`. Old spellings still work.

### Improved

- A long running turn folds its older rows behind a live "N tool calls"
  line and keeps the newest five on screen.
- The Changes tab keeps the last diff when a turn only answers a
  question.
- Remote sessions take attachments, up to 100MB each.
- A remote server that is down shows Reconnecting… above the composer,
  with Try again, and a silent connection is dropped and retried.
- A localhost link from a remote session opens the server's port,
  forwarded over SSH.
- The default appearance follows the system; ⌘⌥L toggles light and dark.
- ⌘⇧↑/↓ opens every session it steps to, and a ⋯ button on each row
  opens its menu.
- Starting a task in another project moves the sidebar's filter to it.
- The quit dialog puts Quit first, so ⌘Q then ⏎ quits and leaves
  sessions running.
- Settling or deleting a session removes its browser profile.
- Chromium updated to 154.0.8037.98.

### Fixed

- Typing in the composer could crash the app and leave the window
  empty. It no longer does, and a crash now shows a Reload button.
- Notification banners no longer pin the CPU.
- Switching from the Browser tab to Chat no longer blanks the page area.
- A video player no longer appears for a path that is not a recording.

## 0.28.0-beta.3 · 2026-10-15 · notify

### New

- **Update servers from the app.** A row in Settings → Servers says
  "Update available" when a newer release is out on that server's
  channel. Update installs it, and the server restarts once its agents
  finish. The ⋯ menu has Check for updates and Join beta. Restart to
  update offers to update your servers too. A server on a CLI older than
  0.12 needs one `dray update` by hand first. Pairs with CLI
  0.12.0-beta.1.
- **The sidebar groups sessions by stage.** Needs you, unread and idle
  first, then open PRs, running checks and merged, across every
  project.
- **Jump to a session with ⌃ and a digit.** Hold ⌃ and the first ten
  rows show 1–0. Change the modifier in Settings → Shortcuts, which now
  has a search field.
- **Swipe to switch projects.** A two-finger swipe over the sidebar
  steps the project filter. Over the side panel it steps the tabs.
- **Attachments on remote sessions.** Files upload to the server as you
  add them, up to 100MB each.
- **See when the agent drives a browser tab.** The tab glows and its
  icon says what the agent is doing.

### Improved

- The `dray` CLI follows the app's update channel when the app updates.
  Leaving beta never downgrades it.
- A remote server that is down shows Reconnecting… above the composer,
  with Try again. The transcript loads once the server is back. A
  connection that goes silent is dropped after 45s and retried.
- A localhost link from a remote session opens the server's port,
  forwarded over SSH.
- Starting a task in another project moves the sidebar's filter to it.
- A remote project dragged in Settings → Spaces stays where you drop it.
- Settings → Appearance shows the light/dark chord.

### Fixed

- Typing in the composer could crash the app and leave the window
  empty. It no longer does, and a crash now shows a Reload button.
- A video player no longer appears for a path that is not a recording.
- Leaving the drafts view closes the open draft.

## 0.28.0-beta.2 · 2026-10-13

### New

- **Browser history.** Each session remembers the pages its browser
  visited: the empty tab lists them and the address bar suggests
  matches.

### Improved

- A long running turn folds its older rows behind a live "N tool calls"
  line and keeps the newest five on screen.
- The Changes tab keeps the last diff when a turn only answers a
  question, and reads "Latest changes".
- The quit dialog puts Quit first; Quit completely is a quieter link,
  so ⌘Q then ⏎ quits and leaves sessions running.
- The side panel always has its Browser tab.
- Settling or deleting a session removes its browser profile.
- Chromium updated to 154.0.8037.98.

### Fixed

- The thinking orb no longer shrinks beside a long line.

## 0.28.0-beta.1 · 2026-10-12 · notify

### New

- **Sessions keep running when Dray quits.** They run in a background
  server on this Mac now. Quit offers Quit, or Quit and stop sessions.
  macOS shows a "Background item added" notice once; it is Dray's
  server, listed under Login Items.
- **Reach a server without SSH.** `dray server tunnel on` on a Linux
  server gives it a public address; add it in Settings → Servers by
  address and token. A server added over SSH keeps that address and
  falls back to it when SSH is down.
- **Share this Mac.** Remote access on the This Mac row in Settings →
  Servers puts the same address in front of this Mac, so another Mac
  connects to it.
- **A Mac with no Dray app can be a server too.** `dray server install`
  on it, then add it from another Mac. Runs while that user is logged in.
- **The CLI reads noun-verb now.** `dray session new|ls|send|rename|stop|settle|set-aside`,
  `dray server install|start|stop|tunnel`, `dray machine add|ls|rm` for
  the app's server list, `dray share start|stop|ls`. Old spellings
  still work. Pairs with CLI 0.11.0.
- **A session continues when its usage limit resets.** A Claude Code
  turn stopped by the limit sends `continue` a minute after the reset.
  The notice above the composer says when, and Cancel turns it off.
- **Links in a transcript open in Dray's browser.** Click opens the page
  in the Browser view; ⌘-click still leaves for the system browser.
- **Tabs in the titlebar.** Chat, Diff, Files, browser pages and open
  files are one draggable tab row: ⌘1–⌘9 by position, ⌘T new tab, ⌘W
  closes.
- **Set sessions aside.** Row menu → Set aside; rows untouched for three
  days go on their own. Any message brings one back.
- **Drafts have their own sidebar view.** Toggled beside settled;
  right-click to delete.
- **GitHub sign-in from the app.** Settings → Accounts has a GitHub row
  for this Mac and every server.

### Improved

- The default appearance follows the system; ⌘⌥L toggles light and dark.
- ⌘⇧↑/↓ opens every session it steps to.
- A ⋯ button on each sidebar row opens its menu.
- A session tag in a sent prompt is a button that opens that session.
- A fresh Linux server puts `~/.local/bin` on PATH, so its console finds
  `dray`, `gh` and `claude`.

### Fixed

- Notification banners no longer pin the CPU; each times out after a
  minute.
- Switching from the Browser tab to Chat no longer blanks the page area.

## 0.27.0-beta.2 · 2026-10-07

### New

- **Add a server from one SSH line.** Paste how you reach it and the
  app opens the connection, reads the token itself, starts a stopped
  server, and says what is wrong in plain words: an unknown host key,
  a refused key, a password wanted, or Dray missing.
- **Install Dray on a server from the app.** Install it, pick what to
  install, and see the logins left to do.
- **Attach a project by picking one of your GitHub repos.** Dray clones
  it, on a server or on the Mac.
- **Agents on a server get a browser of their own.** Their screenshots
  and recordings show in the transcript, and the Browser tab lists a
  server's dev servers and opens them through a forwarded port.
- Pairs with `dray` 0.10.0.

## 0.27.0-beta.1 · 2026-10-06

### New

- **Connect to your own Dray servers.** Settings → Servers adds one by
  address and token. Its projects join the sidebar and the project
  picker, marked with the server's name, and its sessions run there.
  Pairs with `dray` 0.9.0, which installs a server on Linux in one line.
- **The header names the server** a remote session runs on:
  `server / project / title`.
- **A server that drops shows dimmed** in the sidebar, and picks up
  where it left off when it reconnects.
- **Save a task without starting it.** ⌘S on a new task saves it as a
  draft under its project in the sidebar. Open it to keep editing, or
  send it to start the session. Agents can make them too with
  `dray draft`.

## 0.26.0 · 2026-10-01

### New

- **Rename a session from its header.** Double-click the title. A
  name you give it is kept, and no generated title replaces it.
- **Type or paste from anywhere.** A key or ⌘V pressed while focus
  is on the transcript, the sidebar or a panel lands in the composer.
- **Pick several issues from the `#` list.** ⌘-click or ⌘⏎ adds one
  and keeps the list open. Tagged issues show a check.
- **Rearrange the split view by dragging a pane's header.** Drop it on
  a pane to swap the two, or on an edge to move it.
- **Screenshots and recordings show on a finished turn** without
  opening its tool calls. Several draw as tiles that open the
  lightbox, which now plays video.
- **Filter GitHub issues by type** on the Issues page.
- **⌘⌥E moves the side panel** between left and right.
- **⌘⇧←/→ steps browser tabs.** ⌘⇧[ ] does too in the Browser view
  while the side panel is shut.
- **Agents can zoom the browser** with `dray browser zoom`. Needs
  `dray` 0.8.0, which updates itself.

### Improved

- **The side panel hides in Diff and Files** as it does in Browser.
  ⌘E brings it back, and Chat restores it.
- **Stepping sessions with ⌘⇧↑/↓ is quicker.** The rows either side
  load ahead, and a held chord opens only the row it stops on.
- **Running subagents draw their own orb.**
- **The browser runs Chromium 154.** It downloads once on first launch.
- **Agents hide review sessions by default.**

### Fixed

- **A question card keeps its answers** when you switch session and
  come back.
- **The composer keeps focus while an agent drives the browser.**
- **⇧⏎ in a long draft scrolls the new line into view.**
- **Command colour goes once the command is deleted.**
- **Long sessions no longer wobble** while older turns load.
- **Paired keys in shortcut hints**, like `[ ]`, no longer touch.

## 0.25.2 · 2026-09-30

### Improved

- **New thinking orbs.** The working indicators are redrawn in the
  text colour, so they read the same on every theme and in both
  modes. Background tasks get their own spiral.

## 0.25.1 · 2026-09-26

### Fixed

- **The browser follows its pane when the side panel is on the left.**
  Collapsing or resizing the sidebar left the page drawn where the
  pane used to be.

## 0.25.0 · 2026-09-26

### New

- **Hidden sessions for reviews.** A session started with `dray new
  --hidden` stays out of the sidebar and shows only in the crew beside
  the session that started it. Right-click it there to show it in the
  sidebar. Agents hide review sessions by default. Needs `dray` 0.7.0,
  which updates itself.
- **The side panel can sit on the left.** Settings › Appearance ›
  Panel side.
- **The side panel remembers its width per session.**
- **Drag to reorder tabs** in the Browser and Files views.
- **Grok Build takes a message mid-turn** into the turn it is running,
  instead of holding it until the turn ends.

### Improved

- **On a 14" screen with the side panel open, the crew sits under the
  chat** instead of squeezing in beside it.

### Fixed

- **Leaving the Browser view gives the side panel back** if arriving
  there closed it.
- **A session opened from a notice moves the sidebar's project filter**
  so its row is visible.
- **Merging a PR keeps the panel on the PR tab.**
- **Tooltips no longer stick** after closing the project or permission
  menu.

## 0.24.0 · 2026-09-25

### New

- **Agents can record the browser.** `dray browser record start` and
  `record stop` save an MP4 that plays inline in chat, so checking a
  feature is watching a video. Typing, hover and animation are captured.
  Needs `dray` 0.6.0, which updates itself.
- **Device sizes in the browser.** Pick a device from the icon's menu,
  set a responsive size and save it, rotate any device. MacBook Pro 14
  and 16, 1080p and 4K are new presets.
- **⌘R reloads the browser page and ⌘T opens a new tab.**
- **The Files view plays videos** (mp4, m4v, mov, webm).
- **Drag to reorder projects and spaces** in Settings → Spaces. The
  sidebar and the composer's project picker now keep that order.

### Fixed

- **fx lists the newest Codex and grok models**, read from fx itself.
- **Browser tabs show their favicons** again.
- **`/compact` on a resumed Claude Code session stays busy** until it
  actually finishes.
- **A file the Files view can't show says why**, instead of "Not text".
- **Answering a card in the crew column keeps you on the parent session.**

## 0.23.7 · 2026-09-24

### Improved

- **Faster everywhere.** Streaming a reply no longer redraws the whole
  app per token, long sessions open on their newest turns and load the
  rest as you scroll, and the app starts sooner.
- **Quieter in the background.** An idle Dray barely touches the CPU:
  PR checks pause while the window is hidden, the browser stops ticking
  when no tab is open, and git is no longer run on every agent event.
- **One busy session no longer stalls the others.** Restarting an agent
  in one session used to hold up Stop and sends everywhere else.

### Fixed

- **The window opens at the size and place you left it.**
- **The crew column fits a narrow window.** When there is no room beside
  the chat it starts hidden, and ⌘⇧C draws it under the transcript.
- **Background task rows no longer scroll under the Stop all bar.**

## 0.23.6 · 2026-09-23

### Fixed

- **Codex, fx and grok no longer hang on a permission question after a
  restart of the agent.** The sidebar turned yellow and the sound
  played, but no card appeared to answer.
- **Model, effort and mode picks stick to their session.** Leaving a
  session keeps unsent picks, and picks inside one no longer change the
  new-task defaults.
- **A pick made mid-turn applies to the prompt you queue behind it.**
  Codex locks these controls mid-turn instead, since it can't honour them.
- **pi switches model and effort without restarting the agent.**

## 0.23.5 · 2026-09-23

### New

- **Paste images and files into the composer.** A copied file arrives as
  an attachment, the same as dropping it in.
- **Zoom the whole app with ⌘= / ⌘- / ⌘0.** This replaces the per-area
  font sizes in Settings, which reset on this update.
- **Every harness uses your own model shortlist.** Star the models you
  want at the top of the picker; Shift+Tab cycles them.
- **Switch a harness off** in Settings → Accounts to hide it from the
  picker. Sessions already on it keep working.

### Fixed

- **Links in chat are underlined again**, and bare domains like
  `drayhq.com/docs` or `localhost:3000` are links now, in your messages
  and the agent's.
- **An expanded shell row shows the whole command**, not just the
  one-line summary.
- **The browser pane stays put when the app is zoomed.**

## 0.23.4 · 2026-09-23

### Improved

- **Settings is a full-window page** instead of a dialog. Open
  transcripts stay as they were underneath.
- **Backspace unbinds a shortcut** while recording one in Settings →
  Shortcuts.
- **⌘⌥T cycles themes.**
- **Downloads and updates come from a faster mirror.** GitHub's release
  CDN was taking minutes for some people.

### Fixed

- **Picking a dark-only theme no longer forgets your light-mode choice.**
- **The Accounts tab shows the last reading while it re-reads**, rather
  than a spinner every visit.

## 0.23.3 · 2026-09-23

### New

- **The new-task page says when your agent's CLI has an update**, with
  an Update button that runs the CLI's own updater in place. pi and fx
  wait for their running sessions to finish first.
- **The `dray` CLI updates itself alongside the app**, on the first
  launch of each new version, so agents stop hitting "run `dray
  update`". A machine without `dray` gets nothing installed.
- **Shortcuts can be unbound** from Settings → Shortcuts.
- **GPT-6 Sol and Luna are in the Codex picker**, with 6 Astra, 6 Sol
  and 5.6 Sol at the top.

### Improved

- **Views moved to ⌘1–⌘4 and split-view panes to ⌘⌥1–⌘⌥9.** Custom
  bindings are kept.

### Fixed

- **A CLI installed globally with pnpm 11 is found.**
- **The composer no longer draws a horizontal scrollbar** on a line
  that fills its width.
- **The Grok account row drops the raw team id.**

## 0.23.2 · 2026-09-23

### New

- **Opus 5.5 is in the model picker**, as Claude Code's Opus. Opus 5
  stays reachable under More models, fast mode included, for anyone
  who wants to stay on it.

## 0.23.1 · 2026-09-22

### New

- **A Grok Build session forks**, in a new worktree or in place, like
  every other harness. A session whose worktree has been removed is
  refused at the press rather than failing on its first send.

### Fixed

- **Settling or deleting a Grok session is instant.** It spent about
  four seconds waiting for a goodbye the agent never answers. Nothing
  is lost — its history is written as the turn goes, not on exit.
- **An issue linked by an agent shows up straight away.** The Issue tab
  waited for the next message, a reselect or a restart.
- **A session whose very first message fails no longer leaves processes
  behind**, the agent's own children included.

## 0.23.0 · 2026-09-22

### New

- **Grok Build is Dray's fifth agent harness.** Spawn, stream, resume
  and stop, with permission cards, questions, subagents and the
  context ring. Model and effort move on a running session; a stance
  change respawns it. Fast mode is a switch rather than a second row
  in the picker, since grok ships its fast tier as its own model.
- **GitHub issues read beside Linear.** A second tracker on the same
  surfaces: the issues page, the session's Issue tab and the
  composer's `#` menu. Auth is `gh`, so there is no key to paste and
  nothing stored. An issue is named `owner/repo#12`; a bare `#12` is
  refused, a number alone meaning nothing without a repository.
  Writes are status alone — GitHub has no priority field.
- **The agent's task list is drawn in the right panel.** It used to
  vanish the moment a turn collapsed. The pane opens itself on a list
  you have not been shown and stays quiet otherwise.
- **Subagents is now More**, a catch-all tab holding the task list
  beside the runs. A section with no rows draws nothing.
- **The Browser view takes the full width**, hiding the sidebar while
  you are on it and restoring it when you leave. On by default, with
  a switch in Appearance.
- **A grok plan gets a Plan tab**, since the approval card is the only
  copy of it.

### Improved

- **The landing page is the app itself**, drawn from its own component
  classes and animated in CSS rather than captured as video.
- **Light mode's add accent is a deeper green** — it was clipped to
  the sRGB ceiling on displays that can show more.

## 0.22.4 · 2026-09-21

### Fixed

- **A long permission option no longer runs off the card.** A rule
  carrying its own subject — "Always allow mkdir -p /tmp/thing" — wraps
  instead of overflowing the crew column's right edge.

## 0.22.3 · 2026-09-21

### New

- **Chat input is a font size you can set**, in Appearance beside the
  other three. It had been stuck at the browser default; it now matches
  the transcript it feeds.

### Fixed

- **A crew child asking permission draws its card in the column**
  rather than raising a notice over a session already on screen.
- **A request arriving as a session loads is no longer lost.** It could
  leave the row lit yellow over an empty transcript, with nothing to
  answer — a permission request is never written to the log, so that
  was the only copy.

## 0.22.2 · 2026-09-20

### Fixed

- **A sidebar click on a crew row you are reading now opens it in full.**
  It changed nothing before, so it read as broken.
- **Opening a session no longer flashes.** The layout followed a read
  that had not landed yet, so the main column, crew and right pane were
  torn down and rebuilt on every cold open.
- **The follow pin survives that open too**, so a long transcript lands
  at the bottom rather than a little above it.

### Improved

- **The crew column has a left edge**, a ramp at full strength beside the
  composer and gone by the top.

## 0.22.1 · 2026-09-20

### Fixed

- **The right pane follows the crew, not each row's own memory.** It
  opened and shut row by row through a fan-out; it is one arrangement, so
  it answers under the anchor. From the sidebar or a chord the session
  answers for itself again.
- **Arriving at a long transcript lands at the bottom.** Backfill could
  drop the follow pin mid-way. A drag or a wheel up still wins at once.
- **Show more is readable on a filled bubble in light mode.**

## 0.22.0 · 2026-09-20

### New

- **The crew: a conversation's spawned sessions beside it.** A column of
  the sessions the selected one started, a strip each, so a fan-out is
  read and answered without leaving the conversation that made it.
  Clicking a strip focuses it and the one composer follows. ⌘⇧C toggles
  it; ⌘-click a row to anchor a crew of its own.
- **Accounts, in settings.** Which account each agent runs as — Claude
  Code, Codex, pi and fx — asked of the CLIs themselves, with the
  identity, the auth method and whether the login still works. Signing
  in opens a terminal and runs the command for you; Codex and pi also
  take a key straight from the form. Dray stores no agent credential.
- **Settings groups moved to a rail.** Seven tabs across the top wrapped
  onto a second line; down the side they are one list.

### Improved

- **Placed tags are chips in the composer.** A session tag no longer puts
  36 characters of uuid in your sentence, a file mention shows its name
  and a glyph, and an issue tag shows the title rather than the
  identifier. What gets sent is unchanged.
- **Browser sits before Diff in the view tabs**, so it takes ⌘⌥2 and Diff
  ⌘⌥3.
- **A long user message is clamped to twenty lines.** A pasted stack
  trace or file no longer buries the answer it asked for. Click to open
  it; nothing is truncated.

## 0.21.0 · 2026-09-18

### New

- **Mention another session from the composer with `&`.** A fourth
  picker beside `@`, `#` and `/`. A pick writes the session's title and
  its id, so an agent handed the message has the address to `dray send`
  to rather than a title to go looking for. Two sessions sharing a
  title trail their branch, so you can tell them apart.
- **Each project filter remembers what you had open.** A filter is a
  place you work in, so narrowing to a project no longer leaves a
  session from somewhere else selected, and applying a filter points
  the composer at that project. The arrow keys step the filter.
- **Mark a session unread from its row menu.** A session you have
  already looked at can go back to Completed.
- **Stop all in the subagent panel.** Background tasks an agent left
  running end in one press instead of one at a time.

### Improved

- **fx's provider sits on the agent row as marks.** Both controls now
  fit on one track rather than provider taking a well of its own, and
  each provider opens with a shortlist you can pick from.
- **The Files view opens with the search box focused.** The tree is one
  Escape away.

### Fixed

- **Settling or deleting a session stops everything it started.** A dev
  server or background command an agent launched kept running — and
  settling stopped nothing at all, agent included.
- **Subagent rows no longer shimmer forever.** A run whose task is gone
  now closes instead of sitting there with a Stop button for the rest
  of the session.
- **Switching to the settled list is quick again, and opens as you
  scroll.** A long history mounted every row at once and the press
  itself took a moment to register; both are gone.
- **A new Codex session keeps the model it always used.** Ranking the
  model picker had quietly moved the default for sessions created with
  no model named.

## 0.20.6 · 2026-09-17

### New

- **The PR tab says how to turn pull requests on.** Without the GitHub
  CLI the tab simply vanished, so nothing said that one install puts
  pull requests on screen. It now stays, draws the command to run with
  a copy button, and a terminal to paste it into.
- **Dray can ask you a question in the app.** A short survey card may
  appear for installs with usage reporting on; turning reporting off in
  Settings turns it off too.

## 0.20.5 · 2026-09-17

### Fixed

- **An fx session keeps its own provider's models.** Switching provider
  in one session moved the model list under every other fx session, and
  could repair a session's model onto the provider it had just left.

## 0.20.4 · 2026-09-17

### Fixed

- **The effort control on an fx gateway model now matches what the
  model takes.** Dray reads each model's levels from the gateway's own
  catalog, so a model with no reasoning levels — grok-4.6,
  claude-sonnet-4 — draws no effort control instead of offering four
  the model refuses.

## 0.20.3 · 2026-09-16

### Fixed

- **No more stray chime at the end of an fx turn.** Naming an fx session
  played fx's own completion sound, which landed where the first turn
  finished and read as Dray having grown a sound per turn.
- **A session that fails to get a title now says why.** The agent's own
  reason was being thrown away as it was written.

## 0.20.2 · 2026-09-16

### Fixed

- **An fx turn ends when the answer does.** fx held every first reply
  for several seconds while it wrote the session title, leaving the
  working indicator spinning over finished work. Dray titles those
  sessions itself now.

## 0.20.1 · 2026-09-16

### Fixed

- **The sidebar and the right panel can no longer be dragged over the
  conversation.** Each now stops where the chat's own width begins,
  whatever the window size and whatever the other pane is holding.
- **A session header no longer overlaps itself** in a narrow column.
- **The working indicator shows up when a queued prompt is handed
  over**, instead of leaving the transcript looking dead until the
  model spoke.

### Improved

- **The Changes panel says something useful when a turn changed
  nothing**, with a way through to the Diff view.

## 0.20.0 · 2026-09-16

### New

- **The sidebar and the right panel drag wider.** Both were fixed
  widths; each now holds at its default mid-drag so you can find it
  back by feel, and the separator works from the keyboard too.
- **The split view takes more than four panes.** The 2x2 cap is gone —
  the screen decides — and digits 1-9 reach panes row by row. Dropping
  a session onto an empty main column opens it.
- **⌘W closes the thing you are looking at**: the Files view's file,
  the Browser's tab, a split pane, then the panel's browser.
- **The file list hides**, leaving its filter row and the code pane.
- **fx sessions change provider mid-conversation.** It used to be
  creation-time only, and a session whose provider had moved
  underneath it could not be opened at all.

### Improved

- **A large file opens instantly in the Files view.** An 8000-line
  lockfile switched tabs in ~56ms where it took up to 900ms.
- **The PR panel costs a fraction of your GitHub rate limit.** Reading
  a branch used to spend 11 API points per poll, which two Dray windows
  could drain in an hour and leave every agent's own `gh` call failing.
  It is 2 now.

### Fixed

- **fx keeps its working indicator up for the whole turn**, instead of
  going dark while the model wrote its first message or worked behind a
  finished one.
- A newly opened file tab scrolls into view rather than sitting off the
  end of the strip.

## 0.19.0 · 2026-09-16

### New

- **A Files tab beside Chat, Changes and Browser.** A folder tree with a
  filter box, an editor's tab strip, and the same code renderer the diffs
  use. A file link in the transcript opens here rather than leaving for an
  external editor; ⌘-click still goes out there.
- **fx takes your whole held queue as one turn.** A second sentence typed
  while fx is working no longer waits out the answer to the first, and
  **Now** (⌘⏎) under the newest bubble stops the wait and sends
  immediately.

### Improved

- **Code colours ~6x faster.** A 2000-line diff took 5.8s to highlight and
  now takes 0.9s.

### Fixed

- **A prompt sent to a resumed session shows up straight away**, instead of
  sitting off screen for the seconds the agent takes to wake up.
- ⌘⏎ no longer sends the draft by accident.

## 0.18.5 · 2026-09-16

### Fixed

- **A screenshot no longer disturbs the page you are looking at.** An agent
  sizing one used to leave the browser pane letterboxed for the rest of the
  session, and taking one visibly reflowed the page on screen. The size an
  agent asks for is capture-only now, and the view hides behind a still of
  the page for the shot.

## 0.18.4 · 2026-09-15

### New

- **fx is told Dray's rules**, which it had no way to learn before —
  `fx acp` has no system-prompt surface at all, so they ride the first
  prompt of a new session and the transcript still shows what you
  wrote.
- **fx's remaining tool calls are drawn as work** rather than as wire
  names: a fetched page reports what it fetched, a search names its
  pattern instead of the directory it scoped, and a run of subagents
  lists its tasks rather than collapsing into a count.

### Fixed

- **The browser pane stays on screen under menus and dialogs.** Any
  dropdown anywhere left it a hole; now it only hides where something
  actually lands on it, behind a picture of the page.
- **An error stays in the session it came from.** One session's
  failure used to follow you into every other session and the new-task
  composer.
- **A new fx chat keeps a model that matches its provider**, rather
  than sitting at "Select Model" after a provider switch.
- **fx is drawn last in the agent list**, and ⌘⇧A steps the same
  order.

## 0.18.3 · 2026-09-15

### Fixed

- **fx sessions get the MCP servers from `~/.fx/mcp.json`.** `fx acp`
  reads no config of its own, so a Dray fx session ran without the
  tools the same machine's `fx` shell had. Sent on resume too. A
  server Dray cannot authenticate is dropped rather than taking the
  whole session with it, and tokens named by `bearer_token_env` are
  read through the login shell, so a launch from the Dock resolves
  them like a terminal does.
- **⌘⌥↑/↓ steps projects**, which is what it always said it did — it
  only moved by project where a split group existed, and otherwise
  repeated ⌘⇧↑/↓.

## 0.18.2 · 2026-09-15

### New

- **Fast mode**, a row in the model picker, on Claude Code, Codex and
  fx. Each vendor charges for it differently, so the row carries their
  own sentence about what it costs. Claude Code and Codex can be moved
  in place; fx settles at creation. pi has none.
- **`dray new --fast`** starts a spawned session on that tier. A
  session inherits its parent's setting only within the same agent.
- **Claude Code says when it refuses fast mode**, and that sentence is
  drawn under the row rather than the switch sitting lit while the
  turn runs at ordinary speed.

### Fixed

- **An fx session resumed after a provider switch keeps its own
  provider**, rather than coming back on whatever fx points at now and
  failing the turn with nothing on screen saying why.
- **An fx model that refuses the effort it was left on now opens.**
  The level is dropped, the prompt still sends, and the transcript
  names the levels that model does take.
- **fx's fast tiers are read off the gateway's own list**, so the
  toggle is offered where it works and the duplicate `-fast` rows stay
  out of the picker.
- **Switching fx provider leaves `~/.fx/settings.json` at the
  permissions it found**, where it used to hand the file back
  world-readable on every switch.

## 0.18.1 · 2026-09-14

### New

- **fx sessions get a `/` picker**, filled from the skills fx itself
  would run — its own roots on disk, since fx publishes no command
  list. A skill linked in from outside the workspace or home is left
  out, matching what fx will actually load.

### Improved

- **A harness with no slash commands says so in one line** instead of
  opening an empty menu, and only once its own list has answered — a
  CLI that could not be reached is not a CLI with nothing to offer.

## 0.18.0 · 2026-09-14

### New

- **fx is a fourth harness.** Pick it in the composer like Claude Code,
  Codex or pi: sessions stream, resume and stop, permission requests
  are answered in the transcript, and model, effort and stance apply to
  a running session in place. Models come from fx itself, so one it
  ships is pickable without a Dray release. fx has two stances of its
  own, Ask and Auto, so the picker offers those: a session arriving on
  Plan asks about everything, and one arriving on Bypass runs as Auto.

## 0.17.3 · 2026-09-14

### Improved

- **A failed turn draws one muted line, not a paragraph in red.** A
  refusal's own reasoning is truncated to its first line, and it leads
  with "Permission denied." where that verdict would otherwise sit past
  the cut.
- **The `#` issue picker opens from the same cache the Issues page
  fills.** Opening it and typing in it no longer costs a Linear round
  trip each, and cached rows are filtered locally while the network
  answers.

### Fixed

- **A session whose login expired now recovers on the next prompt.**
  The CLI remembers being logged out for the life of its process, so
  logging in next door changed nothing and restarting the app was the
  only cure. Dray restarts the child itself, even where a background
  task is still running.
- **Sessions whose worktree was removed outside Dray are repaired at
  launch**, so the PR panel stops reporting that it could not run `gh`.
  A session is never moved into a checkout another session is working
  in.
- **Browser screenshots are laid out at a real viewport** — 1440×900,
  or whatever `set viewport` / `set device` last asked for — rather
  than at the pane's own width, which returned desktop pages at phone
  breakpoints.
- **A subagent run with nothing to open no longer sits indented** under
  one that has something.

## 0.17.2 · 2026-09-13

### New

- **Codex's model list comes from Codex.** A model OpenAI ships is
  pickable the day it lands rather than the day Dray next releases. The
  first two rows are the top level and the Shift+Tab cycle, so a new
  flagship arrives there on its own; the rest fold into More models. The
  built-in table stays as the offline fallback.

### Improved

- **A prompt running one of Greptile's commands is tinted to say whose
  it is**, queued or sent.
- **Analytics counts a day you used Dray**, not only a launch or a new
  session — a day spent in one resumed session read as nobody there.
  Still nothing about what you write.

### Fixed

- **Links in your own messages no longer draw a dark underline** under
  white text in default light.
- **A subagent run with nothing to show can't be expanded** onto an
  empty box. It opens again as soon as it has events.

## 0.17.1 · 2026-09-12

### Improved

- **Analytics moved to PostHog, and the settings row now says what is
  measured.** Three events — a launch, a session starting, a feature
  being used — and nothing about what you write. Opting out clears the
  install id, so opting back in reads as a new person. Crashes and
  wire-format failures report where they happened — a file and line, a
  harness and stage — and never the message beside it, since those carry
  prompts, code and paths.

### Fixed

- **Opting out can no longer be undone by an unrelated setting.** A
  transcription pick or a Linear account written back from a stale read
  restored analytics to on.
- **Installing an update waits on the turn, not on background tasks.** A
  session running a dev server used to block the button for good.
- **A subagent row stops shimmering once its run goes to background.**
- **Sidebar dates stay on one line.**

## 0.17.0 · 2026-09-11

### New

- **Font size and shortcut rebinding in Settings.** Interface, chat and
  code each take their own size, applied before the first paint like the
  theme. Every shortcut in the app can be recorded onto another chord;
  a chord another action or the system already holds is refused and the
  row names the holder. Keycaps everywhere draw what the key actually
  fires.

### Improved

- **A fresh install opens in light mode.** A pick you have already made
  is untouched.
- **Unfocused panes dim while you type.** One composer under four
  transcripts can send into the wrong session, so the panes step back
  the moment typing takes the placeholder's name away.

### Fixed

- **The right pane remembers itself per session.** One app-wide flag left
  it opened on a session's PR and blank beside the next, which had none.
  The tab pick follows the session; in a split, the pane's open state
  follows the group.
- **The Subagents tab is hidden where a session has none**, the same rule
  the PR, Docs and Issue tabs follow.
- **PR comment previews read as text.** A bot writes HTML as often as
  markdown, so a collapsed row drew raw `<h2><a href="...">` tags.

## 0.16.2 · 2026-09-10

### Fixed

- **⌘1–4 run clockwise round the split.** They followed the order panes
  were added, so in a 2×2 ⌘2 landed under ⌘1 rather than beside it. Now
  top row left to right, then bottom row right to left.

## 0.16.1 · 2026-09-10

### Improved

- **Each theme sets its own glass.** How much desktop shows through the
  window was one number for every palette, so it was tuned for none of
  them. Every shipping theme now names its own, light and dark apart.

## 0.16.0 · 2026-09-10

### New

- **Up to four sessions side by side.** Drag a sidebar row onto the
  transcript to open it beside, above or below the one you are on, or to
  drop it on top to replace it. The panes make a group, which lives under
  the space you made it in and draws as its own run at the top of the
  sidebar; it dissolves when one session is left. One composer serves the
  focused pane and names it in the placeholder. ⌘1–4 focus a pane, ⌘⌥W
  closes one, ⌘⌥↑/↓ step groups as a single row. **The view tabs moved to
  ⌘⌥1–3.**

### Fixed

- **Stop no longer kills your dev server.** It interrupted the turn and
  then stopped every background task with it — Monitors, subagents and any
  server you had asked to keep running. Backgrounding a task is a request
  for it to outlive the turn, so Stop now ends the turn and leaves them be.
  The subagent panel still stops one on its own.
- **Code takes its colours from the app's palette.** Every diff and fence
  drew Pierre's theme whatever you had picked, since the default only ever
  resolved the light or dark half. Catppuccin, Gruvbox and One Dark Pro now
  reach the themes they were ported from.
- **Switching to a session with browser tabs no longer opens the right
  pane.** Only an agent opening the first tab does that, which is what it
  was for.

## 0.15.0 · 2026-09-09

### New

- **An issue's status and priority change from Dray.** Menus on the opened
  issue's header and on the Issues page's rows — the first thing Dray
  writes back to a tracker. The glyph moves as you click and the write
  reconciles behind it; a refused write puts the old value back and shows
  what Linear said. ⌘⇧F focuses the Issues search, ⌘-click opens a row in
  Linear.
- **Markdown in your own messages renders.** `**bold**`, `` `code` `` and
  `[links](https://example.com)` draw as themselves in the prompt bubble
  instead of showing their delimiters. Inline marks only — a prompt is a
  sentence, not a document, so headings and bullets stay the characters you
  typed.
- **Paths in a message are clickable and open at their line.** `src/a.ts:12`
  in your own message or the agent's opens the file there. Relative paths
  resolve against the session's directory.
- **Shift+Enter continues a markdown list.** A new `- ` or the next number,
  with the items below renumbered; on an empty item it takes the marker off
  instead.

### Fixed

- **A message relayed with `dray send` no longer arrives as one paragraph.**
  A literal `\n` written into a shell string now draws as a line break.
- **Opening a menu no longer killed every keyboard shortcut for the rest of
  the session.**

## 0.14.0 · 2026-09-05

### New

- **Dray has a browser.** ⌘3 for the full view, or the Browser tab in the
  right pane. Tabs with favicons, device sizes, zoom, hard reload and
  DevTools on their chords, and a list of local servers that shows only
  this checkout's — another worktree's dev server never appears. Each
  session gets its own tabs and its own cookies.
- **Chromium is not in the download.** The app fetches it a few seconds
  after the first window opens, ~330MB, and Settings → Integrations shows
  where it has got to. Keeping it out of the bundle keeps it out of every
  update too.
- **`dray browser` lets an agent drive that browser** — open pages, click,
  type, read and screenshot, in its own session's tabs and nowhere else.
  **It needs a matching CLI: run `dray update`.** An older `dray` is
  refused by this app outright, and that refusal covers every command, not
  just the browser ones.
- **A link in the chat asks where to open.** Dray's browser or the system
  one, with ⌘-click skipping the question. URLs you type in your own
  messages are clickable now too.
- **⌘F searches the sidebar.** It works with the sidebar collapsed, and Esc
  clears the field while you are typing in it. Settling a session clears
  the query too — you found the row you came for, and the list it lands in
  is filtered by that same query.

### Improved

- **Transcripts you have stopped looking at leave memory.** Every one opened
  since launch used to stay resident, around 650MB after a day. A transcript
  is dropped on archive, on settle, and after ten minutes unviewed — never
  the one on screen, never one mid-turn, never one holding a card. Pictures
  in a transcript load as you reach them rather than all at once.
- **The main column's Changes tab is now called Diff**, which is what it
  shows. The right panel keeps its own Changes tab — that one answers what
  this turn did, where the view answers what the repository looks like.
- **A large amount of unused code is gone** — dead components, duplicated
  helpers, a marketing page's worth of unshipped sections. None of it was
  meant to change what the app does.

### Fixed

- **A notice on its way out no longer swallows the next one's shortcut.** A
  card that says "Deleted" sits for a moment before it goes, and it stayed
  what ⌘G and ⌘⇧D acted on for that whole moment — so one press did nothing
  and the other dismissed a card already leaving. One press is now one card.

## 0.13.2 · 2026-09-04

### Fixed

- **Installing an update relaunches the app again.** Install swapped the
  bundle and then quit for good — the relaunch ran on a path this app's own
  exit handler got to first. It now launches the new bundle before the old
  one exits, and a refusal is reported instead of leaving nothing running.
- **A sidebar row's working orb no longer overlaps its title.** The slot
  took its width from the hover buttons, which a pinned row mid-turn draws
  none of.

## 0.13.1 · 2026-09-03

### Improved

- **The space switcher takes the project filter's shape** — a name over a
  dot track, click to step to the next — so the two controls that scope the
  session list work the same way. Their order is yours to set, with ▲▼ in
  Settings.

### Fixed

- **Memory: the working orb and the shimmer get their own compositing
  layers.** Both repaint every frame, and painted into the page they
  repainted the whole document at animation rate whenever a session was
  mid-turn — which fed a WebKit leak of around a gigabyte an hour of use.

## 0.13.0 · 2026-09-03

### New

- **Spaces scope the sidebar to a set of projects.** A space is a tag on a
  project, so joining one needs nothing set up. Switching narrows the
  sidebar, the project picker, the session chords and both notification
  channels; the dock badge still counts everything, since it names no
  session.
- **The docs panel watches the files it has open.** A doc edited elsewhere
  is picked up rather than sitting stale until Refresh — a clean one adopts
  the new text, a doc you were editing keeps every keystroke and asks at the
  save whether to discard, overwrite, or back out with the text intact.
  ⌘⇧← and ⌘⇧→ step between docs.
- **Codex gets a slash picker, filled from its skills.** Codex expands no
  slash command, so a picked skill travels as its own input item instead of
  as prompt text. A lookup that cannot be made fails the send rather than
  going out as literal text.

### Improved

- **A question card's free-text answer is a box that grows.** A typed answer
  runs to a sentence, where the old single-line input scrolled it sideways
  out of view. Shift+Enter adds a newline.
- **Settle is hidden while a turn is running**, since the write lands but
  the agent keeps working.

### Fixed

- **Memory: transcripts you are no longer looking at are let go.** Every
  transcript opened since launch stayed resident — around 650MB after a day.
  They are now dropped on archive, on settle, and after ten minutes
  unviewed, never the one on screen, one mid-turn, or one holding a card.

## 0.12.8 · 2026-09-02

### Improved

- **Dictation loads its model on the press, and lets it go.** The engine was
  warmed at launch and held for the session — most of a gigabyte resident
  whether or not you ever dictated. It now loads when you start recording
  and unloads after ten idle minutes.
- **Settled sessions no longer split out Pinned.** A pin keeps a session in
  reach while the work is live; a history has no use for the group, so it
  and the Pin action are gone from the settled view.

## 0.12.7 · 2026-09-02

### Improved

- **Light mode is tinted, and it is Default's own palette now.** Light was
  the derived ramp at no hue; it runs cool blue throughout — tinted greys,
  a blue primary, and veils mixed off the foreground so they take the hue
  without naming a colour.

## 0.12.6 · 2026-09-02

### New

- **Check for Updates from About.** The menu bar's check reported into the
  sidebar, so a collapsed sidebar left the answer nowhere to land. The
  About tab carries the same check and every state of it.

### Fixed

- **pi's edits draw a diff again.** pi spells a replaced region
  `oldText`/`newText`, where the diff reader only knew
  `old_string`/`new_string` — so every pi edit printed raw JSON instead of
  the change it made.

## 0.12.5 · 2026-09-02

### New

- **A More models submenu, and Ultra on Codex.** The model menu keeps the
  models worth a chord at its top level and folds the rest under "More
  models"; Shift+Tab cycles exactly what the top level draws. Claude Code
  cycles Fable 5.1 and Opus 5, with Fable 5, Sonnet and Haiku below —
  where a pinned previous generation is the only route to a model no CLI
  lists. Effort gains Ultra above Max, offered per model, since that is
  how Codex reports it.
- **The sidebar leads with what is waiting on you.** Each project splits
  into needs-attention, then completed, then the rest, so a session
  blocked on a question no longer sits wherever recency put it. A nest
  takes the strongest state anything in it holds, and a project under
  three rows is left whole.
- **Start a task from a project heading.** Hovering a heading reveals a
  plus; clicking it opens the empty composer with that project picked.
  ⌘⇧P steps the project picker where it is drawn.

### Fixed

- **Agent CLIs installed through a version manager are found.** A bundled
  app inherits launchd's PATH, so only the known-directories list can find
  a CLI, and it knew nvm alone — a mise- or asdf-managed install went
  undetected. Every child also gets a `node` it can actually run, which is
  what an npm-installed CLI needs to start at all.
- **A new session's first prompt draws straight away.** It used to wait on
  the worktree, the spawn and the harness ack — one to two seconds on
  Codex and pi — while every later prompt appeared at once.
- **The spinner stops wobbling over glass.** Unpromoted, the rotating box
  was snapped to whole device pixels every frame, so a small arc orbited
  by a subpixel wherever it sat over the window's vibrancy.
- **Switching agent no longer flickers the model menu.** One list carried
  the previous harness's answer until the next landed, drawing one agent's
  models under the other's name.

## 0.12.4 · 2026-09-01

### Fixed

- **Quitting no longer crashes.** Once a transcription model had been
  loaded, quitting raised a crash report every time: the Metal backend
  frees its residency sets on the way out, after the Metal runtime is
  already down. 0.12.3 made this everyone's problem by loading a model
  at launch rather than on the first press.

## 0.12.3 · 2026-09-01

### New

- **A failed dictation keeps the audio.** The samples used to go into
  the engine and vanish with it, so the only cure was saying the whole
  thing again. Every recording is now parked on disk until the model
  answers, and Retry sends the same audio back through — including when
  the failure was a model that wasn't installed yet.
- **Other audio is muted while you dictate.** The microphone hears the
  speakers, so anything playing landed in the transcript as words nobody
  said. Your prior state is restored, so a machine already muted stays
  that way.

### Improved

- **The model loads before you press the mic**, at launch and whenever
  the selected model changes. Loading takes seconds and a first
  dictation is usually one word, so it could not hide behind the
  recording. Costs a resident model for a reader who never dictates.
- **Deleting a worktree from a notice is ⌘⇧D**, since plain ⌘D is
  dictation app-wide and a card raising itself mid-sentence must not
  take a chord the composer owns.
- **The composer takes focus when dictated words land**, and only if
  you are still on the session you spoke into.

## 0.12.2 · 2026-09-01

### New

- **Start work on an issue from the issues page.** The button hands you the
  empty composer with the issue already tagged, rather than starting a session
  behind your back — the page spans the whole workspace, so the project, agent
  and model are still yours to pick.

### Fixed

- **Dictation can reach the microphone.** 0.12.1 shipped it unable to: the
  bundle is signed with the hardened runtime, under which macOS refuses the
  mic before ever prompting unless the audio-input entitlement is granted. No
  dialog appeared and no row showed up in Privacy & Security.
- **The context ring fills for pi sessions**, and stays empty rather than
  showing a figure that would mislead — after a compaction, or on a turn that
  failed or was stopped.
- **The issues page waits for its first read.** Only the settled headings can
  draw without an answer, so for a beat they were the whole page and it read
  as a workspace with nothing left to do.

## 0.12.1 · 2026-09-01

### New

- **Dictate a prompt, transcribed on this machine.** ⌘D, or the mic beside
  send. No audio leaves your computer.

  **No model ships with the app** — Settings gains a Transcription tab that
  downloads one, and pressing the mic with none opens it. Each model lists its
  languages, size, and speed and accuracy scores.

  The words land in the draft of the session you spoke into, so switching away
  mid-recording doesn't lose them or file them somewhere else. Stop and cancel
  are separate controls; Escape cancels.

### Fixed

- **A resumed session no longer sorts its whole history above the reply.** A
  subagent numbers its own events from zero in the same log, so reading the
  last line restarted the count — and every event after it drew above
  everything that came before, which read as the answer never arriving.
  Already-affected logs heal on the next read.
- **⌘⇧A reaches pi.** The chord toggled between two agents, written when there
  were two, so the third was unreachable from the keyboard. It now steps the
  picker's own order.
- **A new session keeps the model you picked for that agent.** Starting one
  after visiting another agent's session repaired your pick against the wrong
  agent's list and landed on whatever led it.
- **The send button turns into Stop rather than swapping**, and spinners no
  longer wobble on the pull request buttons.

### Upgrading

- **macOS 11 is now the minimum.** The transcription engine needs it, and the
  version claimed before was a default nothing had tested.

## 0.11.0 · 2026-09-01

### New

- **pi runs, as a third agent.** Pick it in the composer beside Claude Code and
  Codex. Sessions stream, resume and stop; reasoning, answers, tool calls and
  token counts all reach the transcript.

  **A pi session runs ungated, and that is pi's own shape, not a setting.** pi
  has no permission system — not a different one, none — so there is nothing
  for Dray to ask through and the stance picker is hidden there. Everything the
  agent runs, it runs. The gate is an extension Dray will ship; until then, know
  what you are starting.

  pi names no default model on purpose, since which models work depends on the
  providers you have logged into. With none picked, pi's own settings decide.

- **A model library, for agents with more models than a menu can hold.** pi's
  list is whatever every provider you're logged into serves, so the picker draws
  your starred models grouped by provider and a searchable dialog holds the
  rest. A session's own model always draws, starred or not. Claude Code and
  Codex keep their whole list — each ships a handful, where a shortlist would be
  one more thing to set up.

### Fixed

- **Stopping a pi session asks it to leave rather than killing it.** pi holds a
  lock while it runs and a clean exit releases it, where a kill leaves the next
  pi waiting the stale one out for ~30 seconds — which looked exactly like Dray
  hanging, in a different session.
- **A pi that dies mid-turn closes its own turn**, rather than leaving the
  session working with a finished transcript and a Stop that did nothing.

## 0.10.1 · 2026-09-01

### New

- **Two more themes: One Dark Pro and Cobalt2.** Both dark-only. The default
  palette is called Dray now — the same colours under a name of its own, and
  the theme you had set stays set.
- **Copy a table from the chat.** Wide markdown tables scroll in place instead
  of being squeezed to a letter a line, and hovering one reveals a copy
  control.

### Fixed

- **A queued prompt draws its attachments.** An image attached to a prompt sent
  mid-turn looked dropped until the turn ended. Cancelling a queued prompt now
  hands the files back to the tray with the text.
- **A new worktree can't take a name a landed branch still holds.** The
  `worktree-<name>` branch stays on the remote after a session settles, and the
  PR tab looks sessions up by branch — so a redrawn name opened onto an
  unrelated merged pull request. The pool of names is much larger now, since
  every landed PR retires one for good.
- **Deleting a worktree no longer holds the dialog open** behind a spinner. The
  press starts the work and the surface answers at once; a refusal that lands
  afterwards takes it back and carries git's own reason.
- **A project heading no longer drifts a tooltip over the sidebar** while
  you're scanning it.
- **Fullscreen drops the glass for every theme**, not just the default. There
  is nothing behind a fullscreen window, so the layering cost contrast and
  bought no depth.

## 0.10.0 · 2026-08-31

### New

- **Markdown opens in the side panel, and you can edit it there.** Clicking a
  `.md` file in the chat used to hand it to an external editor to read
  something Dray already renders. It now opens in a Docs tab beside Changes
  and PR, with a view/edit toggle. Anything that isn't markdown still goes to
  your editor.

  Saving is explicit, and a save is refused rather than landing if the file
  changed underneath — the agent shares the checkout — with Reload or
  Overwrite offered at that point.

- **A Branch tab in the Changes view, for this session's own commits.**
  History logs the whole branch, so a session's commits sat buried under
  however long the branch it forked from is. The base comes from the branch's
  own reflog, so a session started from another session's branch doesn't claim
  that branch's work.

- **Beta updates, in Settings under About.** The channel existed and nothing
  could reach it. Turning it on offers prereleases; turning it off leaves you
  on the next stable build, since a stable release always sorts above the
  betas that preceded it.

### Fixed

- **A light palette on a Mac set to Dark no longer goes grey.** The window's
  blur followed the system rather than the mode you picked, and light hid it
  by nearly giving up on glass. It's properly translucent again.
- **The composer has an edge again in dark mode.** It was left with neither
  border nor shadow, so the card floated over the transcript with nothing
  drawing the box.
- **A stable release no longer moves the beta channel backwards.** A hotfix
  shipped while a beta was open replaced the beta manifest with an older
  version, so beta readers saw nothing and a fresh opt-in could never reach
  the open beta.

## 0.9.3 · 2026-08-31

### Fixed

- **Merging a pull request no longer announces every other one as ready.**
  GitHub recomputes mergeability across the project on a merge, and each PR
  settling back out of that window raised its own "Ready to merge" card.
- **An unrecognised agent name no longer empties the sidebar.** One session
  written by a build that knows an agent this one doesn't failed the whole
  index, so every other session vanished with it. The name is now carried
  through untouched.
- **Unsettling a session follows it out of the settled view.** The row left
  the list it was drawn from and the view stayed put, so the reader was left
  looking at where it had been.
- **The agent names files by absolute path**, so a filename in its prose is a
  link you can click. Codex also learns what "parent session" means — it read
  it as a git parent and went looking through commits.

## 0.9.2 · 2026-08-30

### New

- **Light mode works for the Default theme.** It was the last theme with no
  light side, so the mode picker sat disabled for anyone who never changed
  palette. System, Light and Dark all apply now.
- **A logged-out agent offers a way back in.** An expired login ended every
  turn with the harness's own sentence and nothing to do about it — `/login`
  cannot be reached from inside a session. The composer now names the cure and
  a button opens the login in a terminal. A wording neither harness recognises
  still reports the failure as before.

### Improved

- **Model takes Shift+Tab**, the cheapest chord, since it is the pick reached
  for most often; effort moves to ⌘⇧E and double-tap Shift is gone. ⌘I opens
  the issues page.

### Fixed

- **A failed turn draws its sentence once.** The harness sends it twice, so
  every failure appeared in white and again in red.
- **Opening a long session is fast again.** A 61-turn session took ~700ms
  before anything appeared; the newest turns now draw first and the rest fill
  in above them.
- **`dray` tells a sandboxed refusal from a closed app.** Every connect error
  read as "Dray isn't running", which named no cure when the real cause was
  the agent's own sandbox. Update the CLI with `dray update`.

## 0.9.1 · 2026-08-29

### New

- **Codex knows Dray's rules.** Claude Code was given them at spawn and Codex
  was given nothing, so it knew neither the reply style nor that `dray`
  exists. It has its own instructions now, sent on resume too, and
  `dray skill install` writes the skill where Codex reads it. Update the CLI
  with `dray update`.

### Fixed

- **A Codex session gets a generated title.** Titling always shelled out to
  `claude`, so a reader without it installed silently kept every session's
  prompt-derived title. Codex titles itself now.
- **The model picker remembers a model per agent.** One stored pick served
  both, so switching agent and back replaced a deliberate choice with whatever
  led the list. A new Claude Code session also seeds Opus rather than Haiku —
  seeding cheap made every untouched session weak.
- **A spawned session no longer inherits an effort its agent didn't ask for.**
  The two ladders share every name and Codex accepts whichever is passed, so a
  Claude parent on High started its Codex child above Codex's own default,
  silently.
- **The composer's picker is readable over the transcript.** It was the last
  floating list with no blur behind it, so the transcript showed through the
  list of files or commands.

## 0.9.0 · 2026-08-29

### New

- **Codex runs, as a second agent.** Pick it in the composer beside Claude
  Code and the session spawns `codex app-server` instead. Sessions stream,
  resume and stop; the transcript draws messages, reasoning, shell calls and
  file diffs; the context ring fills. Approvals are wired, and the buttons on
  the card are Codex's own — where it offers no way to refuse, Dray adds one.

  Two differences are Codex's, not choices: it splits Dray's permission mode
  into two settings (when it asks, and what a command may touch), and it has
  no plan mode, so Plan is hidden there. Changing model, effort or mode
  restarts the session, image prompts are not supported yet, and a Codex
  session cannot be forked.

- **The agent's CLI is checked before you type.** Picking an agent that isn't
  installed marks it in the picker and draws a notice with the vendor's own
  install command and a link, rather than failing after a session already
  exists.

- **Click a filename in the chat to open it in your editor.** It revealed the
  file in Finder before. Tool rows, `@mentions` in your own messages and a
  path an agent writes into a sentence all reach it, and the editor is its own
  preference — Finder stays the default, and any failure falls back to it.

- **Open a session's working directory in an editor, terminal or Finder.** A
  split button in the right panel's tab row: the left half opens in whichever
  app you chose last, the chevron picks without launching anything. Installed
  apps are detected with their own icons.

### Improved

- **Settings has tabs.** Five groups in one scroll meant reading past four
  to change one.
- **Accept edits is gone as a permission mode.** It applied file edits without
  asking while still asking about commands — too narrow a promise to sit
  beside Auto. Sessions set to it now read as Auto.

### Fixed

- **A session running a dev server can be forked again.** Fork refused while
  any background task was outstanding — and a dev server never ends — so it
  was refused for the rest of that session's life, with the menu item left
  enabled. It now refuses only while a turn is actually in flight.
- **`dray issue link` works inside a worktree session.** The documented form
  named `$DRAY_SESSION_ID`, and the agent's own guard refuses any command
  naming an environment variable there — silently, so the issue was never
  linked. The session id is now optional and read by the CLI itself. Update
  the CLI with `dray update`.
- **"Spin up a session" starts a Dray session.** That phrasing and its
  neighbours reached for the agent's own subagent tool instead.

## 0.8.2 · 2026-08-28

### New

- **A Skill call reads as one.** The harness types it like any other tool and
  leaves the title empty, so the row said "Skill" over raw JSON and a result
  that only repeated the name. It now carries the skill's name in the header
  and its brief as prose, and the name shows as soon as it lands.
- **A retrying turn says so.** The API retries up to ten times behind a turn
  that otherwise just looked slow. The attempt count leads, and the cause is
  named where the wire carries one.

### Improved

- **Run server moved into the handoff row**, behind the composer, where the
  other canned prompts live — the toolbar sets things, and this one acts.
  The row is three buttons now: Commit, Create PR and Run server. Five ran
  wider than the composer and drew over the right panel. Commit & push,
  Draft PR and Push are a sentence in the composer like every other button
  there already is.

### Fixed

- **A `#DRA-53` you typed no longer links the session to that issue.** Every
  tag in a prompt was written onto the session, so "this is unrelated to
  #DRA-53" filed the session under it forever. The tag still draws as a
  button; linking is the agent's to do.
- **A question the CLI withdraws no longer leaves its card standing.** The
  card sat there answering nothing and the waiting mark stayed lit until the
  session ended.
- **A failed turn shows what went wrong.** It printed "Turn failed —
  stop_sequence" over the harness's own sentence, which is the half worth
  reading — "resets 9:05pm", "run /login".
- **The branch button in the session header says what it copies.**

## 0.8.1 · 2026-08-28

### New

- **Run server, in the composer toolbar.** Starting a session's dev server
  meant finding its worktree path and pasting it into a terminal, once per
  session. The button sends the prompt instead, so the server lands as a
  background task the orb already shows and the subagent panel already stops.
- **Click the branch in the session header to copy its directory.** That path
  is what gets pasted into a terminal, and a worktree session's directory is
  not the repository root the title names.

### Fixed

- **A background task no longer holds the turn open.** A dev server, a
  `Bash(run_in_background)` or a `Monitor` never ends on its own, so the
  session sat working — Stop armed, the indicator spinning, no completion
  notice — until you clicked Stop yourself. The turn now ends with the
  agent's own reply, and a background subagent reporting back later opens
  its own turn, which is what the hold was there for.
- **A tool call caught by a child exiting no longer shimmers forever.** The
  CLI cannot announce its own death, so the last task set stood until
  something else replaced it.
- **Badge images in a pull request comment sit on their line.** A severity
  badge inside a heading dropped the title to the badge's bottom edge and
  padded the line out. A paragraph holding nothing but an image keeps its
  own spacing.

## 0.8.0 · 2026-08-27

### New

- **Linear issues, read-only.** An Issues page in the main column with scope
  chips, search and groups by state; an Issue tab in the right panel carrying
  the description, uploads, people and comments; and `#DRA-53` tags in the
  composer that resolve on send and open the issue from the sent message.
  Connect with a personal API key on the page itself — Dray never writes to
  the tracker, so nothing moves status or leaves a comment. Your agent still
  wants Linear's own MCP server to read an issue in full.
- **Themes, and light mode.** Default (the old greys), plus Catppuccin and
  Gruvbox as real ports. Light mode ships for both; Default stays dark-only
  and the mode control says so. Set them in Settings, under Appearance.
- **Search the sidebar.** The Search button becomes a field in place and
  typing narrows the list by title. Pins, project headings and nesting all
  hold while a query is on.
- **A Pinned group leads the sidebar.** Pinning worked end to end and drew
  nothing; a pinned session now leads the list whatever project it is in, and
  its children follow it there.
- **Delete branch on a merged or closed pull request.** Merging left the head
  branch on the remote forever. The row is remote-only and refuses a fork's
  branch outright.
- **`dray update` stops when it is already current.** It used to download and
  swap the binary every time and say nothing about being up to date. `--force`
  still reinstalls.

### Fixed

- **A new task no longer opens with the wrong pane.** The right pane is
  app-wide, so a new task inherited whichever one the last session left open
  and drew an error the moment the first prompt created the session.
- **`[blocked]` no longer lands in prose.** Link hardening dropped an
  unresolvable href and then wrote the word beside it, so review badges and
  bare relative paths in agent output both put it into the text you read.
- **The dev build names its checkout.** Several worktrees mean several dev
  builds that look alike, so the badge reads `Dev · <branch>` and sits at the
  bottom of the sidebar.
- **A busy dev port no longer fails the build.** One worktree's `pnpm tauri
  dev` refusing to start because another's is already running was the ordinary
  case with several sessions open; the port is now probed upward from 1420.

## 0.7.3 · 2026-08-26

### Fixed

- **The sidebar mark and the PR panel no longer disagree.** They read GitHub
  separately — one per repo, one per branch — with nothing joining them, so a
  "Ready to merge" notice could land on a panel still saying checks were not
  passing, or the panel went green beside a row still spinning. Each read now
  tells the other when something changed, and a panel-triggered read stays
  quiet so the two cannot keep asking `gh` on each other's behalf.
- **A stale answer can no longer overwrite a newer one.** Reads are sequenced
  per branch, so a slow reply landing last stops winning, and two pull requests
  on one branch are now picked the same way in both places.

## 0.7.2 · 2026-08-26

### New

- **A settings dialog, and analytics behind a switch in it.** Dray now reports
  one event — `app_started`, carrying no properties — so there is a count of
  how many people run it. Nothing about your sessions, prompts, repositories or
  files is collected, and there is no second event.

  **It is on by default.** Turn it off in Settings, or set `DRAY_NO_ANALYTICS`
  in the environment, which wins over the stored setting in one direction: it
  can switch reporting off, never on.

### Fixed

- **A dev build no longer steals the installed app's socket.** They share one
  file, so running `pnpm tauri dev` took the channel over — every `dray` call
  reached the dev app while the installed app's own agents wrote into a socket
  nobody was listening on. Each build now has its own.
- **Project groups follow the project list's order**, not the recency of the
  sessions inside them. Replying to any session used to lift its whole project
  above the others, moving a heading under your eye mid-turn.
- **A relayed message no longer shows its plumbing.** The
  `[message from the Dray session …]` prefix is what tells the receiving agent
  who sent it, but it was drawn in the bubble too — the avatar above already
  says that.

## 0.7.1 · 2026-08-26

### Improved

- **The sidebar groups sessions by project.** All Projects used to interleave
  rows from every repo with nothing saying which one a row belonged to. Rows
  now gather under a muted project name, taken from the sessions actually
  present — so an idle project draws no heading at all. A spawned session stays
  under its parent whatever its own project says, and ⌘⇧↑/↓ still walks the
  order you see.

## 0.7.0 · 2026-08-26

### Upgrading

**Update the app first, then the CLI.** This release moves the app/CLI socket
to protocol v2, and the two refuse each other across that line rather than
guessing — an old CLI silently ignoring a field it does not know is how a
session spawned to review unpushed work reviews none of it and reports back
that everything looks fine. The app is the half that cannot be fixed from an
agent, so it goes first; the CLI then self-heals with `dray update`.

**If you are on CLI 0.1.0, re-run the install command by hand:**

```sh
curl -fsSL https://www.drayhq.com/install.sh | sh
```

`dray update` shipped in 0.2.0, so the refusal names a command that version
does not have. This is the last release that can happen to.

### New

- **Fork a session from the sidebar.** Right-click a row to carry a
  conversation on twice — in place, or into a worktree of its own. The copy
  opens reading exactly like its source, and the fork is lazy: the row appears
  at once and the CLI only does its half on the first send, so forking costs no
  child process and no waiting. Refused while the source is mid-turn, since a
  fork is taken by reading a transcript a live session is still writing to.

- **`dray new --from` bases a spawned session on existing work.** Sessions
  always forked from `origin/<default>`, so a spawned session could not see
  what the session that spawned it had just done — putting "have a second model
  review this" out of reach. Takes a session id, a branch or any ref. Still a
  new worktree; only the base moves, and only committed work travels.

- **The sidebar draws lineage as connector rails.** Each level gets its own
  rail and a row elbows onto its parent's, so a grandchild reads as hanging off
  its own parent rather than off the root.

- **A relayed message is drawn as its sender.** A `dray send` used to land
  looking like something you typed, with the attribution as prose in the text.
  The sender now rides the event itself, above the bubble and clicking through
  to the session that sent it. It gets a generated mark seeded on session id —
  a session is not an account, and the initial-in-a-circle was a people
  fallback standing in for a picture that never existed.

- **`dray ls` says which session spawned which.** The parent is named on the
  row rather than given a second id column, since most rows have no parent and
  two bare uuids under no header read as noise.

- **`dray update` upgrades the CLI in place.** Re-running the installer used to
  be the only route, and it reinstalled the same version forever.

### Improved

- **The commit buttons name what they act on.** "commit" on its own reads as a
  topic rather than an instruction; "commit your changes" settles it.

- **`dray new` no longer takes a worktree name.** An agent has no basis for
  picking one, the app already generates a readable name, and a supplied name
  is one more thing that can collide. Every spawned session still gets a
  worktree.

### Fixed

- **`dray new` from inside a worktree session named the wrong project.** It
  read the worktree it was standing in rather than the repository, so the new
  session got a directory that never gets created — leaving Changes, commit and
  PR all reading somewhere that does not exist. Silent, because nothing could
  tell that guess apart from a deliberate `--project`.

- **A long path or URL moved every other message sideways.** With no
  whitespace to break on it ran past the bubble and set the scroll width of the
  whole column.

- **Re-running the CLI installer reinstalled 0.1.0 forever.** It asked for a
  pinned tag, and nothing else could push a CLI update — the app's updater
  swaps the `.app` bundle, which the CLI is not in. The installer now resolves
  the newest CLI release itself, and refuses rather than quietly installing
  something ancient when it cannot reach the API.

- **A protocol mismatch names the cure, and the right half of it.** A CLI
  behind the app is told to run `dray update`; an app behind the CLI is told to
  update the app. Naming the wrong one is worse than naming neither.

- **A running check no longer sits off the row's centre line**, and it outranks
  the working orb rather than the other way around. The orb reports something
  you set going and can read in the transcript; CI reports on its own schedule
  and the row is the only place it lands.

## 0.6.0 · 2026-08-26

### New

- **An agent can fan work out into its own Dray sessions.** "Work through these
  three issues" now becomes three sessions, each in its own worktree, each a row
  in the sidebar you can open, interrupt and delete like any other. Spawned
  sessions nest under the one that created them, and messages travel both ways —
  a child reporting a summary up and a parent handing extra context down are the
  same command. They inherit the model, effort and permission mode of the
  session that spawned them, and a spawned session may spawn once more but no
  deeper.

  It wants the `dray` CLI, which the agent installs itself:
  `curl -fsSL https://www.drayhq.com/install.sh | sh`. The app installs nothing —
  it only names the capability, and the agent gets on with it.

- **⌘⇧← and ⌘⇧→ step the Changes sub-tabs**, the same shape ⌘⇧↑/↓ already steps
  the session list. Clamped rather than wrapped: with two entries, wrapping
  makes both chords do the same thing.

### Fixed

- **The `dray` install command 404'd.** It resolved GitHub's latest release,
  which the app's own releases take over — so the one command that installs the
  CLI reached a build that never carried it. It now asks for the CLI release by
  name.

## 0.5.3 · 2026-08-25

### New

- **A pull request turning ready to merge says so.** CI reports with nobody
  watching, and the panel's own line going from "Checks not passing" to "Ready
  to merge" is a silent two-word swap you'd only catch by looking. The notice
  is raised whatever you're doing, and only on the transition — a PR already
  ready when the app opens is recorded in silence rather than opening a card
  per landed branch at every launch.

### Fixed

- **Worktree sessions kept their first-prompt title.** Title generation ran in
  the session's own directory, which for a worktree the CLI only creates after
  launch — so the spawn failed into stderr and the fallback stood. Every
  worktree session on disk had one.
- **Deleting a worktree still cost the PR tab.** The session moves to the
  project root when its tree goes, and git's HEAD there is whatever that shared
  checkout is on — usually `main` — so the tab looked the PR up by the wrong
  branch, got nothing back, and hid itself. Sessions settled before this
  release get their tab back on startup.
- **A merge state GitHub hadn't worked out yet read as ready.** It put a merge
  button under a pull request that couldn't take one, and would now have
  sounded a notification for it too.

## 0.5.2 · 2026-08-25

### New

- **The sidebar says which work has landed.** A merged PR now marks its row
  alongside open and draft, so the question the list gets scanned for at the
  end of a day — what can I settle — no longer means opening every session in
  turn. A branch whose first PR merged and whose follow-up is open still reads
  as live work.
- **CI on the row, in the two places it matters.** A running check takes the
  timestamp's slot behind the working orb; a failing one turns the PR's own
  glyph red, because a broken build is a fact about that pull request rather
  than another thing on the row. Passing draws nothing at all — marking every
  green branch green a second time makes the mark that does need reading
  harder to find.
- **⌘R refreshes whichever panel tab you're reading**, the same action as the
  button in the tab row.

### Improved

- **The PR tab keeps its place whatever state the PR is in.** Merging one sent
  it to the end of the row, reshuffling the tabs under the cursor at the moment
  you were looking at what you'd just done. The pane opening itself on a new PR
  now selects that tab too, instead of landing on Changes.
- **The PR buttons stay hidden on a branch holding nothing new.** Level with
  its base and a clean tree means the button opens a pull request with no diff
  in it.
- **Red is for failures worth acting on.** A group header no longer reds
  because one call inside it failed — the failing row says so itself once
  expanded. Across ten sessions of logs, 38 of 45 failed `Bash` calls were the
  agent probing and missing: a guessed path, a glob, a binary check. Red on
  every one made red the transcript's resting state.
- **The worktree card shows itself deleting.** Unlocking, removing and deleting
  the branch run for seconds, and a dead button through all of it read as a
  click that missed.

### Fixed

- **The PR tab looked up the wrong branch and hid itself.** It rebuilt the name
  from a guess made when the session was created, so a `git checkout` inside a
  worktree left it asking GitHub about a branch holding no PR — an empty
  answer, a hidden tab, and nothing said. It reads the branch git reports now.
- **Deleting a worktree took the PR tab with it.** The session's branch was
  cleared alongside the tree, dropping the only record of where its pull
  request lives — exactly when the reader was settling the work.
- **A second edit to the same file could crash the diff.** Highlighted lines
  were cached under the file's name alone, so a longer diff reused the first
  one's and walked off the end mid-render.

## 0.5.1 · 2026-08-24

### New

- **A row of end-of-turn actions, parked behind the composer.** Hover the strip
  above it and Commit, Commit & push, Push and Create PR slide clear. All but
  push send a short prompt rather than running git themselves, so the agent
  writes the message with the context it just worked in and anything that goes
  wrong lands in the transcript like any other tool failure. Push runs
  directly — it has one correct implementation and nothing to decide. Which
  buttons exist follows the tree: dirty gets Commit, clean-and-ahead gets Push
  with a count, and PR buttons stay hidden on the default branch or where the
  branch already has one.
- **Sidebar rows mark a branch that has somewhere to land.** Open PRs are
  emerald, drafts carry the draft glyph, and the whole list costs one `gh` call
  per repository rather than one per row.
- **A screenshot the agent takes is one you can see.** A `Read` of an image
  answers in an image block and no text, so the row used to name a picture and
  show nothing. It now draws it uncropped at reading size, opens into the
  lightbox, and leaves its tool group — "Read 3 files" says nothing useful
  about three screenshots.
- **⌘↓ scrolls the transcript to the bottom.**

### Improved

- **A PR now appears the moment the turn that opened it ends.** The panel used
  to poll only while the PR tab was visible, and that tab hides when there is
  no PR — so the one state that needed a recheck could never recover on its
  own, and a PR stayed invisible until you switched sessions and came back.
- **The delete-worktree dialog stays open while git works.** Unlocking,
  removing and deleting the branch take seconds on a large tree, and a dialog
  that closed on the click left the app looking idle.

### Fixed

- **Links in the transcript opened nothing.** The link-safety modal confirmed
  through `window.open`, which a Tauri webview ignores without a word — Copy
  link worked, Open did not.
- **A session that read images carried them twice.** The CLI repeats the bytes
  on a sidecar field that was being persisted verbatim: 12MB of base64 in one
  14MB log, read whole on every open, drawing nothing.
- **A default branch with a slash in it broke the handoff row.** `release/current`
  was cut to `current`, which matches no branch, so the row read the default
  branch as a feature branch and offered a PR against the branch already
  checked out.

## 0.5.0 · 2026-08-23

### New

- **A session's worktree can be deleted, and the chat survives it.** Nothing
  else cleans these up — the CLI never sweeps a tree it made with
  `--worktree` — so every one Dray spawned sat there after the work landed.
  Settling a task now offers removal on a card that expires into keeping it,
  the settled bar carries a button for later, and deleting a session takes its
  worktree with it. The transcript, the log and the session itself stay; only
  the directory goes.
- **The dialog counts what would be lost first** — commits no other branch or
  remote holds, and uncommitted files — so a tree with work still in it says
  so before you answer. A tree another session is working in right now is
  refused outright.
- **A commit's own message, above its diff.** The history row holds the subject
  alone, so a commit whose reasoning is in its body read as a bare headline.
  Clamped to two lines, with "Show more" only where two genuinely don't hold
  it.

### Improved

- **⇧⇥ cycles effort now, not permission mode.** Permission gets set once and
  left; effort is the dial you reach for mid-work, so it takes the cheapest
  chord. `low` stays out of the cycle and pickable from the menu — a blind
  chord shouldn't make the model worse at the job. The toolbar is reordered to
  match: model first, permission last.
- **The sidebar's pin action and search are parked.** Neither was wired to
  anything you could use, so neither is drawn.

## 0.4.0 · 2026-08-22

### New

- **The main column has tabs now, and Chat is one of them.** Beside it sits
  **Changes** — a read-only view of the session's whole repository: the files
  you have uncommitted against HEAD, the branch's history, and the selected
  file's diff in its own pane. ⌘1 and ⌘2 switch between them, and the
  transcript is hidden rather than torn down, so scroll position and every
  diff you had open survive the flip.
- **Split or unified diffs**, toggled in the pane and remembered. Split is the
  default — it's what you get in every other git client.
- **A face on every commit**, resolved from the author's email.

### Improved

- **The right pane's Changes tab still answers the older question** — what did
  *this turn* do. The new view follows the branch instead. Two surfaces, not a
  duplicate.

### Fixed

- **A review that left only file comments showed nothing.** Inline comments
  live in their own list and the review holding them comes back with an empty
  body, so the panel dropped the envelope and the whole conversation with it.
  A review row now opens onto its file comments, and each of those onto its
  replies.
- **One long file path in a bot's table pushed every other column off the
  pane.** Table cells wrap anywhere now.
- **A fresh `git init` with nothing committed** said it wasn't a repository and
  hid its files. It now reads as what it is: every file an addition.

### Note

The repo view reads and never writes. Committing and pushing stay with the
conversation next door, which is where the work is being made.

## 0.3.0 · 2026-08-22

### New

- **A PR tab in the right pane**, beside Changes and Subagents. It shows merge
  readiness, the checks on the tip commit, and the review and bot comments as
  one timeline. When a session's branch has an open PR the tab leads the row
  and the panel toggle turns green — at that point the work is about landing,
  not about the last turn.
- **Merging, from the app.** The button names the method — merge, squash or
  rebase — in its own menu, and arms a confirm before it does anything. A draft
  can be marked ready and a closed PR reopened.
- **A dock badge for what's waiting**, counting the same rows the sidebar rail
  marks: turns you haven't read, and sessions blocked on an answer.

### Fixed

- **Desktop notifications were silent.** They fire only when you're in another
  app, which is exactly where the in-app sound can't reach you. A question now
  sounds different from a finished turn.

### Note

The PR tab runs on the `gh` CLI, so it uses the login and enterprise host you
already have. Without `gh`, or on a checkout with no GitHub remote, the tab
stays hidden; logged out, it says so rather than erroring.

## 0.2.0 · 2026-08-21

### New

- **A session tells you when it wants you.** A turn finishing, a permission
  request and a question each announce themselves once, on the channel that
  suits where you are: a desktop notification when Dray isn't focused, a card
  in the corner when it is focused but that session is off screen, and nothing
  at all when you're already looking at the transcript. Clicking the desktop
  notification opens the session it came from.
- **⌘G opens the oldest card** without reaching for it. The card names what is
  wanted — "Needs permission", "Task finished" — and leaves on its own.
- **The sidebar marks both states, in two colours.** Green means a turn
  finished and you haven't read it, and clears when you look. Yellow means the
  session is waiting on an answer, and only answering clears it.
- **A sound when a session settles**, alongside the card.

### Note

macOS asks for notification permission the first time Dray posts one. Deny it
and the in-app card and the sidebar marks still work — the desktop banner is
the only thing lost.

## 0.1.2 · 2026-08-15

### New

- **The window is glass.** The desktop shows through the transcript, while
  cards, menus and the composer keep their own fill — so the wallpaper reads as
  the room the app sits in rather than a wash over the text. Fullscreen drops
  it, since there's nothing behind a fullscreen window to show through.
- **A scroll-to-bottom button.** Scrolling up unpins the transcript for good,
  so a session that kept growing left no way back to the live end but a drag.

### Fixed

- **The titlebar drags the window again.** Every drag was being rejected before
  it started, and the parts of the bar carrying a label — session title, project
  name, branch — were dead to the pointer even once it wasn't.
- **Long paths in the file and command pickers no longer spill past the row.**
  They ellipsize.
- **The send hint hides while a picker is open.** It sat behind the list, and it
  was untrue there anyway: Enter completes the highlighted row.

### Improved

- **Stepping between sessions is ⌘⇧↑/↓**, was ⌘⌥↑/↓.
- **Shift+Tab is stated on the permission button's tooltip**, rather than only
  inside the menu it opens — where the modes already are.

## 0.1.1 · 2026-08-14

### New

- **Check for Updates… in the app menu.** Answers either way: "Up to date" or
  "Couldn't check", rather than going quiet the way the background check does.
  A check nobody asked for stays silent; one you asked for doesn't.
- **Stop now stops background tasks.** Stopping a turn left backgrounded tasks
  running, so the session sat busy until they drained on their own. Stop now
  interrupts the turn and stops each outstanding task.
- **You can send while a background task runs.** A prompt typed with a task
  outstanding was queued behind a turn boundary that a background shell never
  produces, so it sat there. It sends now.
- **Confetti when a session settles**, on the same beat as the sound.

### Fixed

- **Esc no longer leaves fullscreen.** With the composer unfocused, Esc fell
  through to the webview, which macOS reads as "leave fullscreen" — so the
  window resized instead of the key cancelling anything.
- **The blocked-install reason moved into a tooltip.** It sat under the button
  as a standing line of prose, which read as a permanent second row.

## 0.1.0 · 2026-08-14

First stable release.

### New

- In-app updates on a stable and a beta channel, with the app checking on launch
  and every six hours and installing on request.
- Quitting asks first, so a turn in flight isn't killed by a stray ⌘Q.
