#!/usr/bin/env node
// Dray sandbox adapter for Cubicle (https://cubicle.sh), written from
// ../../sandbox-adapters.md. Node 18 or newer, no dependencies.
//
// One process per command: Dray writes one JSON request on stdin and reads
// the last JSON line on stdout. Everything Cubicle can say about a box comes
// from its REST API at https://api.cubicle.sh/v1.
//
// Cubicle records every command's argv, env and output for the org to read
// for 7 days, so nothing secret goes in either: a command's script and env
// are uploaded as a file (owner-only) and the command only names that file.

import { randomUUID } from "node:crypto";

const API = process.env.CUBICLE_API ?? "https://api.cubicle.sh/v1";
const SCRIPTS = ".cache/dray-adapter";

class Refusal extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function api(key, method, path, { body, raw, query } = {}) {
  const url = new URL(API + path);
  for (const [k, v] of Object.entries(query ?? {})) if (v !== undefined) url.searchParams.set(k, String(v));
  const headers = { Authorization: `Bearer ${key}` };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (method === "POST") headers["Idempotency-Key"] = randomUUID();
  for (let attempt = 0; ; attempt++) {
    let res;
    try {
      res = await fetch(url, {
        method,
        headers,
        body: raw ?? (body === undefined ? undefined : JSON.stringify(body)),
        signal: AbortSignal.timeout(60_000),
      });
    } catch (e) {
      if (attempt < 2) {
        await sleep(1000 * (attempt + 1));
        continue;
      }
      throw new Refusal("unreachable", `couldn't reach Cubicle: ${e.message}`);
    }
    // Rate limits and a full host are worth a short wait; nothing else is.
    if ((res.status === 429 || res.status === 503) && attempt < 3) {
      const after = Number(res.headers.get("retry-after")) || 2 ** attempt;
      await sleep(Math.min(after, 10) * 1000);
      continue;
    }
    const text = await res.text();
    if (res.ok) return text && (res.headers.get("content-type") ?? "").includes("json") ? JSON.parse(text) : text;
    let error = {};
    try {
      error = JSON.parse(text).error ?? {};
    } catch {}
    const message = error.message ?? `Cubicle answered ${res.status}`;
    if (res.status === 401) throw new Refusal("bad_key", message);
    if (res.status === 404) throw new Refusal("not_found", message);
    if (error.code === "api_key_not_allowed") throw new Refusal("no_access", message);
    throw new Refusal(error.reason ?? error.code ?? String(res.status), message);
  }
}

const box = (id) => `/boxes/${encodeURIComponent(id)}`;

/// A box whose snapshot still uploads can't go, though the snapshot already
/// reads complete; that takes a minute or two.
async function deleteBox(key, id) {
  for (let tries = 0; ; tries++) {
    try {
      return await api(key, "DELETE", box(id));
    } catch (e) {
      if (tries >= 50 || !/still uploading/i.test(e.message)) throw e;
      await sleep(10_000);
    }
  }
}

/// A Cubicle box name: lowercase, digits and dashes, unique per org.
function boxName(label) {
  const slug = label.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 48);
  return `${slug || "dray"}-${randomUUID().slice(0, 6)}`;
}

async function snapshotsNamed(key, name) {
  const found = [];
  let cursor;
  do {
    const page = await api(key, "GET", "/snapshots", { query: { limit: 200, cursor } });
    found.push(...page.items.filter((s) => s.name === name));
    cursor = page.next ?? undefined;
  } while (cursor);
  return found.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
}

async function waitFor(read, done, { every = 2000, within = 9 * 60_000, what }) {
  const until = Date.now() + within;
  for (;;) {
    const now = await read();
    if (done(now)) return now;
    if (Date.now() > until) throw new Refusal("timeout", `${what} took too long`);
    await sleep(every);
  }
}

const STATES = {
  creating: "starting",
  starting: "starting",
  restoring: "starting",
  pausing: "starting",
  running: "running",
  unknown: "running",
  paused: "stopped",
  deleting: "gone",
  failed: "failed",
};

/// The env as exports, each value base64 so no quoting can break it.
function exports(env) {
  return Object.entries(env ?? {})
    .filter(([name]) => /^[A-Za-z_][A-Za-z0-9_]*$/.test(name))
    .map(([name, value]) => {
      const text = typeof value === "string" ? value : JSON.stringify(value);
      return `export ${name}="$(printf %s '${Buffer.from(text).toString("base64")}' | base64 -d)"\n`;
    })
    .join("");
}

async function putFile(key, id, path, text) {
  await api(key, "PUT", `${box(id)}/files`, { query: { path }, raw: text });
}

/// Runs `script` through `bash -l` as the box's user. The script and its env
/// ride a file that deletes itself first thing.
async function run(key, id, script, env, timeout) {
  const path = `${SCRIPTS}/${randomUUID()}.sh`;
  await putFile(key, id, path, `rm -f -- "$0"\n${exports(env)}${script}`);
  const seconds = Math.max(1, Math.min(Math.round(timeout), 604800));
  const quick = seconds <= 60;
  let cmd = await api(key, "POST", `${box(id)}/commands`, {
    body: { argv: ["bash", "-l", path], timeoutSeconds: seconds, wait: quick },
  });
  const finished = (c) => !["pending", "running"].includes(c.state);
  if (!finished(cmd) || cmd.stdout == null) {
    cmd = await waitFor(() => api(key, "GET", `${box(id)}/commands/${cmd.id}`), finished, {
      every: 1500,
      within: (seconds + 30) * 1000,
      what: "the command",
    });
    cmd.stdout = await api(key, "GET", `${box(id)}/commands/${cmd.id}/stdout`, { query: { follow: false } });
  }
  const exit = cmd.state === "complete" ? cmd.exitCode : cmd.state === "timeout" ? 124 : -1;
  return { exit, stdout: typeof cmd.stdout === "string" ? cmd.stdout : "" };
}

