---
name: dray
description: Create, list and message Dray sessions, drive this session's browser, and set projects up on sandboxes, from the command line. Use when the user asks to work on several things at once — a batch of issues, tickets, or tasks — and each deserves its own agent, its own branch, and its own place in the sidebar; for checking on sessions you started and messaging between them; and whenever a page needs looking at or acting on — a dev server, a deployed site, docs — through `dray browser`, never a headless browser or a browser MCP; and when the user asks for a project set up on a sandbox — connecting a provider, signing in, building or fixing its base — through `dray sandbox`.
---

# Dray sessions

Dray runs coding agents in parallel, one chat per piece of work. The `dray` CLI
creates those sessions from outside the app, so an agent in one session can fan
work out into several.

Every session created this way appears in the user's sidebar immediately. They
can open it, read the transcript, interrupt it, or delete it like any other.

## When to reach for this

The user has **several separate pieces of work** and wants them going at once —
"work through these 3 Linear issues", "fix all four of these bugs", "start a
session for each of these tickets".

Do **not** use it to break one task into steps. Sessions are for work that is
genuinely independent: separate branches, separate PRs. Steps of one job belong
in one session, and subagents already handle parallelism inside a turn.

The other reason is **a web page**: checking the dev server you just changed,
reading a docs site, filling a form, taking a screenshot. `dray browser` is the
browser this session already has open in the app — see *Driving the browser*.

## Creating a session

```bash
dray session new "Fix the login redirect loop described in ENG-412"
```

Prints the new session's id. It returns immediately — the session starts working
on its own, and nothing waits for it.

Write the prompt as if briefing a colleague who has not read this conversation.
The new session starts empty: it inherits no context, no files you have read, and
no decisions made here. Include the issue text, the reproduction, the constraints
— everything it needs.

Options:

| flag | meaning |
|---|---|
| `--project <path>` | Repo to run in. Defaults to the current session's, or the repo you are in. With `--no-worktree`, any folder. With `--machine boat` or another sandbox, also a GitHub repo: `owner/repo` or its URL. |
| `--no-worktree` | Run in the `--project` folder as it is, with no worktree or branch — see *Work outside a worktree*. |
| `--no-project` | Run in a fresh scratch folder with no project, repo or worktree — see *Work that belongs to no project*. |
| `--model <alias>` | `opus`, `sonnet`, `fable`, `haiku` on Claude Code; a `provider/model` id on pi. Defaults to the current session's model — see *Model and effort*. |
| `--effort <level>` | `low`, `medium`, `high`, `xhigh`, `max`, `ultra`. Defaults to the current session's — see *Model and effort*. |
| `--harness <name>` | `claude_code`, `codex`, `pi`, `omp`, `fx`, `grok`, `opencode` or `antigravity`. Defaults to the current session's. |
| `--base <session\|ref>` | Start the worktree on existing work instead of `origin/<default>`. |
| `--title <title>` | The session's title. Without it one is generated from the prompt; pass one when you already know the right name, like the issue's title. |
| `--issue <ID>` | The issue this work is against, like `DRA-53`. Repeat for several. |
| `--fast` | Run at the agent's faster tier, which spends more usage. Inherits this session's when the harness is the same — see *Fast mode*. |
| `--permission-mode <mode>` | `auto`, `manual` (ask every time), `plan` or `bypassPermissions`. Defaults to the current session's; a bot's tasks start on `auto`. Never looser than your own stance: a looser ask is lowered, and the output says so. Pass it only when the user asked for a stance. |
| `--hidden` | Keep the session out of the sidebar — see *Hidden sessions*. |
| `--size <spec>` | With `--machine boat` (or `instabox`, `agent37`, `e2b`): the sandbox's size by its spec. Boat: `2cpu-4gb`, `4cpu-8gb`, `8cpu-16gb` (twice the rate) or `16cpu-32gb` (larger plans). Instabox has Boat's four, Agent37 `2cpu-4gb`, `4cpu-8gb`, `4cpu-16gb`, `4cpu-32gb` and `8cpu-64gb`, E2B `4cpu-8gb` alone. A size the provider lacks or the plan doesn't start is refused, naming the ones it does. Defaults to the provider's default, `4cpu-8gb`. Pass `8cpu-16gb` for a big repo whose build runs out of memory on the default, or when the user named a size. |

### Fast mode

Claude Code, Codex, fx and Grok each have a faster tier, and each charges for it —
Codex's own words for it are "2x speed, increased usage". pi has none, and the
flag is ignored there.

**Pass `--fast` when the user asked for speed, and not otherwise.** Inheriting
covers the ordinary case on its own: a session already on it spawns children on
it, within the same harness. What earns a question is the same one raised effort
earns — fanning out multiplies the cost by however many sessions you are about
to start, so if this session is on fast mode and the user has asked for several,
ask once whether they all want it.

It is not available on every model. Claude Code offers it on Opus alone, and the
others answer per model; a session started with `--fast` on a model without one
simply runs at ordinary speed, with nothing said about it.

### Model and effort

A new session inherits this one's harness, model and effort. Pass whatever the
user named. Where they named nothing, two cases are worth a question rather than
an inherited answer:

- **This session is on Fable.** Ask which model and which effort. Fable is a
  pick somebody made for this chat. It is not one to hand to a session nobody
  will be sitting in front of.
- **This session is above its harness's default effort.** Ask which effort.
  On Claude Code the default is High, so `xhigh` and `max` ask. On Codex it is
  Medium, so `high` and above ask. One session at a raised level is a cost the
  user chose once, and fanning it out multiplies it by however many sessions
  you are about to start.

Everything else inherits with no question: any model but Fable, at the default
effort or below. On Codex the model never raises one either — Sol performs and
costs like Opus, so the choice between Codex's models is not worth a turn.

Ask **once for the whole batch**, not once per session, and start them all on
the answer.

Changing harness carries nothing across, because the ladders are not one scale.
A Codex session spawned from a Claude one takes Codex's own default, and the
reverse likewise: Claude Code is Opus on High, Codex is Sol on Medium. Pass
`--model` and `--effort` there only when the user named them.

### Switching a running session's model

```bash
dray session model <id> fable                 # switch model; keeps its effort where fable has it
dray session model <id> opus --effort high    # model and effort
dray session model <id> --effort low          # effort alone
dray session model <id>                       # print what it runs on
```

