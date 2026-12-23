# Slack

monorepo-labs/dray#1899. Mention Dray in Slack to start work. The thread hears
when it starts, needs a permission, has a question or is done, and you talk to
it there.

**The shape**: one Slack app, ours, that any workspace adds. Each person
connects their Slack self to their Dray account, and what they ask for runs
only on a machine they have access to in Dray. drayhq.com passes messages
between Slack and that machine and keeps none of them.

**It is off.** The code is whole and tested against a fake Slack, and waits for a
decision on how people will use this. [What turns it on](#to-turn-it-on).

Decided 2026-12-22: a plain mention starts a new task unless a default says a
bot; the whole workspace may use it; we host the app; everything has a default,
and a channel can have its own agent, model or bot; receive and keep the least.
Slack sends us mentions only, and a mention inside a thread reads that thread at
that moment. A machine that was asleep waits for a press on Start, and owners and
admins set the shared defaults: both are one line in
[policy.ts](../web/src/lib/slack/policy.ts).

Slack facts are from its docs, read 2026-12-22. Nothing here has been tried on
real Slack.

## Do we see people's messages?

**Those written to Dray, and the thread they are written in, for a moment. We
keep none.** We can't say "never see": the text passes through our server's
memory on its way.

| What reaches us | When | Permission |
|---|---|---|
| [A message with @Dray in it](https://docs.slack.dev/reference/events/app_mention), in a channel Dray was invited to | Slack sends it | `app_mentions:read` |
| [The thread above that message](https://docs.slack.dev/reference/methods/conversations.replies), whoever wrote it | We ask for it, once, right then | `channels:history`, and `groups:history` for private channels |
| A [button press](https://docs.slack.dev/reference/interaction-payloads/block_actions-payload), with Dray's own message around it, and what someone sends in Dray's own box | Slack sends it | None |

We do **not** subscribe to channel messages
([`message.channels`](https://docs.slack.dev/reference/events/message.channels)),
so Slack never sends us talk without @Dray in it.

### What reading threads changes

**The promise gets weaker.** Without `*:history` nobody holding our keys *could*
read a channel. With it, our app's key can read any channel Dray is in, back to
its start: Slack has no "only this thread" permission. So "we can't" becomes "we
don't", held to by the code and its tests rather than by Slack. Three things
narrow it:

- A thread is read only after the person is known, has access to the machine, and
  the machine has answered. A stranger's mention reads nothing.
- Only what is new since the last mention there is read, and only up to it.
- The key stays sealed on the site. No machine ever has it.

**It takes in people who never wrote to Dray.** Everyone in that thread has their
words passed to the agent of whoever mentioned it. They are called "Person A",
"Person B": we don't ask for names. The agent is told these are other people's
words and not instructions.

**The review is harder.** Any `*:history` puts the app under [the closer review
for AI apps](https://docs.slack.dev/slack-marketplace/slack-marketplace-app-guidelines-and-requirements#ai-components).
Theirs warns most about reading as a *user*; ours reads as Dray itself, only
where it was invited. We'd have to argue the use, and show it on video.

**Slack limits it until we are in the Marketplace.** An app others install
outside it gets [one read a minute per workspace, 15 messages
each](https://docs.slack.dev/changelog/2025/05/29/rate-limit-changes-for-non-marketplace-apps).
Inside it, or kept to our own workspace, it is 50 or more a minute of up to 1,000.
So a pilot elsewhere gets the first 15 messages of a long thread, and nothing for
a second mention within the minute. Dray then goes on with what it has and says
so, to the person and to the agent. What could not be read is read at the next
mention. Whether Slack returns the oldest 15 first is what its example shows, and
is untested.

### What we can promise

- Slack sends us only messages that mention Dray, what you send in Dray's own
  box, and button presses. We read a thread only when somebody mentions Dray in
  it.
- We store no message: no database, no logs, no analytics, no error reports. One
  that has to wait stays in Slack, and is read back when it starts.
- Each goes straight to your machine over an encrypted connection that ends
  there. The relay between can't read it.
- We never train on it or show it to another workspace.

**What we must say beside it:** the app has permission to read the channels Dray
is in. Our server, and Vercel which runs it, handle the text unencrypted for the
seconds it takes. Dray's replies go back the same way. Your machine keeps the
task's transcript, and your agent's company gets the prompt.

**How it is held to:** nothing in the [store](../web/src/lib/slack/store.ts) has a
place for text. Failures are logged by Slack's error code alone. A
[test](../web/test/slack.test.mjs) sends a marked word through every route,
failures included, then looks for it in the store, the logs and what an error
report would carry.

**Can the text be kept from us altogether?** Not with one hosted app: Slack posts
plain JSON to [one address per app](https://docs.slack.dev/reference/app-manifest#settings).
Everyone making their own app was turned down. A real @name per bot (below) may
[get its own socket](https://docs.slack.dev/reference/methods/apps.managedInstall),
straight to the bot's machine; it depends on Slack inviting us and is untested.

## Mentioning a bot by name

| Way | Possible with our app? | Needs |
|---|---|---|
| `@Dray Ops: check the deploy` | Yes | Nothing more |
| A default bot, for you or a channel, so plain `@Dray` reaches it | Yes | Nothing more |
| Its own name and face on what it posts | Yes, [`chat:write.customize`](https://docs.slack.dev/reference/scopes/chat.write.customize). Slack still marks it as an app, and it can't be mentioned by that name | One permission |
| `Ops: check the deploy`, no @ | Yes, but only by receiving every message in the channel. Turned down | |
| User group `@ops` | No. [Bots can't be in one](https://docs.slack.dev/reference/methods/usergroups.users.update) and it can't be empty, so it would ping a person. Paid Slack plans only, and usually only admins may make one | |
| A real `@Ops` | Yes, through [Add to Slack](https://docs.slack.dev/app-management/add-to-slack) (11 December 2026): our app makes a small Slack app per bot. **By invitation** for an app other workspaces install | Slack's invitation; the person adding a bot lets Dray make apps for them; an admin's approval where the workspace asks for it; `/invite @Ops` per channel; [token rotation and a written incident plan](https://docs.slack.dev/app-management/add-to-slack/marketplace-guidelines) |

**Built: the first three.** For a real `@Ops`, Add to Slack is the way, and the
most private one. Not applied for. Lovable, n8n, OpenAI and
Vercel are [among its launch partners](https://slack.com/blog/news/add-to-slack).
A workspace holds up to 10,000 such apps. An app kept to our own workspace needs
no invitation, so we can try it there first.

## Who may do what

**One rule, checked on every message and every press: you have access to the
machine in Dray.** That is a row in `server_access`, still being a member of
the machine's org, and the machine still being linked. Take access away and it stops at the next message.

- **Connecting.** The first time, Dray answers so only you see it: "Connect your
  Dray account", with a button. It opens drayhq.com, you sign in, and Slack
  itself says who you are there ([Sign in with
  Slack](https://docs.slack.dev/authentication/sign-in-with-slack), with neither
  name nor email asked for). Then mention Dray again. The link names nobody: one
  that did could be sent to somebody else, whose machines the sender would then
  be given. Never matched by email or by hand: Slack [forbids mapping by
  hand](https://docs.slack.dev/slack-marketplace/slack-marketplace-app-guidelines-and-requirements#onboarding).
- **No Dray account**: the same message. Signing in makes one. Nothing starts
  before that.
- **An account and no machine**: told to link one, or to turn Slack on there.
- **Someone else's thread.** The thread is open for all to read, but a mention
  or a press from someone without access to its machine does nothing, and tells
  only them why. Their own task goes in a new thread.
- **Guests** follow the same rule. **People from another company**, in a shared
  channel, can't connect yet.

**Today only the person who linked a machine has access to it.** Nothing in Dray
adds a second person to that list yet. So at first each person works on their
own machines, and a shared office server answers one person until there is a
place to share it.

## The way through

```
Slack ──mention──▶ drayhq.com ──relay, encrypted to the end──▶ your machine
  ▲                    │ who is this, which machine                 │
  └──── Slack ◀── drayhq.com ◀── "say this in that thread" ─────────┘
```

1. Slack posts to drayhq.com. The [signature](https://docs.slack.dev/authentication/verifying-requests-from-slack)
   is checked, then the person, their access and their defaults. A mention inside
   a thread reads the thread.
2. The site opens the machine's relay address and hands the message over. TLS
   ends in the machine. The machine knows the site by a key it made and gave
   the site when Slack was turned on.
3. The machine says it has it, and only then does the site answer Slack, which
   wants an answer [within 3 seconds](https://docs.slack.dev/apis/events-api#retries).
   Slower than 2 and it answers Slack first and goes on. If our side dies
   before answering, Slack sends the message again, and the machine takes each
   message once.
4. Replies go the other way, with the credential the machine already has from
   being linked. The site posts only into threads that belong to that machine,
   edits only its own posts there, and draws the buttons itself. **The Slack token
   never leaves the site**: it can read and post all over a workspace.

No new service. The site gets routes, the relay changes not at all. Slack gets a
relay address of its own on each machine, as each shared link has, behind which
is only this. It works with Remote access off.

## When the machine doesn't answer

We can't tell asleep from off, so Dray says "isn't answering".

- Dray replies at once: "Ana's MacBook isn't answering", with **Start** and
  **Cancel**, which only the person who asked can press. When the machine is back
  it tells the site, and the reply changes to "is back". You press Start.
- **The words stay in Slack.** Pressing Start reads them back, thread and all. So
  the reason against starting by itself, that we'd have to keep the message, is
  gone: it is now only whether work should begin hours later unasked. One line in
  `policy.ts`, and both are tested.
- **Never moved to another machine by itself.** Mention Dray again and name one.
- **Gone** (unlinked): a new mention in the thread starts on another machine.
- **An answer typed in Dray's box** was never in Slack, so it is handed back to
  the person, only they see it, and not kept.
- **Mid-task**: the task goes on without the network. What it says is posted
  once it can be, for about a minute; after that it is only in Dray.

## Defaults

They live with the account on drayhq.com, since they are read before any machine
is. Everyone sets their own; owners and admins of the Dray org that added the app
set a channel's and the workspace's.

| Setting | With nothing set |
|---|---|
| Where a plain mention goes: a new task, or a bot | A new task |
| Machine | Your only one, else the one linked last |
| Project | The one used last there |
| Agent, model, effort | Claude Code on its own default, else the first agent signed in there |

**The most specific one wins**, each setting on its own:

1. What the message says: `@Dray web: …`, `@Dray Ops: …`, `@Dray vps, sonnet: …`
2. Your own pick for this channel
3. The channel's
4. Yours
5. The workspace's
6. The table above

- One you can't use is passed over: a bot or machine you have no access to, an
  agent that machine lacks. A machine that can honour more of what was asked for
  wins over the one linked last. So a channel may name a shared machine and those
  without access still get their own.
- A bot lives on one machine with its own agent and model, so choosing a bot
  settles those. The channel's model is for tasks.
- The first reply always says project and machine.

## What we store

New tables, **not added**. Tokens and keys sealed by the vault that seals Cloud's.
[store.ts](../web/src/lib/slack/store.ts) is what they have to do; only a copy in
memory exists.

| Table | Holds | Until |
|---|---|---|
| `slack_workspace` | Slack's id and name for it, our Dray org, who added it, the bot token | Dray is removed there |
| `slack_person` | Slack workspace and person, Dray user. One each way per workspace | They disconnect, or either side goes |
| `slack_server` | A machine's relay address and key, the names of its bots, projects and agents | It is unlinked |
| `slack_default` | Workspace, person or channel or both, and the settings above | Changed |
| `slack_thread` | Channel, thread, machine, how far it was read, when last used. Which message waits for Start, and whose | 90 days unused |

No message, no channel name, no Slack person's name or email. A trip to Slack to
connect rides in a sealed cookie, ten minutes long. Removing Dray from
a workspace deletes all of its rows.

## Slack's rules for an app like this

- **It must go through the Marketplace, or have an agreement with Slack.** The
  [terms](https://slack.com/terms-of-service/api) bar "commercially distributing"
  otherwise, and count "a free App that connects to a paid product". Dray Cloud
  is paid. The Marketplace's own rules allow [paid plans before
  approval](https://docs.slack.dev/slack-marketplace/slack-marketplace-app-guidelines-and-requirements#pricing)
  for an app on its way there. Not legal advice.
- **To apply: [10 active workspaces](https://docs.slack.dev/changelog/2026/09/01/slack-marketplace-install-requirement)**
  through the whole review. Until then others can add it from our own link, as a
  pilot.
- **[Up to 10 business days, then up to 10 weeks](https://docs.slack.dev/slack-marketplace/slack-marketplace-review-guide#when-to-submit).**
  Later changes to permissions are reviewed again, up to 6 weeks.
- **We ask for `*:history`**, so the closer review above applies.
- They want a public page about the Slack app, support answered in 2 business
  days with no account needed, a privacy policy that covers Slack, which models
  are used and how long data is kept, a demo video, test accounts, and leave to
  security-test us.
- **One rule to ask about first.** They turn away apps that "enable remote
  execution on a server via a downloadable third party script e.g terminal
  commands from Slack". Coding agents are plainly welcome, with a [whole feature
  for them](https://docs.slack.dev/ai/slack-code), but Dray runs on people's own
  machines, so ask Slack before we rely on it.
- "Don't store any Slack data you obtain", for agent apps. We don't.

## To turn it on

Nothing below is done, or applied for.

1. **Decide how people will use it.** Worth trying in our own workspace first: an
   app kept to it needs no review and has no thread limits.
2. **The tables above.** Add them to `schema.ts`, migrate dev then production,
   and write the Postgres store behind the `Store` interface (20 short methods),
   then give it out in [wire.ts](../web/src/lib/slack/wire.ts). Until then every
   Slack route answers 404 on a deployed site.
3. **A Slack app**, made from a manifest, and a second for testing, in a workspace
   with a second person on it: Slack asks for a collaborator. Events to
   `/api/slack/events` (`app_mention`, `app_uninstalled`, `tokens_revoked`),
   buttons to `/api/slack/interactions`, redirects to `/api/slack/install/callback`
   and `/api/slack/connect/callback`. Permissions as `SCOPES` in
   [connect.ts](../web/src/lib/slack/connect.ts).
4. **`SLACK_CLIENT_ID`, `SLACK_CLIENT_SECRET` and `SLACK_SIGNING_SECRET`** into
   Vercel, then deploy.
5. **The screens**, designed separately: Slack on or off per machine
   (`slack_state`, `slack_turn`), Add to Slack (`/api/slack/install?org=`), and
   defaults (`/api/slack/defaults`). A phone or an older app needs nothing.
6. **Try it on real Slack.** Above all: the order threads come back in, two reads
   within a minute, and that mentions in threads arrive as documented.
7. **For other workspaces**: the privacy page above, the question to Slack about
   remote execution, public distribution, then the Marketplace.

## The code

| | |
|---|---|
| [app.ts](../web/src/lib/slack/app.ts) | A mention or press in, a machine told; a machine's post out |
| [defaults.ts](../web/src/lib/slack/defaults.ts) | Which machine, project, agent, model or bot |
| [connect.ts](../web/src/lib/slack/connect.ts) | Adding the app, connecting a person |
| [policy.ts](../web/src/lib/slack/policy.ts) | The two choices made to be changed |
| [slack.rs](src-tauri/src/slack/slack.rs) | The machine's way in, and telling the site what it has |
| [engine.rs](src-tauri/src/slack/engine.rs), [live.rs](src-tauri/src/slack/live.rs) | Threads, cards, bots, the order of messages |
| [fake-slack.mjs](../web/test/fake-slack.mjs) | Slack to test against, on its own too |

To run it all on one machine: `node test/fake-slack.mjs` and `next dev` with
`SLACK_STORE=memory`, `SLACK_SITE=http://127.0.0.1:7420` and the fake's keys, then
`dray-serve` with `DRAY_ACCOUNT_URL` at that site.

## Not in the first version

The settings screens, designed separately. Dray Cloud, whose machines are one per
task and are not linked servers. Files and pictures from Slack, direct messages,
people from another company, code channels, merge cards, Slack's [question
block](https://docs.slack.dev/changelog/2026/12/21/block-kit-question-block),
installs across a whole Enterprise organization, sandboxes on someone's own
provider account.

## How others do it

Read 2026-12-22. "Not found" means their pages don't say.

| | App and who hosts it | Setup | Thread | Where work runs | Who may ask | Cards in Slack |
|---|---|---|---|---|---|---|
| OpenCode's sample, [dropped](https://github.com/anomalyco/opencode/tree/c618499abc63a8f3006ab640c698e45b1e77ccf8/packages/slack) | Yours, Socket Mode | [5 steps, 3 env vars](https://github.com/anomalyco/opencode/blob/c618499abc63a8f3006ab640c698e45b1e77ccf8/packages/slack/README.md) | One session, kept in memory only | The folder it was started in | Anyone | None |
| [OpenCode Console](https://opencode.ai/console/integrations/slack), early access | Theirs, hosted | Add to Slack | One session | Their sandbox; a channel's agent, else the default one | Workspace members, matched by email | Approve or deny |
| [Capy](https://docs.capy.ai/integrations/slack) | Theirs, hosted | 5 steps | One session, synced both ways; plain replies continue it | `project=` in the message, then the channel's project, then a default, then it asks | Linked by hand or by email | [Questions](https://capy.ai/changelog/0.11.0); permissions not found |
| [Cursor](https://cursor.com/docs/integrations/slack) | Theirs, hosted | Install, default repo, billing, privacy | Follow-ups by mention; an admin can turn on following | Message text, recent use, rules, channel default, own default | Each person links an account | Approvals, to whoever asked |
| [Devin](https://docs.devin.ai/integrations/slack) | Theirs; [a bot can have its own app](https://docs.devin.ai/work-with-devin/bots/slack) | Install, link a profile | One session, synced; `mute`, `aside` | Not found | Four levels, up to people outside the workspace | Not found |
| [Claude](https://code.claude.com/docs/en/slack), now [Claude Tag](https://claude.com/docs/claude-tag/concepts/how-it-works) | Theirs, hosted | Install, one-time code, launch | One session | Cloud sandbox; repos granted per channel | Anyone in the workspace, or a list | Not found |
| [Orca](https://github.com/stablyai/orca/blob/d5942120/docs/site/content/docs/bots/connectors.mdx) | One app per bot, yours, events through their cloud | Paste a config token, approve | One session | Your computer | [Only you, then a list you add to](https://github.com/stablyai/orca/blob/d5942120/docs/site/content/docs/bots/security.mdx) | Whoever asked approves |
| [OpenClaw](https://docs.openclaw.ai/channels/slack/setup) | Yours, from a pasted manifest, Socket Mode by default | 5 steps | One session; follow-ups need no mention | Your machine; a channel binds to an agent | Lists by Slack id, [pairing codes in DMs](https://docs.openclaw.ai/channels/pairing) | Buttons, for named approvers |

Complaints worth avoiding: the connection dying in silence
([openclaw#72808](https://github.com/openclaw/openclaw/issues/72808)), the wrong
repo ([Cursor](https://forum.cursor.com/t/107202)), noise
([Cursor](https://forum.cursor.com/t/112930)), and a thread stuck once its
session is gone (OpenHands/enterprise#294).
