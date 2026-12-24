# Remote MCP — a chat front door to every Dray server

monorepo-labs/dray#858. Claude, ChatGPT, Grok, or an agent in a terminal
somewhere else can do what the `dray` command does on every server a person
has: start, message, follow and stop sessions, pass on the user's answers to
their cards, and work with bots, routines, drafts, browsers and other machines.
The apps stay the place to watch and steer; MCP is for firing work off and
checking on it.

**MCP sits on top of the server, never in place of it.** Something on the
machine still spawns the agents and owns `~/.dray`; MCP only replaces the
client.

## One address for everyone

**Approved 2026-12-23. Built**: sign-in and the screens on the site ([assistants.ts](../web/src/lib/assistants.ts)),
the service ([apps/mcp](../mcp/README.md)), a server's line to it
([link.rs](src-tauri/src/mcp/link.rs)) and the app's list of assistants
([AssistantsSettings.tsx](src/components/settings/AssistantsSettings.tsx)).
What is live, and what isn't yet, is under [Going live](#going-live).

Everyone connects to `https://mcp.drayhq.com` and signs in to their Dray
account. That one connection reaches any of their servers, or only the ones
they pick.

```
Claude, ChatGPT, Grok, Codex
        │  MCP over HTTPS, the person's token
        ▼
mcp.drayhq.com ───────► www.drayhq.com
        ▲   who is this, which servers?
        │  one link each, dialled by the server
   Mac · Linux box · work server
```

### 1. The service

**A small Rust program, always running, on a box of its own.** It does four
things:

