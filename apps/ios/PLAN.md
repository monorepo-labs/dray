# Dray for iPhone

A native SwiftUI client for `dray-serve`. It runs no core and no agent: every
session lives on a server — This Mac through Remote access, or a VPS — and the
phone reads and drives it over the same WebSocket the desktop uses
([SERVE-PLAN.md](../desktop/SERVE-PLAN.md)).

## What v1 does

- **Every saved server at once, one merged list**, the desktop sidebar's live
  list: stages workspace-wide with a gap between runs and no headings, PR marks
  read through `pr_marks` once per repo, and a strip of project names under
  the bar to narrow it. Drafts (`list_drafts`) and settled sessions are two
  more views of the same list. A session's card is answered under its row.
  Pins are not drawn apart.
- **Transcript**, live, shaped like the desktop's: finished turns fold to
  prompt, summary line and answer; runs of one tool group into a row; a
  running turn keeps its newest five rows on screen. No diffs, no
  highlighting. A tapped picture opens full screen among the rest of its
  turn's: swipe or the strip to page, pinch to zoom, drag down to close.
- **Reply** from a dock at the session's foot, the list's orb held to talk:
  the words show as the bubble they will send as, the keyboard edits them
  in a sheet that can also send, and Cancel asks first. A swipe up from the
  resting orb or under it opens that sheet too, on every dock (#1302);
  "Swipe up to type" sits over the orb until the reader has done it three times.
  Claude Code's guess at the next prompt (`prompt_suggestion`, `live_state`'s
  `suggestions`, #1894) takes that line's place in an empty dock, led by a
  sparkle: a swipe left to right or a tap makes it the draft, the desktop's
  Tab; in the field and the sheet it is the placeholder and a sparkle key fills it in. The session going
  `in_progress` retires it, as on the server. Android's #2063 is the twin.
  The sheet opens short over the keyboard, as Android's does, and a drag up
  its header takes it to full height (#1415): one detent at a time, since a
  sheet offered both goes to the larger as soon as the keyboard is up. A
  swipe down the short sheet closes it with the keyboard, never the keyboard
  alone (#1453). In a
  bot's chat a swipe in from the right edge opens its Tasks sheet, the button
  being a reach to the top of the screen. The model chip opens
  **This task**: the session's model, effort, fast mode and
  stance for the next reply, each locked mid-turn where the harness can't
  carry it onto a queued prompt (`liveControls.ts`, restated in
  `Picks.lockedMidTurn`). Nothing there reaches the session until a reply
  goes out, since `send_msg` is what carries it. Its agent row moves the
  session to another agent at that send (#1439), as the desktop does: a task
  calls `switch_agent` first and continues in place, so a server from before
  it refuses and nothing goes out; a bot chat starts a new session in its
  folder. Neither draws a line in the chat, and `agent_switched` moves the
  picker when the switch was made elsewhere. **Stop** sits at the end of
  the picks while a turn runs. The top bar names the project and machine,
  never the branch.
- **Permission and question cards**, answered in place. A hidden task's card,
  a bot's above all, draws at the foot of the chat that started it under the
  task's title, on whichever machine the task runs, and lights the bot's face.
- **Secret cards** (#1605), the desktop's `SecretRequest` ([secrets.md](../desktop/docs/secrets.md)):
  paste and Share, Save to Vault, Use saved with its picker, Decline. Held in
  `Store.secretAsks`, apart from `asks`, since they are logged and close only
  on their own `secret_answered`, and the Island, which shares the store, has
  no card for them. A closed card's line leads the turn its answer opens, and
  that turn's prompt (Dray's own, carrying the path) draws no bubble.
  Settings › Vault lists, adds, replaces and deletes saved ones per machine.
  A passphrase vault's fields and the Unlock vault card are `VaultUnlock.swift` (#2284).
- **Reactions in a bot's chat** (#1416), never a task's: a long press on the
  bot's message opens the seven emoji and nothing else, so its words cannot be
  copied there while the chat is open (`react_to_message`). The pick is a badge
  beside the bubble's bottom corner; the bot's own sits beside the top corner
  of the reader's. Both are overlays, so neither moves a row.
- **Replies and open questions** (#1971, the desktop's #1944): swiping the
  agent's words left to right replies, as a messenger's does: the reply icon
  fades in behind them and a light tick marks the threshold. The swipe is a
  UIKit pan the chat's scroll waits on (`Replies.swift`), since a SwiftUI drag
  in the scroll view was cancelled by the scroll's own pan. It is the one way to
  reply, so the long press stays the reactions. The dock shows a quote strip
  with ×, sent as `send_msg`'s `replyTo`; the sent bubble's quote jumps to the
  original, reading earlier pages in, and borders it for a second. Waiting on
  you lists the server's open questions (`live_state`'s `questions`,
  `questions_changed`) above a bot's waiting tasks, and in a task's chat on its
  own; a tap opens one in place with Reply and Dismiss (`dismiss_question`,
  final on every device). Questions and task rows swipe to reply too, and a task
  row has Reply.
- **Subtasks** (#2064, the desktop's #2005): in a bot's Tasks sheet a subtask
  draws the six-point asterisk where the face goes, or the orb while it works,
  and a tap on the asterisk opens its parent. A parent's asterisk spins on the
  right only while a subtask works, as does a list row's whose hidden subtask
  works. A task's chat carries a Subtasks card at its foot while it has
  unsettled subtasks, Waiting on you's shape and cap; never a bot's chat.
- **A bot's Library** (#1753) in its Tasks sheet, the desktop's: its `docs/`
  files and what it filed (`list_library`), pinned first, search, filter and
  Load more past ten. A long press pins, copies or removes. A link opens in
  Safari's in-app view, a Markdown doc in Read with Edit and Save
  (`read_doc`/`save_doc`), anything else in Quick Look through `read_file`,
  which hands over text and pictures alone, so a PDF says why it can't.
- **A bot's own controls** (#1828), the desktop's: a long press on its row
  offers Edit… and Delete bot… (`delete_bot`, with the desktop's confirm).
  A Learned row opens on a tap to the change it made (`bot_learned_diff`),
  with Undo under it (`bot_undo_learned`). Auto merge (#1771) is a switch
  per bot in Settings and a strip under an open PR's merge card
  (`set_bot_auto_merge`), gone once turned on or dismissed
  (`dray.autoMergeHintHidden`). The phone posts no merge cards itself
  (`auto_merge_card`): the desktop does.
- **New task by voice**, from a dock under the list: hold the orb to talk,
  and the recording runs hands-free until Done or Cancel. The words land as
  the task's text; holding again adds to them, the keyboard edits them in a
  sheet, and Cancel offers Save draft (`create_draft`), Keep or Discard.
  Run with offers Save draft too once there are words, the one way to it
  in keyboard mode, whose field has no Cancel.
  Under the orb machine and project have a line of their own, above plus,
  the model and the keyboard. Every pick there but plus opens **Run with**: server (where two hold the
  project), project with Attach inside its menu, worktree, the agent and its
  model as chips, effort, fast mode and stance. Double-tapping a model stars
  it, on this phone, per agent; starred ones lead. With the worktree off a
  Branch row switches the checkout at once (`checkout_branch`), asking
  Bring or Stash first where files are uncommitted, as the desktop does.
  On an iPad or an unfolded Duo (#1390) the list is a sidebar whose foot is
  a **New task** button instead: the same dock fills the main pane, which
  shows it whenever no session is open. A sidebar laid over the pane shuts;
  one beside it stays, as a row tap does.
- **Open bot at launch** (Settings, Off by default): a cold launch opens the
  picked bot's chat as its first screen, read off the cached list before the
  first frame, so the list never shows first; Back is the list. A bot with no
  chat cached waits on its server's index and bots, then opens its own page.
  Coming back from the background, a link, a tap first or ten seconds and the
  list stays. Nothing opens by itself with it Off, one bot or not.
- **Pairing** by paste or by QR, and every server's name, token and removal
  in one Settings screen.
- **Shared machines** (#847): a paired server that shares its list
  (`share_machines`, `machines_shared`) adds each machine as a server of its
  own, never saved, with a hello naming `via` its id and `/file`/`/upload`
  carrying `via=`, under the paired server's token. Its id is hashed from the
  pair, so transcripts survive a reconnect. The Island skips this: it follows
  the app's links, which already name those machines. **A machine the phone
  also pairs directly is shown once, the direct way** (#1404): every welcome
  carries `identity`, a hash of the server's token that a relay passes
  through untouched, so a relayed copy whose `identity` hashes a token the
  phone holds gives way to the direct pairing **while that one works**
  (#1466): a copy on screen goes once its twin connects, never before, so a
  reconnect takes no open chat away; a copy not on screen stays off while its
  twin is coming up, and comes back once the twin is lost or turned off.
  Identities are kept across launches, so a launch draws no duplicate even
  for a moment. An alert tagged by a copy that gave way opens and answers on
  its twin (`reachable`). A server from before `identity` is still shown twice. Never `id` in a welcome:
  `Head` reads every frame's `id` as a call's, and fails on a string.
- **Pull request** sheet from the session view: readiness in the desktop's
  order with checks speaking first, checks failing-first, comments; every
  check and comment opens on GitHub. Merge is the desktop's split button —
  the chevron picks the method, kept on the phone, and a confirm runs before
  it lands; it stays shut while checks run or fail. Mark ready, reopen.
  Hidden when the branch has none. Reads and merges only: no comment, reply
  or close.
- **Changes** (#1326), a button in the session's top bar pushing its own
  screen: uncommitted work against HEAD, a tab only while `work_status`
  counts some and then the one it opens on, the whole branch from the parent
  of its oldest own commit (`log_branch_commits`) to its tip, and the
  history, a commit opening its own files. No last turn: the desktop's
  Changes panel is where that lives. Files group under their folder,
  each with the desktop's Material glyph (`scripts/file_icons.py` copies the
  set and its lookup from `apps/desktop`). Every file opens a unified diff
  built on the phone from `file_change`'s two sides, lines wrapping. Only
  calls `dray-serve` has had from the start. Reads only, like the repo view.
- **Dictation**, transcribed on the Mac or on the phone: the phone records a
  16kHz mono WAV, then either uploads it through `POST /upload` and calls
  `transcribe_upload` — only the Mac's server has that command, and its
  welcome frame says `dictation: true` — or, from iOS 26, reads it with
  Apple's `SpeechAnalyzer` (#1261). Settings › Dictation picks one; with no
  pick a server that can goes first, then Apple. Below iOS 26 Apple shows
  disabled. Apple asks no speech recognition permission: that prompt is the
  old `SFSpeechRecognizer`'s and says speech goes to Apple. The simulator's
  analyzer offers no audio format, so a read there fails; test it on a phone.
  Where nothing can transcribe, every dock trades the orb for a text field
  and send. The Island's `VoiceOrb` draws it.
- **Pull requests and Issues** (#1361), the desktop's two pages, each a
  button beside Settings opening a sheet with its own stack. Pushed inside
  the split view's sidebar instead, a page's own push looped the layout.
  GitHub's search and the trackers are asked through `trackerServer`: the
  Mac app's server where one is connected, else the first. Both keep their
  last answers on disk, per server; a server switched off loses its kept
  answers and their freshness at once, so none draws and it is read afresh
  once back on (#1547). A GitHub repository picked through one server is no
  pick on another that does not hold it.
  - Pull requests (`Pulls.swift`, `PullDetail.swift`, rules from
    `prInbox.ts` restated and tested in `PullsTests`): All reads each
    project's `pr_marks` with `listing`, plus bot tasks' repos; the other
    three filters are one `pr_search`, each row read through a checkout
    `repo_checkouts` finds, else its `github:` slug. Spaces, Owner and
    Repository sit behind the filter button. The phone has no active space,
    so Spaces starts on All. A PR opens the PR sheet's rows, a comment
    opening in place on a tap, and its tasks newest first (a settled one
    opens with no dock). The top bar holds Share (the system sheet) and play,
    which opens the start sheet (`StartTask.swift`): the reader's words, a
    bot's task or the reader's own on a machine, agent, model, effort and
    fast mode, always Auto. A checkout is attached or cloned
    (`clone_github_repo`) only on Start, then `start_pr_session`.
  - Issues (`Issues.swift`): GitHub and Linear, the desktop's scopes,
    Open/Closed, search, repository, type and label or team and project;
    Linear grouped by state with Done and Cancelled read on opening. An
    issue moves its status and priority (`update_issue`). Its play opens
    the same start sheet: sent to a bot (`send_issue_to_bot`), or a task
    right there (`send_msg` with `issueIds`) on a checkout of the issue's
    repo, cloned if none, any project for Linear's; the task then opens.
    Linear connects by pasting a key.
- **Attachments** (#2772, `Attachments.swift`). Plus in the picks, or under
  the words in the sheet, takes photos and videos, a camera shot, files and
  a copied picture; the text's own Paste takes a picture too. Each goes to
  the message's machine as it is picked (`POST /upload`), a new task's after
  a second on one machine, and the send names that machine's copy, as the
  desktop's does. Send waits for them all: a failed one goes again on a tap,
  one over 100 MB has to come off. HEIC, and a photo the server would not
  send as a picture (over 5 MB, or turned by a tag), goes as a JPEG. A
  sandbox or a machine asleep gets its files at the send. Unsent ones live in
  memory: a saved draft's come back with it until the app is closed.

Left out: push, the Diff/Files/Browser views,
forks, settle/pin, the settled list, spaces.

## Stack

SwiftUI, iOS 17 (`@Observable`), iPhone and iPad from one
`NavigationSplitView`. **One dependency**, [Thinking Orbs](https://github.com/yogesharc/thinking-orbs)
for the orb, pinned to a revision in `project.yml`. Everything else is the
platform's: `URLSessionWebSocketTask` for the socket, `AttributedString(markdown:)`
for text, VisionKit's `DataScannerViewController` for QR, Keychain for tokens.

The Xcode project is generated by [XcodeGen](https://github.com/yonaskolb/XcodeGen)
from `project.yml`; the `.xcodeproj` is not committed, since a hand-merged
`project.pbxproj` is the one file in an iOS repo nobody can review.

```bash
cd apps/ios && xcodegen && open Dray.xcodeproj
```

Bundle id `com.yogesh.dray.ios`, team `7WYP3LRDL8`.

**To TestFlight** — with Xcode signed in to the team's Apple ID and the app
record made in App Store Connect:

```bash
cd apps/ios && xcodegen
xcodebuild -project Dray.xcodeproj -scheme Dray -destination generic/platform=iOS \
  -archivePath build/Dray.xcarchive -allowProvisioningUpdates archive
xcodebuild -exportArchive -archivePath build/Dray.xcarchive \
  -exportOptionsPlist ExportOptions.plist -exportPath build -allowProvisioningUpdates
```

`ExportOptions.plist` uploads as it exports and lets App Store Connect number
the build, so `CURRENT_PROJECT_VERSION` never needs bumping by hand.

## Testing on a simulator

**Clone the base simulator rather than setting one up.** `Dray Base` is an
iPhone with the app installed, paired with a dev server and past the
notification prompt, saved shut down. A clone boots straight onto the list.

**Start the base's server first**, or the clone opens with its server offline.
The base is paired with a scratch `dray-serve` whose home is
`~/.dray-ios-base`, outside `/tmp` so the token survives a reboot:

```bash
DRAY_HOME=~/.dray-ios-base dray-serve --port 7461   # same home, same port: the saved pairing still holds
```

Then clone:

```bash
udid=$(apps/ios/scripts/base-sim.sh clone my-task path/to/Dray.app)   # boots, installs over the base's build
xcrun simctl launch "$udid" com.yogesh.dray.ios
xcodebuild test -destination "id=$udid" …                             # or a test run, which installs its own build
apps/ios/scripts/base-sim.sh clean                                   # deletes every clone, never the base
```

**Tests run from a signed build, never `CODE_SIGNING_ALLOWED=NO`.** An unsigned
simulator app cannot write the Keychain, so a paired server "refused the token"
and `ServerDedupeTests` stops at its Keychain check.

**A test opts into the paired server by leaving out `-servers ""`.** Most
`DrayUITests` launch with `app.launchArguments = ["-servers", ""]`, which hides
saved servers so a run starts empty; that test then pairs by hand as before,
and a clone saves it only the device creation and first boot. Drop the
argument, or launch with none, and the app comes up on the base's server:

```swift
let app = XCUIApplication()
app.launch()   // no "-servers", "": the clone's saved server is used
```

**Refresh it when the app's state or Xcode's runtime moves**, or to pair a
different server: `base-sim.sh refresh <ws://host:port> <token>` makes a new
base on the newest runtime that takes an iPhone 17 Pro (`DEVICE`, `RUNTIME`
override) and pairs it through `BaseSimTests/testPair`, a UI test no suite
runs. The old base goes only once the new one has paired. For the usual base:

```bash
apps/ios/scripts/base-sim.sh refresh ws://127.0.0.1:7461 "$(cat ~/.dray-ios-base/serve-token)"
```

## Design

Dark only, one palette: the desktop's dark tokens, its one yellow and its
radius scale. **Every colour, size, radius, font and haptic is in
[Theme.swift](Dray/Theme.swift)** and nowhere else; a view naming a hex or a
point size is a bug. Yellow means *needs you* — a card, a refused token, an
app to update — and nothing else, so the global tint is the page's ink.
Rationale and the screens it was judged on are in #631.

- **The list has no title.** Settings on the left, the drafts and settled
  views in one glass pill on the right, each only while a server is connected
  and it has something in it, the project strip under them once there are two
  projects. Rows are one line; a child hangs off its parent on a solid elbow,
  and a waiting card sits under its row, a fill and no border.
- **An empty list is the whole screen** ([EmptyArt.swift](Dray/EmptyArt.swift)),
  drawn in the middle: connect a server (no dock until one is paired),
  connecting, can't reach with its countdown (the dock dims), no tasks yet or
  nothing in this project with a line down to the orb, and all clear with
  the last task settled today and how many were.
- **One type scale** in `Theme.Font`, five rungs, SF Pro only, regular and
  semibold only. Buttons are semibold: Headline full-width, `pill` compact;
  a text-only action stays regular.
- **Each server reports its own trouble**, written by `Store.health`
  ([ConnectionStatus.swift](Dray/ConnectionStatus.swift)): reconnecting,
  can't reach with a visible countdown, token refused, protocol behind in
  either direction, a list that failed to load. Each carries Retry or Fix, and
  none holds up another server. In the list it is a card at the top and that
  server's tasks dim; in a session it floats under the title bar and the dock
  dims, still usable. Offline is one banner, not one per server, and an HTTPS
  probe to drayhq.com and github.com decides it, so a captive portal or a link
  carrying nothing counts (#1715). Toasts it explains are dropped.
- **A failure stays where it happened.** A failed send keeps the draft and
  offers Retry under it; a failed transcript read is the screen's own empty
  state with Try again; an action with nowhere of its own is a toast, never an
  alert.
- **Orbs.** [Orb.swift](Dray/Orb.swift) is the one place app states map to
  the package's: working, delegating (gyro), background (spiral), reconnecting
  (lighthouse, fast), loading. Dictation is the Island's `VoiceOrb`, shared by
  path from `apps/island/Island` the way the Island shares this app's client,
  driven by the recorder's meter.

**Screens are checked by `DesignTests`**, which walks every screen and failure
state and attaches a screenshot of each. Two stand-ins answer the failure
states a real server cannot be made to show (`/tmp/dray631-fake.py` in #631).

## The wire, as the phone speaks it

One socket per server. Address is the `wss://…` Remote access shows, or any
`ws://host:port`.

```text
→ {"v":1,"token":"…"}
← {"v":1,"version":…,"release":…,"stale":…}   or {"err":"…"}
← {"event":"live_state","payload":{"asks":[…],"tasks":[…]}}
→ {"id":n,"cmd":"…","args":{…}}               camelCase args, as invoke sends
← {"id":n,"ok":…} | {"id":n,"err":…}
← {"event":"agent_event"|"session_status"|"session_created"|"session_title"|…,"payload":…}
```

No `Origin` header is sent, so the server's browser check does not apply; the
token answers for the connection.

Commands used: `list_session_index_items`, `get_session_by_id`,
`get_session_page`, `get_session_calls`, `send_msg`, `interrupt_session`, `respond_permission`,
`answer_questions`, `list_projects`, `agent_availability`, `list_models`,
`list_branches`, `checkout_branch`, `mark_session_read`, `work_status`,
`prs_for_branch`, `merge_pr`, `mark_pr_ready`, `reopen_pr`, `set_last_selected_project`,
`add_project`, `github_repos`, `clone_github_repo`, `recheck_gh`, `pr_marks`,
`transcribe_upload`, `create_draft`, `delete_draft`.

**A new task restates the desktop composer's rules** (`Picks` in
`Picks.swift`): which stances each harness honours (`permission.ts`),
fast mode only where the harness has a route and the model a faster tier
(`fastMode.ts`), the effort ladder per model and the model fallback
(`model.ts`). Change one there, change it here.

**Types are hand-written `Codable`, and every decode is lenient.** An unknown
event `type` decodes as `.unrecognized`, an unknown enum value as its raw
string — the rule `Harness::Other` already follows, since a newer server must
never take the list down.

## Identity

A session is `(serverId, sessionId)`. The server id is a UUID the phone mints
when a server is added. Nothing on the wire carries it; the connection a frame
arrived on is the answer.

**A server can be switched off on the phone alone** (`Server.on`, saved with
the list and read as on where absent). Off drops its connection and everything
held of it, so its tasks, cards, banners and Run with rows go; nothing is sent,
and its tasks keep running there. Everything the list reasons about reads
`store.live`, never `store.servers`, or an off server comes back as a stuck
"Connecting".

## Transcript

Built from the events, the desktop's rules cut down:

- events carrying a `subagent` are not drawn — the desktop filters them too;
- `tool_call_started` and `tool_call_completed` join on `callId`; a call with
  no result is pending only while the session is `in_progress`;
- deltas are dropped; the orb and a word stand in while a turn runs;
- a failed turn draws its `finalText` as a red row; a user's Stop draws none.

The shape is `buildTranscript` and `TurnBlock`'s, ported in `Transcript.swift`:
a finished turn of three rows or more folds behind "N tool calls · M messages"
with its last message below; consecutive calls to one tool group ("Read 3
files", "Edited Store.swift +12 -3"); a queued prompt cuts the work so it stays
where it was typed; a running turn draws its newest five rows and slides older
ones up under the summary line. Labels follow `tools.ts` (`Tools.swift`) —
keep the two in step.

The orb is the package's own, mapped in `Orb.swift`: the working state while a
turn runs, gyro for a subagent, spiral for background tasks.

Opens on the newest turns (`turns: 8`), pages older ones in on scroll to top.
A reconnect re-reads the open session's tail and appends what it does not hold,
matched on event id, never `seq`. The chat on screen is read beside the session
list, and the other held ones after both (`readsFirst`, #2417). **A socket reading connected is not trusted**
(#1635): one the server dropped while the phone slept stays open here and
silent, failing no ping, so coming back to the front pings it and reconnects
where no pong comes in 5s, and the 25s ping reconnects past 15s with neither a
pong nor a frame. `StaleSocketTests` runs it behind `scripts/freeze_proxy.py`.
**Nothing is drawn as working on a cached row's word** (#2885): `Store.working` wants
the server's list read this launch and the server not `lost` since (10s down), or a
stopped sandbox's tasks work for good. Background tasks go by the same rule (`running`).
**Every list and count draws a row through `Store.overlaid`** (#2888): on a server not
`vouched`, what it last told the bot's server (`BotStalls.lastKnown`, bots.md) goes over
an older copy, and a flag any server holds for it goes over both.
A chat's first read since launch draws "Checking new messages…" at its foot;
later opens read quietly (`serverRead`).

The view holds the end only while the reader is within 40pt of it, the
desktop's pin: a scroll up leaves them where they are, coming back or sending
follows again (`FollowsBottom`, iOS 18; iOS 17 follows new rows only, always).
The pin answers the content's height and the room it shows in, not new rows:
a picture's placeholder is 10pt tall and a video's is a guess, so a chat grew
by hundreds of points after it opened and the newest message sat behind the
dock (#1104). The stack is a `VStack`, not lazy: a lazy one's height estimates
left a chat opened from the cache scrolled past its end, blank, once the read
drew less.

`OpenAtBottomTests` checks all of it against a scratch server behind
`scripts/late_turns_proxy.py`, which holds media back and lands turns on
demand. A Mac serves a picture before the first frame, so without the proxy
every one of these passes on a build that fails on a phone.

## Pairing

A connect line is `<address> <64-hex token>`, what `dray server tunnel on`
already prints. The QR encodes `dray://connect?url=<address>&token=<token>&name=<name>`,
which the phone registers as a URL scheme, so the system Camera opens it too.

- **The Mac app** draws the QR on This Mac's Remote access row, beside the
  address, once the address is up.
- **`dray server pair`** prints it in the terminal, for a VPS with no app.

## PRs

1. The app: connect by paste, list, transcript, reply, cards.
2. New session.
3. QR: the desktop row, `dray server pair`, the phone's scanner.
