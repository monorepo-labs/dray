import type { ChangelogItem, Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them. Pictures
/// are drawn in code ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx))
/// and captured at 2560×1440, white for What's New's white cards; for the
/// release itself they move to apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  // Bring your own Boat (#1863): sandboxes on the reader's own Boat account,
  // connected in Settings › Sandboxes.
  {
    version: "next",
    item: {
      title: "Run each task in its own sandbox, on your own Boat account",
      body: "Connect Boat in Settings and sign your agents in once. Each project gets a base, and each task a sandbox of its own: pick Boat in the composer, or for a project's bot tasks.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/boat-path-white.png",
          alt: "Boat connected, Claude, Codex and GitHub signed in, a project base, and a sandbox for each of three tasks",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: { label: "Open Sandboxes settings", target: "settings/sandboxes" } },
    },
  },
  // Status labels in a bot's Tasks tab (#1889).
  {
    version: "next",
    item: {
      title: "A bot's Tasks tab labels each group: Needs you, Ready to merge, Almost ready, Idle and Working",
      body: "See at a glance which tasks want you.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/tasks-labels-white.png",
          alt: "A bot's tasks in five labelled groups, Needs you first",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: null },
    },
  },
];
