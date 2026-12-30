import type { Highlight } from "@/lib/changelog";

/// The next release's highlights, as CHANGELOG.md will carry them; a release
/// that ships them empties this for the next. Pictures are drawn in code
/// ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx)), white whatever
/// the theme, and captured at 2560×1440 straight into
/// apps/web/public/changelog/. One of the app's own parts is a scene of its
/// snapshots instead, in apps/rune: `DRAY_UI_MODE=light ./snap browser
/// whats-new --scale 8`, and the same for `settings-spaces` and
/// `dictation-settings`.
export const NEXT_RELEASE: Highlight[] = [
  {
    version: "0.54.2",
    item: {
      title: "Chrome extensions in Dray's browser",
      body: "",
      media: [
        {
          kind: "image",
          url: new URL("../../../web/public/changelog/browser-extensions.png", import.meta.url).href,
          alt: "Three extensions, each switched on: uBlock Origin Lite, Bitwarden and Dark Reader",
        },
      ],
      highlight: { apps: ["desktop"], action: { label: "Add one", target: "settings/browser" } },
    },
  },
  {
    version: "0.54.2",
    item: {
      title: "Put your bots in spaces",
      body: "",
      media: [
        {
          kind: "image",
          url: new URL("../../../web/public/changelog/bot-spaces.png", import.meta.url).href,
          alt: "Two spaces, Work and Home, with three bots' faces in each",
        },
      ],
      highlight: { apps: ["desktop"], action: { label: "Open Spaces", target: "settings/spaces" } },
    },
  },
  {
    version: "0.54.2",
    item: {
      title: "TinyASR: 35 MB, fast dictation model in 75 languages by Telegram",
      body: "",
      media: [
        {
          kind: "image",
          url: new URL("../../../web/public/changelog/tinyasr.png", import.meta.url).href,
          alt: "The TinyASR model with its language menu open: English, Hindi, Spanish",
        },
      ],
      highlight: { apps: ["desktop"], action: { label: "Get it", target: "settings/transcription" } },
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