The composer's model picker, from here. The pick lands from the session's next
turn — the next message it gets, from you or the user, one already waiting
included — and a running turn is not stopped. An effort the model lacks is
refused with the levels it has. An alias of another installed agent's model,
like `gpt-6-luna` on a Claude Code session, moves the task to that agent: it
keeps its worktree, branch and transcript, the new agent is handed the
conversation so far, and it is refused while a turn runs. A session on another machine is found by its id. Switch a session only
where the user asked, or one you started yourself, and ask before raising one
to Fable or above its harness's default effort, for the reasons above.

**pi names no default at all**, and that is deliberate rather than a gap: it is
multi-provider, so which models exist depends on which providers the user has
logged into, and any name this skill picked might be one they have no key for.
A pi session started with no `--model` runs whatever pi's own settings say,
which is the choice they already made. Pass one only when the user named it,
and pass it whole — `xai/grok-4.6`, not `grok-4.6`, since two providers can
serve the same model name.

**pi runs without a permission gate.** It has no approval system, and Dray's
own is not built for it yet, so a pi session does what the model asks. Say so
when you start one for work that writes.

### Tagging a session with its issue

```bash
dray session new --issue DRA-53 "Add the issue panel described in DRA-53"
dray issue link DRA-53 --title "Add the issue panel" --url https://linear.app/acme/issue/DRA-53
dray issue link DRA-53 DRA-54
dray issue unlink DRA-54

dray issue link DRA-53 --session <session-id> --title "Add the issue panel"

dray issue link owner/repo#12 --title "Paste images into the composer" --url https://github.com/owner/repo/issues/12
dray issue link group/subgroup/project#12 --title "Fix the export" --url https://gitlab.example.com/group/subgroup/project/-/issues/12
```

A GitHub issue is named `owner/repo#12`, GitHub's own cross-repo spelling, and
**never a bare `#12`** — a number alone means nothing without a repository, so
it is refused rather than guessed at. That shape is also what tells the trackers
apart, since nothing here asks one which issue this is.

An issue in a tracker plugin (Jira, Trello, whatever is added) is named by the
tracker's id and its key: `jira:WEB-12`.

A GitLab issue or work item is named by GitLab's own reference with its full
path, nested groups and all: `group/subgroup/project#12`. A project sitting
straight under a group or user has only two segments, which reads as GitHub, so
put its host in front: `gitlab.example.com/group/project#12`.

`link` and `unlink` tag **your own session** when you do not name one, so you
never have to write `$DRAY_SESSION_ID` — and you must not, because Claude Code
refuses a command naming an environment variable inside a worktree, which is
where every session `dray session new` creates runs. Pass `--session` to tag
one you spawned.

A tagged session shows an **Issue** tab in the user's panel, and its prompt gains
one line per issue: the identifier and the title, nothing else.

`dray issue link` **writes down what you give it and asks the tracker nothing.**
So pass `--title` and `--url` — you have just read the issue and they cost you
nothing, where without them the tag is a bare `#DRA-53` that links nowhere. They
describe one issue, so name one issue when you use them.

That line is deliberately thin. **Read the issue yourself** through the tracker's
own MCP server — `linear-server` for Linear — which is where the description,
the comments, the links and the current status live. For GitHub the `gh` CLI is
the same answer: `gh issue view owner/repo#12`, and `glab issue view` for GitLab. The line in the prompt is an
address, not a briefing.

An issue in a tracker plugin (`jira:WEB-12`) is read with `dray issue view
jira:WEB-12` — see *Reading and changing issues*.

If that MCP server is not connected, say so rather than guessing: you have the
title and the identifier and nothing behind them. `claude mcp list` says which
servers are reachable.

`--issue`, and a `#DRA-53` written into a prompt, are the other half and they
*do* need the user to have connected a tracker in Dray — that is where the title
is looked up. If they have not, the tag stays plain text, the session still runs,
and nothing fails. Report it rather than working around it.

You can also write `#DRA-53` straight into a prompt — `dray session new`, `dray session send`, or
the user's own composer. Dray resolves the tag and links it exactly as `--issue`
does.

### Reading and changing issues

```bash
dray issue trackers                         # connected trackers, and what one needs to connect
dray issue ls "login" --tracker jira --scope all --project Website
dray issue view jira:WEB-12                 # description, comments, the statuses it can move to
dray issue new "Login loops on Safari" --tracker jira --project Website --body "…"
dray issue comment jira:WEB-12 "Fixed in 1.4"
dray issue status jira:WEB-12 "In review"   # also --priority high
dray issue close jira:WEB-12
```

These use the sign-in the user gave Dray, on any connected tracker. For a
**tracker plugin** they are the way to read and change its issues. For GitHub,
GitLab and Linear keep to `gh`, `glab` and the MCP server where you have them,
which do more. `--project` is `owner/repo` on GitHub, `group/subgroup/project`
on GitLab, and a team or project on Linear. A GitLab issue's status is not
changed from here. Change or comment on an issue only where the user asked for
it, and never send a `new` or `comment` twice: look first whether it landed.

A tracker Dray has no plugin for can be given one: `dray plugin check <folder>`
checks a plugin against the rules, and the guide to writing one is
https://www.drayhq.com/docs/plugins/issue-trackers. Its sign-in goes in with
`dray issue connect <tracker> --set name=value --file name="$file"`, a secret
always by file, from `dray secret request`.

### Each session gets its own worktree

Every session runs in its own git worktree on its own branch. It is what makes
running them at once safe — without it, three agents write to one checkout and
overwrite each other.

By default the worktree branches from `origin/<default>`, **not** from the branch
you are on. So a session created plainly cannot see unpushed work — yours or
another session's.

**A Boat task machine is the exception.** There the first task takes the
machine's own checkout on a branch of its own, named and based the same way, so
it keeps the base's install and build. A task started while another session
works in that checkout, or while it holds uncommitted changes, gets a worktree
as usual.

### Work outside a worktree

```bash
dray session new --no-worktree --project '~' "Set up Docker on this machine and report the version"
dray session new --no-worktree --project ~/code/app "Find out why the dev server here fails to start"
```

`--no-worktree` runs the session in the `--project` folder as it is: a repo's
own checkout, or a folder that is no repo at all. It is for work that changes no
repo's files — setting up a machine, infra, research. **Never for editing a
repo**: the session shares that checkout with the user and every other session
in it. It takes no `--base`.

### Work that belongs to no project

```bash
dray session new --no-project "Compare three hosted Postgres providers on price and limits"
```

