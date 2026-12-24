//! What a GET of either address tells an assistant whose user said "connect to
//! this": a page of plain text, since the reader is a model holding a URL and
//! maybe a shell. The link and code come first and are plainly allowed: put
//! after the apps, or behind a warning about approval, small models stopped
//! before reaching them. Commands are the vendors' own, checked against their
//! docs in December 2026.

/// The guide. `url` is the address it was read at, `site` is drayhq.com.
pub fn text(url: &str, site: &str) -> String {
    fill(&format!("{SHELL}{NO_SHELL}"), url, site)
}

/// What a page reader gets: the way to the guide. Claude Code's `WebFetch`
/// hands its model a summary, which kept the story and lost the commands, and
/// agents then guessed them or stopped to ask.
pub fn pointer(url: &str, site: &str) -> String {
    fill(&format!("{POINTER}{NO_SHELL}"), url, site)
}

fn fill(text: &str, url: &str, site: &str) -> String {
    let encoded: String = form_urlencoded::byte_serialize(url.as_bytes()).collect();
    text.replace("{claude_url}", &encoded).replace("{url}", url).replace("{site}", site)
}

const POINTER: &str = r#"# Connect to Dray

To connect yourself to this MCP server, run this in your shell and follow what it prints:

    curl -s {url}

It prints the exact commands for Claude Code, Codex and other agents, and gives you a link to show your
user. This page doesn't have those commands, so don't work from it.

"#;

const SHELL: &str = r#"# Connect to Dray

This is a remote MCP server: {url}
It lets an assistant start, follow and message coding agents on its user's own computers.

If you can run shell commands (Claude Code, Codex and others), you can connect yourself: do the steps
below now. Your user asked for it, and they approve it by opening a link you show them.
If you can't run commands, go to "No shell".

## With a shell

1. Ask for a link. Put your own app's name in client_name:

   curl -s {site}/api/mcp/device --data-urlencode "client_name=Claude Code"

2. Show your user verification_uri_complete and user_code, and ask them to open the link, check that the
   page shows the same code, and allow you. It lasts 10 minutes.
   Then go on to step 3, which waits for them. If you can't keep a command running, end your turn here
   and do step 3 when they say they have allowed it.

3. Get the token and save it in your app's config, in one command: device_code from step 1, then the last
   line for your app. The token works like a password: never print it or keep another copy.

   CODE='<device_code>'
   for i in $(seq 110); do
     R=$(curl -s {site}/api/mcp/device/token --data-urlencode "device_code=$CODE")
     case "$R" in *access_token*) break;; *authorization_pending*|*slow_down*) sleep 5;; *) echo "$R"; break;; esac
   done
   TOKEN=$(printf %s "$R" | sed -n 's/.*"access_token":"\([^"]*\)".*/\1/p')
   [ -n "$TOKEN" ] || echo "Not connected."

   Claude Code:
   [ -n "$TOKEN" ] && { claude mcp remove --scope user dray; claude mcp add --transport http --scope user dray {url} --header "Authorization: Bearer $TOKEN"; } >/dev/null 2>&1 && echo Connected. || echo "Not saved."

   Codex:
   [ -n "$TOKEN" ] && printf '\n[mcp_servers.dray]\nurl = "%s"\nhttp_headers = { Authorization = "Bearer %s" }\n' '{url}' "$TOKEN" >> ~/.codex/config.toml && echo Connected.

   Any other app that takes a header: add a remote MCP server with URL {url} and the header
   `Authorization: Bearer <token>`.

4. Tell your user it is connected, and that the tools show up in a new session of your app.

The token keeps working while it is used at least once every 30 days. Your user can sign it out, or change
which of their servers it reaches, on their account page at {site}.

"#;

const NO_SHELL: &str = r#"## No shell

Your app signs in through the user's browser. Tell them how to add the server:

- Claude (web, desktop, phone): give them this link, then have them press Add and Connect.
  https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=Dray&connectorUrl={claude_url}
- ChatGPT: Plugins, the plus button, Add custom MCP server, URL {url}
- Grok: grok.com/connectors, New Connector, Custom, URL {url}
- Grok Bot: add the remote MCP server {url} yourself. The user presses Connect on the card.

A page opens where they sign in to their Dray account and press Allow.

A user at a terminal can also do it by hand: `claude mcp add --transport http --scope user dray {url}` and
then /mcp in Claude Code, or `codex mcp add dray --url {url}`, which opens the sign-in itself.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_left_to_fill_in() {
        for (url, encoded) in [("https://mcp.example", "https%3A%2F%2Fmcp.example"), ("https://mcp.example/mcp", "https%3A%2F%2Fmcp.example%2Fmcp")] {
            for text in [text(url, "https://site.example"), pointer(url, "https://site.example")] {
                assert!(!text.contains("{url}") && !text.contains("{site}") && !text.contains("{claude_url}"), "{text}");
                assert!(text.contains(&format!("curl -s {url}\n")) || text.contains(&format!("This is a remote MCP server: {url}\n")));
                assert!(text.contains(&format!("connectorUrl={encoded}\n")));
            }
        }
    }
}
