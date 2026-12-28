import type { Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them; a release
/// that ships them empties this for the next. Pictures are drawn in code
/// ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx)), white whatever
/// the theme, and captured at 2560×1440 straight into
/// apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  {
    version: "0.53.0",
    item: {
      title: "Less memory, more speed (Rewritten in Rune)",
      body: "",
      media: [
        {
          kind: "image",
          url: new URL("../../../web/public/changelog/less-memory.png", import.meta.url).href,
          alt: "Memory, Open remote task, Open app and Open long task, before and now, with how many times less each takes",
        },
      ],
      highlight: { apps: ["desktop"], action: null },
    },
  },
];

/// What less-memory.png draws, its words and its bars both read off these:
/// today's app and 0.53.0 side by side on one Mac, ten tasks running. Change
/// one, then capture the picture again.
export const BEFORE_AND_NOW = {
  memory: { label: "Memory", unit: "MB", before: 785, now: 157 },
  remoteTask: { label: "Open remote task", unit: "ms", before: 226, now: 91 },
  openApp: { label: "Open app", unit: "s", before: 1.06, now: 0.5 },
  longTask: { label: "Open long task", unit: "ms", before: 169, now: 92 },
} as const;