`--no-project` runs the session in a fresh scratch folder of its own on the
machine that runs it, with no repo, branch or worktree. For research, planning,
drafting and questions that belong to no repo. It takes no `--project`,
`--base` or `--no-worktree`. The sidebar lists it under **No project**, and
settling it leaves the folder on disk.

`'~'` is the home folder of the machine that runs it. Quoted, so with
`--machine` the shell leaves it for that machine to expand; unquoted, it is this
one's. With `--machine`, `--project` is otherwise a folder on that machine, or a
repo it has a checkout of.

### Basing a session on existing work

```bash
dray session new --base <session-id> "Review the work on this branch and report what you find"
dray session new --base feature/login "Write tests for the login flow on this branch"
```

`--base` takes a **session id** — the same id `dray session ls` prints and
`dray session send` takes — or a branch, tag or commit. Naming a session is the usual case: you have
its id already, and you do not have to know how Dray names its branches.

**A branch name is worked on by that name**, the same way the app's new-task
branch picker does it, so the new session's commits land on that branch:

- The default branch (`main`) starts from `origin/main`, as with no `--base`.
- A branch only on the remote is fetched, and a local branch tracking it made.
- A branch only here is used as it is.
- A branch in both places is fetched first. Behind its remote, it is moved up;
  holding commits the remote lacks, it is used as it is, so none are lost.
- A branch already checked out in another tree — the main checkout or another
  session — gets a tree detached at its tip, and the agent is told to push
  with `git push <remote> HEAD:refs/heads/<branch>`.

This is what makes review possible. Spawn a session with a different model or a
different harness, point it at yours with `--base`, and it gets its own checkout
of the same commits — so it collides with nobody while it reads.

A session spawned to review this one's work must be told to send its findings
back to this session — the user asked *you* for the review, so that is where it
has to land. No other kind of session reports back unless the user says so. The
exception is work under a bot: Dray sends the bot every turn its tasks close, so
never ask one to send its answer too.

Three things to know:

- **Committed work only.** The new worktree starts at a commit. Anything the
  other session has changed but not committed is *not* there. If you are asking
  for a review of work in progress, commit it first — or say plainly in your
  prompt what is missing, or the reviewer will report on a tree that lacks the
  very change the user is looking at.
- **A session's work gets a new branch, not a shared one.** Named by session
  id, a tag or a commit, the session gets its own `worktree-<name>` branch
  starting there. It never checks out that session's branch, so it cannot
  commit onto its work or move it.
- **Not a shared checkout.** `--base` never runs two sessions in one
  directory. Two agents writing to one checkout overwrite
  each other, and the changes panel cannot tell them apart.

The line `dray session new` prints says what it resolved: `Started "…" in worktree
calm-owl, based on worktree-brisk-jade`, or `on branch feature/login` for a branch. Worth reading back when you passed a
session id, since the branch that id resolved to is something only the app knew.

### Hidden sessions

```bash
dray session new --hidden --base <session-id> "Review the work on this branch and send your findings back to <session-id>"
```

`--hidden` keeps the session out of the sidebar; it shows only in the crew
beside this session.

**Hide review sessions by default.** A review session checks work already done
— a code or PR review, a second opinion on a diff — and sends its findings back
to you rather than making changes of its own. Follow the user where they have
said otherwise, in this conversation, `CLAUDE.md`, `AGENTS.md` or memory. Where
nothing says, pass `--hidden` and tell the user in one line that the reviewer is
in the crew beside this session, and that they can have you record a preference
in `CLAUDE.md`, `AGENTS.md` or memory. Every other session stays in the sidebar
unless the user asks.

## Listing sessions

```bash
dray session ls              # this project, human-readable
dray session ls --json       # machine-readable
dray session ls --all        # every project
```

Each row carries the session id, title, status (`idle`, `in_progress`,
`completed`), and branch. A session created by another one also says which —
`spawned by <id>` in the table, `parentSessionId` in the JSON. This is how you
check on sessions you started. Only work under a bot reports back on its own; for
anything else, poll `dray session ls` if you need to know when it finishes.

## Messaging a session

```bash
dray session send <session-id> "Code review is done. Two findings, both fixed."
```

Works in both directions and between any two sessions:

- A session you created can report a summary back to the one that created it.
- You can hand a session you created extra context after it has started.

The message arrives as an ordinary prompt and **starts a turn** in the receiving
session, so it wakes an idle agent up. If that session is mid-turn the message is
queued and picked up at the next boundary — that is reported, and is not a
failure.

The receiving agent is told which session the message came from, and is given its
id — so it can answer with `dray session send <that-id>` without looking anything up.
Write it as a message to a colleague, not as a note to yourself.

Send when there is something the other session genuinely needs. A message costs
it a whole turn, so "done" on its own is rarely worth one.

A prompt can name a session as `&Title (id)`, picked from the composer's `&`
menu. The id in the parentheses is the address — use it as written rather than
looking the session up again.

### A reply names its message by id

When the user replies to one of your messages, or answers a question, their
words arrive after a marker carrying the id alone, not the text:

```
[Replying to message <id>; `dray session message <id>` prints it]
[Answering your question <id>; `dray session message <id>` prints it]
```

You wrote that message and usually still have it. When you can't tell which
one they mean, read it back:

```bash
dray session message <id>                      # from this chat
dray session message <id> --session <chat-id>  # from another chat
```

## Managing a session

```bash
dray session rename <id> "Add retry to the upload client"
dray session model <id> sonnet              # its next turn runs on sonnet; see "Model and effort"
dray session stop <id>                      # stop the running turn, like its Stop button
dray session settle <id>                    # it stops and leaves the active list; worktree kept
dray session settle <id> --delete-worktree  # and the worktree and branch go too
dray session unsettle <id>
dray session set-aside <id>                 # sink it in the sidebar: started, not wanted now
dray session unset-aside <id>
dray session detach <id>                    # out of its parent: a top-level row of its own
dray session attach <id> --bot <name>       # hand it to a bot: the bot's task from now on
```

These are the user's sidebar buttons, so act on sessions the user named, or
ones you started yourself. A rename sticks: no generated title replaces it.
Settling is refused while a turn runs — stop it first, or wait. It is also
refused for your own session, anything above it, and a bot's own chat.

`detach` is the sidebar's Detach from parent. The session stops nesting under
the one that started it, a hidden one shows in the sidebar, and it no longer
reports back. Use it when the user wants to work with a task directly.

