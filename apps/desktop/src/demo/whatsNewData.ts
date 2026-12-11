import type { ChangelogHighlight, Highlight } from "@/lib/changelog";

const card = (title: string, body: string, art: string, alt: string, action: ChangelogHighlight["action"] = null): Highlight => ({
  version: "next",
  item: {
    title,
    body,
    media: [{ kind: "image", url: `/demo/whats-new/${art}-white.png`, alt }],
    highlight: { apps: ["desktop"], action },
  },
});

const SANDBOXES = { label: "Open Sandboxes settings", target: "settings/sandboxes" };

/// The next release's highlights, as CHANGELOG.md will carry them. Pictures
/// are drawn in code ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx))
/// and captured at 2560×1440, white for What's New's white cards; for the
/// release itself they move to apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  // Bot faces (#2035).
  card(
    "Your bots have new faces",
    "Pick from ten shapes and twelve colours, and see at a glance when a bot is working.",
    "bot-faces",
    "Four bots, Developer, Designer, CTO and Marketer, each a different shape and colour, Developer working",
  ),
  // Terminal tabs (#1989).
  card(
    "A terminal in every task",
    "Open one beside the chat, and your agent can use it too.",
    "terminal-tab",
    "Terminal picked beside Chat and Diff, a dev server running in it",
  ),
  // Instabox, Agent37 and E2B beside Boat (#1994).
  card(
    "Use your own Instabox, Agent37 or E2B",
    "Connect your account, and tasks run in its sandboxes, as they do on Boat.",
    "sandbox-accounts",
    "Boat, Instabox, Agent37 and E2B listed, Instabox picked",
    SANDBOXES,
  ),
  // Bases that detect, build and fix themselves (#2018).
  card(
    "Sandbox bases set themselves up",
    "Dray finds what your project needs, builds the base, and fixes what fails.",
    "base-build",
    "A project's base, its build steps done, Auto fix among them",
    SANDBOXES,
  ),
  // GitLab through glab (#2025, #2031).
  card(
    "Dray works with GitLab",
    "Your GitLab issues and merge requests, with merge requests on the Pull requests page.",
    "gitlab-requests",
    "GitLab, with its merge requests and issues side by side",
  ),
];
