# Teams

monorepo-labs/dray#1742. A plan, not built yet. Open questions are marked **Q1–Q14** and answered by Yogesh before any code.

What's decided:

1. Invites go by email, with a role (admin or member). The invitee accepts after signing in.
2. A member can use the team's servers (desktop and phone, no pairing code), see teammates' tasks, and talk to the team's bots.
3. A bot is private or team. A bot on a team server can stay private to the user who made it. A task on a team bot is shared by default. A task on a private bot, and a plain task, starts private and can be shared.
4. Session data stays end-to-end between a member's app and the team's server. drayhq.com holds membership and access lists, never session content.

## Where we start

- **A team is an org.** Better Auth's organization plugin already gives us orgs, members, roles (owner, admin, member) and an `invitation` table. Its own "teams" option (sub-teams inside an org) stays off: an org is the team, and turning that option on adds two tables.
- **The server knows no users.** One `serve-token` per server, and anyone holding it has the owner's full power ([serve.rs](src-tauri/src/serve.rs) `judge_hello`). Every event goes to every client. No session, bot, draft or project records who made it.
- **The site knows no addresses.** A `server` row holds its org, name, who linked it and the hash of its org-link credential. Nothing holds its relay address or its serve token. `server_access` is written on link and read by nothing.
- **Phones have no Dray account.** iOS and Android pair by QR (`dray://connect?url&token&name`) and never talk to drayhq.com.
- **TLS is plain WebPKI everywhere.** A relayed server holds its own key and a real certificate for `<id>.relay.drayhq.com`. The relay sees ciphertext.

## 1. How a member's app finds and gets into a team server

### Finding it

**The server tells the site its address.** A linked server already asks `GET /api/link/server` once a minute. That request will also carry its relay address (`wss://<id>.relay.drayhq.com`, or none while Remote access is off), kept on a new `server.address` column. A team server needs Remote access on. The site's Servers page says so when it is off.

**The app asks the site which servers it may use.** A new route, `GET /api/app/servers`, takes the app's `app_session` bearer and answers every server in every org the user belongs to: `{id, name, org: {id, name, slug}, address, owner: {id, name}}`. Never a token.

- **Desktop:** the local server holds the account ([dray_account.rs](src-tauri/src/dray_account.rs)), so it reads that list every 60s and on sign-in, the way `watch_cloud` reads Cloud's. Each entry becomes a `Saved` marked `team: {org, serverId}`. Old builds keep the field through `Saved`'s `unknown` map. A server that leaves the list goes, credentials and cached lists with it, as a Cloud machine does.
- **Phones:** they need a Dray sign-in first (section 4). After that they read the same list.

### Getting in: a pass, then a device key

**The site signs a short-lived pass. The server checks it on its own.**

1. The app asks `POST /api/app/servers/<id>/pass` with its `app_session`. The site checks the user is a member of that server's org and answers a pass: `{v, aud: serverId, sub: userId, org, role, name, image, device, iat, exp: +5 min, jti}`, signed with Ed25519. The signing key is an env secret (`TEAM_PASS_KEY`), not a table. The public keys are served at `/api/team/keys`, by key id, so the key can rotate.
2. The app connects to the address it was given, over TLS to the server's own certificate, as today. Its hello carries `"pass": "…"` where it used to carry `"token"`.
3. The server checks the signature against the site's key, which it reads with its org-link credential and keeps in `org-link.json`. It also checks `aud` is its own `server_id` from `org-link.json`, `exp` has not passed, the `jti` is unseen, and the user is on its member list (below).
4. The welcome frame answers a **device key**: 256 random bits, made by the server and kept hashed in `<home>/members.json` with the user id, the device name and when it was last used. The app keeps it (`credentials.json` under `member:<id>`, the Keychain, the Android keystore) and sends `"member": "…"` on every reconnect after.

The pass is only for the first connect from a device. A reconnect needs no site, so a phone moving between networks, or drayhq.com being down, never locks a member out of a server they already reached.

**The server keeps the member list itself.** `GET /api/link/server`, already asked every minute, will also answer the org's members: `[{id, name, email, image, role}]`, plus `ownerId` (the user who linked the server). Someone missing from it has their device keys dropped and their sockets closed within the minute. That is the revocation path, for both removal from the team and the server being unlinked.

**`ring`, already a dependency of the server, verifies Ed25519.** Node signs Ed25519 natively. Neither side needs a new package.

