# Dray for Android

A native Kotlin + Jetpack Compose client of `dray-serve`, ported from the iOS
app's first App Store version (0.1.0, `apps/ios` before its 0.2.0 additions).
It runs no core and no agent: every session lives on a server, and the phone
reads and drives it over the same WebSocket the desktop and iOS use
([SERVE-PLAN.md](../desktop/SERVE-PLAN.md)). #1379.

## What this foundation does

- **Pairing**: a `dray://connect?url=…&token=…&name=…` link (the pairing QR,
  which the system camera opens too) fills Add server but never adds unasked;
  the in-app scanner reads the same QR (CameraX + ML Kit); or paste the
  address and token, where a whole connect line fills both. Tokens are sealed
  with an Android Keystore key, never stored plain.
- **Every saved server at once, one merged list**: the desktop sidebar's
  stage runs, a child hanging off its parent on an elbow, PR marks from
  `pr_marks`, a project strip, the settled view, a waiting card under its
  row, and each server's trouble as a card with Retry or Fix. Shared machines
  (`share_machines`) join as servers of their own. The list draws from the
  last read's cache before any socket is up.
- **Nothing is drawn as working on a cached row's word** (#2888, iOS's #2885):
  `Store.working` and `running` want the server `vouched`: its list read this
  launch, and the server not `lost` since (10s down). A stopped sandbox's tasks
  worked for good without it.
- **Every list and count draws a row through `Store.overlaid`**: on a machine
  not `vouched`, what it last told the bot's server (`BotStalls.lastKnown`,
  bots.md) goes over an older copy, and a flag any server holds for it goes
  over both, that being a change still on its way there.
- **A machine the phone also pairs directly shows once** (#1404, Store.swift's
  rule with the iOS review applied). Every welcome carries `identity`, a hash
  of the server's token a relay passes through; a shared machine's is learnt
  on its first connect and kept (`copyIds`), so later launches hold the copy
  back before it ever connects. It is held back only while the direct one is
  on and not failing: refused, or down past `LOST_AFTER_MS`, brings the copy
  back and hides the direct one's stale rows instead (`covered`). Removing a
  server lets back only copies held for it. A dropped copy never unregisters
  push — the server keeps one tag per handle, so its twin re-registers — and
  an alert tagged with either id opens through `shownAs`.
