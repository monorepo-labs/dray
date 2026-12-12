// One real `dray-serve` per trial, on a scratch DRAY_HOME with the fake
// `claude` first on its PATH, and a client on its WebSocket wire. Nothing of
// the caller's home is reachable: HOME, DRAY_HOME and PATH are all the trial's.

import { spawn, spawnSync, type ChildProcess } from "node:child_process";
import { createServer } from "node:net";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const HERE = new URL(".", import.meta.url).pathname;
const REPO = resolve(HERE, "../../..");
export const SERVE_BIN =
  process.env.DRAY_SERVE_BIN ?? join(REPO, "apps/desktop/src-tauri/target/debug/dray-serve");
const FAKE_BIN = resolve(HERE, "../fake");

export interface Frame {
  event?: string;
  payload?: any;
  id?: number;
  ok?: unknown;
  err?: unknown;
}

function freePort(): Promise<number> {
  return new Promise((res, rej) => {
    const s = createServer();
    s.listen(0, "127.0.0.1", () => {
      const port = (s.address() as { port: number }).port;
      s.close(() => res(port));
    });
    s.on("error", rej);
  });
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** A scratch git repo with one commit, to attach as the project. */
function scratchRepo(root: string, env: NodeJS.ProcessEnv): string {
  const dir = join(root, "project");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "README.md"), "scratch\n");
  const git = (...a: string[]) => spawnSync("git", a, { cwd: dir, env, stdio: "ignore" });
  git("init", "-q", "-b", "main");
  git("add", "-A");
  git("-c", "user.email=t@t", "-c", "user.name=t", "commit", "-q", "-m", "init");
  return dir;
}

export class Serve {
  root: string;
  home: string;
  fakeDir: string;
  project = "";
  proc!: ChildProcess;
  ws!: WebSocket;
  port = 0;
  frames: Frame[] = [];
  lastActivity = Date.now();
  private nextId = 0;
  private pending = new Map<number, (f: Frame) => void>();
  private env!: NodeJS.ProcessEnv;
  private strays: ChildProcess[] = [];
  log: string;

  constructor() {
    this.root = mkdtempSync(join(tmpdir(), "dray-tear-"));
    this.home = join(this.root, "dray-home");
    this.fakeDir = join(this.root, "fake");
    this.log = join(this.root, "serve.log");
    mkdirSync(this.home, { recursive: true });
    mkdirSync(this.fakeDir, { recursive: true });
    mkdirSync(join(this.root, "home"), { recursive: true });
  }

  async start(): Promise<void> {
    this.env = {
      PATH: `${FAKE_BIN}:/usr/local/bin:/usr/bin:/bin`,
      HOME: join(this.root, "home"),
      SHELL: "/bin/sh",
      LANG: "C.UTF-8",
      DRAY_HOME: this.home,
      DRAY_NO_ANALYTICS: "1",
      FAKE_CLAUDE_DIR: this.fakeDir,
      GIT_CONFIG_NOSYSTEM: "1",
      GIT_AUTHOR_NAME: "t",
      GIT_AUTHOR_EMAIL: "t@t",
      GIT_COMMITTER_NAME: "t",
      GIT_COMMITTER_EMAIL: "t@t",
    };
    if (!this.project) this.project = scratchRepo(this.root, this.env);
    this.port = await freePort();
    try {
      rmSync(join(this.home, "serve-token"), { force: true });
    } catch {}
    this.proc = spawn(SERVE_BIN, ["--port", String(this.port)], {
      env: this.env,
      cwd: this.root,
      stdio: ["ignore", "pipe", "pipe"],
      detached: true,
    });
    const tee = (d: Buffer) => appendFileSync(this.log, d);
    this.proc.stdout!.on("data", tee);
    this.proc.stderr!.on("data", tee);
    await this.connect();
  }

  private async connect(): Promise<void> {
    const deadline = Date.now() + 30_000;
    let token = "";
    while (Date.now() < deadline) {
      if (this.proc.exitCode !== null) throw new Error(`dray-serve exited ${this.proc.exitCode}, see ${this.log}`);
      try {
        token = readFileSync(join(this.home, "serve-token"), "utf8").trim();
      } catch {}
      if (token) {
        try {
          await this.open(token);
          return;
        } catch {}
      }
      await sleep(20);
    }
    throw new Error(`dray-serve never became ready, see ${this.log}`);
  }

