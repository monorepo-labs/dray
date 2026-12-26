// How long `claude` takes from spawn to its first model request, against the replay server, with this Mac's Claude
// config and with an empty one. Splits A4's "before the request" into Claude Code's own boot and Dray's share.
//   bun spawn.ts <reps>
import { spawnSync } from "node:child_process";
import { readFileSync, mkdirSync, appendFileSync } from "node:fs";

const N = "/tmp/ademark-src/repo/bench/native/bin/ademark-native";
const LOG = "/tmp/ademark-run/replay.jsonl";
const now = () => JSON.parse(spawnSync(N, ["now"], { encoding: "utf8" }).stdout).t_ns as number;
const firstHi = (t: number) => readFileSync(LOG, "utf8").trim().split("\n").map((l) => JSON.parse(l)).find((j) => j.t_ns >= t && j.session === "hi")?.t_ns;
mkdirSync("/tmp/ademark-run/cleancfg", { recursive: true });
const reps = Number(process.argv[2] ?? 3);
for (const config of ["mine", "clean"]) {
  for (let i = 1; i <= reps; i++) {
    const env: Record<string, string> = { ...process.env } as any;
    delete env.DRAY_SESSION_ID; delete env.DRAY_ENDPOINT;
    if (config === "clean") { env.CLAUDE_CONFIG_DIR = "/tmp/ademark-run/cleancfg"; env.ANTHROPIC_API_KEY = "sk-ant-replay"; }
    const t0 = now();
    // Dray's own spawn shape (claude_code.rs), fed one stream-json prompt
    const r = spawnSync("claude", ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
      "--model", "opus", "--effort", "high", "--permission-mode", "auto"], {
      cwd: `${process.env.HOME}/arena/dray`, env, encoding: "utf8", timeout: 60_000,
      input: JSON.stringify({ type: "user", message: { role: "user", content: [{ type: "text", text: "replay:hi" }] } }) + "\n",
    });
    const tReq = firstHi(t0);
    const line = { config, rep: i, spawn_to_request_ms: tReq ? (tReq - t0) / 1e6 : null, exit: r.status };
    appendFileSync(`${import.meta.dir}/results/rows.jsonl`, JSON.stringify({ t: new Date().toISOString(), test: "spawn", ...line }) + "\n");
    console.log(JSON.stringify(line));
  }
}
