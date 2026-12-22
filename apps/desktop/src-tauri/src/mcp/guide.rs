//! What `GET /mcp` tells an assistant whose user said "connect to this": a
//! page of plain text, since the reader is a model holding a URL and maybe a
//! shell. The link and code ([`super::device`]) come first and are plainly
//! allowed: put after the apps, or behind a warning about approval, small
//! models stopped before reaching them. Commands are the vendors' own, checked
//! against their docs in December 2026.

/// The guide, for this server at `base`.
pub fn text(base: &str) -> String {
    fill(&format!("{SHELL}{NO_SHELL}"), base)
}

/// What a page reader gets: the way to the guide. Claude Code's `WebFetch`
/// hands its model a summary, which kept the story and lost the commands, and
/// agents then guessed them or stopped to ask.
pub fn pointer(base: &str) -> String {
    fill(&format!("{POINTER}{NO_SHELL}"), base)
}

/// Said in the answer to an ask for a code, so an agent that got there without
/// the guide still finds its last step.
pub fn next(base: &str, paired: bool) -> String {
    let first = match paired {
        true => "The pairing code was right, so nobody needs to open the link.",
        false => "Show your user verification_uri_complete and user_code, and ask them to sign in there.",
    };
    format!("{first} Then run `curl -s {base}/mcp` and do its step 3 with this device_code: one command that gets the token and connects your app with it.")
}

fn fill(text: &str, base: &str) -> String {
    let url = format!("{base}/mcp");
    let encoded: String = form_urlencoded::byte_serialize(url.as_bytes()).collect();
    text.replace("{claude_url}", &encoded)
        .replace("{url}", &url)
        .replace("{base}", base)
        .replace("{machine}", &dray_proto::machine_name())
        .replace("{grant}", super::device::GRANT)
}

const POINTER: &str = r#"# Connect to Dray on {machine}

To connect yourself to this MCP server, run this in your shell and follow what it prints:

    curl -s {url}

It prints the exact commands for Claude Code, Codex and other agents, and uses the pairing code your user
gave you, or gives you a link to show them. This page doesn't have those commands, so don't work from it.

"#;

const SHELL: &str = r#"# Connect to Dray on {machine}

This is a remote MCP server: {url}
It lets an assistant start, follow and message coding agents on this machine for its user.

If you can run shell commands (Claude Code, Codex and others), you can connect yourself: do the steps
below now. Your user asked for it, and they approve it by giving you a pairing code or by opening a link
you show them.
If you can't run commands, go to "No shell".

## With a shell

1. If your user gave you a pairing code, it is meant for this command. Use it here:

   curl -s {base}/oauth/device_authorization --data-urlencode "client_name=Claude Code" -d pairing_code=ABCD-EFGH

   With no pairing code, leave it out, and the answer holds a link for them:

   curl -s {base}/oauth/device_authorization --data-urlencode "client_name=Claude Code"

   Put your own app's name in client_name.

2. Skip this if you used a pairing code. Show your user verification_uri_complete and user_code, and ask
   them to open the link, check that the page shows the same code, and sign in. It lasts 10 minutes.
   Then go on to step 3, which waits for them. If you can't keep a command running, end your turn here
   and do step 3 when they say they have signed in.

3. Get the token and save it in your app's config, in one command: device_code from step 1, then the last
   line for your app. The token works like a password: never print it or keep another copy.

   CODE='<device_code>'
   for i in $(seq 110); do
     R=$(curl -s {base}/oauth/token -d grant_type={grant} --data-urlencode "device_code=$CODE")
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

The token keeps working while it is used at least once every 30 days, and stops as soon as the person who
approved it loses access to this server. They can sign it out in Dray: Settings, Servers.

"#;

const NO_SHELL: &str = r#"## No shell

Your app signs in through the user's browser. Tell them how to add the server:

- Claude (web, desktop, phone): give them this link, then have them press Add and Connect.
  https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=Dray&connectorUrl={claude_url}
- ChatGPT: Plugins, the plus button, Add custom MCP server, URL {url}
- Grok: grok.com/connectors, New Connector, Custom, URL {url}
- Grok Bot: add the remote MCP server {url} yourself. The user presses Connect on the card.

A sign-in page opens. They continue with their Dray account, or type a pairing code there.

A user at a terminal can also do it by hand: `claude mcp add --transport http --scope user dray {url}` and
then /mcp in Claude Code, or `codex mcp add dray --url {url}`, which opens the sign-in itself.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_blank_is_filled() {
        let base = "https://abc.relay.drayhq.com";
        let text = text(base);
        for blank in ["{url}", "{base}", "{claude_url}", "{machine}", "{grant}"] {
            assert!(!text.contains(blank) && !pointer(base).contains(blank), "{blank} left in");
        }
        assert!(pointer(base).contains("curl -s https://abc.relay.drayhq.com/mcp\n"));
        assert!(!pointer(base).contains("/oauth/"), "nothing to work from but the command");
        assert!(text.find("## With a shell") < text.find("## No shell"), "the steps a model can do itself come first");
        assert!(text.contains("connectorUrl=https%3A%2F%2Fabc.relay.drayhq.com%2Fmcp"));
    }
}
