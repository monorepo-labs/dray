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
    "Import your existing sessions into Dray",
    "Import sessions from Claude Code, Codex, pi, omp, OpenCode, Grok and fx, and carry on any of them here.",
    site("import-sessions"),
    "Claude Code, Codex, pi, omp, OpenCode, Grok and fx, flowing into Dray",
    { label: "Open Import settings", target: "settings/import" },
  ),
  card(
    "Keep your API keys in an encrypted vault",
    "Save the keys your agents ask for, encrypted on the machine you pick, and use them from your others.",
    site("vault-key"),
    "OPENAI_API_KEY, its value hidden as dots, a blue lock beside it",
    { label: "Open Vault settings", target: "settings/secrets" },
  ),
  // omp gets its own card: 0.50.0's ACP card shipped telling readers to add
  // omp as a command, and this release makes that step unnecessary.
  card(
    "omp is built in",
    "Pick it like any agent, with its models, plans and questions. No command to add.",
    site("omp-logo"),
    "omp's logo, a π in its pink-to-cyan gradient",
    { label: "Open Agents settings", target: "settings/accounts" },
  ),
];
