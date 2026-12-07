import type { ChangelogItem, Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them. Pictures
/// are drawn in code ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx))
/// and captured at 2560×1440, white for What's New's white cards; for the
/// release itself they move to apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  // Cloud for bots (#1864): one shared Cloud machine per reader on the $12
  // Bots plan, picked in New bot's server picker or moved to from Edit bot.
  {
    version: "next",
    item: {
      title: "Run your bots on Dray Cloud, so they stay available when your computer is off",
      body: "Pick Cloud when you create or edit a bot. $12 a month.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/cloud-path-white.png",
          alt: "A phone reaching two bots, Developer and CTO, on Dray Cloud while the computer is off",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: { label: "Open Cloud settings", target: "settings/cloud" } },
    },
  },
  // Warm starts (#1870), idle repaint (#1871) and a leaner appended prompt
  // (#1869). Each number is its PR's own measurement: Claude Code on haiku
  // in a sandbox, idle CPU on a Mac, a new thread's "hi" on Opus 5.5 high.
  {
    version: "next",
    item: {
      title: "Faster and lighter: new tasks answer sooner, and Dray uses less CPU and fewer tokens",
      body: "A new task in your project starts on an agent Dray warms up while you type: Claude Code's first word comes in 1.3s, down from 2.6s. Idle CPU drops from 11.8% to 4.9%, and a new thread spends fewer tokens.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/faster-lighter-white.png",
          alt: "First word 2.6s to 1.3s, idle CPU 11.8% to 4.9%, tokens to answer hi 36.2K to 19.4K",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: null },
    },
  },
  // Grouped secret cards (#1818).
  {
    version: "next",
    item: {
      title: "Agents ask for several secrets in one card",
      body: "Paste each value in its own row and share them all at once. Each still lands in its own file.",
      media: [
        {
          kind: "image",
          url: "/demo/whats-new/secrets-card-white.png",
          alt: "One secret card with three named rows and a single Share button",
        },
      ] satisfies ChangelogItem["media"],
      highlight: { apps: ["desktop"], action: null },
    },
  },
];
