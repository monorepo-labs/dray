import type { ChangelogHighlight, Highlight } from "@/lib/changelog";

const card = (title: string, body: string, url: string, alt: string, action: ChangelogHighlight["action"] = null): Highlight => ({
  version: "next",
  item: {
    title,
    body,
    media: [{ kind: "image", url, alt }],
    highlight: { apps: ["desktop"], action },
  },
});

/// A picture in apps/web/public/changelog/, read from the checkout so the demo
/// draws it before the site deploys or offline; the release's feed gives it as
/// https://www.drayhq.com/changelog/<file>.png.
const site = (file: string) => new URL(`../../../web/public/changelog/${file}.png`, import.meta.url).href;

/// The next release's highlights, as CHANGELOG.md will carry them; a release
/// that ships them empties this for the next. Pictures are drawn in code
/// ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx)), white whatever
/// the theme, and captured at 2560×1440 straight into
/// apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  // Needs remote MCP switched on and its service up (MCP-HELD.md), or its
  // button opens a page with nothing about it.
  card(
    "Use Dray from Claude, ChatGPT, Grok or any agent",
    "Add one MCP address, https://mcp.drayhq.com/mcp, and start tasks, check on them and pass on your answers from there.",
    site("mcp-address"),
    "Claude, ChatGPT and Grok, side by side on one address: mcp.drayhq.com/mcp",
    { label: "Open Servers settings", target: "settings/servers" },
  ),
  // Needs #2395 in the release, and both plugins listed in the marketplace.
  card(
    "Bring your Jira and Trello issues into Dray",
    "Add them as plugins beside Linear, GitHub and GitLab, and make new issues in any of the five without leaving Dray.",
    site("trackers-join"),
    "Linear, GitHub and GitLab, with Jira and Trello in blue beside them",
    { label: "Open Integrations settings", target: "settings/integrations" },
  ),
  // No button: speed is no one place.
  card(
    "Dray stays quick with many projects and long chats",
    "In our test with 777 chats and five agents working, a chat opens in half a second, down from two.",
    site("speed-chats"),
    "777 chats as small grey bars, the one being opened in blue: 2s before, 0.5s now",
  ),
];
