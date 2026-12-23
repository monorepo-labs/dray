# Remote MCP — a chat front door to every Dray server

monorepo-labs/dray#858. Every Dray server — the Mac's background server, a
Linux `dray-serve` — answers the Model Context Protocol at `/mcp`, so Grok Bot,
Claude or ChatGPT, or an agent in a terminal somewhere else, can do what the
`dray` command does: start, message, follow and stop sessions, pass on the
user's answers to their cards, and work with bots, routines, drafts, browsers
and other machines. The apps stay the place to watch and steer; MCP is for
firing work off and checking on it.

**MCP sits on top of the server, never in place of it.** Something on the
machine still spawns the agents and owns `~/.dray`; MCP only replaces the
client.

## One address for everyone

**Decided and approved 2026-12-23.** Everyone connects to
`https://mcp.drayhq.com/mcp` and signs in to their Dray account. That one
connection reaches any of their servers, or only the ones they pick. It replaces an address per
server, which is what the rest of this file, from *Where it is reached* on,
describes and what the branch holds today. The screens are being redrawn in
Mirror and are not covered here.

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

- Answers MCP at `/mcp`, both protocol eras, and the connect guide at the same
  address.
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
| Assistant signed out on the account page | It reaches nothing from then on. |
| Account deleted | All of its assistants are signed out. |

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
  so no trail of use builds up.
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

### 6. What stays, changes and goes

Nothing here has shipped, so nobody has to be moved over.

| | What |
|---|---|
| **Stays on the server** | All the tools and what they do, what is left out and why, the rules for cards, the request allow list. |
| **Moves to the service** | The MCP protocol code, the connect guide and its one-sentence prompt. The tool list becomes a shared crate, so both sides read one copy. |
| **Moves to drayhq.com** | Assistant sign-in, client documents, registration, link and code, the list of connected assistants and signing one out. |
| **Changes** | A server checks a signed permit in place of asking the site on each call. Read only covers every server, not one. The held docs are rewritten for one address. |
| **Goes** | `/mcp` and `/oauth/*` on each server, loopback included, where agents have `dray`. `mcp.json`. Pairing codes, `dray server assistant`, and the assistant list per server. Turning Remote access on to connect, and the refusal on Tailscale. The relay limits work under *Before it goes out*. |

Pairing codes go because link and code does their job: the agent shows a link,
the person approves it on any device, and access is theirs from the start.

### 7. What it needs

Each of these waits for a yes.

- **Tables** on drayhq.com, from the sign-in plugin: `oauthClient`,
  `oauthResource`, `oauthClientResource`, `oauthRefreshToken`,
  `oauthAccessToken`, `oauthConsent`, `oauthClientAssertion`, and one for link
  codes, `deviceCode`. And one of ours, `connection_server`, the servers
  each connection reaches. The exact migration is shown before it runs, dev first.
- `mcp_sign_in`, already in production, is left unused, and dropping it is a
  question for later. `server`, `server_access` and `member` don't change.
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
- **Text**, all written and held ([MCP-HELD.md](MCP-HELD.md)): the privacy
  page, the assistants page and the page about a missing server.

### Order

1. Sign-in on drayhq.com, against a local Postgres. The three things to prove
   come first.
2. The server's link and permit check, and the service, all on one machine.
   Tested with Claude Code and Codex, two servers, one going offline, and
   someone dropped from an org mid-call.
3. Going out, in this order, each with a yes:
   1. The tables, on dev and then on production.
   2. The box, its certificate and the DNS record.
   3. **The privacy page's text.** The connect pages don't say that Dray's
      service can read what passes, so nobody may connect before this is live.
   4. The two docs pages, which the connect pages link to.
   5. The site's deploy, with `MCP_ORIGIN` and `MCP_SERVICE_SECRET` set. From
      here a sign-in works.
4. Real Claude, ChatGPT and Grok, which only reach a public address, against a
   dev build's server. Then `REMOTE_MCP`, and a release.

## Where it is reached

**On the serve listener, beside `/file` and `/upload`** ([serve.rs](src-tauri/src/serve.rs)
routes by request line, [mcp.rs](src-tauri/src/mcp/mcp.rs) takes `/mcp`,
`/oauth/*` and `/.well-known/oauth-*`). So it is at Remote access's public
address, which is the only way in that counts: the MCP client lives in xAI's,
Anthropic's or OpenAI's cloud, never on the phone, and Grok's docs say outright
that the server "must be reachable over the public internet".

