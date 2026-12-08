/// The comparison pages by slug and name, in hub order. Kept apart from
/// `vs.ts` so the site-wide footer, a client component, links them without
/// shipping every page's table data; `vs.ts` fails the build if they drift.
export const VS_PAGES = [
  { slug: "t3-code", name: "T3 Code" },
  { slug: "conductor", name: "Conductor" },
  { slug: "orca", name: "Orca" },
  { slug: "herdr", name: "Herdr" },
  { slug: "capy", name: "Capy" },
] as const;
