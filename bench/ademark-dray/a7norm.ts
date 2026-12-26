// A7 re-summed with ten agents. Dray keeps a thread's agent alive for 15 idle minutes, so A7 here ran with 13 idle
// arena agents from A3/A4 beside the 5 streams. ADEMark's Bare CLI ran 10 (5 seeded threads + 5 streams). This keeps
// the 5 streaming subtrees and the 5 newest idle ones, from the same samples.csv, and appends the row.
import { readFileSync, appendFileSync } from "node:fs";

const here = import.meta.dir;
const d = `${here}/results/samples/A7`;
const cwd = new Map<number, string>(JSON.parse(readFileSync(`${d}/claude-cwd.json`, "utf8")));
const lines = readFileSync(`${d}/samples.csv`, "utf8").trim().split("\n").slice(1).map((l) => l.split(","));
const ticks = new Map<number, string[][]>();
for (const c of lines) (ticks.get(+c[0]!) ?? ticks.set(+c[0]!, []).get(+c[0]!)!).push(c);
const order = [...ticks.keys()].sort((a, b) => a - b);
const MB = 1048576;

// root of every agent row, per tick
const rootAt = (rows: string[][], c: string[]) => {
  const byPid = new Map(rows.map((r) => [+r[1]!, r]));
  let cur = c;
  while (byPid.get(+cur[2]!)?.[3] === "agents") cur = byPid.get(+cur[2]!)!;
  return +cur[1]!;
};
const firstSeen = new Map<number, number>();
for (const t of order) for (const c of ticks.get(t)!) if (c[3] === "agents") {
  const root = rootAt(ticks.get(t)!, c);
  if ((cwd.get(root) ?? "").startsWith(`${process.env.HOME}/arena/dray`) && !firstSeen.has(root)) firstSeen.set(root, t);
}
// Every root's lifetime in the window; a title call lives about a second and is no thread's agent.
const lastSeen = new Map<number, number>();
for (const t of order) for (const c of ticks.get(t)!) if (firstSeen.has(+c[1]!)) lastSeen.set(+c[1]!, t);
const threads = [...firstSeen.keys()].filter((p) => (lastSeen.get(p)! - firstSeen.get(p)!) / 1e9 > 100).sort((a, b) => b - a);
const streaming = threads.slice(0, 5); // the five newest threads are the streams
const idle = threads.slice(5, 10);
const keep = new Set([...streaming, ...idle]);
const totals = order.map((t) => {
  const rows = ticks.get(t)!;
  let s = 0;
  for (const c of rows) {
    if (c[3] === "app") s += +c[5]!;
    else if (keep.has(rootAt(rows, c))) s += +c[5]!;
  }
  return s / MB;
});
const sorted = [...totals].sort((a, b) => a - b);
const p95 = sorted[Math.ceil(0.95 * sorted.length) - 1]!;
const r = { t: new Date().toISOString(), test: "A7", variant: "total-p95-10-agents", rep: 1, value: p95, unit: "MB",
  streaming_roots: streaming, idle_roots_seen: threads.length - 5, kept: [...keep] };
appendFileSync(`${here}/results/rows.jsonl`, JSON.stringify(r) + "\n");
console.log(JSON.stringify(r));
