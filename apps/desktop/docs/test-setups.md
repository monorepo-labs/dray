# Test setups

**One command puts a running dev server into a ready test state** (#1995, [seed.mjs](../scripts/seed.mjs)). Building a bot with tasks in every state by hand took tasks most of their testing time; `pnpm seed` writes it in about a second.

```bash
cd apps/desktop
pnpm seed ls                 # the scenarios
pnpm seed bot                # one or more scenarios
pnpm seed all
pnpm seed reset              # take seeded state back out
pnpm seed reset --all        # every session, bot, question and machine in the dev home
```

It targets the dev home of the checkout it runs from: `~/.dray-worktrees/<name>` in a worktree, else `~/.dray-dev` (`store::dev_home`). `--home <dir>` names another, which keeps its projects in its own `projects.json` as `store::config_dir` does for a `DRAY_HOME` that is no dev home; `~/.dray` is refused without `--force`. Start the dev app first (`pnpm tauri dev`).

## Scenarios

| Name | What it writes |
|---|---|
| `projects` | Three git repos (`acme-web`, `acme-api`, `notes`) attached as projects, and five sessions with history: one unread with an image, Read/Edit/Bash rows and a list; one whose last turn failed; one pinned; one settled; one idle on a hidden tester that is working. |
| `bot` | **Seed Bot**, its chat and eight hidden tasks: working, idle, done and unread, waiting on you (a need line), asking (an open question), set aside, and two idle on subtasks of their own — one with a working subtask and an idle one, one with an idle subtask. The chat has Started-a-task rows, task reports with the bot's replies, a message of the reader's quoting the bot's with a 👍, a second open question, and **Ops Bot** asking it something with `--ask`: "Message from" on the question and "Replied to" on the answer in Seed Bot's chat, "Reply from" in Ops Bot's. |
| `machines` | Three machine rows: unreachable, turned off, and a stopped Boat sandbox. |
| `pr` | A merge card in Seed Bot's chat for the newest merged PR on `monorepo-labs/dray`, or the one `--pr <number>` names (to see an open PR's marks, say a conflicting one), its task's checkout a stand-in repo whose origin is that repo. Needs `gh`. Adds `bot` first if missing. |
| `gitlab` | A merge card in Seed Bot's chat for the newest merged merge request on the GitLab project `--gitlab <host>/<group>/<project>` names, its task's checkout a stand-in repo on the MR's branch. Needs `glab`. `--gitlab-mr <iid>[,<iid>…]` seeds open MRs instead, a task each, to see their pipelines and mergeability: only ones the signed-in glab user wrote, since a card's Merge merges for real, bar a GitLab on this machine (`localhost`), which is a throwaway one. Skipped without `--gitlab`. |
| `pictures` | Three chats of 30 turns full of 2880×1800 screenshots, about 3MB each, generated at seed time and never committed: **Pictures: proof shots** names one under `browser/recordings` each turn, as `dray browser` leaves them, with sent attachments and Read results among them; **Pictures: markdown files** draws markdown pictures from `seed/files`, outside Dray's folders, so each is refused and read through `read_file`, with rows of three; and **Picture Bot**'s chat sends a proof shot every reply. Thirty distinct pictures, hard-linked under every other name. For memory and scrolling work on chat pictures (#2149); takes about 6s. |

## How it works

**It writes the server's own files, then restarts the server.** Index, logs, `bots.json`, `questions.json`, `stalls.json` and `servers.json` in the dev home; projects in the shared `~/.dray-dev/projects.json`. Then `SIGTERM` to the pid in `serve-port`, which the dev app restarts at once. A restart is what makes every client read it: `questions.json` and `stalls.json` are read once per server, and the app reloads `servers.json` when its server comes up. The desktop app, iOS and Android all resync on that reconnect, so seeded state reaches all three. `--no-restart` skips it.

**Seeded ids start with `5eed`**, fixed per scenario and slot, so seeding again replaces rather than doubles, and `reset` finds them by prefix. Repos and the Boat stub live in `<home>/seed/`, which reset deletes.

**Turns are faked, but a seeded session can still take a real one.** Every seeded Claude Code session also gets the same conversation, text alone, as Claude Code's own transcript under `~/.claude/projects/<cwd>/`, so a send resumes it rather than failing with "no conversation found". Seeded sessions are on Haiku at low effort.

**Working is written after the restart**, since a server's start resets every `in_progress` to idle (`reset_in_progress_sessions`), bar a task's own sandbox, which reports it cut off, and a rename to the same title makes the server send the row out again. No child is behind it. Every run puts seeded working tasks back (`seedWorking` on the row), so `pnpm seed pr` after `bot` keeps it; a restart from anything else leaves it idle until the next `pnpm seed`.

**Event ids are fixed too**, by session and `seq`. An open tab merges a reread log by event id, so fresh ids drew every message twice after a re-seed.

**Stall nudges are marked as sent** in `stalls.json` for every seeded task. A stalled task otherwise has the server wake the bot with a nudge, which is a model call.

**The Boat row needs no sandbox.** A dev build asks `<home>/seed/bin/boat` before the real `boat` (`binpath::boat`); the stub answers `info` for `bx_seedstpd` as stopped and hands everything else to the real CLI. Resume on that row fails with a sentence saying so.

**Reset closes nothing.** A tab open on a seeded session keeps drawing it after reset, since no client is told a session is gone; close it or reload. `reset --all` leaves the home as a fresh one, so the desktop makes Dray Bot again.

## What it cannot seed

- **A live permission or question card** (`asking` in the Tasks tab). Those live in the server's memory, held by a running child, so only a real turn makes one.
- **A ready-to-merge PR.** The merge card reads the PR live through `gh`; a merged PR is stable and safe, an open mergeable one is not something to seed in a real repo.
- **iOS and Android machine rows.** Each app keeps its own server list; seeded machines show on the desktop.

## Adding a scenario

A function in `RUN` returning one line for the summary. Build sessions with `session({ id: sid(<scenario>, <n>), title, cwd, turns })`, where `turns` is a short script (`{ user }`, `{ say }`, `{ tool: [name, toolType, input, output] }`, `{ done }`, `{ failed }`, or a raw `{ payload }`), and write them with `writeSessions`. Mark a bot's tasks with `markNudged`. Payload shapes are `AgentEventPayload` in [events.rs](../src-tauri/src/events/events.rs); a log line the server cannot parse reads as nothing, so check a new one in the app.
