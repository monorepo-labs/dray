import type { Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them; a release
/// that ships them empties this for the next. Pictures are drawn in code
/// ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx)), white whatever
/// the theme, and captured at 2560×1440 straight into
/// apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  {
    version: "0.54.0",
    item: {
      title: "Feed: everything that needs you, in one place",
      body: "",
      media: [
        {
          kind: "image",
          url: new URL("../../../web/public/changelog/feed.png", import.meta.url).href,
          alt: "A bot's post, Dark mode is ready, with a picture, liked",
        },
      ],
      highlight: { apps: ["desktop"], action: { label: "Turn it on", target: "settings/labs" } },
    },
  },
];

/// What less-memory.png draws, its words and its bars both read off these:
/// 0.52 and 0.53.0 side by side on one Mac, ten tasks running. Change one, then
/// capture `?art=less-memory` again.
export const BEFORE_AND_NOW = [
  { label: "Memory", unit: "MB", before: 785, now: 157 },
  { label: "Open remote task", unit: "ms", before: 226, now: 91 },
  { label: "Open app", unit: "s", before: 1.06, now: 0.5 },
  { label: "Open long task", unit: "ms", before: 169, now: 92 },
];
