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
          alt: "Memory, Switch task and Open app, each a long grey bar before and a short blue one now",
        },
      ],
      highlight: { apps: ["desktop"], action: null },
    },
  },
];

/// What less-memory.png draws, its words and its bars both read off these:
/// memory in MB, times in ms. Change one, then capture `?art=less-memory` again.
export const BEFORE_AND_NOW = {
  memory: { label: "Memory", unit: "MB", before: 1900, now: 282 },
  switchTask: { label: "Switch task", unit: "ms", before: 162, now: 82 },
  // Stand-ins until the timing lands.
  openApp: { label: "Open app", unit: "ms", before: 1200, now: 500 },
} as const;
