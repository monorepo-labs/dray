# Remote MCP, held back

Remote MCP ([MCP-PLAN.md](MCP-PLAN.md), #863) is off in release builds until
its one address, `mcp.drayhq.com`, is up. Dev builds keep all of it. This is
the list to undo; the order it goes out in is the plan's *Going live*.

## The switch

Two lines, flipped together:

- `REMOTE_MCP` in [crates/dray-proto/src/lib.rs](../../crates/dray-proto/src/lib.rs):
  a server's line to the service, and the `mcp_*` serve commands.
- `REMOTE_MCP` in [assistants.ts](src/lib/assistants.ts): the assistants in
  Settings → Servers, and the dialog that connects one.

Set both to `true`, or delete them and the conditions they guard.

## What is already out

The privacy text and the two docs pages, *MCP Servers* and *Add a server for your
assistants*, went live before the site's switch, since the connect pages don't
say what passes through Dray's service.

**The app links to both pages**: Copy prompt to
`/docs/reference/assistants#ask-an-agent-to-connect-itself`, and "Don't see a
server?" to `/docs/reference/missing-server`.

**The docs name the release this ships in**, 0.52.0 and `dray` 0.36.0, on *MCP
Servers* and under *Other connections Dray makes* on Privacy. If another
release goes out first, move both.

**Changelog.** No entry was written. Add one under the release that ships it.
