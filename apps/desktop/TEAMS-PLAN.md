# Teams, v1

monorepo-labs/dray#1742. A plan, not built yet.

**Everything on a team server is visible to its members, as it is today to any device connected to it.** v1 adds three things:

1. **Invites** by email with a role (admin or member), accepted after sign-in.
2. **Per-person access** to the team's servers, revocable per person, with no pairing code.
3. **Who did what.** Tasks, messages and actions record which member did them, and the apps show it with avatars.

**Session data stays end-to-end** between a member's app and the server, as with the relay. drayhq.com holds membership and nothing else.

## Dropped from v1

- Private and team visibility for bots and tasks.
- Share with team / Make private on a task.
- Filtering events, `live_state`, `/file` and pushes per member.
- Sandboxing agents per member, or an OS user per member.
- `owner`/`visibility` fields on bots and drafts. Drafts and bots are the server's, as today.

## 1. Invites (site only)

- **Members page:** an invite form (email, role), pending invites with Resend and Cancel, a role menu and Remove for owners and admins, Leave for everyone else. The last owner can't leave.
- **`/invite/[id]`:** the team and who invited you, sign in, then Accept or Decline. Built on Better Auth's `inviteMember`, `acceptInvitation` and `rejectInvitation`, and its existing `invitation` table.
- **Only the invited address can accept,** and the page names both addresses when they differ.
- **Email can't be sent in production yet** (#1298), so the form also shows the invite link to copy and send by hand.
- **Any org can invite,** the personal one included. Linking a server to a team is its own step.
- **Admin is a site role:** invites, members, servers. On a server, an admin is a member.

## 2. Per-person access

**Finding a server.** A linked server already asks `GET /api/link/server` once a minute. That request will carry its relay address too, kept on `server.address` (the one schema change, waiting on a yes). A new route, `GET /api/app/servers`, answers a signed-in app every server in its teams: `{id, name, org, address, owner}`, never a token. A member gets every server in the team.

**Getting in.**

1. The app asks `POST /api/app/servers/<id>/pass`. The site checks membership and answers an Ed25519-signed pass: `{aud: serverId, sub: userId, name, image, exp: +5 min, jti}`. The key is derived from `BETTER_AUTH_SECRET`, so a deploy needs no new secret, and its public half rides the server's minute check.
2. The app connects to the server's address. TLS still ends in the server. The hello carries `"pass"` in place of `"token"`.
3. The server checks the signature, `aud`, `exp`, the unseen `jti`, and its own member list. It answers a **device key**, kept hashed in `<home>/members.json`. Every reconnect after sends that key, so a reconnect never needs the site.

`ring`, already a server dependency, verifies Ed25519, and Node signs it natively. No new package on either side.

**Revoking, per person.** `GET /api/link/server` also answers the team's members. Someone gone from that list loses their device keys, and their sockets close within the minute. That covers removal from the team and the server being unlinked. The server's Settings → Servers row lists members' devices, each with Remove, for a revoke that needs no site.

**The server's own owner** keeps the serve token and the pairing code, which mean owner as today. The Settings row warns never to hand them to a teammate.

**What a member may not do.** Each connection carries a caller: Owner or Member. These commands stay owner-only, deny by default:

- settings, agent logins, the secrets vault
- installs, updates and restarts
- Remote access, org link, MCP pairing
- `forward`, `via`, `/upload`
- reading files outside a session's own folder

Members also can't:

- attach or clone projects. They work in the owner's projects.
- send to a teammate's task. They can read it.
- edit or delete a team bot, its memory or its routines, unless they made it or are an admin.

**New members.** Each teammate's device shows on the owner's Settings → Servers, under the server, with Remove. The server also emits `team_member_joined` the first time a member connects; no app draws it as a notice yet.

## 3. Who did what

- **The index records who started a task.** It gets a `createdBy` user id. An agent's task records the member whose prompt the agent was answering. `None` is the server's owner, so everything existing today reads as theirs.
- **Messages record their author.** `user_message` gets `author: {id, name}`, logged. The prompt the agent reads ends in `[from Sam]`, sent and never logged, as the device tag is.
- **Acts on a task record who did them.** Stop, settle, merge, rename, delete and answering a card record the caller. That lands on the logged event where one exists, and in a bot's act notes ("Sam settled it" where it says "the user" today).
- **Avatars come from the server's member list.** A new `team_members` command answers `{id, name, image}`, and events carry ids alone.
- **Pushes about a task** go to the devices of whoever started it or sent to it, with text as today.

## 4. What each app shows

- **Desktop:** Settings → Account lists your teams and pending invites, with Accept. Settings → Servers lists team servers under their team, with their owner and no token. "Share this Mac with a team" runs the org-link flow with an org picker. On a team server, a teammate's task row and its messages carry their avatar, and your own look as today. A teammate's task is read-only.
- **iOS and Android:** Sign in to Dray (`ASWebAuthenticationSession` or a Custom Tab, back to `dray://auth/callback`, then `/api/app/token` with PKCE). After that the same team servers and avatars. The hand-written wire types gain `createdBy` and `author`, and Dray Island with them.
- **Site:** Members (above), `/invite/[id]`, and on Servers each row's owner and whether teammates can reach it.

## 5. Schema

| Table | Change | Status |
|---|---|---|
| `server` | add `address text null` | **Waits on a yes.** Nothing that needs it gets built before. |

Invites use Better Auth's `invitation` table, which `db:migrate` already made with the org tables. Confirm it in production first (`select count(*) from invitation`). Passes, device keys and the phone's sign-in need no tables.

## 6. Known limits

- **A member's turns run on the server owner's agent logins and `gh`.** That spends the owner's subscription, and PRs and commits come out under the owner's name. It is the same as any connected device today.
- **A member is trusted with the machine.** Agents run as the server's OS user, so a member's agent can read anything on it, the owner's credentials and secrets vault included. Owner-only commands stop the app from doing that, not an agent.
- **The site can sign a pass for anyone,** which is the trust any login provider holds. The owner's list of teammates' devices is what shows it.
- **Revocation takes up to a minute** through the site. Remove on the server is immediate.
- **A team server needs Remote access on.** The site's Servers page and the server's Settings row say so when it is off.
- **A server too old for passes refuses the hello.** The app shows "Ask <owner> to update this server".

## Order of work

1. Site: invites, Members page, `/invite/[id]`. No schema change, so it can start now.
2. Server: passes, device keys, the member list, owner-only commands, `createdBy`/`author`/act records.
3. Desktop, then iOS and Android.
4. `server.address` and `/api/app/servers`, once approved. Until then, a member's app can be tested against a server added by address.
