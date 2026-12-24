// Which processes belong to an app, and which of them are a browser's. `ps`
// answers the same on Linux and a Mac.

import { execFileSync } from "node:child_process";

/** Every process there is: `{ pid, ppid, args }`. */
export function processes() {
  const out = execFileSync("ps", ["-axww", "-o", "pid=,ppid=,args="], { encoding: "utf8", maxBuffer: 1 << 26 });
  return out.split("\n").flatMap((line) => {
    const m = /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line);
    return m ? [{ pid: Number(m[1]), ppid: Number(m[2]), args: m[3] }] : [];
  });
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