  private open(token: string): Promise<void> {
    return new Promise((res, rej) => {
      const ws = new WebSocket(`ws://127.0.0.1:${this.port}/`);
      let greeted = false;
      ws.onopen = () => ws.send(JSON.stringify({ v: 1, token }));
      ws.onerror = () => !greeted && rej(new Error("ws error"));
      ws.onclose = () => !greeted && rej(new Error("ws closed"));
      ws.onmessage = (m) => {
        this.lastActivity = Date.now();
        const f = JSON.parse(String(m.data)) as Frame;
        if (!greeted) {
          if ("err" in f) return rej(new Error(String(f.err)));
          greeted = true;
          this.ws = ws;
          return res();
        }
        if (typeof f.id === "number" && this.pending.has(f.id)) {
          const done = this.pending.get(f.id)!;
          this.pending.delete(f.id);
          return done(f);
        }
        this.frames.push(f);
      };
    });
  }

  /** One command; resolves to its `ok`, or rejects with its `err`. */
  call(cmd: string, args: Record<string, unknown> = {}): Promise<any> {
    const id = ++this.nextId;
    this.lastActivity = Date.now();
    return new Promise((res, rej) => {
      this.pending.set(id, (f) => ("err" in f ? rej(Object.assign(new Error(JSON.stringify(f.err)), { wire: f.err })) : res(f.ok)));
      this.ws.send(JSON.stringify({ id, cmd, args }));
    });
  }

  get inFlight(): number {
    return this.pending.size;
  }

  /** Size of everything the fake children wrote, to tell when they went quiet. */
  fakeStamp(): string {
    const parts: string[] = [];
    if (!existsSync(this.fakeDir)) return "";
    for (const sid of readdirSync(this.fakeDir)) {
      for (const f of ["stdin.jsonl", "children.jsonl", "ctl.jsonl", "state.json"]) {
        try {
          const s = statSync(join(this.fakeDir, sid, f));
          parts.push(`${sid}/${f}:${s.size}:${s.mtimeMs}`);
        } catch {}
      }
    }
    return parts.join("|");
  }

  /**
   * Fake children this trial's server started whose python has not run yet:
   * the `claude` wrapper marks each pid before python's start, which can
   * outlast the quiet window on a loaded machine, and reading state then sees
   * the previous child's. A mark whose process is gone is stale.
   */
  startingChildren(): number {
    const dir = join(this.fakeDir, "starting");
    if (!existsSync(dir)) return 0;
    let starting = 0;
    for (const pid of readdirSync(dir)) {
      if (processInfo(Number(pid))) starting++;
      else rmSync(join(dir, pid), { force: true });
    }
    return starting;
  }

  /** Waits until no call is open, no fake is starting, and neither the wire nor the fakes moved for `quietMs`. */
  async settle(quietMs = 250, limitMs = 10000): Promise<void> {
    const deadline = Date.now() + limitMs;
    let stamp = this.fakeStamp();
    let since = Date.now();
    while (Date.now() < deadline) {
      await sleep(25);
      const now = this.fakeStamp();
      if (now !== stamp) {
        stamp = now;
        since = Date.now();
      }
      const quietFrom = Math.max(since, this.lastActivity);
      if (this.pending.size === 0 && Date.now() - quietFrom >= quietMs && this.startingChildren() === 0) return;
    }
    throw new Error(`no quiet within ${limitMs}ms (${this.pending.size} calls open)`);
  }

  /** A line to a session's live fake child, through its control FIFO. */
  ctl(sid: string, cmd: string): boolean {
    const fifo = join(this.fakeDir, sid, "ctl");
    if (!existsSync(fifo)) return false;
    try {
      // O_WRONLY|O_NONBLOCK: fails at once with ENXIO when no child holds it.
      const fs = require("node:fs") as typeof import("node:fs");
      const fd = fs.openSync(fifo, fs.constants.O_WRONLY | fs.constants.O_NONBLOCK);
      fs.writeSync(fd, cmd + "\n");
      fs.closeSync(fd);
      this.lastActivity = Date.now();
      return true;
    } catch {
      return false;
    }
  }