**That address is the relay's, and only the relay's.** Dray's relay passes the
TLS through to this process unread, so a cloud reaches `/mcp` there like any
page. Remote access over Tailscale (#1713) can't be used: its address answers
only on the reader's own tailnet. Asking for a pairing code there is refused
with that sentence rather than switched, since a new address signs out every
paired phone. On a Mac `/mcp` is also on the local listener, so Claude Code on the same machine can use
`http://127.0.0.1:<port>/mcp`.

**Cloud machines are not covered.** They are linked to no org, so nobody can
sign in to one. A bot's task on one is still followed through its bot.

**One connector reaches the user's other machines**, with full access: a tool
takes `machine`, and a session id this server lacks is looked for on the
others, as `dray` does. A start goes the CLI's way (`OnMachine`), which also
makes sandboxes; everything else runs as the same tool over there (`mcp_tool`
on the serve wire, under the token this machine holds). A read-only grant reads
the machine it signed in to and no other.

**Streamable HTTP at its plainest**: every POST answered with one JSON body, no
`Mcp-Session-Id`, no SSE stream (a GET after one, and DELETE, answer 405, which
the spec allows). Nothing here is pushed, and a stateless server survives a restart
mid-conversation. Connections are not kept alive, so an idle client holds no
task in the listener's set.

**Both of the protocol's eras are answered** ([protocol.rs](src-tauri/src/mcp/protocol.rs)).
`2026-07-28` dropped the `initialize` handshake: each request names its version
and capabilities in `_meta` and repeats the version, method and tool in
headers, which must match the body (`-32020`). `server/discover`, `resultType`,
`ttlMs` and a 404 for an unknown method are its too. A client that opens with
`initialize` is served `2025-11-25`, `2025-06-18` or `2025-03-26` as before.
The request's own `_meta` says which it is, so nothing is remembered between
calls.

**A browser's `Origin` is checked** (403): this server's own address, loopback,
or an assistant's site. Its own comes off Remote access, never off `Host`,
which a rebinding page controls. Most clients are servers and send none.

**The origin is read off each request's `Host`**, never stored. Behind Remote
access the tunnel ends TLS in this process and passes the public `Host`
through, and OAuth's `resource` must equal the URL the reader pasted. Loopback
hosts read as `http`, everything else as `https`.

## Connecting by asking for it

"Run `curl -s <url>` and follow what it prints to connect yourself" is all a
user has to say. **`GET /mcp` answers it**: plain text for a model
([guide.rs](src-tauri/src/mcp/guide.rs)), the shell steps first and then how the
apps without one sign in, and a 401 on `/mcp` points there. Claude takes a
prefilled link; ChatGPT and Grok take the URL in their settings.

**The sentence says `curl` because opening the page fails.** Claude Code's
`WebFetch` hands its model a summary: given the guide that way, small agents
lost the commands and guessed or gave up. So a page reader, told by its `Accept`
(`text/html`, `text/markdown`), gets a short page naming the `curl` command
alone. Asked only to "open" the address, an agent still tends to stop and ask
before running what a web page says, which is right of it. With the `curl`
sentence, five Haiku agents of five did their part unaided. The answer to an ask
for a code says the next step too, in `next`.

**An agent with a shell and no browser signs in by link and code** (RFC 8628,
[device.rs](src-tauri/src/mcp/device.rs)). `POST /oauth/device_authorization`
answers a link and a code to show its user, who opens the link on whatever they
have, checks the code and signs in as anyone else does; the agent asks
`/oauth/token` until they have. Sent with a pairing code, the first ask is
settled at once and no browser is needed at all. One way for Claude Code, Codex
and whatever takes a header, since none of them can finish a browser sign-in
from inside a run: `claude -p` can't at all, and `codex mcp login` waits at a
terminal for a pasted address.

- **What it gets is one token, not a pair**: it lives in a line of the agent's
  own config, which nothing would refresh. Kept as a hash in `mcp.json`, good
  for 30 days after its last use, checked with the site on every call like any
  other, listed and signed out like any other.
- **The code is shown on both pages**, the server's and drayhq.com's, with the
  advice to close the page if it isn't the one your assistant shows. That is
  the defence a device flow has against a link sent by someone else.
- **A sign-in finishes only in the browser that began it.** Continue sets a
  cookie, hashed off the flow's nonce, and `/oauth/dray` wants it back. Without
  it a drayhq.com link sent to someone on the allow list would connect the
  sender's assistant as them. `__Host-`, so no other machine under the relay's
  domain can plant one.
- Twenty asks a minute, ten minutes a code, 250 waiting.

## Auth: OAuth, signed in at drayhq.com or with a pairing code

What each client can send decided this:

| Client | Auth it takes |
|---|---|
| Grok Bot | OAuth. Cursor staff: "Connectors in Grok Bot authenticate only via OAuth." |
| Claude (web, desktop, mobile, Claude Code) | OAuth (CIMD, then DCR), static headers, or none. |
| ChatGPT | OAuth (CIMD, then DCR) or none. A tool without `readOnlyHint` asks for confirmation. |

OAuth is the one all three take. A token in the URL works through "no auth",
but Claude's docs and the MCP spec both forbid tokens in URLs, and it cannot
be revoked per client. **The serve token is never accepted on `/mcp`**: an
assistant's cloud must not hold the key to every other door.

**T3 Code ships the same shape** — OAuth whose sign-in page asks for a pairing
code — and [auth.rs](src-tauri/src/mcp/auth.rs) copies it:

- **Discovery**: `/.well-known/oauth-protected-resource[/mcp]` names this
  origin as its own authorization server; a `/mcp` call with no good token
  answers `401` with `WWW-Authenticate: Bearer resource_metadata=…` — Claude
  ignores the header on anything but a 401.
- **A client names itself by its own document** (CIMD,
  [client_doc.rs](src-tauri/src/mcp/client_doc.rs)): its `client_id` is an
  `https` URL this server fetches. Claude and ChatGPT prefer it, and the spec
  has deprecated DCR for it. Whoever reaches the page picks the URL, so the
  fetch goes to public addresses on 443 alone, checked on the very addresses
  the connection uses, follows no redirect, and is bounded in size, time and
  rate. The page names the host beside the name, `Claude (claude.ai)`, since
  the name is only what the document's author typed.
- **Open DCR stays for the rest**, Grok Bot first. Every client is public
  (`none` at the token endpoint) and held to S256 PKCE. **A client is kept a
  month unused and half a year after its last sign-in**, since ChatGPT
  registers once per connector and reuses that id: forgetting it after a day
  left a connector that could only be deleted and added again. Open to anyone
  who reaches the address, so what it stores is bounded: ten redirects of 2KB
  a client, a hundred clients never signed in (the oldest make room), twenty
  registrations a minute.
- **Every answer carries `iss`** (RFC 9207), errors too. ChatGPT gives a server
  that sends it one fixed redirect for all its connectors.
- **Redirects accepted**: `https:`, loopback `http:` matched on any port (RFC
  8252; Claude Code's port changes per run), and an app's own scheme —
  Grok Bot registers `cursor://anysphere.cursor-mcp/oauth/callback`, and
  servers refusing it refuse its whole registration.
- **`/oauth/authorize` is a page asking for the code.** An unknown client or
  unregistered redirect is answered on the page, never redirected to. The page
  names the client and where it sends you back, may not be framed, and carries
  no CSP `form-action`: Chrome applies it to the redirect after the post, and
  `*` does not cover `cursor://` or a loopback port.
- **A pairing code is a person's, and so is what it connects.** Made in an app,
  it is the account signed in there; made with `dray server assistant add`, the
  account signed in on that machine, else whoever linked the server
  (`server.linkedBy`). The site must allow that person when the code is made,
  when it is used, and on every call after, so taking them out of the org ends
  what their code connected like any other sign-in. A signed-out app is
  refused a code. Handed to someone else, it connects them as its maker.
- **Codes**: 8 characters from an alphabet with no 0/O/1/I/L/U, shown
  `ABCD-EFGH`, read case- and dash-blind. Good once, for 10 minutes. Ten wrong
  codes throw every outstanding code away.
- **Tokens**: access tokens last an hour and live in memory alone, so a
  restart costs a client one refresh, which every client does on a 401.
  Refresh tokens rotate on every use and roll 30 days forward, so an assistant
  in use never signs out. What is stored is hashes.
- **Someone who lost access loses the grant** at the next call or refresh, not
  just the answer: restoring them must not revive a grant no list showed.
- **Grants** — client, name, whose, access, created, last used — are kept in
  `<home>/mcp.json`, `0600`. One process owns a home, so a process mutex is the
  only lock. An unreadable file reads as empty: every assistant signs in again,
  which beats `/mcp` failing outright.

## Signing in through drayhq.com

#874 stage 3, [account.rs](src-tauri/src/mcp/account.rs). The server keeps
its own OAuth; drayhq.com only answers "who is this, and may they".

- **Linked servers only.** An unlinked server's sign-in page says how to
  link, a code is refused there too, and `/mcp` answers 401 for every grant.
  The pairing code stays as a fallback under **Use a
  pairing code** (a `<details>`, since the page runs no script).
- **The server pushes the flow before the browser goes.** Continue posts the
  return address (`<origin>/oauth/dray`), a nonce, the client's name and its
  redirect host to `/api/mcp/sign-in` under the server's link credential,
  and gets back `/connect/<id>`. The site never takes a return address from
  the browser, which is what keeps an assertion for this server from being
  sent anywhere else. **Nor does the server take it from `Host`**: the return
  address is Remote access's own, or loopback on the port this listener is
  really on, and anything else is refused. A spoofed `Host` would send the
  assertion to an attacker who replays it here and reads the code off the
  302. Continue is held to ten a minute, and the site keeps fifty waiting a
  server, dropping the oldest, so a flood can't lock anyone out.
- **`/connect/<id>`** signs the reader in with Google, checks
  `server_access` joined to `member`, and shows Allow with Full or Read only.
  Anyone else sees one sentence naming neither server nor org, and **Use
  another account**. Cancel sends `error=access_denied` back, which the
  server hands on to the assistant.
- **The assertion is an Ed25519 JWT** from Better Auth's `jwt` plugin, keys in
  the site's `jwks` table: `aud` the server's row id, `nonce` the pushed flow's,
  `access`, `sub` the user, two minutes' life. The server checks it against
  `<site>/api/auth/jwks` with `aws-lc-rs`, refetching on an unknown `kid` at most
  every 30s, and pins `EdDSA`. `iss` is not read: the key came from the site
  this server is linked to.
- **Every `/mcp` call asks again** (`/api/mcp/access`), so removal from the
  allow list or the org cuts an assistant off at once. Answers are cached 10s,
  keyed by the link credential as well as the user, so none outlives a relink;
  an unreachable site leans on the last yes for 10 minutes, then answers 503,
  not 401, since a sign-in would need the site too. A refresh asks the same
  question.
- **A grant remembers the account** (`user` in `mcp.json`, its email on
  `AssistantSummary`). One with none, from before codes had an owner, admits
  nobody.

## Making a code

- **Settings → Servers**: each connected row's `⋯` → **Connect an
  assistant…**, This Mac included. The dialog asks that row's server
  (`mcp_pair`), so a code for a Linux box is minted on that box. The row lists
  its assistants with **Sign out** (`mcp_assistants`, `mcp_revoke`, refreshed
  on `mcp_assistants_changed`).
- **`dray server assistant add [--read-only] | ls | revoke <id>`** on a
  headless box, over the socket (protocol v15). Not `dray server pair`, which
  already prints the phone's QR.
- **Asking for a code turns Remote access on** and waits for its address, up
  to 150s: a first start provisions a certificate.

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
- **Decides who gets in**: `server pair`, `server assistant`, `server tunnel`,
  `login`, `logout`, `machine share`. An assistant could invite another, or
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
  one it names anyway. Access is chosen when the code is made and carried by
  the grant for its life.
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

- **A `scope` vocabulary**: access is the sign-in's or the pairing's, not a
  scope.
- **Push.** No SSE stream, no notifications: a client polls with `wait`.
- **Per-project grants**, or per-machine ones.
- **Telling agents an assistant wrote to them.** Its messages land as the
  user's own.

## Before it goes out

- **The relay's limits are one visitor address's across every server**: 64
  streams at once, 2 new a second after 60
  ([limits.rs](../relay/src/limits.rs)). An assistant's cloud calls from
  addresses its users share, a call is a connection, and a `wait` holds one for 50s,
  so 64 waits at once from one address would lock out the rest. `Proven` doesn't
  help: it needs a stream over 60s, and only lifts a server's own limits. What
  it takes: a list of the assistants' published ranges (OpenAI's is
  https://openai.com/chatgpt-connectors-oauth.json, Anthropic's
  https://platform.claude.com/docs/en/api/ip-addresses) held to limits per address **and server**, with a far higher
  total. It ships with a relay deploy.
- **drayhq.com's database needs `jwks` and `mcp_sign_in`** before the site
  deploys. Production had both on 2026-12-22. `Postgres-dev` is unchecked: run
  `pnpm db:migrate` there first.
- **The new screens are undesigned**: the link-and-code pages reuse the sign-in
  page's own styles, and the Connect dialog still speaks of connectors alone.
- **The switch and the held text** are in [MCP-HELD.md](MCP-HELD.md).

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