**The pairing code stays.** It is still how the owner pairs their own phone, and how anyone without a team uses Dray. Its token still means owner, so it must never be handed to a teammate. The Servers settings row will say so.

### Who the server thinks you are

Each connection carries a **caller**: `Owner` (it presented the serve token, or a pass whose `sub` is the server's `ownerId`), or `Member{user_id, name}`. Every command and every event is judged against it (section 2).

### What stays private from the site and the relay

- The relay: nothing changes. TLS still ends in the server.
- The site sees: who is in which team, invite emails, server names and addresses, and when a device asked for a pass. Never a session, title, bot name, prompt or file. Passes are not logged.
- The site **could** sign a pass for anyone, since it decides who is a member. That is the trust any login provider holds. See Risks.

## 2. Bot and task visibility: stored and enforced on the server

The site stores none of it. The server stores it next to the thing it describes.

**Stored:**

- `SessionIndexItem` gets `owner: Option<String>` (a drayhq user id) and `visibility: Option<"private" | "team">`. `None` for an owner means the server's owner, so every session that exists today stays the owner's and private.
- The `Bot` entry in `bots.json` gets the same two fields. `owner: None` is the server's owner. `visibility: None` is private.
- `Draft` (`drafts.json`) gets `owner`. Drafts are personal, never shared.
- `user_message` gets `author: Option<{id, name, image}>`. It is logged, so a team bot's chat shows who wrote each message after a reload. The prompt the agent reads gets a tag after the text, like the device tag (`[from Sam]`), sent and never logged.
- Projects, settings, the secrets vault, agent logins and routines stay server-wide (see Q6 and Q7).

**The rule, written once, in a `visibility.rs` beside `store.rs`:**

- A bot is `team` or `private`, set when it is made. Its creator can switch it later.
- A task under a team bot is `team` from the start. Its owner is the bot's creator, since the bot started it (Q3).
- A task under a private bot, and a plain task, starts `private`. Its owner is whoever sent its first message.
- A hidden sub-task follows the task above it unless set on its own.
- `can_see(caller, item)`: the owner sees their own. A member sees anything `team` on this server. The owner of the server sees only their own and team items in the app (Q4).
- `can_act(caller, item, act)`: see the table below.

**Enforced at five places in the server, deny by default:**

1. **Commands.** The serve table gets a column naming who may call each command: `Owner`, `Member`, or `Session(arg)`/`Bot(arg)`, where the command acts on one session or bot and the rule above decides. About 23 commands read sessions or bots and about 35 act on one, out of roughly 170. Lists (`list_session_index_items`, `list_bots`, `list_drafts`, `bot_previews` and the rest) filter instead of refusing. Anything not marked is `Owner`. That covers settings, agent logins, the secrets vault, installs, `update_server`, Remote access, org link, MCP pairing, `set_share_machines`, `forward`, `via`, `/upload`, and `read_file`/`list_dir`/`read_doc`/`save_doc` outside a visible session's own folder.
2. **Events.** Today the hub broadcasts one frame to every socket. Each frame will be published with the session or bot it is about, and each connection's writer drops frames its caller can't see. Frames about no session (bots list, drafts, projects) are filtered the same way by their own owner and visibility.
3. **`live_state`** is built per caller. Open cards, background tasks, stalls and secret cards are filtered by the same rule.
4. **`/file`**: attachments live in `attachments/<session-id>/`, so a member gets only those of sessions they can see. Recordings stay owner-only.
5. **Pushes and the island.** A phone's push registration records its user, and a push about a session goes only to phones whose user can see it.

**What a member may do:**

| | Own task | Teammate's shared task | Team bot | Private bot not theirs |
|---|---|---|---|---|
| See it, its changes and PR | yes | yes | yes | no |
| Send, stop, answer its cards | yes | Q2 | yes | no |
| Rename, settle, delete | yes | no | creator or admin (Q5) | no |
| Share or make private | yes | no | creator | no |
| Start a task | in any project on the server (Q6) | | by talking to it | |

**Agents act as their session's owner.** A `dray` call from an agent names its session (`DRAY_SESSION_ID`). The orchestration socket will act as that session's owner, so `dray session ls` from a member's agent lists what that member can see, and a team bot's `dray session new` makes team tasks. This is only as strong as the server's OS account: see the first risk.

## 3. Sharing a private task

- **Where:** the session's menu (sidebar row and titlebar on desktop, the long-press sheet on phones) gets **Share with team**, and once shared, **Make private**. Only the task's owner sees it.
- **What it does:** `set_session_visibility(session_id, "team" | "private")`, a new serve command. It writes the index and applies to the task's hidden sub-tasks too. It takes no restart and nothing moves on disk.
- **Teammates see it appear:** the server sends the index item to every member's connection, which treats it like a session created elsewhere. The transcript loads when opened, as any other does.
- **Making it private again:** the server sends teammates a removal, and their apps drop the row and any loaded transcript. What they already read can't be taken back. The menu says so.
- **A shared task on a private bot:** teammates see the task, not the bot or its chat. The task still reports to the private bot, and the bot's messages to it show as "from <owner>'s bot".
- **A task on a team bot:** shared from the start. Whether its owner can make it private is Q3.

## 4. What each app shows

### Desktop

- **Settings → Account:** the user's teams and their role in each, with a link to manage them on the site. Pending invites show here too, with Accept, so nobody has to dig out the email.
- **Settings → Servers:** team servers appear under each team's name, with their owner, and no token or pairing. A server of yours that is linked to a team says "Shared with Acme". "Share this Mac with a team" runs the existing org-link flow with an org picker. Today the app's sign-in links This Mac to the oldest org the user runs.
- **Sidebar, on a team server:** your own tasks as today, then a **Team** group with teammates' shared tasks, each row carrying the owner's avatar. Bots are marked team or private with a small glyph. Private bots of others are not there at all.
- **Titlebar and row menu:** a lock or people glyph, plus Share with team / Make private.
- **New bot on a team server:** a Private/Team pick, Private first.
- **A team bot's chat:** each message from someone else shows their avatar and name. Your own look as today.
- **A teammate's task:** read-only, unless Q2 says otherwise. The composer is replaced by "Sam's task" and the owner's avatar.

### iOS and Android

- **Sign in to Dray** in Settings. The site's sign-in opens in `ASWebAuthenticationSession` (iOS) or a Custom Tab (Android) and comes back to `dray://auth/callback` with a one-time code. The phone trades that code with its PKCE verifier at `/api/app/token`, as the desktop's server does, for an `app_session` and no org link. `readAppAuth` accepts loopback alone today, so it learns that one redirect. PKCE is what makes a custom scheme safe here.
- **Servers:** team servers listed under their team, tapped to connect, no QR.
- **The same marks and menus as desktop:** owner avatars, Team group, Share with team, read-only teammate tasks, authors in a team bot's chat.
- **The hand-written wire types grow** `owner`, `visibility` and `author` on both apps, and Dray Island compiles a dozen of those iOS files by path, so it changes with them.

### The site (drayhq.com/app)

- **Members:** an invite form (email, role), pending invites with Resend and Cancel, a role menu and Remove for owners and admins, and Leave for everyone else. The last owner can't leave.
- **`/invite/[id]`:** shows the team and who invited you, then asks you to sign in, then Accept or Decline. All of it runs on Better Auth's `inviteMember`, `acceptInvitation` and `rejectInvitation`, with `sendInvitationEmail` sending the link.
- **Servers:** each row gains its owner and whether teammates can reach it (an address, or "Remote access is off").
- **Nothing about tasks or bots.** The site never learns they exist.

## 5. Schema changes, listed exactly

**One column. Nothing ships it before you say yes.**

| Table | Change | Why |
|---|---|---|
| `server` | add `address text null` | The server's relay address, reported by the server on its minute check. Null while Remote access is off. |

Declared in [schema.ts](../web/src/lib/schema.ts) as `address: { type: "string", required: false }`. `pnpm db:migrate` adds it. It is nullable with no default, so old rows and old site builds read and write past it.

**What needs no change:**

- Invites use Better Auth's `invitation` table: `id, organizationId, email, role, status, expiresAt, createdAt, inviterId`. The plugin declares it whatever the options, so `db:migrate` made it with the org tables. I couldn't read production from this box (the local `.env.local` points at a Postgres that isn't running here), so **confirm it there before building** with `select count(*) from invitation`.
- Passes are signed with an env key and never stored. Replay is caught by the server's own `jti` memory.
- Device keys live on the server, in `members.json`.
- The phone's sign-in reuses `app_session` and `verification`.
- `server_access` keeps its meaning, the MCP allow list. If Q1 makes server access per server, it can hold that list too, with no change.

## 6. Risks

1. **"Private" is a view rule, not a wall, on a shared server.** Every agent runs as the server's OS user. Any member's agent can `cat ~/.dray/sessions/*.jsonl`, read `credentials.json` and the secrets vault, open another member's worktree, or forge `DRAY_SESSION_ID` to the socket. The app can hide a private task from a teammate, but a teammate's agent can read it. Fixing that means an OS user per member, or a sandbox around each agent that keeps it out of `~/.dray` and other members' folders. That is weeks of work, Linux first. **Q7.**
2. **Agents spend the owner's accounts.** A member's turn runs on the server owner's Claude, Codex and `gh` logins. It bills their subscription, hits their rate limits, and opens PRs and commits under their name. **Q8.**
3. **The site can mint a pass for anyone.** A compromised drayhq.com could add itself to a team and connect, which is the power any login provider has. To soften it, the server can show its owner a notice the first time a new member connects, and optionally hold new members until the owner approves them on the server. **Q9.**
4. **Revocation takes up to a minute**, the member-list poll. A removed member's open socket stays up that long.
5. **Filtering every event is the deep change.** Today one frame goes to every socket. A missed frame type leaks a private title or text to a teammate. To guard it, every frame carries its subject when published, and a test fails on any `emit` site that names none.
6. **Push text passes through the site.** It is not stored or logged, as today, but team pushes carry teammates' task titles through drayhq.com. Strictly, that is session content in transit. **Q10.**
7. **Email can't be sent in production yet** (`EMAIL_PROVIDER` unset, #1298), so an invite email goes nowhere. The invite form can show a link to copy and send by hand until it can. **Q11.**
8. **Better Auth only lets the invited address accept**, and wants it verified. Someone invited at work who signs in with a personal Google or a GitHub account with another primary email gets "not the recipient". **Q12.**
9. **Old clients and servers.** A server too old for passes refuses the hello ("the first frame must be …"). The app shows "Ask <owner> to update this server", and the site can skip such servers once the minute check carries a version. Old apps never see team servers, since they never ask.
10. **A team server must keep Remote access on.** If it is off, teammates can't reach it, which the Servers page and the server's own Settings row say.

## 7. Open questions

- **Q1.** Does joining a team give a member every server in it, or only those an admin turns on per server (`server_access`)? Plan: every server.
- **Q2.** Can a teammate send to, stop, or answer cards on a teammate's shared task, or only read it? Plan: read only.
- **Q3.** Can a task on a team bot be made private? Who owns a task a team bot starts: the bot's creator, or the member whose message led to it? Plan: no, and the bot's creator.
- **Q4.** Does the server's owner see every member's private tasks in the app? They can read them on disk anyway. Plan: no, the same rule as everyone.
- **Q5.** Who may edit or delete a team bot, its instructions, memory and routines: its creator only, or org admins too? Plan: creator and admins.
- **Q6.** Can a member attach new projects or clone repos onto a team server, or only work in projects the owner attached? Plan: only the owner's projects.
- **Q7.** Is "private hides it, it doesn't lock it" acceptable for the first version, with the UI saying so? Or do we sandbox agents per member first (Risk 1)?
- **Q8.** Should a member's turns run on the owner's agent logins (Risk 2), or should a member bring their own, kept per member on the server?
- **Q9.** Should the server owner approve a new member on the server before their first connect (Risk 3)?
- **Q10.** Should pushes about teammates' tasks carry their text, or a bare "Sam's task needs you" (Risk 6)?
- **Q11.** Until email works in production, is a copyable invite link enough (Risk 7)?
- **Q12.** Should an invite be accepted by whoever opens its link while signed in, or only by the invited address (Risk 8)? Plan: the invited address, with a clear message naming both.
- **Q13.** Do org admins get any power on a server beyond members, or is admin only a site role (invites, servers page)? Plan: site role only, plus Q5.
- **Q14.** Should a personal org (the one every account starts with) be inviteable as-is, or should Teams start with "New team" so personal servers never become shared by accident? Plan: any org can invite, and linking a server to a team is its own step.

## Order of work, once answered

1. Site: invites, Members page, `/invite/[id]`, the `address` column, `/api/app/servers`, passes and keys. Shippable alone.
2. Server: callers, the member list, passes and device keys, command gating, event filtering, `owner`/`visibility`/`author`.
3. Desktop: team servers in Settings, sidebar Team group, sharing, bot pick, authors.
4. iOS and Android: Dray sign-in, team servers, the same views.
5. Sandboxing (Risk 1) if Q7 asks for it, likely its own issue.