  fakeState(sid: string): { pid: number; turnOpen: boolean; tools: string[]; turns: number } | null {
    try {
      return JSON.parse(readFileSync(join(this.fakeDir, sid, "state.json"), "utf8"));
    } catch {
      return null;
    }
  }

  /** Every line the fake children for `sid` read on stdin, oldest first. */
  stdinLines(sid: string): any[] {
    return jsonl(join(this.fakeDir, sid, "stdin.jsonl")).map((l) => {
      try {
        return JSON.parse(l.line);
      } catch {
        return l.line;
      }
    });
  }

  /** Whether any fake child for `sid` is still a running process (a SIGKILL logs nothing). */
  childAlive(sid: string): boolean {
    return this.children(sid).some((c) => c.ev === "spawn" && !!processInfo(c.pid)?.includes(sid));
  }

  /** A fake agent for `sid` the server never started, for a planted bug. Killed with the server. */
  strayAgent(sid: string): void {
    const child = spawn(join(FAKE_BIN, "claude"), ["-p", "--input-format", "stream-json", "--resume", sid], {
      env: this.env,
      cwd: this.project,
      stdio: ["pipe", "ignore", "ignore"],
    });
    this.strays.push(child);
  }

  children(sid: string): any[] {
    return jsonl(join(this.fakeDir, sid, "children.jsonl"));
  }

  /** The session's persisted log. */
  sessionLog(sid: string): any[] {
    return jsonl(join(this.home, "sessions", `${sid}.jsonl`));
  }

  index(): any[] {
    try {
      const raw = JSON.parse(readFileSync(join(this.home, "sessions", "index.json"), "utf8"));
      return Array.isArray(raw) ? raw : raw.sessions ?? [];
    } catch {
      return [];
    }
  }

  events(name: string): any[] {
    return this.frames.filter((f) => f.event === name).map((f) => f.payload);
  }

  async restart(): Promise<void> {
    this.kill();
    this.frames = [];
    await this.start();
  }

  kill(): void {
    try {
      this.ws?.close();
    } catch {}
    for (const stray of this.strays.splice(0)) stray.kill("SIGKILL");
    if (this.proc && this.proc.exitCode === null) {
      try {
        process.kill(-this.proc.pid!, "SIGKILL");
      } catch {}
    }
    // The fake children are the server's; a SIGKILL'd server leaves them on a
    // dead pipe, where they read EOF and exit by themselves.
  }

  close(): void {
    this.kill();
    if (!process.env.TEAR_KEEP) rmSync(this.root, { recursive: true, force: true });
  }
}

/**
 * A live process's command line, or null where it is gone or a zombie. `ps`
 * rather than /proc, which macOS lacks; its `stat` and `command` columns read
 * the same on both.
 */
function processInfo(pid: number): string | null {
  if (!Number.isInteger(pid) || pid <= 0) return null;
  const out = spawnSync("ps", ["-o", "stat=", "-o", "command=", "-p", String(pid)], { encoding: "utf8" });
  const line = out.stdout?.trim();
  if (out.status !== 0 || !line || line.startsWith("Z")) return null;
  return line;
}

function jsonl(path: string): any[] {
  try {
    return readFileSync(path, "utf8")
      .split("\n")
      .filter((l) => l.trim())
      .map((l) => JSON.parse(l));
  } catch {
    return [];
  }
}

/** send_msg's args, as the desktop app's composer sends them. */
export function sendArgs(sid: string, cwd: string, prompt: string, isNewSession: boolean) {
  return {
    sessionId: sid,
    prompt,
    attachmentPaths: [],
    harness: "claude_code",
    model: "sonnet",
    effort: null,
    permissionMode: "auto",
    fast: false,
    cwd,
    branch: null,
    useWorktree: false,
    worktreeName: null,
    baseRef: null,
    isNewSession,
  };
}
