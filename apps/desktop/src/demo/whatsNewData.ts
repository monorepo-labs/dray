import type { ChangelogHighlight, Highlight } from "@/lib/changelog";

const card = (title: string, body: string, url: string, alt: string, action: ChangelogHighlight["action"] = null): Highlight => ({
  version: "next",
  item: {
    title,
    body,
    media: [{ kind: "image", url, alt }],
    highlight: { apps: ["desktop"], action },
  },
});

/// A picture in apps/web/public/changelog/, read from the checkout so the demo
/// draws it before the site deploys or offline; the release's feed gives it as
/// https://www.drayhq.com/changelog/<file>.png.
const site = (file: string) => new URL(`../../../web/public/changelog/${file}.png`, import.meta.url).href;

/// The next release's highlights, as CHANGELOG.md will carry them; a release
/// that ships them empties this for the next. Pictures are drawn in code
/// ([whatsNewIllustrations.tsx](whatsNewIllustrations.tsx)), white whatever
/// the theme, and captured at 2560×1440 straight into
/// apps/web/public/changelog/.
export const NEXT_RELEASE: Highlight[] = [
  card(
    "Bring your past sessions into Dray",
    "Import sessions from Claude Code, Codex, pi, omp, OpenCode, Grok and fx, and carry on any of them here.",
    site("import-sessions"),
    "Claude Code, Codex, pi, omp, OpenCode, Grok and fx, flowing into Dray",
    { label: "Open Import settings", target: "settings/import" },
  ),
  card(
    "Your keys, encrypted in a vault",
    "When an agent asks for a key, save it encrypted on the machine you pick, and find it in Settings later.",
    site("vault-save"),
    "STRIPE_KEY, its value hidden, saved encrypted to This Mac over devbox and studio",
    { label: "Open Vault settings", target: "settings/secrets" },
  ),
  // omp gets its own card: 0.50.0's ACP card shipped telling readers to add
  // omp as a command, and this release makes that step unnecessary.
  card(
    "omp is built in, on sandboxes and Cloud too",
    "Pick it like any agent, with its models, plans and questions. No command to add.",
    site("omp-built-in"),
    "omp's mark in blue, beside This Mac, Sandboxes and Cloud",
    { label: "Open Agents settings", target: "settings/accounts" },
  ),
];