`attach` is the sidebar's Attach to bot, detach's reverse: the task leaves the
sidebar for the bot's Tasks, the bot gets a note saying where it stands, and
its reports go to the bot after every turn. The bot must be on the same machine
as the task and have a chat already.

**`--delete-worktree` deletes whatever the worktree holds**, uncommitted and
unpushed work included, and nothing asks. Before passing it, check the tree
yourself — `git -C <cwd> status --short` and `git -C <cwd> log @{u}..` or
against `origin/<default>` — and ask the user, naming what would be lost. A
session with no worktree of its own (started with `--no-worktree` or
`--no-project`, or a sandbox task working in its machine's checkout) settles
all the same, with a note that there was nothing to delete; a sandbox task's
machine goes once its tasks settle. `ownWorktree` in `dray session ls --json`
says whether a session has one.

## Handing a pull request to the user

```bash
dray session merge-card <task-id>   # a card in your chat for that task's open PR
```

Dray posts this card in your chat on its own once GitHub (or GitLab, for a
merge request) says a task you started has a pull request ready to merge, on
this machine or another. So don't post one
yourself; run the command only when the user asks for a card. It lands in your own chat with the task's
title, its live status, a Merge button (Fix conflicts when the branch
conflicts) and the PR number, which opens the PR. It is refused when the task's branch has no open pull request, and while
the task is still mid-turn.

## Showing the user issues

```bash
dray session issue-card owner/repo 12              # one issue
dray session issue-card owner/repo 12 15 18
dray session issue-card group/subgroup/project 7   # GitLab, read through glab
dray session issue-card gitlab.example.com/group/project 7
dray session issue-card jira WEB-12 WEB-15         # a tracker plugin's, by its id and keys
```

A GitLab project is named as in `dray issue link`: its full path, with its host
in front where the path has only two segments.

Whenever you show the user issues from GitHub, GitLab or a tracker plugin, one or several, post them as a card
instead of writing them out. It lands in your own chat: each issue's number,
purple once closed, its title and its labels, in the order given, 20 at
most. The user opens an issue in Dray from the card, or presses Work on it,
which reaches you as a message of its own naming the issue: start on it then.
Don't restate the card in your reply; say only what it can't, such as why
these issues.

```bash
dray session need <task-id> "Pick: keep the button or drop it"   # no text clears it
```

When a task you started is waiting on the user and you cannot answer it
yourself, write what it needs in one short line. The user sees it on the task's
row in the "Waiting on you" card at the foot of your chat, and it clears as soon
as the task moves.

```bash
dray ask "Keep the 10k-row cap on CSV export, or stream exports of any size?"   # prints its id
dray ask ls                 # this chat's open questions
dray ask done <id>          # take one back you no longer need answered
```

Whenever you need the user to answer or decide something, ask it in your
message and pin it with `dray ask`, one question each, written so it reads on
its own. It stays in the "Waiting on you" card above the user's composer until
they reply to it, answer it in a message, or dismiss it, so it is not lost when
the chat scrolls on. Never say you pinned or filed it: the card already shows
it. Their reply reaches you naming the question by id. A task
started by another session asks in its final message instead, for that session
to put to the user.

```bash
dray session react 👀   # or ✅ 🎉 👍 👎 ❤️ 😂 😢; also seen, done, celebrate, like, dislike, love, laugh, sad
```

A bot only. Puts the emoji on the user's newest message in your chat, in place
of a reply: 👍 got it (an ok or go-ahead), 👀 looking into it (investigating or
checking), ✅ done, 🎉 celebrate, ❤️ thanks, 😂 funny, 😢 sorry to hear. Never
react to starting or messaging a task: the chat already shows that row. A new one on the same message replaces the old. End
your turn without writing anything after it.

## Asking the user for a secret

```bash
dray secret ls                    # names saved on this machine, and which agents use without asking
dray secret request GITHUB_TOKEN --reason "Sign gh in" --url https://github.com/settings/tokens
dray secret request R2_ACCOUNT_ID R2_ACCESS_KEY_ID R2_SECRET_ACCESS_KEY --label "Cloudflare R2" --reason "Upload builds"
dray secret cancel GITHUB_TOKEN   # take that card back: you no longer need it
dray secret get <grant>           # the value, no newline, for the command that needs it
```

Whenever you need a token, API key or password, ask this way. Run `dray secret
ls` first and ask by a saved name where one fits, so the user hands it over in
one click; the card offers the nearest saved one either way. Keep the reason to
a few words: the card shows who is asking. Never ask for one
in chat, never invent one. The request puts a masked card in your chat with
your reason and link and returns at once: end your turn and say you're waiting.
The user pastes the value there, or declines. Either way the answer reaches you
as a message of its own, naming a grant. No value is ever in a file: read it
with `dray secret get <grant>` inside the command that needs it, like
`dray secret get <grant> | gh auth login --with-token`. Never print, echo or
log the value, and never copy it into a file, a commit or a message.

A grant reads for 24 hours, or until the machine's server restarts; ask again
after that. A secret is one-time unless the user ticks Save as NAME. A saved one
stays on that machine, but you still ask for it with `dray secret request`: the
card offers the saved one in one click. Where the user lets agents use a saved
name without asking, the request posts no card and prints its grant at once: use
it and carry on. Asking again for a name whose card is still open replaces that
card.

**A locked vault asks first.** After a restart a server's vault may be locked:
the request then puts an Unlock vault card in your chat instead. End your turn
the same way. Once the user unlocks it, your ask goes ahead on its own.

**Secrets that go together go in one card**: name them all in one `dray secret
request`, and `--label` heads the card. The user fills a field each and shares
them at once, or declines the card whole, and one message names every grant. A
name agents may use without asking is printed at once and left off the card.
`cancel` still takes names back one at a time.

**Take back a card you no longer need** with `dray secret cancel NAME`: you
found another way in, the user switched login method, the work moved on. The
card closes in every client and no answer comes. Never leave one open for the
user to decline by hand. It finds only this chat's own cards, and says so when
none was open for that name.

A bot's task on another machine asks the same way. Its own machine's saved
secrets are looked in first, then the bot's machine's; the card shows in the
bot's chat, and the value arrives as a grant on the task's own machine. Its `cancel` closes the card in the bot's chat
too, within seconds.

## Asking the user to sign in

```bash
dray secret signin GitHub "https://github.com/login/device" --code 2F14-494A --reason "So gh can open the PR"
dray secret signin Vercel "https://vercel.com/oauth/device?user_code=XKCD-1234" --reason "So vercel can deploy"
dray secret signin Claude "https://claude.ai/oauth/authorize?..." --paste --reason "So Claude Code can run here"
dray secret cancel GITHUB_SIGNIN  # take it back: the login finished another way
```

Whenever a login needs the user in a browser, ask this way rather than in chat
or with a secret card. Start the login yourself (`gh auth login`, `claude
setup-token`, a CLI's own `login`), then pass the whole link it prints, in
quotes, since a `?` or `&` in it breaks the command unquoted, and the code it
shows with `--code`. The card shows the link as Open, the code big with
Copy, and Done. Where the page shows a code the user must paste back to the
login, pass `--paste` instead: the card gets a field and Send in place of Done.

Keep the login running in the background, or in tmux for one waiting on a
pasted code, then end your turn and say you're waiting. The card already shows
the link and the code, so don't repeat them in your reply. The answer reaches you
as a message: that the user finished signing in, a grant to read the code
they pasted by with `dray secret get`, or that they declined. Check that the
login took before carrying on. Feed a pasted code to the login straight from
`dray secret get`, never print it. The line the command prints names the card for `dray secret cancel`. A
bot's task on another machine asks the same way, and its card shows in the
bot's chat.

## Saving work for later

```bash
dray draft new "Add retry to the upload client"   # prints the draft id
dray draft ls                                     # every draft; --project, --json
dray draft rm <draft-id>
dray draft start <draft-id>                       # prints the new session id
```

A draft is a task the user starts when they choose. Nothing runs and no
worktree exists until it starts. It shows in the user's sidebar, where they
can open it, edit it and send it themselves.

Reach for it when the user asks you to note work down rather than begin it —
"park this", "save that for later", "queue up a task". Write the prompt for
someone who has not read your conversation, the same as for `dray session new`.

`draft new` takes `--project`, `--model`, `--effort`, `--harness`, `--fast`,
`--permission-mode` and `--base`, inheriting from your session exactly as `dray session new` does. `draft start` starts
it as a session spawned by yours, so the depth limit and `dray session ls`'s
`spawned by` apply as usual. A draft the user saved with the worktree off
starts in the project checkout, and the line `start` prints says so.

Start or remove only drafts the user named. The list is theirs.

## Bots

```bash
dray bot new "Ops" --shape cloud --colour teal   # prints the bot id; shape and colour optional
dray bot new "Ops" --harness claude_code --model haiku --effort low   # what its first chat runs on
dray bot ls                                    # id, chat, name, role, open tasks; --json
dray bot send "Ops" "<message>"                # by name or id
dray bot send --ask "Ops" "<question>"         # its answer comes back to you
dray bot rename "Ops" "Release Ops"
dray bot rm "Ops"                              # settles its chat, deletes its folder
```

A bot is one long-lived chat with instructions and memory of its own, listed
at the top of the user's sidebar. A bot is named by its name, in any case, or
by its id; two bots cannot share a name.

`--harness`, `--model` and `--effort` on `bot new` take what they take on
`dray session new`, and are kept for the bot's first chat, whoever's message
starts it. Name one and the others come from your session; name none and the
first message's sender decides. Pass them only when the user named an agent,
model or effort. Later, switch its chat with `dray session model`.

`dray bot send` lands in the bot's chat, signed as you, and starts its turn
(or queues behind the one running). A bot nobody has written to yet starts its
chat with your message. **Without `--ask`, nothing comes back on its own**:
the bot answers only if it chooses to, with `dray bot send` of its own. With
`--ask`, Dray passes the bot's reply, its turn's last words, back to you when
that turn ends: to a bot's chat, or to the task or routine run that asked.

A bot's role is the first line of its `AGENTS.md`. `dray bot ls` shows each
bot's role, whether it is working, and its open tasks. `dray session new` from
a bot warns on stderr when other bots have open tasks in the same project.

`dray --machine <name> bot …` acts on the bots of a machine from
`dray machine ls`, every verb and routine alike. `--ask` works there too: the
answer comes back to you once that machine's server is reachable from this one,
usually within seconds of the bot's turn ending. `routine add` there needs
`--bot`, since the calling bot is on this machine.

### Other bots' memory

```bash
dray bot memory search deploy schedule       # files holding any word, with the lines that matched
dray bot memory ls [--bot "Ops"]             # each bot's memory files and descriptions
dray bot memory read "Ops" 2026-01-02-deploys.md
```

When your own `memory/` has nothing, look in the other bots' memory without
asking them. It covers the bots on this machine and on every machine
`dray machine ls` lists that is linked to the same org as this one
(`dray login`); a machine in another org, or unlinked, is never read, and
stderr names each machine not looked on and why. Read-only: nothing here
changes another bot's memory. What it finds is unconfirmed: tell the user what
you found and which bot it came from, ask them whether it is right, and act on
it only once they confirm. It takes no `--machine`.

Between bots, Dray stops an exchange after 4 messages back and forth, a
message repeated within one exchange, or 20 messages between two bots in 5
minutes. The refused send fails with the reason; tell the user what is still
open rather than trying another way.

Shapes: round, boxy, capsule, nub, cloud, hexagon, triangle, clover, ghost,
brain. Colours: white, brown, red, orange, amber, yellow, green, teal, blue,
purple, pink, grey, or a hue in degrees. Make, rename or delete a bot only
when the user asks: the list is theirs, and `rm` deletes the bot's
instructions and memory with it.

### Routines

```bash
dray bot routine add "PR watch" "<what to do each run>" --every 2h
dray bot routine add "Standup" "<what to do>" --at 9am --days weekdays
dray bot routine add "CI" "<what to do>" --every 10m --check "gh pr view 970 --json statusCheckRollup -q '.statusCheckRollup[] | .conclusion // .state'"
dray bot routine ls            # this bot's: schedule, next run, last result; --json
dray bot routine pause <id|name>    # also resume, rm, and run (fires once, now)
```

A routine is a bot's own scheduled check: Dray sends the bot its prompt on the
schedule, hidden from the chat, and the user sees and stops it under Routines in
the bot's More tab. Run from a bot's chat, every verb acts on that bot; `--bot`
names another. `--every` is at least 5m, or 1m with a `--check`; `--at` is
local time, daily unless `--days` says otherwise. A machine that slept through runs runs once on waking.

`--check` runs a shell command in the bot's folder first and wakes the bot only
when its output differs from the last run's, so a quiet watch costs no turn.
Print only what matters, and nothing that changes every run. A failing check
wakes the bot once, then waits quietly until it passes again. A check is cut
off after 60s, so a one-minute watch wants a quick one.

### Library

```bash
dray bot library add http://100.66.247.24:4401/ --title "Weekly review dashboard"
dray bot library add ./out/q4-chart.png --title "Q4 signups chart"
dray bot library ls            # docs and filed items; --json
dray bot library rm <id|url|path>
```

A bot's Library sits in its More tab: every file in its `docs/` folder, listed
on its own, and the links and files filed here. File what the user will come
back to that lives outside `docs/`: a dashboard or a page you host, or a
report, image or video somewhere on this machine. A file stays where it is,
and drops out of the Library if it is deleted. Filing one already there
retitles it. Run from a bot's chat, every verb acts on that bot; `--bot` names
another.

## Driving the browser

Every session has its own browser, drawn in the app beside the chat. `dray
browser` drives it: the user watches the same tabs you act on, and no other
session's pages are reachable from here. The verbs are agent-browser's.

```bash
dray browser open http://localhost:3000       # a page, in the active tab
dray browser snapshot -i                      # what is on it, with @refs
dray browser click @e4                        # a @ref or a CSS selector
dray browser fill @e2 "hello"                 # fill clears first; type appends
dray browser press Enter
dray browser find role button click --name "Sign in"
dray browser find text "Forgot password" click
dray browser find label "Email" fill "me@example.com"
dray browser get text                         # the page's text; or html, value, attr, title, url, count, box
dray browser is visible ".toast"
dray browser wait ".results"                  # or 1500, or --url /done, --text "Saved", --load load
dray browser screenshot --full                # prints the PNG's path; a path of your own must be inside the checkout
                                              # laid out at 1440×900 whatever the pane's width, or the last set viewport/device
dray browser eval "document.title"
dray browser console                          # what the page logged since last asked; `errors` for errors alone
dray browser set device "iPhone 15"           # or: set viewport 375 667 — what screenshots are
                                              # laid out at; the pane on screen is left alone
dray browser zoom 150                         # page zoom, 25–500; `zoom reset` for 100. The user sees it too,
                                              # screenshots and recordings carry it, and it holds for that site
dray browser record start                     # record the active tab, at the screenshot size
dray browser record stop "checkout flow"      # prints the MP4's path: checkout-flow.mp4
dray browser tab                              # list tabs; also: tab new [url], tab <id>, tab close [id]
dray browser back                             # also: forward, reload, close
```

`snapshot` is the way to see a page: one line per element with a `@e<n>` ref
that the actions take. Refs are re-numbered on every snapshot, so take a fresh
one after anything that changes the page. `-i` lists interactive elements only,
`-c` interactive elements and headings, `-s <selector>` limits it to one
region. Only `http(s)` pages open here. Read a screenshot
with your image tooling only when the layout itself is the question; the
snapshot is cheaper and names what to act on.

**Record a video when you have built something the user will want to see
working.** `record start`, walk through the feature the way a person would,
`record stop` with a name for the feature, since the file travels by it. Put
the path it prints in your reply: the app plays it inline,
so the user checks your work by watching instead of redoing it. Clicks are
marked with a ring and pauses between your actions are cut to a second, so
don't rush or pad. Screenshots work while recording.

**Every other video goes through `dray video add`.** A screen recording, a clip
from a test run: the chat plays a path of your own too, but only while the file
stays where it is and in a format the app plays, so keep a copy this way.

```bash
dray video add ~/Desktop/run.mov "login flow"  # prints the path to put in your reply
```

It works out the folder and the session itself, keeps an MP4 as it is and
converts anything else: with `avconvert` on a Mac, `ffmpeg` where that cannot read
it and on Linux. A machine with no way to convert it says so; `dray server
install` offers ffmpeg on a server. **It runs on the machine serving this session**,
so a video made on another machine, a VM or a remote box has to be copied here
first. Name no environment variable to find any of this, and don't build the path
by hand: the home moves. It is deleted with the session.

**A screenshot shows the same way through `dray image add`.** A PNG or JPEG
from a simulator, a sandbox desktop or `dray browser screenshot`: put the path
it prints in your reply and the chat draws the picture. Crop it to what changed
first. Same rules as `dray video add`: this machine, folder worked out for you.

```bash
dray image add ~/shots/after.png "settings after"  # prints the path to put in your reply
```

**Keep a video of the test that confirms UI work or work on another machine**,
and show it the same way, so the user can watch it pass.

**On a Mac, `screencapture -v` needs Screen Recording for Dray.** Until the user
turns it on in System Settings it exits 1 and prints nothing, and raises a prompt
only they can answer. Say so rather than retrying.

`open` waits for the page to load; `click` and `press` wait for any navigation
they cause. A local dev server is the usual page — start it in the background
first, then open it. `--json` on any verb answers as JSON for scripting.

## Driving the terminal

A session has terminal tabs, "Terminal", "Terminal 2" and so on, each a shell
in its own directory on its own machine, which the user sees and types in too.
Without `--tab` a verb uses the first **idle** terminal (a shell at its
prompt), or opens a new tab where every one runs something, so it never types
into the user's dev server. Each verb prints the tab it used on stderr, as
`[Terminal 2]`.

```bash
dray terminal run "pnpm test"     # types it, presses Enter, prints the output once it goes quiet
dray terminal read                # the screen as the user sees it
dray terminal read --lines 200    # the last 200 lines, scrollback included
dray terminal type "y" --enter    # answer a prompt
dray terminal list                # every tab, idle or what runs in it
dray terminal read --tab "Terminal 2"          # a busy one's output, a dev server's log
dray terminal press ctrl-c --tab "Terminal 2"  # stop what runs there
dray terminal wait --tab "Terminal 2" --text "ready" --timeout 60
```

`--tab` names a terminal busy or not; only use it on a busy one when you mean
to. Something you started and come back to is busy now, so name its tab:
`run` waits 30s at most (`--timeout`), and one still going says which tab to
`read --tab` again. Run your own commands in your own shell: the terminal is
for when the user asks you to work in it, or to read what they ran there.

A tab the user opened in your chat on another machine is listed with that
machine's name, "Terminal on mac", and every verb takes it by that name, no
`--machine` needed: `dray terminal press ctrl-c --tab "Terminal on mac"`.
Without `--tab` a verb stays on your own machine.

## Sharing a dev server

```bash
dray share start 5173    # prints a public https://….relay.drayhq.com/?dray=… link
dray share ls            # this project's live links; --all, --json
dray share stop 5173
```

A public link to one of this session's own dev servers — the ones
the user's Browser tab lists for it, nothing else on the machine. **Anyone with
the link can open it**, and only with all of it: hand it on as printed, its
`?dray=` key included. Share when the user asked for a link they can open
elsewhere or send on, and not to check your own work: `dray browser` does that
without publishing anything. The link shows on that server's row in the app,
where the user can stop it, and it goes when the session is settled or deleted.
Sharing the same port from the same session again gives the same link.

## Other machines

```bash
dray machine add vps root@203.0.113.7                   # or ssh -p 2222 …, or an ~/.ssh/config alias
dray machine add --token-file t vps ws://127.0.0.1:7317  # a token from stdin works too
dray machine add --token-file t mac wss://….relay.drayhq.com # a Mac, by its Remote access address
dray machine ls                                          # name, address, connected or not, OS, sandbox; --json
dray machine rename vps box                              # '' puts back the host
dray machine disconnect vps                              # stays listed; requests to it are refused
dray machine connect vps                                 # tries now, says if it worked
dray machine rm vps
```

The machines this one can reach, on any Dray server — a Mac, a Linux box, a
headless Mac. On a Mac it is the same list as Settings → Servers. A name
belongs to one machine: `add` and `rename` refuse one another machine already
has. Reach for it after you have set a machine up and the user wants it
reachable. A Mac is reached by its Remote access address and token (Settings →
This Mac), never over SSH. `add` connects before it saves, so a refusal is the
machine telling you what is wrong — an unknown host key, a password login, no
Dray on the server — and its fix is the user's to make, never yours: do not
accept a host key on their behalf. An SSH add uses this machine's own `ssh`,
so its key must already be authorized there. A token never goes on the command
line. Remove only machines the user named.

## Working on another machine

```bash
dray --machine vps session new "Run the load test" --title "Load test"
dray --machine vps session ls                # that machine's sessions
dray session ls --machine all                # this one's and every connected machine's
dray session send <session-id> "Use the staging DB"   # finds the machine on its own
dray session model <session-id> sonnet                # so does every verb taking an id
```

`--machine <name>` runs a `session`, `draft`, `issue`, `browser`, `share` or `bot`
command on a machine from `dray machine ls`, through this machine's Dray
server — app open or not. A session id needs no `--machine`: one this machine
has never heard of is looked for on every machine it reaches.

A new session there runs in that machine's checkout of the same repository,
found by its `origin` remote; pass `--project <path on that machine>` where it
has none. `--base <session-id>` names that session's branch, which the other
machine can only see once it is pushed. Model, effort, agent and fast mode
inherit from you as they do here.

`--machine boat` starts the session in a fresh sandbox of its own on the
user's Boat account, made from the project's base, the repo cloned in;
`--machine here` starts it on this machine. On a sandbox `--project` can name
the GitHub repo itself, `owner/repo` or its URL, so no checkout is needed here:
`dray --machine boat session new --project owner/repo "<brief>"`. A bot's task with no `--machine` starts on its project's
default machine, which the user picks; anyone else's starts here.
`dray machine ls` names each machine's OS and whether it is a sandbox, so work
only a Mac can do (Xcode, iOS simulators) goes to a Mac.

**Reach follows tokens.** You reach a machine this one added; it reaches you
only if it added this one too. A session you start there can message you back
with `dray session send <your-id>` where it can — otherwise check on it with
`dray session ls --machine <name>`, and ask it to open a PR or push a branch
when its result should come back.

## Sandboxes and project bases

```bash
dray sandbox ls                                   # every account, the sign-ins its bases carry, every base
dray sandbox connect boat --key-file "$file"      # the provider's API key, from a `dray secret request` file
dray sandbox connect instabox --key-file "$file"  # boat, instabox, agent37 or e2b: every provider the app has
dray sandbox connect boat --add --key-file "$file"  # another account on the same provider
dray sandbox base ls --account boat-1a2b3c4d      # any verb, on one account where the server holds several
dray sandbox signin add gh                        # sign GitHub in on the sign-ins sandbox; claude, codex… likewise
dray sandbox signin code --file "$file"           # the code the sign-in page showed the user
dray sandbox base detect acme/app --save          # read the setup off a checkout here, else GitHub, and save it
dray sandbox base show acme/app                   # setup, env names, apps, last build, each failed app's error
dray sandbox base set acme/app --install "…"      # change what is named, keep the rest
dray sandbox base set acme/app --app apps/api --build "cargo build" --on
dray sandbox base set acme/app --env-file "$file" # env vars from a dotenv file, `-` for stdin
dray sandbox base build acme/app --no-wait        # start a build; `wait` follows it
dray sandbox base wait acme/app --max-minutes 1   # follow it, a line per step, then how each app did
dray sandbox base log acme/app --app apps/api    # the whole output of a failed step; no --app for Install's
dray sandbox base rm acme/app                     # delete the base and its snapshot
dray plugin add cubicle --yes            # install a provider from the marketplace, or a folder or git URL
dray plugin ls                           # the plugins installed on the server
dray plugin rm cubicle                   # take one out, its account disconnected first
```

What Settings → Sandboxes does, for when the user asks you to set a project up
on a sandbox. A **base** is a sandbox with the project cloned, installed and
built, saved once; each task on that project starts from it. Its **setup** is a
runtime, one install command and the apps it builds, each with a build and a
test command and switched on or off. Detection fills it: the system packages
the repo's CI installs and its frameworks need, then each language's install,
then every project it finds. What you set is kept; detection only fills what is
empty.

The order a person would take: `ls` to see what is connected, `connect` where
nothing is, `signin add` until GitHub and one agent read signed in (a base
needs both), `base detect <repo> --save`, `base show` to check it, then `base
build`. **Keys and env values never go in arguments**: ask the user with `dray
secret request` and pass the file it names (`--key-file`, `--env-file`,
`signin code --file`). A sign-in prints the page the user must open; tell them,
and where it says the page hands back a code, ask for that code the same way.

**A build takes from minutes to most of an hour**, longer than a shell call may
run. Start it with `--no-wait` and follow it with `base wait --max-minutes 1`,
again until it ends, or run the waiting form in the background. A build ends
ready even when some apps fail: each failed app is printed with the lines of
its output that name the error, and the rest of the base is saved. Those lines
are a pick; where they don't say enough, `base log` prints the step's whole
output. A base build runs no app's tests. **Fixing one** is reading that error, changing
the setup — a missing system package goes in `--install`, before the project's
own install; a wrong command in that app's `--build` — and building again,
which starts from the base there is (`--fresh` starts from the sign-ins). Turn
an app `--off` only where it cannot build on Linux at all, and say so.

**Every provider Settings → Sandboxes offers works here**: Boat, Instabox,
Agent37 and E2B. `ls` lists the ones not connected yet; connect the one the
user named. **A server can hold several accounts**, two on one provider
included, and each has its own sign-ins and bases. `ls` names each as the app does — `Boat`, or
`Boat · Dray 2` where two share a provider, with its id beside it. With one
account, every verb acts on it. With several, a verb refuses until `--account`
names one: its id, its name (`"Dray 2"`) or its label. Pass `connect --add`
only where the user asked for another account; without it `connect` replaces
the key of the account it acts on.

**A provider Dray doesn't build in is added as a plugin**: a folder holding
`plugin.json` and a program answering one JSON command per run, written by
following [Sandbox plugins](https://www.drayhq.com/docs/plugins/sandboxes).
Where the user asks for one, write it there, `plugin add` it, then `connect
<its id>` and go on as with any provider.

The provider's key and the bases live on the server that holds the key; where
that is another machine, add `--machine <name>`. A server too old for these
answers that `dray sandbox` needs a newer Dray server.

## This machine's server

```bash
dray server install      # install what is missing, then start the server; --tools git,gh,… to skip asking
dray server start        # in the background, surviving reboot
dray server run          # in this terminal instead
dray server status       # running or not, and its tunnel address
dray server tunnel on    # a public address in front of it, the same across restarts; off takes it down
dray server pair         # a QR code the Dray iPhone app scans to add this server
dray server stop         # stop it and remove it from the background
```

What makes a machine with no Dray app — Linux, or a headless Mac — a Dray
server. On a Mac with the app, the app runs the server and these are refused,
apart from `tunnel`, which is the Remote access button in Settings → Servers.

## Reporting back to the user

Say briefly what is now running, in terms of the work — "three sessions, one per
issue". **Do not list session names or ids.** The user sees every session in the
sidebar, nested under this one, and reading ids back is noise they cannot act on.

Don't poll in a loop waiting for sessions to finish unless the user asked you to.
They can watch the sidebar.

### Where the user typed

A message the user typed ends with a line such as `[sent from iPhone]`: Mac app,
Windows app, Linux app, iPhone, iPad, Android or Island. Dray adds it and the user
never sees it, so never quote it. In a bot's chat it also holds the user's local
time (`[sent from iPhone, 14:32]`). On a phone, reply shorter, skip wide tables,
never ask them to open a file or look at their screen, put screenshot and video
paths in the reply so they show inline, and read past dictation typos. On
Island, keep it to a line or two. Messages from `dray session send`, other
sessions and routines carry no tag, so never add one yourself.

## Staying current

```bash
dray update
```

Resolves the newest release and stops there when it is the one already running,
so this is cheap to run and safe to run often. Otherwise it downloads the new
binary over the current one — and rewrites this skill, which ships inside that
binary. So whatever you are reading always describes the `dray` you actually
have.

`dray update --force` installs the newest release even when it is the one you
have, which repairs a damaged binary. A beta build updates to betas and a stable
one to stable releases; `--channel beta` or `--channel stable` switches.

On a Mac with the Dray app, the app ships this CLI and puts it in
`~/.local/bin` each launch, so `dray update` there says so and does nothing.
Updating the app is how the CLI moves.

The app and this CLI ship separately, so they can drift. When they disagree about
the protocol the app **refuses the command** — every command, not just whichever
one is new — rather than doing something you cannot see is wrong. You do not need
to know which flags need which version: run the command, and if the two disagree
you get a refusal naming the cure. There are only two:

- *"this dray CLI speaks protocol vN, the app speaks vM — run `dray update`"* —
  you are behind. Run it, then retry the command. This is the common case and
  you can fix it yourself, in one step, without asking anyone.
- *"… — update the Dray app"* — the **app** is behind. You cannot fix this from
  here. Say so to the user, name the command you were trying to run, and stop.
  Do not work around it.

A refusal is not a failure of the thing you were doing. Nothing was created and
nothing was sent, so retrying after the fix is safe.

## When a command cannot reach the app

Every `dray` command reaches the app over a unix socket — `ls` as much as `new` —
so a failure to connect is one of three things, and the line tells you which.

- **`permission denied reaching Dray at …`** — something blocked the connection,
  usually a sandbox. If this command is sandboxed, retry this one command with
  escalated permissions; ask on that command alone, never for a sandbox-free
  shell. A retry refused the same way is the socket path's own permissions, which
  no escalation fixes — say so and name the path.
- **`Dray isn't running. Start the app and try again.`** — the app is closed and
  you cannot fix it from here. Only this sentence means that.
- **`could not connect to Dray at …`** — the line names its own reason. Report it
  as written; it says nothing about whether the app is up.

Nothing was created and nothing was sent in any of the three, so retrying after
the cure is safe.

## Limits

- **Tagging does not write to the tracker.** Tagging records the link on the
  session and nothing else: no status change, no comment, no attachment. If the
  user wants the issue moved or commented on, do it through the tracker's own
  MCP server or CLI, or the `dray issue` verbs.
- **The browser is the session's own.** `dray browser` reaches the tabs of the
  session running it and nothing else; downloads, file pickers and native
  dialogs are out of reach.
- **No reading transcripts.** You can create, list and message. You cannot read
  what another session said — ask it to send you a summary instead. The one
  exception is a single message by id: `dray session message`.
- **Another machine answers only where it can reach this one.** A session
  there can be started, messaged and listed from here; it can message you back
  only if its machine added this one — see *Working on another machine*.
- **Two levels deep.** A session you create may create sessions of its own; those
  may not. If you hit this, say so — the user can start the next batch from a
  top-level session.
- **Dray must be running.** If it is not, `dray` says so in those words and
  exits non-zero. Only that sentence means it — see above, and do not read any
  other connection failure as the app being down.
- **Nothing updates itself.** A CLI too old for the app is refused with a line
  saying so; `dray update` is how that gets fixed. If the refusal says the *app*
  is behind, tell the user — you cannot update it from here. Updating the app
  first is the smoother order for exactly that reason: it leaves the CLI behind,
  which is the half that can fix itself.