- **Transcript**, live: finished turns fold to prompt, summary and answer;
  runs of one tool group; a running turn keeps its newest five rows; `lite`
  reads with a call's body read whole on demand (`get_session_calls`);
  pictures inline and full screen (pager, pinch, double-tap, drag down);
  browser recordings play in place (Media3, token in `/file`'s query).
  A chat's first read since launch draws "Checking new messages…" at its
  foot; later opens read quietly (`serverRead`).
- **A turn too long to come at once opens on its newest part** (#2788): that
  first read says `part` beside `lite`. A part is told by its first event being
  no prompt while `olderBefore` is set (`beginsInside`), and names its work
  without a count ("Tool calls · messages"), its first run of calls included,
  until `get_session_page` has brought the rest, read as its top is reached. A
  server from before `part` sends the turn whole. Later reads ask for the turn
  whole, being laid over what is held, and a part never joins a held event: it
  could sit past a gap.
- **A socket reading connected is not trusted** (iOS's #1635). One the server
  dropped while the phone slept stays open here and silent, and the app is
  frozen in the background, so no ping runs to find it. Coming back to the
  front probes it and reconnects where nothing answers in 5s; every 25s a probe
  reconnects past 15s with neither its answer nor any frame. The probe is a
  `live_state` call, not a WebSocket ping: OkHttp sends none on demand, and a
  relay answers pings itself for the machine behind it. The reconnect re-reads
  the index and every held transcript: the chat on screen first, alongside the
  index, then the rest one by one, newest first (`catchUpOrder`); one opened
  meanwhile goes next. Test it behind iOS's
  `scripts/freeze_proxy.py` with `adb reverse` to the proxy's port.
- **A reply can be older than an event that landed before it** (#2455): the
  server runs calls side by side and one socket carries both. So a list read
  has what events said meanwhile laid over it again (`readRows`), a chat's
  first read keeps what arrived before it (`early`), and a page asked before a
  catch-up is dropped.
- **A send, an answer or a start runs on past the screen that asked**
  (`Store.outlive`, #2455). A composition's own scope ends with it, which cut
  the call off halfway: words unsent, or sent and still in the box. The store
  empties the box and says which chats have a send out.
- **A lost answer is not a refusal** (`store/StoreLost.kt`, #2489, iOS's
  `unsure`): `DrayError.answered` says the server itself refused, and anything
  else leaves it open whether the call was carried out. So the same words sent
  again ask the session's log and its queue first, a start again asks for the
  session the last one was to make, and a draft is saved again under the same
  id. A cut link stops nothing on the server, so for a while after it went
  out "not there" reads as "not there yet" and is asked again. Its box empties, and "Couldn't send" goes, as soon as the words are seen
  in the chat. A prompt taken back whose answer was lost returns to the box on
  the next read, where it is neither waiting nor sent.
- **Settled sessions are read once per connection** (#2411), after the
  transcripts, and again as the settled view opens: every one of them, so never
  each time the list shows. `session_changed` keeps them current between.
- **Large frames come packed** (`"deflate": true` in the hello, SERVE-PLAN.md):
  a binary frame is raw-deflated JSON, inflated off the main thread. A server
  from before it ignores the field and sends text.
- **An agent is warm by the time a new task is sent** (`store/Prewarm.kt`, the
  desktop's prewarm.ts): typing or dictating in the new task dock asks for one on
  the dock's picks, and it is let go a minute after the last key. Never for a
  bot, a sandbox or a project still to be cloned. `NewTask.agentArgs` builds
  both the warm-up and the send, since only a send that matches takes it.
- **Offline is a probe's verdict** (`net/Network.kt`, #1704, the desktop's
  #1703). The default-network callback says when something moved; an HTTPS
  `HEAD` to drayhq.com and github.com decides, so a captive portal or a link
  carrying nothing reads as "You're offline" rather than blaming a server. A
  server going to Waiting asks again, at most once per 30s while the network
  proves fine. While offline, toasts for connection failures are dropped, and
  the network coming back retries every server at once. Test it with
  `iptables -I OUTPUT -o wlan0 -j DROP` (and `eth0`) under `adb root`; `svc wifi
  disable` only covers a network that is gone, and `adb reverse` keeps the
  socket up through both.
- **Reply dock**: a message field (text first, as Android chat is, with
  Dray's own dictation on the mic), the session's model and effort under it
  opening **This task** (model, effort, fast mode, stance, each locked mid-turn
  per `Picks.lockedMidTurn`), and Stop while a turn runs. The field's `/`
  lists the agent's commands (`list_slash_commands`) and `@` searches the
  project's files (`search_files`), `slash.ts` and `mention.ts` restated in
  `model/Composer.kt`; no `@` files in a bot's chat. The newest queued bubble
  has Cancel (`cancel_queued`), its text back in the draft. A session waiting
  out a usage limit shows when it continues, with Cancel and the way back on
  (`continueAt`, `set_auto_continue`), the desktop's `AutoContinueNotice`.
  Claude Code's guess at the next prompt (`prompt_suggestion`, `live_state`'s
  `suggestions`, #1894) sits in an empty dock as ghost text led by a filled
  sparkle. A swipe right on it takes it in, the reply swipe's feel; so does a
  tap, on the line over the orb or on the sparkle in the field and the type
  sheet: the desktop's Tab. The session going `in_progress` retires it, as on
  the server (`store/Suggestions.kt`).
- **Attachments** (#2773, `ui/Attach.kt`, `store/Trays.kt`): the plus in the
  picks row of a chat, a bot's chat and New task opens Photos, Camera, Files,
  and Paste while a picture is copied. A picture pasted into the text field or
  sent by the keyboard lands the same way. Each file is copied into
  `filesDir/attached` and goes to the server's `/upload` as it is picked, New
  task's after its machine has stood a second, a sandbox task's at Start.
  `send_msg` then names where they landed (`attachmentPaths`), as the
  desktop's does, so Send waits for all of them. A failed tile retries on a
  tap; one over 100 MB never goes. HEIC, a photo over 5 MB and one turned by
  its EXIF become JPEG first, since the server shows an agent only PNG, JPEG,
  GIF and WebP up to 5 MB and names anything else by path. A sent message
  shows such a path as `@name` (`model/SentFiles.kt`), and a queued one taken
  back brings its files along. Trays live as long as the app, as drafts do.
  Every way to a server carries them: the network, Tailscale, Remote access,
  and a machine shared through another (`via`).
- **Shared in from other apps** (#2773): Dray is in the share menu for photos
  and files, and what is picked waits on New task. `text/plain` is left out:
  it is also how apps share a link, and Android can't tell the two apart.
- **Permission and question cards**, answered in place, in the transcript and
  under the row in the list.
- **Replies and open questions** (#1937, the desktop's #1944): swiping the
  agent's words left to right replies, as a messenger's does: the reply icon
  fades in behind them and a light tick marks the threshold. It is the one way
  to reply on the phone, so the long press stays the reaction set in a bot's
  chat and text selection in a task's. Waiting on you rows swipe the same way.
  Reply puts a quote strip over the dock, sent as `send_msg`'s `replyTo`; the sent
  bubble's quote jumps to the original, read back a page at a time, and
  borders it for a second (`ui/Replies.kt`). Waiting on you lists the
  server's open questions (`live_state`'s `questions`, `questions_changed`)
  above a bot's waiting tasks, and in a task's chat on its own; a question
  opens in place with Reply and Dismiss (`dismiss_question`, final on every
  device), and a task row has Reply.
- **Servers** in Settings: state, on/off, Fix, remove, add.
- **Open bot at launch** in Settings (#1517), Off unless a bot is picked: the
  app opens on that bot's chat at launch (the first bot where the picked one
  is gone), over the list so back lands there. Read off the cached list, the
  chat is the launch's first frame; only a launch with no cache waits for the
  server. An alert, a link or any move off the list first spends it. Nothing
  else opens a bot unasked (`OpenIntoBot`).
- **Chat switcher** (`ui/Switcher.kt`, Switcher.swift, #2067): a swipe in from
  a chat's right edge shrinks it into a card among the list's bots and tasks,
  never from a bot's task, which the list hides. Only the chat it came from
  shows its picture (a `GraphicsLayer` recorded under the routes); the rest
  draw face and title. The strip is scaled whole and has its own drag, as iOS's
  (#2117, iOS #2112): an ordinary swipe moves one card, and distance past half
  a card or speed past 1600dp/s skip more (`SwitcherDrag.steps`, unit-tested).
  It trails the finger for the first 56dp, rubber-bands past either end and
  settles on a spring carrying the release speed. A tap opens a card with no
  slide; Back leaves, and so does a drag in from the left edge with 3-button
  navigation. The haptic plays on entering, never on leaving.
  Under gesture navigation the edge is the system's Back outside the 200dp
  band Android lets an app exclude, in the middle of the chat. Once ever
  (`SwitcherLearned`, iOS's #2068), a chat with others to switch to peeks a
  second after it opens: a picture of it slides 48dp left onto black to show
  the next card's edge, then springs back, taking no touches. Entering the
  switcher first spends it too; animations off skips it.

- **Dictation** (`voice/`, Dictation.swift): per draft, outliving the screen
  that started it. Two engines: Android's `SpeechRecognizer` on the phone
  (on-device where it has one, AppleSpeech.swift's place), listening live and
  restarting across pauses; or a server's model, a 16 kHz WAV through `/upload`
  and `transcribe_upload`, kept for Retry where the server never answered.
  Settings → Dictation picks one. **The voice orb** is VoiceOrb.metal's `prism`
  as AGSL (Android 13+), the same math on the CPU below that, eased and clocked
  as OrbDriver/OrbClock do. The list's foot is VoiceDock (orb, then Cancel and
  Done, then the words and Start task); its picks and start are a stand-in
  until New task lands (`NewTaskDock`). Debug builds carry `OrbDemoActivity`.
- **Push** (`push/`, Push.swift on FCM): the FCM token is sealed by the relay
  (`/api/push/register` with `platform: "android"`) into a handle each server
  gets with `push_register`, exactly as iOS hands its APNs handle over; the
  server needs no change. Alerts are FCM data messages drawn by the app: a
  channel per kind, Allow and Deny, a question's options (three at most, or
  none and the tap opens the app) and Reply, answered on the store's socket or
  one of its own, with no app coming forward. A tap opens the chat (`open`
  where a bot's task alerts). Settings → Notifications holds the switches.
  The chat open while the app is in front is told to its server
  (`set_viewing`, Presence.kt, #1661), which then pushes no phone for it;
  the background says `[]`, a reconnect says it again, and an older server's
  `unknown command` is asked again only after it reconnects.

- **Pull requests and Issues pages** (Pulls.swift, PullDetail.swift,
  Issues.swift): beside Settings on the list. Each draws its last read at
  once, from `page-pulls.json` and `page-issues.json` in the cache dir on a
  fresh launch, and reads behind it (`store/Pulls.kt`, `store/Issues.kt`).
  The PR list's search box narrows by title, number, author or branch on the
  phone; the issues one asks the tracker. GitHub with no repository picked is
  one search for what involves the reader across every repo (#2048); a server
  from before it refuses that read, and the page falls back to picking a repo.
  **Any tracker #2395 takes** (#2442, `model/Trackers.kt`, `ui/Trackers.kt`):
  the page's title is the tracker on it and the switch to another; with none
  on it the page is the trackers to add, which Settings › Integrations lists
  under the ones on it. One sheet signs in to any of them, off the fields the
  server names, their values in plain `remember` alone. New issue
  (`ui/NewIssue.kt`) keeps its draft for the app's life. A server from before
  #2395 answers `get_integrations` with no `on`, which hides GitLab, plugins,
  New issue, commenting and taking GitHub off. A list goes on
  a hundred at a time behind Load more (`list_issues_page`), and a refresh reads
  as deep as it was loaded. An issue takes comments under its last one, a draft
  kept per issue for the app's life.
  A PR's page reads it through
  `prs_for_branch` and its description, labels and reviewers through
  `pr_detail` (#1511), and reuses the PR sheet's readiness, checks and
  comments. A comment opens whole in place, replies and threads with it.
  **Play and Share sit at the right of both detail pages' bars** (#1534):
  Play opens a sheet holding the start box (`StartSheet.kt`), a bot or the
  reader's own task, its place, agent, model, effort and fast mode. A PR's task
  goes through `start_pr_session` on the PR's branch; an issue's through
  `send_msg` with its tag, link and body and `issueIds`, or
  `send_issue_to_bot`, so nothing is handed to the list's dock. Share is the
  system share sheet with the title and link; neither page opens a browser.
- **Secrets** (#1604, the desktop's [secrets.md](../desktop/docs/secrets.md)):
  `dray secret request`'s card (`SecretCard.kt`) in the chat, a bot's chat and
  under the row, answered through `answer_secret_request`; several names asked
  together as one card (`SecretGroupCard`, answered through
  `answer_secret_requests`); its closed lines in
  both chats; Settings › Vault (`SecretsSettings.kt`), one machine at a time.
  A passphrase vault's fields and the Unlock vault card are `VaultUnlock.kt`
  (#2284).
  A value lives in plain `remember`, never saved state, and is cleared once sent.
- **A bot's Library** (#1747, the desktop's #1741): a section of its Tasks
  sheet (`BotLibrary.kt`), `list_library` read again on `library_changed`.
  One-line rows, pinned first; search, filter and Load more past 10. A long
  press pins, copies or removes. A link goes to the system browser (the app
  has none of its own), a Markdown doc opens in Read with Edit and Save
  (`read_doc`/`save_doc`, a stale save refused and named), a picture in the
  image viewer, a video in place after `read_file` lets `/file` stream it, and
  anything else is shared out: its bytes where the server hands them over,
  else its path.
- **Auto merge, Delete bot and Learned rows** (#1836, the desktop's #1771):
  the phone posts a task's merge card itself (`auto_merge_card`, the
  desktop's `useAutoMergeCards` gate in `model/AutoMergeCard.kt`, run with the
  30s marks poll), and under an open PR's card in a bot's chat draws the Auto
  merge strip until turned on or dismissed (`autoMergeHintHidden`); Settings →
  Auto merge holds every bot's switch (`set_bot_auto_merge`). A bot row's long
  press offers Edit and Delete bot (`delete_bot`, the desktop's confirm). A
  Learned row opens its diff (`bot_learned_diff`) with Undo under it
  (`bot_undo_learned`).
- **Runs of Learned rows and of started tasks fold** (#2852, the desktop's
  #2847) as "Messaged" does: "Memory 3 updates", "Learned" where the kinds
  mix, and "Started [faces] 3 tasks". `botRows` works a run out from the log
  and keeps the id its row was first drawn under, and `BotFolds` holds what is
  open for the whole chat, so an opened run stays open as it grows at either end.
- **A routine's run that did not get through** (#2899, the desktop's #2883)
  draws from `routine_outcome`: "Missed Morning scan", "Stopped … after 30m",
  "… failed", the same one again folding into "×2". A tap opens the Tasks sheet
  on that routine, while `list_routines` still names it. So the chat holds the
  sheet's `BotRoutinesModel`, reading only while the sheet or such a row is up.
- **A bot's attachments** (#1829, iOS's `BotAttachments`): under the Library
  in the Tasks sheet (`BotAttachments.kt`), every picture and recording in the
  bot's chat, newest first, read back ten at a time through `list_attachments`,
  newest session first, and again on each new event. All, You and AI show only
  where both sides sent some. A picture opens the viewer over the list's
  pictures; a recording plays over the sheet, as a Library video does.
- **Run with's Branch row** (#1829, iOS's `pickBranch`): with Worktree off,
  picking a branch runs `checkout_branch` at once, so the task starts on it.
  Uncommitted files ask Bring changes or Stash changes first, counted afresh;
  git refusing is said under Where, naming the files.
- **A server without the picked project** (#2260, the desktop's #2251): a
  GitHub project stays picked on a paired server that lacks it (`attach`),
  its Server menu row reading "Project not here yet"; shared machines never
  are one. `github_repo_access` asks that server's own `gh`, cached 30s and
  asked ahead when the menu opens; a refusal holds Start with a line and Sign
  in to GitHub (`agent_login_*` for `gh`) or Install GitHub CLI. Start clones
  with `clone_github_repo` there, then sends. A draft saved on one names
  `/:attach/<remote>`, which `dray draft start` clones too.
- **Agents added over ACP** (#2249, #2260): `Picks.learn` keeps each one's
  `acp.stances` off `agent_availability`, else Ask and Bypass, falling to
  Ask, as the desktop's `acpStances`. While one reads `signedOut`, a card over
  the new-task and reply docks runs its own sign-in (`acp_agent_sign_in`): an
  agent method at once, a terminal one shown as the line to run on that
  machine, since the phone has no terminal there. A refused send reads it again.
- **Sandboxes** (#2065, the desktop's #1861): Settings › Sandboxes
  (`SandboxesSettings.kt`) has each provider's switch, on while a paired
  server holds its key (`boat_account`, asked of every paired server), the
  key going to the server picked in Connect. A connected provider opens its
  page, the desktop's whole Sandboxes settings with the same calls: Replace
  key and Remove, Default size, sign-ins (`boat_sign_in_*`, polled 1–1.5s
  while the sheet is open, cancelled on close unless done or checking), the
  sign-ins sandbox's Update Dray, and a base per project or repo with Set up,
  Rebuild, Update Dray, Auto rebuild (local on screen, UTC on the wire), the
  build sheet with Cancel, and Update all. Add from GitHub lists
  `boat_github_repos`; a base's page (`SandboxBase.kt`) is `withDetected` over
  `detect_cloud_setup` (or `_github` with no checkout), env with Paste .env
  and reveal, runtime, install and apps, Save and Build base. Fix starts a
  task on the key's server in its checkout (cloned if none), not on This Mac,
  so its `dray sandbox` names no machine. Bases are read again on
  `boat_bases_changed`, every 2s while one builds and 30s while one has a
  schedule. `latest_dray` is app-only, so "behind" reads the CLI channel
  manifest (`Releases.cli`). Update Dray and auto rebuild hide on a server
  before cli 0.27.0. Run
  with's Sandbox row (a GitHub project only) and Size (`boat_set_size`, kept
  by the key's server) pick where the task runs, per project on this phone.
- **Several sandbox accounts** (#2118, the desktop's #2116): a server lists
  its accounts with `sandbox_accounts` (one before cli 0.30.2 is asked
  `boat_account` per provider), and every `boat_*` call's `provider` names an
  account id: `boat` for a provider's first, as every key from before was,
  else `boat-1a2b3c4d`, picked by the server on `sandbox_add`. `KeyAt` is a
  server and an account id. Once one account is connected the page lists
  accounts, each opening its own page, and the provider switches go; Add
  sandbox at the title's right picks a provider, then Connect. An account is
  named after its org, else its login, else its provider, a repeat numbered
  ("Dray 2"); Run with names one as "Boat · Dray 2" only where two share a
  provider. A Sandbox pick saved before names a provider, which is its first
  account's id, so it carries over.
  Start is `placeTask`: `boat_start_machine` on the key's server, which
  shares the new machine like any other (`machines_shared`), then
  `clone_github_repo` on it and `send_msg` there with a worktree
  (`store/Sandboxes.kt`). Boat's calls name no `provider`; the others are
  hidden on a server before cli 0.30.0, which would read them as Boat. No
  warm start: the phone sends no keystrokes to warm on.
- **Subtasks** (#2060, the desktop's #2005 and #2155, `model/Subtasks.kt`): a
  task another listed task started waits on that task, not the reader. In a
  bot's Tasks sheet it sits under its parent wherever the parent files
  (`nestTasks`), hung off opaque rails (`LineageRails.kt`), a row shorter, with
  the orb while it works and nothing otherwise: no face, no asking colour, no
  room kept. One on its parent's branch shares the parent's PR (`ownPr`,
  `taskPr`), so it draws no PR mark and posts no merge card. It never reaches
  Waiting on you, even from a server that still sends it. The list spins the
  asterisk on a row while its hidden subtasks work. Above a task's composer, a
  Subtasks card in Waiting on you's shape and cap lists its unsettled
  subtasks, the orb on a working one; never in a bot's chat. Read off the
  index's `parentSessionId` and `adoptedBy`.
- **A task with more than 3 subtasks shows the first 3**, then "Show all 40"
  (#2817, `taskLines`): the order never changes and a hidden one at work is not
  pulled out, so the row wears the orb for it. Opened, it reads "Show less",
  which scrolls the list back by the rows that go, so it stays where it was.

Left for the tasks building on this: New task (Run with), bots and bot chat,
Changes, the rest of Settings, the PR sheet, the runs sheet behind "N
background tasks running", Share in the image viewer.

## Push setup

**Push is off until the Firebase project's files are in.** Without
`app/google-services.json` the app builds, `FirebaseApp` never starts, and
Settings → Notifications says push isn't set up. To light it up:

1. The Firebase project is `dray-hq`, its Android app `com.dray.app` (the
   Play Store id; the Kotlin namespace stays `com.yogesh.dray`). The
   google-services plugin fails the build when the file names no client for
   that id, so a file downloaded for an older id must be replaced.
   Its `google-services.json` goes at `apps/android/app/google-services.json`
   and is **kept out of git** (gitignored). Download it from the Firebase
   console (Project settings → Your apps). A release build gets it the same
   way: by hand today, and from a CI secret written to that path before
   `assembleRelease` once an Android release workflow exists.
2. The project's service account key is `FCM_SERVICE_ACCOUNT` on the site
   (Vercel production), base64 of the key file. FCM's HTTP v1 API; the
   legacy "server key" is retired and not used.
3. `PUSH_HANDLE_SECRET` is the one iOS already uses.

**FCM on a sandbox emulator**: Play services' FCM socket sits idle up to two
minutes between heartbeats, and a boat sandbox's network drops it well before,
so a message sent then is lost. Measured, a message sent onto a fresh
connection lands in milliseconds; a test run there restarts Play services
every few seconds (`am force-stop com.google.android.gms`) to keep it fresh.
A phone on a real network needs none of this.

**Testing without FCM**: a debug build takes `--es pushRelay <url>` (seal at a
local relay) and `--es pushPayload '<data JSON>'` (an FCM message's `data`,
drawn in 3s as `PushService` would). Run the site with `FCM_ORIGIN` pointing
at a stand-in and `token_uri` in the key file at one too, and every message the
relay sends lands there to replay into the app.

## Release signing

**A Play bundle is `./gradlew :app:bundleRelease`, signed with the upload
key.** The key's four values come from `apps/android/keystore.properties`
(`storeFile`, `storePassword`, `keyAlias`, `keyPassword`; a relative
`storeFile` resolves against `apps/android/`) or from the env vars
`DRAY_ANDROID_STORE_FILE`, `DRAY_ANDROID_STORE_PASSWORD`,
`DRAY_ANDROID_KEY_ALIAS` and `DRAY_ANDROID_KEY_PASSWORD`. With neither, the
release build still configures and comes out unsigned, so CI needs nothing.
The properties file, `*.jks` and `*.keystore` are gitignored. Play App Signing
holds the real app key; a lost upload key is reset from Play Console, not
fatal. Bump `versionCode` for every upload.

**`app/src/main/baseline-prof.txt` is what a phone compiles as an update
installs** (#2411), so the first runs after it are not the slow ones. AGP packs
it into the bundle and Play hands it over. Compose and AndroidX ship their own
rules; it names whole packages for the rest, so there is nothing to record
again as the code changes, and it measured the same as compiling the whole app.
To install as Play does, with the profile beside the app:

```bash
cd app/build/outputs/apk/release   # after a signed assembleRelease
adb install-multiple app-release.apk baselineProfiles/0/app-release.dm
adb shell dumpsys package dexopt | grep -A2 com.dray.app   # speed-profile, install-dm
```

## Layout

```
app/src/main/java/com/yogesh/dray/
  wire/    JSON helpers and the wire types (Wire.swift)
  net/     Connection: one OkHttp WebSocket per server, reconnecting (Connection.swift)
  push/    FCM token, the relay's handle, alerts and their buttons (Push.swift)
  voice/   dictation: the phone's recognizer, a server's model (Dictation.swift)
  model/   pure logic: buildTurns, stageRuns, tool labels, markdown blocks, Picks
  store/   Store (Store.swift) and the Keystore-sealed tokens
  ui/      Compose screens; Theme.kt holds every colour, size and font
```

**Port by file, keep the names.** Each Kotlin file says which Swift file it
restates; a rule changed in one belongs in the other, and in the desktop file
both restate (`tools.ts`, `permission.ts`, `liveControls.ts`, `model.ts`).

**Every colour, size, radius and font is in [Theme.kt](app/src/main/java/com/yogesh/dray/ui/Theme.kt)**:
the iOS app's dark tokens, dark only, yellow for *needs you* alone. Roboto
stands in for SF Pro; Material is used where Android readers expect it
(back arrow, bottom sheet, pull to refresh, switches).

**The orbs are the [Thinking Orbs](https://github.com/yogesharc/thinking-orbs)
library**, its Compose port from JitPack, pinned to a tag in
`app/build.gradle.kts` as iOS pins the Swift package. `Orb.kt` only maps an
`OrbKind` to its state and variant. Change the drawing there, not here.

**The launcher icon is the iOS icon's layout as vectors**: `res/drawable/ic_launcher_*`
hold the mark, tile and themed (monochrome) layer. The splash is the mark
alone, white and 40dp wide (`splash_mark.xml`), with no tile. A vector draws no blur, so the mark's shadow and the legacy
`ic_launcher.png`s are rendered by `scripts/launcher_icon.sh`; rerun it after
moving the mark.

## Build and test

JDK 17 and the Android SDK (platform `android-37.2`, which AndroidX needs to compile against; the app targets 36, what Play requires). AGP 9 compiles Kotlin itself, so there is no `kotlin-android` plugin: the compose plugin's version in `build.gradle.kts` is the Kotlin in use. From `apps/android`:

```bash
./gradlew assembleDebug        # app/build/outputs/apk/debug/app-debug.apk
./gradlew testDebugUnitTest    # the pure logic, and the store against a scripted server (SyncTest)
./gradlew installDebug         # onto a running emulator or phone
```

`pnpm test:affected` does not reach this app (no `Cargo.toml` or
`package.json`); run the unit tests above.

**Against a real server on this box**: start a `dray-serve` on its own home
and port, `adb reverse tcp:<port> tcp:<port>`, then open the pairing link:

```bash
DRAY_HOME=~/.dray-android-test dray-serve --port 7419 &
adb reverse tcp:7419 tcp:7419
adb shell am start -a android.intent.action.VIEW \
  -d "'dray://connect?url=ws://127.0.0.1:7419&token=<serve-token>&name=Test'"
```

A `dray` command meant for that server needs `DRAY_HOME` set and
`DRAY_ENDPOINT` unset, or it lands on the box's own server.