- Answers MCP at its root, both protocol eras, and the connect guide at the same
  address. `/mcp` does the same: it was the address first, and people stay
  connected through it ([Two addresses](#two-addresses)).
- Asks drayhq.com who a token belongs to and which servers they may use.
- Passes each tool call to the right server and hands back its answer. A list,
  such as `list_sessions`, asks all of them and joins the answers.
- Holds the links the servers dial in on.

It runs no agents, has no database and keeps nothing on disk but its
certificate.

**Sign-in is drayhq.com's**, which already has the accounts. The service only
names it as its sign-in server, which the MCP spec allows on another address.
Better Auth does the work: `@better-auth/oauth-provider`, `@better-auth/cimd`
for client documents, and its device flow for link and code
([mcp-oauth.ts](../web/src/lib/mcp-oauth.ts),
[assistants.ts](../web/src/lib/assistants.ts)). The three things to prove first
all hold, each with a test ([assistants.test.mjs](../web/test/assistants.test.mjs)):

- Grok's `cursor://` return address registers and gets its code back, through
  the plugin's `infer` setting.
- A loopback return works on any port, and only on the path that was
  registered.
- An agent that can't refresh gets one token, good for 30 days after its last
  use. No table of its own: it is an ordinary access token whose end moves as
  it is used, taken off the browser session it was allowed in.

Tokens are rows on drayhq.com, never signed ones that outlive a sign-out.
Every sign-in is asked, even for an assistant allowed before: any program can
claim a public client's id.

**Why not Vercel, beside the site.** Vercel takes WebSockets now, but closes
each at the function's time limit, minutes, and two links can land on two
instances that can't see each other. This needs one process holding every link.

**Why not the relay's box.** The relay's promise is that it reads nothing. A
program that does read has no place beside it.

**Why a plain VPS rather than a host like Railway.** There, TLS ends at the
host's edge, so one more company could read the traffic. On our own box it ends
in our process, as the relay's own pages do.

One process to begin with. A deploy drops every link for a few seconds and the
servers dial back. A second one would need calls passed between the two, and
waits until load asks for it.

### 2. Reaching a person's servers

**Each linked server dials the service itself**, on a second outgoing
connection beside the relay's.

- It works with Remote access off, and with it on Tailscale. Neither the relay
  nor a public address is involved, and nobody opens a port.
- The server asks drayhq.com for a ten-minute ticket with the credential it
  already holds from `dray login`, and shows that to the service. The service
  never sees the credential itself.
- It sends a heartbeat every 10s, counts as gone after 30s, and redials with a
  growing wait, as the relay's link does.
- The link carries assistants' tool calls and nothing else. No serve token
  crosses it, and the server still checks each request against its own list
  (`for_assistants`).

**The rejected way was calling each server at its relay address.** It needs
Remote access on, drayhq.com to learn every address, and higher relay limits,
since every call would come from one place.

**Every linked server holds a line by itself**, with nothing to turn on. What
it may be used for is the connection's list and the server's own Access list,
below. There is no switch per machine.

**Naming one.** Each server's name is the `machine` argument the tools already
take, and every answer says which server it came from. A session id finds its
own server. Starting work or writing to a bot with two possible servers is
refused with their names, never guessed. Two servers with one name are told
apart by org.

**Machines that aren't linked** are still reached through a server that holds
them, as today, with full access. A linked one is only ever reached directly:
going through another would step round its own allow list. Dray Cloud machines
are linked to no org and are left out of the first version.

### 3. Access, and how it ends

- **An assistant's connection belongs to a person**, with full access unless
  they pick Read only while signing in.
- **A person with a missing server gets a docs page**, linked from the allow
  page, the no servers page and the tools' own answer: which servers show, how
  to add the first one or another, and that one somebody else linked stays
  hidden until they tick you under its Access.
- **Each connection has its own servers**, chosen on the allow page as one of
  two things. **Any of my servers**, the default, is every server the person
  may use, now and later. **Only selected servers** is the ones they ticked,
  and one linked later is not added. They can switch between the two, or tick
  others, on the account page or in the app's Settings without connecting
  again.
- **The choice is stored on drayhq.com**, in a table of its own,
  `connection_server`, pointing at the connection (its `oauthConsent` row) and
  the server. One row naming no server means any of them; otherwise there is a
  row for each one ticked. No rows reach nothing, so unlinking the last ticked
  server never opens the rest. Signing the assistant out deletes its rows, and
  unlinking a server deletes the rows that name it.
- **Three things must all hold, checked again on every call**: the connection
  reaches the server, the person is on the server's Access list, and they are
  still in its org. A tick alone is no way in.
- **The yes is signed.** For each server drayhq.com gives the service a permit
  naming the person, the server and the access, good for 60s. The server checks
  the signature itself and refuses a call without one. The service can't write
  its own.

| What happens | Effect |
|---|---|
| Dropped from an org | That org's servers disappear from their assistants within 10s, 60s at the very worst. Other orgs' servers carry on. |
| Taken off one server's Access list | The same, for that server. |
| Server unticked for one connection | The same, for that one assistant. |
| Server unlinked | Gone for everybody. |
| Assistant signed out on the account page | It reaches nothing from then on. Its registration, a name and web addresses, stays 90 days so it can connect again. |
| Account deleted | All of its assistants are signed out. |

A wait already running then ends within the same 10s, with the refusal a new call
gets ([watch.rs](../mcp/src/watch.rs)). A call that changes something is never cut
off: it could not say what it had done.

A session an assistant already started keeps running: it is the server's work.

**One thing differs from today**: adding someone back to an org brings those
servers back to the assistants they still have connected. Today they would sign
in again. The sign-in is the account's now, not the server's.

**A connection spans every org the person is in**, so a work server and a home one sit in the
same chat, and an assistant can carry text between them. Ticking only one org's
servers keeps them apart, and an org can take people off a server's Access list.

### 4. What the service can see

**Everything an assistant sends and gets back.** Prompts, agents' replies, the
commands on permission cards, terminal output, screenshots, file names. The
encryption from the assistant ends at our service, and a new one begins to the
server. It can't be otherwise: assistants speak plain MCP to one address, and
something there has to read a call to know where it goes.

**It could also act.** While someone has an assistant connected, whoever took
over the service could use that sign-in on that person's servers, and full
access includes a terminal. This is the real cost of one address. Today each
server is its own door and the relay can't read what passes.

What limits it:

- **No assistant connected means no way in.** Permits are only given for a live
  sign-in, so for everyone else the service holds a link it can't use.
- **Nothing from MCP is stored.** Not what was asked or answered, and not who
  called which server or tool either. All that is kept is the sign-in itself:
  the assistant, whose it is, its access, its servers, when it was connected and
  last used, which the account page needs to list it and sign it out. "Last
  used" is one time, moved at most once an hour, and spent tokens are cleared,
  so no trail of use builds up. A client that was connected keeps its registration
  for 90 days after its last use or its sign-out, naming nobody.
- **Health is a count of errors by kind**, with no person, server or tool in
  it.
- Tokens are held in memory for seconds and never logged.
- Signing keys stay with drayhq.com, so taking over the box doesn't give the
  power to make permits.

What doesn't change: **the apps, phones and share links still go through the
relay, which still reads nothing.** drayhq.com learns which assistant a person
connected and when it was used, not what was said.

The assistant's maker reads all of this already. What is new is that we could
too. The privacy page says so in plain words, and that none of it is stored.
The connect pages don't, so that text is live before anyone can connect.

### 5. When a server is offline

- **No screen says whether a server is online.** The tools do, when a call
  can't reach one: `list_machines` and the answer to the call itself.
- **A call to it waits 10s**, enough for a restart, then says "Mac Studio is
  offline, last seen 2 hours ago. Nothing was sent."
- **Nothing is queued.** A message that lands hours later, unseen, is worse
  than one refused.
- **Lists give what they have** and name the servers that didn't answer. Each
  gets 5s, so one slow machine doesn't hold up the rest.
- **A link lost halfway through a change** answers "this may have gone through,
  check before trying again". It is never sent twice by us.
- **A Dray too old for a tool** says so, with how to update.
- **If the service is down**, assistants reach nothing. Agents, the apps and
  phones carry on. If drayhq.com is down, calls fail within a minute, since no
  permit can be renewed.

### 6. What it replaced

The first build put `/mcp` and an OAuth server of its own on every Dray server,
reached through Remote access and signed in to with a pairing code or a trip
through drayhq.com. It never shipped, and all of it is gone: `/mcp` and
`/oauth/*` on a server, `mcp.json`, pairing codes, `dray server assistant`, and
the assistants under each server in Settings. Link and code does the pairing
code's job: the agent shows a link, the person approves it on any device, and
access is theirs from the start.

### 7. What it needs

Each of these waits for a yes.

- **Tables** on drayhq.com, from the sign-in plugin: `oauthClient`,
  `oauthResource`, `oauthClientResource`, `oauthRefreshToken`,
  `oauthAccessToken`, `oauthConsent`, `oauthClientAssertion`, and one for link
  codes, `deviceCode`. And one of ours, `connection_server`, the servers
  each connection reaches. The exact SQL is
  [2026-12-23-mcp.sql](../web/migrations/2026-12-23-mcp.sql), dev first.
- `mcp_sign_in`, already in production, is out of the code, and dropping it
  there is a question for later. `server`, `server_access` and `member` don't change.
- **Packages**: `@better-auth/oauth-provider` and `@better-auth/cimd`, and Better
  Auth from 1.7.27 to at least 1.7.31, which they ask for.
- **Keys**: permits and tickets are signed with the key drayhq.com already has
  (`jwks`). One new secret, `MCP_SERVICE_SECRET`, on both the site and the box,
  so only the service can ask for permits.
- **Settings**: `MCP_ORIGIN` on the site, `https://mcp.drayhq.com`. Without it
  the site is no sign-in server at all and none of the tables are made, so
  merging this changes nothing; the migration is run with it set. A server
  learns the address with its ticket, so it needs no setting of its own.
- **A box and a DNS record** for `mcp.drayhq.com`, with its own certificate.
- **Text**: the privacy page, the *MCP Servers* page and the page about a missing
  server.

### Order

1. Sign-in on drayhq.com, against a local Postgres. The three things to prove
   come first.
2. The server's link and permit check, and the service, all on one machine.
   Tested with Claude Code and Codex, two servers, one going offline, and
   someone dropped from an org mid-call.
3. [Going live](#going-live), a yes for each step.

### Going live

In this order. Every step up to 8 can be done days ahead: nothing is on until
the site is told the address. Prices read 2026-12-23.

| | What | Costs | Undone by |
|---|---|---|---|
| 1 | **What the box needs. Built**: the service gets its own certificate from Let's Encrypt, and [install.sh](../mcp/deploy/install.sh) sets it up on a plain Ubuntu. Tried on a stand-in box with a test CA ([box.sh](../mcp/test/box.sh)). | Nothing | Reverting it |
| 2 | **Merge #888. Done.** The site and docs deploy with it switched off. The site moves to Better Auth 1.7.31. | Nothing | Reverting the merge |
| 3 | **The tables**, on `Postgres-dev`, then production: [2026-12-23-mcp.sql](../web/migrations/2026-12-23-mcp.sql). **In both.** Nine new, none altered: `oauthClient`, `oauthResource`, `oauthClientResource`, `oauthRefreshToken`, `oauthAccessToken`, `oauthConsent`, `oauthClientAssertion`, `deviceCode`, `connection_server`. **Dev has them, 2026-12-23**, after [2026-12-23-jwks.sql](../web/migrations/2026-12-23-jwks.sql), which production doesn't need. Better Auth refuses every sign-in while a table it lists is missing, and it lists these only with `MCP_ORIGIN` set, so they go in before step 8 and step 2 needs none. | Nothing; a few rows for each assistant | The `drop table` in that file, after step 8 is undone. Every assistant is signed out, nothing else is lost |
| 4 | **The box. Up**: a VPS of its own in Virginia, 2 vCPU, 4 GB, with a real certificate, tested against dev alone. Loaded from outside it held 20,000 servers' lines and levelled off near 2,300 calls a second ([README](../mcp/README.md)); it stops at 40,000 lines. | From $4.54 a month | Cancelling it. Nothing on it needs keeping |
| 5 | **The DNS record. In**: `mcp.drayhq.com`, an A record to the box, in Cloudflare, DNS only. Proxied, Cloudflare could read what passes. TTL 300. | Nothing | Deleting it, gone within 5 minutes |
| 6 | **The service, and its secret. Running, from merged `main`**: install.sh, which makes `MCP_SERVICE_SECRET` on the box, in a root-only file. The same value goes in Vercel's Production settings. | Nothing | `systemctl disable --now dray-mcp`, and a new secret in both places. Without it the service is given no permits |
| 7 | **The privacy text and the two docs pages. Live**, as a small PR. Live before step 8, since the connect pages don't say that the service can read what passes. | Nothing | Reverting it, only after step 8 is undone |
| 8 | **The site, switched on. Done, 2026-12-23**: `MCP_ORIGIN=https://mcp.drayhq.com` in Vercel's Production settings beside the secret, and a redeploy, which must build again: the pages read it then. The Servers page's Access lists appear with it. From here anyone can sign an assistant in, but no released server answers one. | Nothing | Unsetting `MCP_ORIGIN` and redeploying. Every call is refused within a minute. **This is the off switch for all of it**; [the quick way](#undoing-it-in-one-step) is a rollback |
| 9 | **Real Claude, ChatGPT and Grok**, against a dev build's server. | Their own plans | Signing them out |
| 10 | **The releases**: a small PR turns `REMOTE_MCP` on in both places. The changelog line comes with the release itself, or the site shows it early. The docs name the release it ships in, 0.52.0 and `dray` 0.36.0, on *MCP Servers* and under *Other connections Dray makes* on Privacy: if another goes out first, move both. Beta first, then stable; the CLI, which carries `dray-serve`, then the app. | Nothing | A release with it off. An installed one can't be called back, so step 8's switch is the quick way |

### Switching it on, and what to check

**Before**: step 7's pages are live. Any production deploy after `MCP_ORIGIN` is
set switches the site on, so it goes in last.

1. The secret into `/etc/dray-mcp/mcp.env` and Vercel's Production settings, the
   same value. The file holds dev's until then. It must also say
   `DRAY_SITE=https://www.drayhq.com`, as it has since 2026-12-23: install.sh
   never changes a file that is there, so one left on dev would stay on dev.
2. On the box, check that address, then start it:
   `sudo grep -x DRAY_SITE=https://www.drayhq.com /etc/dray-mcp/mcp.env && sudo systemctl enable --now dray-mcp`. Until the site is on it
   can let nobody in.
3. `MCP_ORIGIN=https://mcp.drayhq.com` in Vercel's Production settings, then
   redeploy without the build cache. Note the deployment it replaces: that is
   the undo.

**The site**, first, since a missing table stops every sign-in there:

- In a private window, sign in at drayhq.com with GitHub, then with Google. Sign
  in to the Dray app. A browser signed in from before is still signed in. *Any of
  these failing: undo at once.*
- Your org's Servers page has **Access** on each server, with you ticked. Your
  account page has **Assistants**, saying *No assistants connected*.
- `/connect/code` asks for a code. From a shell:

```bash
S=https://www.drayhq.com M=https://mcp.drayhq.com
code() { curl -s -m 20 -o /dev/null -w "%{http_code}  want $1\n" "${@:2}"; }
code "200, the site signs assistants in" $S/.well-known/oauth-authorization-server/api/auth
code "200, its public keys"              $S/api/auth/jwks
code "200, the docs"                     $S/docs/reference/dray-mcp
curl -s $S/api/mcp/device --data-urlencode "client_name=Switch check" | grep -o '"user_code":"[^"]*"'   # a code
```

**The service**:

```bash
code "200, up, on its own certificate" $M/health
code "401, no token"                   -X POST $M -d '{}'
code "401, a token nobody has"         -X POST $M -H 'authorization: Bearer dma_x' -d '{}'
curl -s $M | grep "$S/api/mcp/device"                                                 # the real site
curl -s $M/.well-known/oauth-protected-resource | grep -o "$S/api/auth"               # the same
ssh <box> sudo journalctl -u dray-mcp -n 20 --no-pager
```

The third is the one that matters: **503 there means the two secrets differ, or
the site is still off**. The service can't tell anyone apart until it says 401.

**One dev build's server**, since no released one answers:

1. Start `pnpm tauri dev` from `main` after the switch, or restart it: one already
   running may not look again for an hour. Sign in from the top of Settings, or
   link it under Settings → Servers → ⋯ → Move to. Its log says `line to the MCP
   service up`, and Settings → Servers has **Assistants on** your address. It is a
   server of its own, with the same name as the released app's on that Mac: rename
   it on the site's Servers page, and unlink it there when done.
2. In Claude Code on Haiku, say "Run `curl -s https://mcp.drayhq.com` and
   follow what it prints to connect yourself." The page shows the code it shows.
   Pick **Only selected servers** and that one.
3. In a new session of it: list machines (that server is online, and no other is
   there), list projects, start a session that says hello, wait for it. It shows
   in the dev app's sidebar.
4. Untick your name under that server's **Access** on the site: within a minute
   it can't list anything. Tick it again.
5. Sign it out under **Assistants**: its next call after 10 seconds is refused,
   and a wait it had running ends by then.
6. Then Claude, ChatGPT and Grok themselves, which is step 9.

### Undoing it in one step

**Vercel → the project → Instant Rollback, to the deployment the switch
replaced.** That one was built with `MCP_ORIGIN` unset and keeps its own settings,
so the site is as it was within seconds: sign-in needs no new table, `/connect`
and `/api/mcp` are 404, and the service lets nobody in within a minute. The tables,
the box and the docs can stay.

Check: `code "404" $S/api/auth/jwks` and a sign-in in a private window.

After a rollback Vercel stops putting new pushes live. So before the next deploy,
unset `MCP_ORIGIN`, redeploy, and promote that one, which turns it back on.

If only the service is at fault, `sudo systemctl disable --now dray-mcp` on the
box stops every assistant and leaves the site alone.

**Versions, site → service → servers → app.** Each is safe beside an older one
of the next:

- The site without `MCP_ORIGIN` answers 404, so a newer server just asks again
  within the hour. That is also how long a server already running can take to
  join after step 8; restarting it joins at once.
- A server from before this never dials. It shows on the allow page, and a call
  to it says it is offline.
- The app reads its list through its own server, which ships inside it, so
  those two can't be apart.
- Later, a new tool goes to the service first. A server too old for it says so.

## The protocol

**Streamable HTTP at its plainest**: every POST answered with one JSON body, no
`Mcp-Session-Id`, no SSE stream (a GET after one, and DELETE, answer 405, which
the spec allows). Nothing here is pushed, and a stateless service survives a
restart mid-conversation.

**Both of the protocol's eras are answered** ([protocol.rs](../mcp/src/protocol.rs)).
`2026-07-28` dropped the `initialize` handshake: each request names its version
and capabilities in `_meta` and repeats the version, method and tool in
headers, which must match the body (`-32020`). `server/discover`, `resultType`,
`ttlMs` and a 404 for an unknown method are its too. A client that opens with
`initialize` is served `2025-11-25`, `2025-06-18` or `2025-03-26` as before.
The request's own `_meta` says which it is, so nothing is remembered between
calls.

**A browser's `Origin` is checked** (403): the service's own address, loopback,
or an assistant's site. Most clients are servers and send none.

### Two addresses

`https://mcp.drayhq.com` is the one to show. `https://mcp.drayhq.com/mcp` came
first, is in a released app and changelog, and works for good (#2449).

**Each names itself**, in its guide, its 401 and its metadata, because a client
refuses metadata naming another address than the one it was given. The root's is
`/.well-known/oauth-protected-resource`, the other's has `/mcp` after it.

**On the site they are one resource**, stored as `/mcp`. Clients write the root
with and without a slash, so `nameResource`
([mcp-oauth.ts](../web/src/lib/mcp-oauth.ts)) reads both as `/mcp` before the
sign-in plugin sees them. Every token looks as it always did: nothing to migrate,
and a connection carries on if its owner changes one address for the other.

**The service goes live before the site.** The site shows the root, which an older
service answers 404. The other way round nothing breaks: `/mcp` still names
`/mcp`, and nobody has been shown the root yet.

**Sign-in is OAuth because it is what all three take.** Grok Bot's connectors
are OAuth only. Claude and ChatGPT take it by CIMD, a client naming itself by
its own document, then DCR, registering. A token in the URL is forbidden by the
spec and can't be revoked per client. Claude looks for the sign-in only on a
401 with `WWW-Authenticate`.

## Connecting by asking for it

"Run `curl -s https://mcp.drayhq.com` and follow what it prints to connect
yourself" is all a user has to say. **A plain GET answers it**: plain text for a
model ([guide.rs](../mcp/src/guide.rs)), the shell steps first and then how the
apps without a shell sign in.

**The sentence says `curl` because opening the page fails.** Claude Code's
`WebFetch` hands its model a summary: given the guide that way, small agents
lost the commands and guessed or gave up. So a page reader, told by its `Accept`
(`text/html`, `text/markdown`), gets a short page naming the `curl` command
alone. Asked only to "open" the address, an agent still tends to stop and ask
before running what a web page says, which is right of it.

**An agent with a shell and no browser signs in by link and code** (RFC 8628).
It asks the site for a code, shows its user the link, and asks again until they
have pressed Allow. One way for Claude Code, Codex and whatever takes a header,
since none of them can finish a browser sign-in from inside a run: `claude -p`
can't at all, and `codex mcp login` waits at a terminal for a pasted address.
What it gets is one token rather than a pair, since it lives in a line of the
agent's own config, which nothing would refresh. **The code is shown on both
sides**, with the advice to close the page if it isn't the one your assistant
shows: that is the defence a device flow has against a link sent by someone
else.

**The app's Copy prompt names the docs page**, not these steps, so they can
change without an app release.

## Tools

Following sessions and bots and answering their cards is
[tools.rs](src-tauri/src/mcp/tools.rs); the CLI's own verbs are
[commands.rs](src-tauri/src/mcp/commands.rs), each building the request `dray`
would send. Verbs of one kind share a tool, and reads never share one with
changes: a read-only grant sees the first and a client may run those unasked.

| `dray` | Tools |
|---|---|
| `session` | `list_sessions`, `start_session`, `send_message`, `stop_session`, `update_session` (rename, model, set-aside, attach, detach), `settle_session` |
| *(no verb)* | `list_projects`, `read_session`, `wait_for_session`, `answer_card`, `read_bot`, `wait_for_bot` |
| `issue` | `link_issues` |
| `bot` | `list_bots`, `send_to_bot`, `change_bot`, `bot_memory`, `list_routines`, `change_routine`, `list_library`, `change_library` |
| `draft` | `list_drafts`, `change_draft` |
| `ask ls` | `open_questions` in `read_session` |
| `machine` | `list_machines`, `change_machine`, and `machine` on every other tool |
| `sandbox` | `read_sandboxes`, `change_sandboxes` |
| `plugin` | `list_plugins`, `change_plugin` |
| `browser`, `terminal`, `share` | `use_browser`, `use_terminal`, `share_port` |
| `transcription` | `dictation_models` |
| `secret ls` | `list_secrets`: names alone, full access alone |

**Left out:**

- **Hands out a secret**: `secret path`, and the GitHub tokens the server gives
  its own agents.
- **Would put a secret in a chat**: `sandbox connect` (an API key), `sandbox
  signin code`, a base's environment values, `machine add` with a token.
  `secret request` and `cancel` too: the card and its answer are the agent's in
  that session, which asks for itself.
- **Decides who gets in**: `server pair`, `server tunnel`, `login`, `logout`,
  `machine share`. An assistant could invite another, or
  widen or cut its own way in.
- **Runs the server itself**: `server install`, `start`, `run`, `stop`,
  `status`, `update`. It could only stop the thing answering it.
- **An agent speaking in its own chat**: `ask`, `session need`, `react`,
  `merge-card`, `issue-card`, `message`, `video add`, `image add`, `bot send
  --ask`. An assistant has no chat here; `wait_for_bot` brings a bot's answer.
- **`--permission-mode bypassPermissions`**: a session that never asks would
  take the user's say away before any card exists.
- **About the terminal it runs in**: `skill`, `completion`.

`orchestration::for_assistants` names every request let through one by one, so
a new one is refused until someone has asked what it hands out. **Full access
is still a shell**: `use_terminal`, or any agent it starts, can do what the user
can on that machine. The list keeps secrets out of the ordinary path; it is no
wall against an assistant that means harm.

- **A card is the user's to answer.** The assistant shows it, waits, and passes
  the reply on. Told in four places, since a model skims: the server's
  instructions (inside the first 512 characters, all ChatGPT may show), the
  tool's description, `ask_your_user` on every card, and `user_said`, a required
  argument for the user's own words, refused blank. `answer_card` is marked
  destructive, so a client that confirms such calls confirms this one. A model
  can still invent the words; the client's own prompt is what it can't.
- **Everything goes the socket's own path** (`orchestration::answer_assistant`),
  so a session started from a chat gets its worktree, its defaults, its title
  and its sidebar row exactly as `dray session new` gives them.
- **A task needs no project** (`no_project`, #1853): it runs in a scratch
  folder, and reads back with `project: null`. `base` starts one on another
  session's work or a branch.
- **A screenshot comes back as a picture**, up to 4 MB: a path on this machine
  is no use to an assistant elsewhere.
- **`open_questions` is what an agent asked in its chat** with `dray ask` and
  still waits to hear (#1937), beside `open_cards`, which block a turn. A
  message answers one, closing it by `question_id`. `needs` is the line a bot wrote on a task that waits on
  the user.
- **`list_sessions` leaves out bots' chats and routine runs**, which sit in a
  bot's folder: `list_bots` has them, with each bot's role and open tasks.
- **A read-only grant is never shown a tool it cannot call**, and is refused
  one it names anyway, by the service and again by the server. Access is chosen
  on the allow page and kept for the connection's life.
- **`wait_for_session` returns within 50s**, under the ~100s at which edges and
  clients drop a silent request — T3 Code splits its waits at the same mark.
  `timed_out: true` says to call again.
- **Status carries the open cards**, read off the hub's `Live`, since a session
  blocked on a permission card is otherwise invisible to a client nothing can
  push to. A card goes back by option id, or by question text → answer, the
  shapes the app's own card sends.
- **A read hands back the turn, not the log**: the latest prompt, the main
  thread's text since (the last 6000 characters), a tool count and the turn's
  outcome. Subagent text is left out, being no answer of the session's.
- **A tool's failure is a result with `isError`**, so the model reads it and
  tries again; only a malformed call or an unknown tool is a protocol error.
- **A bot is read as its chat** (#944), named by name or id. Its chat is an
  ordinary session in its folder, so `read_bot` and `wait_for_bot` are
  `read_session` and `wait_for_session` on the chat's newest session. The
  latest message into the chat may be a task's report rather than the user's,
  since every task turn reports back.
- **A bot's cards are its tree's**: its chat's and every task's under it, at
  any depth, each naming the session `answer_card` takes. Its tasks run hidden
  and `list_sessions` never shows them, so this is the only way an assistant
  learns one is blocked; a task's card also ends `wait_for_bot`, as the app's
  crew column surfaces it.
- **`send_to_bot` is `dray bot send` with no sender**, so it lands as the
  user's own message, unsigned, and starts the bot's chat where it has none.

## Not built

- **Finer scopes**: a connection has full access or reads, nothing between.
- **Push.** No SSE stream, no notifications: a client polls with `wait`.
- **Per-project grants.** Servers are picked, projects aren't.
- **Dray Cloud machines.** They are linked to no org, so no assistant reaches
  one. A bot's task on one is still followed through its bot.
- **Telling agents an assistant wrote to them.** Its messages land as the
  user's own.

## Before it goes out

- Everything under [Going live](#going-live), in that order.
- **The switch** is `REMOTE_MCP`, in [dray-proto](../../crates/dray-proto/src/lib.rs)
  and [assistants.ts](src/lib/assistants.ts), on or off in both together.

## Sources

Read 2026-12-22 unless they are older posts.

- Vercel WebSockets, closed at the function's limit (read 2026-12-23): https://vercel.com/docs/functions/websockets
- Better Auth OAuth provider (read 2026-12-23): https://www.better-auth.com/docs/plugins/oauth-provider
- MCP transport: https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http
- MCP versions: https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning
- MCP authorization: https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization
- Claude connector auth: https://claude.com/docs/connectors/building/authentication
- Claude custom connector link: https://claude.com/docs/connectors/custom/add-unlisted
- Claude Code MCP: https://code.claude.com/docs/en/mcp
- Codex MCP: https://learn.chatgpt.com/docs/extend/mcp
- Device authorization grant: https://www.rfc-editor.org/rfc/rfc8628
- Grok connectors: https://docs.grok.com/grok/connectors
- Grok Bot OAuth only: https://forum.cursor.com/t/grok-bot-custom-mcp-oauth-fails-before-sign-in-redirect-uri-not-allowed/171877
- ChatGPT auth: https://developers.openai.com/plugins/build/auth
- T3 Code remote: https://github.com/pingdotgg/t3code/blob/main/docs/internals/remote.md
- T3 Code `/mcp` setup: https://github.com/pingdotgg/t3code/discussions/22125
