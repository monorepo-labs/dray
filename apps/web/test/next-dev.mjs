import { spawn } from "node:child_process";
import { createServer } from "node:net";

export async function freePort() {
  const server = createServer();
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  await new Promise((r) => server.close(r));
  return port;
}

const CLOCK = new URL("./clock.mjs", import.meta.url).href;

/// Starts `next dev` with `env` over the process's own, and waits until `probe`
/// answers. `env` may be a function of the address it is served at. A request can set the clock it is served on: see `clock.mjs`.
export async function nextDev(probe, env) {
  const port = await freePort();
  const base = `http://127.0.0.1:${port}`;
  if (typeof env === "function") env = env(base);
  const child = spawn("node_modules/.bin/next", ["dev", "-p", String(port), "-H", "127.0.0.1"], {
    cwd: new URL("..", import.meta.url),
    env: { ...process.env, ...env, NEXT_TELEMETRY_DISABLED: "1", NODE_OPTIONS: `${process.env.NODE_OPTIONS ?? ""} --import=${CLOCK}`.trim() },
    stdio: ["ignore", "pipe", "pipe"],
    detached: true,
  });
  let log = "";
  child.stdout.on("data", (d) => (log += d));
  child.stderr.on("data", (d) => (log += d));
  for (let i = 0; i < 240; i++) {
    if (child.exitCode !== null) throw new Error(`next dev exited:\n${log}`);
    try {
      await fetch(`${base}${probe}`);
      const stop = () => {
        const exited = new Promise((r) => child.once("exit", r));
        process.kill(-child.pid, "SIGTERM");
        return exited;
      };
      return { base, log: () => log, stop };
    } catch {
      await new Promise((r) => setTimeout(r, 500));
    }
  }
  child.kill();
  throw new Error(`next dev never answered:\n${log}`);
}
