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
/// release itself they move to apps/web/public/changelog/. A sixth, the new
/// bot faces, joins once that PR merges.
export const NEXT_RELEASE: Highlight[] = [
  // Terminal tabs (#1989).
  card(
    "A terminal in every task",
    "Open one beside the chat, and your agent can use it too.",
    "terminal-tab",
    "A task's tabs with Terminal open beside its chat and Diff, a dev server running in it",
  ),
  // Instabox, Agent37 and E2B beside Boat (#1994).
  card(
    "Use your own Instabox, Agent37 or E2B",
    "Connect your account, and tasks run in its sandboxes, as they do on Boat.",
    "sandbox-accounts",
    "Settings › Sandboxes listing Boat, Instabox, Agent37 and E2B, Instabox connected",
    SANDBOXES,
  ),
  // Bases that detect, build and fix themselves (#2018).
  card(
    "Sandbox bases set themselves up",
    "Dray finds what your project needs, builds the base, and fixes what fails.",
    "base-build",
    "A base building step by step, Auto fix done and the base being saved",
    SANDBOXES,
  ),
  // GitLab through glab (#2025, #2031).
  card(
    "Dray works with GitLab",
    "Your GitLab issues and merge requests, with merge requests on the Pull requests page.",
    "gitlab-requests",
    "The Pull requests page on a GitLab project, three open merge requests",
  ),
  // Subtasks (#2005).
  card(
    "See a task's subtasks",
    "Tasks another task starts show under it as its subtasks.",
    "subtasks-card",
    "A task's Subtasks card, one subtask working and two waiting",
  ),
];