const commands = {
  async whoami(key) {
    const me = await api(key, "GET", "/me");
    if (me.apiKey?.scope === "read") throw new Refusal("no_access", "that key is read-only");
    await api(key, "GET", "/boxes", { query: { limit: 1 } });
    return { login: me.apiKey ? null : me.identity, org: me.orgs?.[0]?.name ?? null };
  },

  async sizes(key) {
    const me = await api(key, "GET", "/me");
    return me.orgs?.[0]?.quotas?.allowedBoxSizes ?? ["small", "default"];
  },

  async create(key, { name, size, from }) {
    const body = { name: boxName(name), size, pauseOnIdleSeconds: 1800 };
    if (from.snapshot) {
      const [snap] = (await snapshotsNamed(key, from.snapshot)).filter((s) => s.state === "complete");
      if (!snap) throw new Refusal("not_found", `no snapshot ${from.snapshot}`);
      Object.assign(body, { snapshotId: snap.id, includeMemory: false });
    } else {
      body.baseImage = from.image;
    }
    const made = await api(key, "POST", "/boxes", { body });
    return { id: made.id };
  },

  async get(key, { id }) {
    const b = await api(key, "GET", box(id));
    return { id: b.id, state: STATES[b.state] ?? "failed" };
  },

  async stop(key, { id }) {
    await api(key, "POST", `${box(id)}/pause`, { body: { includeMemory: true } });
    return {};
  },

  async resume(key, { id }) {
    try {
      await api(key, "POST", `${box(id)}/start`, { body: {} });
    } catch (e) {
      // Already running is what a resume asks for.
      if (e.code !== "conflict" && e.code !== "box_running") throw e;
    }
    return {};
  },

  async delete(key, { id }) {
    await deleteBox(key, id);
    return {};
  },

  async exec(key, { id, script, env, timeout }) {
    return run(key, id, script, env, timeout);
  },

  async write_file(key, { id, path, text }) {
    await putFile(key, id, path, text);
    return {};
  },

  /// Cubicle's own fork keeps the source's size and wants it live, so a copy
  /// goes through a disk snapshot instead, deleted once the copy is made.
  async fork(key, { id, size }) {
    const name = `dray-fork-${randomUUID().slice(0, 8)}`;
    const snap = await api(key, "POST", `${box(id)}/snapshots`, { body: { name, includeMemory: false } });
    try {
      await waitFor(() => api(key, "GET", `/snapshots/${snap.id}`), (s) => s.state !== "pending", { what: "the copy" });
      const made = await api(key, "POST", "/boxes", {
        body: { name: boxName("dray fork"), size, snapshotId: snap.id, includeMemory: false, pauseOnIdleSeconds: 1800 },
      });
      // Dray never hears of a copy whose id it isn't given, so one that
      // fails to come up goes here.
      try {
        await waitFor(() => api(key, "GET", box(made.id)), (b) => b.state !== "creating", { what: "the copy" });
      } catch (e) {
        await deleteBox(key, made.id).catch(() => {});
        throw e;
      }
      return { id: made.id };
    } finally {
      await waitFor(
        () => api(key, "DELETE", `/snapshots/${snap.id}`).then(() => true, (e) => e.code === "not_found" || (e.code === "in_use" ? false : Promise.reject(e))),
        Boolean,
        { what: "deleting the copy's snapshot" },
      ).catch(() => {});
    }
  },

  async snapshot_save(key, { id, name }) {
    await api(key, "POST", `${box(id)}/snapshots`, { body: { name, includeMemory: false } });
    return {};
  },

  async snapshot_get(key, { name }) {
    const [snap] = await snapshotsNamed(key, name);
    if (!snap) return { state: "missing" };
    if (snap.state === "complete") return { state: "ready" };
    if (snap.state === "pending") return { state: "saving" };
    return { state: "failed", error: snap.failure ?? "the snapshot failed" };
  },

  async snapshot_delete(key, { name }) {
    const all = await snapshotsNamed(key, name);
    if (!all.length) throw new Refusal("not_found", `no snapshot ${name}`);
    for (const s of all) await api(key, "DELETE", `/snapshots/${s.id}`);
    return {};
  },

  /// Cubicle's idle pause counts exec, files, SSH and previews, not a box's
  /// own traffic, so a busy box is kept awake with a command.
  async keep_awake(key, { id }) {
    await api(key, "POST", `${box(id)}/commands`, { body: { argv: ["true"], timeoutSeconds: 10, wait: true } });
    return {};
  },
};

async function main() {
  let input = "";
  for await (const chunk of process.stdin) input += chunk;
  const request = JSON.parse(input.split("\n").find((l) => l.trim()) ?? "{}");
  if (request.protocol !== 1) throw new Refusal("protocol", `this adapter speaks protocol 1, not ${request.protocol}`);
  const handle = commands[request.command];
  if (!handle) throw new Refusal("unknown_command", `no command ${request.command}`);
  return handle(request.key, request.args ?? {});
}

main().then(
  (ok) => process.stdout.write(JSON.stringify({ ok }) + "\n"),
  (e) => {
    process.stdout.write(JSON.stringify({ error: { code: e.code ?? "failed", message: e.message } }) + "\n");
  },
);
