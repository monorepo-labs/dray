import capy from "./vs/capy.json";
import conductor from "./vs/conductor.json";
import dray from "./vs/dray.json";
import herdr from "./vs/herdr.json";
import orca from "./vs/orca.json";
import t3 from "./vs/t3-code.json";
import { SITE } from "./links";
import { VS_PAGES } from "./vs-pages";

/// One table cell. `value` is yes/partial/no, free text, or null for "we
/// couldn't verify it", which the page draws as Not documented and never guesses.
/// `label` is the few words drawn beside a mark; `detail`, `source` and `note`
/// are the research behind it, kept for whoever checks the cell next.
export type Cell = {
  value: string | null;
  label: string | null;
  detail: string | null;
  source: string | null;
  note: string | null;
};

/// Homepage drawings a "Where Dray is different" card can borrow.
export type Art = "devices" | "machines" | "bot" | "merge" | "waiting" | "agents";

export type Pricing = { title?: string; amount: string; line: string; notes: string[] };

export type Competitor = {
  slug: string;
  name: string;
  website: string;
  repo: string | null;
  /// Where `public/vs/logos/<slug>.svg` came from.
  logo_source: string;
  /// Tile and mark colours for its logo square, read off its own app icon.
  brand: { tile: string; mark: string; source: string };
  checked_on: string;
  identity: string;
  one_line: string;
  best_for: string;
  /// The grey line under the headline.
  tagline: string;
  /// The hub card's line.
  blurb: string;
  differences: { title: string; art: Art }[];
  strengths: { title: string; line: string }[];
  pricing: Pricing & { title: string };
  faq: { q: string; a: string }[];
  rows: Record<string, Cell>;
  sources: string[];
};

export const DRAY = dray as { name: string; pricing: Pricing; rows: Record<string, Cell> };

/// Hub order. Every slug here gets a page, a hub card and a sitemap entry.
export const COMPETITORS = [t3, conductor, orca, herdr, capy] as Competitor[];

if (COMPETITORS.some((c, i) => c.slug !== VS_PAGES[i]?.slug || c.name !== VS_PAGES[i]?.name) || COMPETITORS.length !== VS_PAGES.length) {
  throw new Error("src/lib/vs-pages.ts is out of step with the comparison data in src/lib/vs/");
}

/// Google's breadcrumb trail for a page under Compare: Home, Compare, then the
/// page itself when it is a comparison. `<` escaped as in `faqSchema`.
export function breadcrumbSchema(other?: Competitor): string {
  const trail = [
    { name: "Dray", url: SITE },
    { name: "Compare", url: `${SITE}/vs` },
    ...(other ? [{ name: `Dray vs ${other.name}`, url: `${SITE}/vs/${other.slug}` }] : []),
  ];
  return JSON.stringify({
    "@context": "https://schema.org",
    "@type": "BreadcrumbList",
    itemListElement: trail.map((t, i) => ({ "@type": "ListItem", position: i + 1, name: t.name, item: t.url })),
  }).replace(/</g, "\\u003c");
}

/// The hub's list of comparison pages, in hub order.
export function hubSchema(): string {
  return JSON.stringify({
    "@context": "https://schema.org",
    "@type": "ItemList",
    itemListElement: COMPETITORS.map((c, i) => ({ "@type": "ListItem", position: i + 1, name: `Dray vs ${c.name}`, url: `${SITE}/vs/${c.slug}` })),
  }).replace(/</g, "\\u003c");
}

export function competitor(slug: string): Competitor | undefined {
  return COMPETITORS.find((c) => c.slug === slug);
}

/// The table's rows, in groups, from parameters.md. `managed_cloud` is
/// researched in every file but held off the page: Dray's honest answer is
/// Dray Cloud, which the site does not promote yet.
export const GROUPS: { title: string; rows: [key: string, label: string][] }[] = [
  {
    title: "Autonomy and orchestration",
    rows: [
      ["orchestrator", "Bot / orchestrator layer"],
      ["agent_control", "CLI or API for agents"],
      ["mcp_server", "Run it from other agents over MCP"],
      ["parallel_worktrees", "Parallel tasks in git worktrees"],
      ["keeps_running", "Keeps working when you close the app"],
      ["built_in_browser", "Browser agents can use"],
    ],
  },
  {
    title: "Where agents run",
    rows: [
      ["remote_machines", "Your other machines"],
      ["sandbox", "Sandbox integration"],
    ],
  },
  {
    title: "Follow-up",
    rows: [
      ["github_prs", "GitHub pull requests"],
      ["issue_trackers", "Issue trackers"],
    ],
  },
  {
    title: "Agents",
    rows: [
      ["agent_harnesses", "Agents it runs"],
      ["own_subscription", "Uses your own subscription"],
    ],
  },
  {
    title: "Basics",
    rows: [
      ["gui", "GUI"],
      ["good_ui", "Good UI"],
      ["open_source", "Open source"],
      ["price", "Price"],
      ["account_required", "Account required"],
      ["platforms", "Platforms"],
    ],
  },
];

/// "7 December 2026", from an ISO date, in UTC so the server and the reader agree.
export function longDate(iso: string): string {
  return new Date(`${iso}T00:00:00Z`).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}
