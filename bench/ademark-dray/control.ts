// Track B control on this Mac: plain `claude -p` in the arena, same user config, same proxy. ADEMark's Bare CLI ran an
// interactive Claude Code on a clean account; this one only separates this Mac's Claude config from what Dray adds.
//   bun control.ts <reps>
import { spawnSync } from "node:child_process";
import { readFileSync, appendFileSync } from "node:fs";

const CAPTURE = "/tmp/ademark-run/capture.jsonl";
const B3 = "Read src/paginate.ts and src/dates.ts. Explain what each function does and list every bug you find with the line number. Do not change any file.";
const reps = Number(process.argv[2] ?? 3);
for (const [test, prompt] of [["B1", "hi"], ["B3", B3]] as const) {
  for (let rep = 1; rep <= reps; rep++) {
    const mark = Date.now();
    const env: Record<string, string> = { ...process.env } as any;
    delete env.DRAY_SESSION_ID; delete env.DRAY_ENDPOINT;
    spawnSync("claude", ["-p", prompt, "--model", "opus", "--effort", "high", "--permission-mode", "auto"],
      { cwd: `${process.env.HOME}/arena/dray`, env, encoding: "utf8", timeout: 600_000 });
    Bun.sleepSync(30_000);
    const ends = readFileSync(CAPTURE, "utf8").trim().split("\n").map((l) => JSON.parse(l))
      .filter((j) => j.t >= mark && !j.start && j.path.endsWith("/v1/messages") && j.usage);
    const parts = ends.reduce((a, e) => { for (const k of ["input", "cache_write", "cache_read", "output"]) a[k] += e.usage[k]; return a; },
      { input: 0, cache_write: 0, cache_read: 0, output: 0 } as Record<string, number>);
    const total = Object.values(parts).reduce((a, b) => a + b, 0);
    const r = { t: new Date().toISOString(), test: `control-${test}`, rep, value: total, parts, requests: ends.length,
      by_model: ends.map((e) => `${e.model}:${e.usage.input + e.usage.cache_write + e.usage.cache_read + e.usage.output}`) };
    appendFileSync(`${import.meta.dir}/results/rows.jsonl`, JSON.stringify(r) + "\n");
    console.log(JSON.stringify(r));
  }
}
