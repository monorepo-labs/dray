# Remote MCP, held back

Remote MCP ([MCP-PLAN.md](MCP-PLAN.md), #863) is off in release builds until
its one address, `mcp.drayhq.com`, is up. Dev builds keep all of it. This is
the list to undo; the order it goes out in is the plan's *Order*.

## The switch

Two lines, flipped together:

- `REMOTE_MCP` in [crates/dray-proto/src/lib.rs](../../crates/dray-proto/src/lib.rs):
  the server's line to the service, and until they are deleted its `/mcp`, `/oauth/*` and `/.well-known/oauth-*` routes, the
  `mcp_*` serve commands, the socket's assistant verbs, and
  `dray server assistant` in the CLI's help.
- `REMOTE_MCP` in [ServersSettings.tsx](src/components/settings/ServersSettings.tsx):
  Connect an assistant… and the assistant list under each server.

Set both to `true`, or delete them and the conditions they guard.

## Text to put back

The privacy text goes live before the switch, never after it: the connect
pages don't say what passes through Dray's service, so this page is the only
place that does.

**Privacy page**, `apps/docs/content/reference/privacy.mdx`. Move its date.

The first line under "In short" becomes:

```md
- Your prompts, code, transcripts and files stay on your own machines. The one exception is an [assistant you connect](#assistants), such as Claude or ChatGPT: what it sends and gets back passes through our service, which stores none of it.
```

A section after "Your Dray account":

```md
## Assistants

You can connect an AI assistant, such as Claude, ChatGPT or Grok, to your servers. This is off until you connect one.

What a connected assistant sends and gets back passes through Dray's service at mcp.drayhq.com. **That service can read it**: your requests, agents' replies, file names, the commands an agent asks to run, terminal output and screenshots. It has to read a request to know which of your servers it is for.

**It stores none of it.** Not what was asked or answered, and not which server or tool was used. It counts its own errors by kind, with nothing about you in the count.

Your account keeps the connection itself, until you sign the assistant out: its name, what it may do, which servers you chose, when you connected it, and when it was last used, to the hour. Sign it out on your account page.

The assistant's maker also sees everything you say to it and everything it reads, under its own privacy policy.

The Dray apps, your phone and share links don't go through this service. They use [Dray's relay](#other-connections-dray-makes), which can't read what passes.
```

A row in the table under "Your Dray account":

```md
| The assistants you connected: each one's name, access, servers, and when it was connected and last used (to the hour) | So you can see them, change them and sign them out. See [Assistants](#assistants). |
```

A bullet under "Other connections Dray makes":

```md
- **Dray's service for assistants** (`mcp.drayhq.com`), from every server linked to your account, whether or not you use an assistant. Without one connected, nothing but a heartbeat passes. See [Assistants](#assistants).
```

**Docs pages.** Move `apps/docs/held/reference/assistants.mdx` and
`missing-server.mdx` to `apps/docs/content/reference/`. They take sidebar
orders 2 and 3; give `remote-access.mdx` and the pages after it the next ones
up. The allow page and the no servers page link to
`/docs/reference/missing-server`, and so does the service.

**The `dray` skill and the CLI docs.** Nothing to restore: `dray server
assistant` goes with the per-server sign-in.

**Changelog.** No entry was written. Add one under the release that ships it.
