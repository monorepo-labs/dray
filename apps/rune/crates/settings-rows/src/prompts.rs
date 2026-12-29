//! Every prompt a Copy button in the app hands the reader's own AI. Each says
//! what to do and names the docs page to follow, never the steps themselves,
//! so a change to the steps ships with the docs rather than waiting on an app release.

macro_rules! docs {
    ($lead:literal, $page:literal, $end:literal) => {
        concat!($lead, "https://www.drayhq.com/docs", $page, $end)
    };
}

pub const SANDBOX_PLUGIN: &str = docs!(
    "Make a Dray sandbox plugin for <my sandbox provider> and add it to Dray. Follow the guide at ",
    "/plugins/sandboxes",
    "."
);

pub const LIST_PLUGIN: &str = docs!(
    "Make a Dray plugin for <my sandbox provider> and list it in the Dray marketplace. Follow the guide at ",
    "/plugins/list-your-plugin",
    "."
);

pub const LIST_TRACKER: &str = docs!(
    "Make a Dray plugin for <my issue tracker> and list it in the Dray marketplace. Follow the guide at ",
    "/plugins/list-your-plugin",
    "."
);

pub const TAILSCALE: &str = docs!(
    "Set up Tailscale on this machine so the Dray server on it can be reached over my tailnet. Follow the guide at ",
    "/reference/remote-access#set-it-up-with-an-agent",
    "."
);

pub const CONNECT_ASSISTANT: &str = docs!(
    "Connect yourself to my Dray servers over MCP. Follow the guide at ",
    "/reference/dray-mcp#ask-an-agent-to-connect-itself",
    "."
);

/// All of them, for the test that holds them to the rule above.
pub const ALL: [&str; 5] = [SANDBOX_PLUGIN, LIST_PLUGIN, LIST_TRACKER, TAILSCALE, CONNECT_ASSISTANT];

/// Why a server isn't there to pick for an assistant, and how to add one.
pub const SERVERS_FOR_ASSISTANTS_URL: &str = docs!("", "/reference/missing-server", "");

#[cfg(test)]
mod tests {
    use super::*;

    /// `/Follow the guide at https:\/\/www\.drayhq\.com\/docs\/[a-z-/]+(#[a-z-]+)?\.$/`
    fn ends_at_a_docs_page(prompt: &str) -> bool {
        let Some((_, rest)) = prompt.split_once("Follow the guide at https://www.drayhq.com/docs/") else {
            return false;
        };
        let Some(link) = rest.strip_suffix('.') else {
            return false;
        };
        let (page, anchor) = link.split_once('#').unwrap_or((link, "a"));
        let word = |s: &str, more: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || more.contains(c));
        word(page, "-/") && word(anchor, "-")
    }

    #[test]
    fn each_says_what_to_do_and_points_at_a_docs_page_with_no_steps_of_its_own() {
        for prompt in ALL {
            assert!(ends_at_a_docs_page(prompt), "{prompt}");
            assert!(!prompt.contains('\n'), "{prompt}");
            assert!(prompt.split(". ").count() <= 2, "{prompt}");
        }
    }

    /// Copied into the reader's clipboard, so held to React's words, not only to the rule.
    #[test]
    fn they_are_the_react_apps_own_words() {
        let source = include_str!("../../../../desktop/src/lib/copyPrompts.ts");
        let theirs = source.replace("${DOCS}", "https://www.drayhq.com/docs");
        for ours in ALL.into_iter().chain([SERVERS_FOR_ASSISTANTS_URL]) {
            assert!(theirs.contains(&format!("`{ours}`")), "{ours}");
        }
    }
}
