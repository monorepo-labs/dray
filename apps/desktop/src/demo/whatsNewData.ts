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
  // Needs `REMOTE_MCP` on in the release (MCP-HELD.md): off, no server answers
  // an assistant and Settings has nothing about them.
  card(
    "Use Dray from any agent with its MCP",
    "Add https://mcp.drayhq.com/mcp to Claude, ChatGPT, Grok Bot or any agent that takes MCP servers, and start tasks, check on them and pass on your answers from there.",
    site("mcp-address"),
    "Claude, ChatGPT and Grok Bot, side by side on one address: mcp.drayhq.com/mcp",
    { label: "Open Servers settings", target: "settings/servers" },
  ),
  // Needs #2395 in the release, and both plugins listed in the marketplace.
  card(
    "Bring in Jira, Trello or your own issue tracker",
    "Add Jira or Trello as a plugin, or build one for the tracker you use, and work from its issues in Dray.",
    site("trackers"),
    "Jira, Trello and an empty slot named Custom",
    { label: "Open Integrations settings", target: "settings/integrations" },
  ),
];
