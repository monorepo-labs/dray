# dray-mcp

`mcp.drayhq.com`: one MCP address for every Dray server a person has. The
design, and what it can and can't see, is *One address for everyone* in
[MCP-PLAN.md](../desktop/MCP-PLAN.md).

An assistant posts to `/mcp` with a token from drayhq.com. The service asks
the site which servers that token reaches ([site.rs](src/site.rs)), picks the
one a call is about or asks them all for a list ([router.rs](src/router.rs)),
and passes it down the line each server dialled in on
([lines.rs](src/lines.rs)). What crosses that line is `crates/dray-mcp`, which
the server is built with too.

**Nothing that passes may be written down**: no file, no database, no log line
about a call. Errors are counted by kind alone ([health.rs](src/health.rs)).

| Setting | |
|---|---|
| `MCP_ORIGIN` | This service's own address, as the site has it. |
| `DRAY_SITE` | The site, `https://www.drayhq.com`. |
| `MCP_SERVICE_SECRET` | Shared with the site, so only this may ask for permits. |
| `DRAY_MCP_LISTEN` | Where to listen, `127.0.0.1:48080` when unset. |

It speaks plain HTTP. Its certificate, its box and its deploy aren't built
yet.

## On one machine

Run the site with `MCP_ORIGIN=http://127.0.0.1:48080` and a
`MCP_SERVICE_SECRET` on a scratch database, this with the same two and
`DRAY_SITE=http://localhost:3000`, and a debug `dray-serve` with
`DRAY_ACCOUNT_URL=http://localhost:3000`, linked with `dray login`. `cargo
test` here needs none of that.
