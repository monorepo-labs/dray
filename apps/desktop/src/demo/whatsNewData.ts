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
      title: "Run tasks in your own Boat sandboxes",
      body: "Connect Boat once in Settings, and each task gets a sandbox of its own.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/boat-menu-white.png",
          alt: "The composer's machine menu with Boat picked, over a focused input and a New task button",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: { label: "Open Sandboxes settings", target: "settings/sandboxes" } },
    },
  },
  // Prompt suggestions, Claude Code only, still being built: must merge
  // before this release, or this card comes out.
  {
    version: "next",
    item: {
      title: "Claude Code suggests your next prompt",
      body: "It waits in the empty composer after each turn. Press Tab to use it. Can be turned off from Settings.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/prompt-suggestion-white.png",
          alt: "Claude Code's reply, and under it the empty composer holding Open a pull request in grey, with Tab to take it",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: null },
    },
  },
];
