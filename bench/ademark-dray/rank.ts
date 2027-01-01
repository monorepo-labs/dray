// Medians of Dray's rows, then Dray's rank in each of ADEMark's 12 headline tests by the site's own rule
// (site/src/data/results.ts `ranked`, site/src/components/Results.astro `cell` and `tally`), against ADEMark v2's
// published numbers (ademark/results.json, CC BY 4.0, from site/src/data/results.json @ 1623569).
//   bun rank.ts [a5-variant]      a5-variant: total (default) or app
import { readFileSync, writeFileSync } from "node:fs";

const here = import.meta.dir;
const rows = readFileSync(`${here}/results/rows.jsonl`, "utf8").trim().split("\n").map((l) => JSON.parse(l));
const median = (xs: number[]) => {
  const s = [...xs].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  return s.length % 2 ? s[m]! : (s[m - 1]! + s[m]!) / 2;
};
const valid = (test: string, variant: string) => rows.filter((r) => r.test === test && r.variant === variant && r.value != null && !r.invalid).map((r) => r.value as number);
const last = (test: string, variant: string) => valid(test, variant).at(-1)!;

const a5Variant = process.argv[2] ?? "total";
const a5App = last("A5", "app");
const dray: Record<string, number> = {
  "A1/cold": median(valid("A1", "cold")),
  "A2/relaunch": median(valid("A2", "relaunch")),
  "A3/default-mode": median(valid("A3", "default-mode")),
  "A4/total": median(valid("A4", "total")),
  "A8/p95": last("A8", "p95"),
  "A11/open": median(valid("A11", "open")),
  "A5/total": a5Variant === "app" ? a5App : last("A5", "total"),
  "A6/front": last("A6", "front"),
  "A7/total-p95": last("A7", "total-p95-10-agents"),
  "A10/mb-per-thread": (last("A10", "rest-20") - a5App) / 15,
  "B1/total": median(valid("B1", "total")),
  "B3/total": median(valid("B3", "total")),
};

const METRICS = ["A1/cold", "A2/relaunch", "A3/default-mode", "A4/total", "A8/p95", "A11/open",
  "A5/total", "A6/front", "A7/total-p95", "A10/mb-per-thread", "B1/total", "B3/total"];
const ademark = JSON.parse(readFileSync(`${here}/ademark/results.json`, "utf8")).apps as Record<string, { tests: Record<string, any> }>;
const apps: Record<string, Record<string, number | null>> = {};
for (const [id, a] of Object.entries(ademark)) {
  if (id === "bare-cli") continue; // never ranked
  apps[id] = Object.fromEntries(METRICS.map((k) => [k, a.tests[k]?.m ?? null]));
}
apps.dray = dray;

const tier = (rank: number, n: number) => {
  const p = n > 1 ? (rank - 1) / (n - 1) : 0;
  return rank === 1 ? "first" : p <= 1 / 3 ? "top third" : p <= 2 / 3 ? "middle third" : "bottom third";
};
const out: Record<string, any> = {};
const tiers: Record<string, string[]> = {};
for (const k of METRICS) {
  const list = Object.entries(apps).filter(([, v]) => v[k] != null).sort((x, y) => x[1][k]! - y[1][k]! || x[0].localeCompare(y[0]));
  const ranked = list.map(([id, v], i) => [id, list.findIndex(([, o]) => o[k] === v[k]) + 1 || i + 1] as const);
  for (const [id, rank] of ranked) (tiers[id] ??= []).push(tier(rank, ranked.length));
  const mine = ranked.find(([id]) => id === "dray")!;
  out[k] = { dray: dray[k], rank: mine[1], of: ranked.length, tier: tier(mine[1], ranked.length) };
}
const measured = (id: string) => METRICS.filter((k) => apps[id]![k] != null).length;
const tally = (id: string) => ["first", "top third", "middle third"].map((t) => tiers[id]!.filter((x) => x === t).length);
const order = Object.keys(apps).filter((id) => measured(id) >= 9).map((id) => ({ id, t: tally(id) }))
  .sort((x, y) => y.t[0]! - x.t[0]! || y.t[1]! - x.t[1]! || y.t[2]! - x.t[2]! || x.id.localeCompare(y.id));
const position = order.findIndex((o) => o.id === "dray") + 1;
const summary = { a5Variant, tests: out, overall: { position, of: order.length, order: order.map((o) => `${o.id} ${o.t.join("/")}`) } };
writeFileSync(`${here}/results/rank-${a5Variant}.json`, JSON.stringify(summary, null, 1));
console.log(JSON.stringify(summary, null, 1));
