import type { ChangelogItem, Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them. Pictures
/// are drawn in code ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx))
/// and captured at 2560×1440, white for What's New's white cards; for the
/// release itself they move to apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  // Google Antigravity (#1909): the seventh agent, in the picker for tasks
  // and bot chats, with its Gemini models and effort, and on Boat.
  {
    version: "next",
    item: {
      title: "Google Antigravity is now an agent in Dray",
      body: "Pick it for any task or bot, with its Gemini models and effort levels. It runs on Boat too.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/agy-logo-white.png",
          alt: "The Antigravity logo",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: null },
    },
  },
];
