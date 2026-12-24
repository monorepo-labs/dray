// Which processes belong to an app, and which of them are a browser's. `ps`
// answers the same on Linux and a Mac.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/**
 * What the bench's server and apps run with. On a Mac both would reach past
 * their home: Dray Island is one process and one preferences domain for the
 * whole Mac, so the commands that write to it, stop it or ping it do nothing
 * here, and the real agents are off `PATH`. The vault stays out of the keychain on
 * both, and no variable names the reader's own folders or keys.
 */
export function benchEnv(root) {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const env = { ...process.env, HOME: path.join(root, "home"), DRAY_HOME: path.join(root, "data"), DRAY_NO_ANALYTICS: "1", DRAY_VAULT_KEEPER: "passphrase", PATH: `${here}:${process.env.PATH}` };
  for (const name of ["DRAY_SESSION_ID", "DRAY_ENDPOINT"]) delete env[name];
  for (const name of Object.keys(env)) if (/^(XDG_.*_HOME|CLAUDE_CONFIG_DIR|CODEX_HOME|GROK_HOME|PI_CODING_AGENT_DIR|GH_CONFIG_DIR|.*_(API_KEY|TOKEN))$/.test(name)) delete env[name];
  if (process.platform !== "darwin") return env;
  const stubs = path.join(root, "stubs");
  fs.mkdirSync(stubs, { recursive: true });
  for (const name of ["defaults", "notifyutil", "pkill", "open"]) fs.writeFileSync(path.join(stubs, name), "#!/bin/sh\nexit 1\n", { mode: 0o755 });
  return { ...env, PATH: `${stubs}:${here}:/usr/bin:/bin:/usr/sbin:/sbin` };
}

/** Every process there is: `{ pid, ppid, args }`. */
export function processes() {
  const out = execFileSync("ps", ["-axww", "-o", "pid=,ppid=,args="], { encoding: "utf8", maxBuffer: 1 << 26 });
  return out.split("\n").flatMap((line) => {
    const m = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line);
    return m ? [{ pid: Number(m[1]), ppid: Number(m[2]), args: m[3] }] : [];
  });
}

/**
 * The pid of the server on the bench's home, or 0. The files outlive a crash or a restart,
 * and a pid is handed out again. An app whose server has gone starts one of its own there,
 * which only the server's own file names.
 */
export function serverPid(root) {
  const lines = (file) => { try { return fs.readFileSync(path.join(root, file), "utf8").split("\n"); } catch { return []; } };
  const all = processes();
  const [pid, binary] = lines("server.pid");
  if (binary && all.some((p) => p.pid === Number(pid) && p.args.startsWith(binary))) return Number(pid);
  const own = Number(lines("data/serve-port")[2]);
  return all.some((p) => p.pid === own && p.args.includes("--serve")) ? own : 0;
}

/** The app and every process it started, bar a server and what that runs. */
export function tree(pid, all = processes()) {
  const walk = (p) => (p.args.includes("--serve") ? [] : [p, ...all.filter((c) => c.ppid === p.pid).flatMap(walk)]);
  return all.filter((p) => p.pid === pid).flatMap(walk);
}

/** Every Chromium starts its helpers with this flag, whoever built it and whatever it is called. */
export const isChromium = (p) => /\s--type=(renderer|gpu-process|utility|zygote|crashpad-handler|broker)\b/.test(p.args);

/**
 * The browser processes of the app `pid`, with one that left its tree but keeps
 * its files under `root`, and how many of other programs run beside them.
 */
export function chromium(pid, root) {
  const all = processes();
  const ours = new Set(tree(pid, all).map((p) => p.pid));
  const found = all.filter(isChromium);
  const own = found.filter((p) => ours.has(p.pid) || p.args.includes(root));
  return { own: own.map((p) => p.pid), others: found.length - own.length };
}

/** Stops a run whose browser is not what was asked for: none, or one that is counted. */
export function checkBrowser(pid, root, wanted) {
  const { own, others } = chromium(pid, root);
  if (wanted && !own.length) throw new Error("--browser: no page is open in this app, so there is nothing to count");
  if (!wanted && own.length) throw new Error(`a browser runs in this app (${own.join(", ")}): close its pages and start it again, or say --browser`);
  if (others) console.warn(`note: ${others} Chromium processes of other programs run on this machine`);
  return own;
}
