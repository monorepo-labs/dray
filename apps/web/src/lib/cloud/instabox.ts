import { randomUUID } from "node:crypto";
import { type ExecResult, type File, type Machine, type Plan, type Provider, ProviderError, type Spec, type State } from "./provider.ts";

/// Dray Cloud on Instabox: one sandbox per machine, each carrying the metadata
/// `dray=cloud` and listed by it, so nothing here keeps state. Calls checked
/// against https://api.instabox.sh/v1/openapi.json; REST rather than the SDK,
/// which has no fork or ports.

/// A sandbox as Instabox answers it. Only the fields Dray Cloud reads.
type Sandbox = { id: string; state?: string; metadata?: Record<string, string> | null };
type Operation = { id: string; machineId: string; state: "queued" | "running" | "succeeded" | "failed"; error?: { code?: string; message?: string } | null };

const CLOUD = { key: "dray", value: "cloud" };
/// Carries `create`'s tag. A fork is given its metadata afresh, so it never has one.
const TAG = "dray-tag";
/// dray-serve's URL, written once the files are in and the port is published,
/// so a list reads it without asking for each sandbox's ports.
const URL_KEY = "dray-url";
/// One lease per machine, renewed by every busy heartbeat.
const LEASE = "dray-busy";
/// Which sandbox the files in its home were written for: `dray-cloud
/// wait-files` in `cloud-image.sh` reads it against `/etc/instabox/identity`.
export const MARK = ".dray/cloud-machine";
const MACHINE_ID = /^m_[a-z2-7]{26}$/;
const SNAPSHOT_ID = /^(sn|im)_/;

const STATES: Record<string, State> = {
  creating: "starting",
  starting: "starting",
  resuming: "starting",
  running: "running",
  stopping: "stopping",
  suspending: "stopping",
  deleting: "stopping",
  stopped: "stopped",
  suspended: "stopped",
  error: "error",
};
const stateOf = (state: string | undefined): State => STATES[state ?? ""] ?? "starting";
/// Gone, or going: a delete is final, so the machine is off the list at once.
const gone = (s: Sandbox) => s.state === "deleting" || s.state === "deleted";

/// A resize before a first start: a size, a disk, or both.
type Resize = Partial<Spec> & { persistentDiskGiB?: number };

export type InstaboxConfig = {
  apiKey: string;
  apiUrl?: string;
  plan: Plan;
  /// Runs work after the answer has gone (Next's `after`): writing the files
  /// and publishing the port, which need the sandbox up.
  background: (task: () => Promise<void>) => void;
  /// How long background work waits for a sandbox to come up.
  upSeconds?: number;
};

export function instaboxProvider({ apiKey, apiUrl, plan, background, upSeconds = 180 }: InstaboxConfig): Provider {
  const base = apiUrl || "https://api.instabox.sh";
  let sizesRead: { at: number; specs: Spec[] } | null = null;

  /// One Instabox call. A change takes a fresh `Idempotency-Key`, which
  /// Instabox requires on every lifecycle call; a retry here is a new request.
  async function api<T>(method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<T> {
    const res = await fetch(`${base}${path}`, {
      method,
      headers: {
        "X-API-Key": apiKey,
        ...(body === undefined ? {} : { "Content-Type": "application/json" }),
        ...(method === "GET" ? {} : { "Idempotency-Key": randomUUID() }),
        ...headers,
      },
      body: body === undefined ? undefined : JSON.stringify(body),
      cache: "no-store",
      signal: AbortSignal.timeout(45_000),
    }).catch((e: Error) => {
      throw new ProviderError(502, "instabox_unreachable", e.message);
    });
    if (res.status === 204) return undefined as T;
    const json = await res.json().catch(() => ({}));
    if (!res.ok) {
      const err = json?.error ?? {};
      throw new ProviderError(res.status, err.code ?? `http_${res.status}`, err.message ?? res.statusText);
    }
    return json as T;
  }

  const machine = (s: Sandbox): Machine => ({
    id: s.id,
    state: stateOf(s.state),
    url: s.metadata?.[URL_KEY] ?? null,
  });

  async function listCloud(extra: [string, string][] = []): Promise<Sandbox[]> {
    const out: Sandbox[] = [];
    let cursor: string | null = null;
    do {
      const query = new URLSearchParams([["metadata", `${CLOUD.key}:${CLOUD.value}`], ...extra.map(([k, v]) => ["metadata", `${k}:${v}`])]);
      if (cursor) query.set("cursor", cursor);
      const page: { machines: Sandbox[]; nextCursor: string | null } = await api("GET", `/v1/machines?${query}`);
      out.push(...page.machines);
      cursor = page.nextCursor;
    } while (cursor);
    return out.filter((s) => !gone(s));
  }

  /// The saved image, by id or by name, or else a template of that id: on
  /// Instabox both are what a new sandbox starts from.
  /// `locked` is the one size a create from a size-locked snapshot may name
  /// (every snapshot saved since Instabox's rule is); any other size is made
  /// by creating it stopped and resizing before the first start.
  async function source(image: string): Promise<{ from: { snapshotId: string } | { templateId: string }; locked: Spec | null }> {
    type Saved = { id: string; name: string; status: string; sizeLocked?: boolean; defaultSpec?: Spec };
    const { snapshots } = await api<{ snapshots: Saved[] }>("GET", "/v1/snapshots");
    const saved = SNAPSHOT_ID.test(image)
      ? snapshots.find((s) => s.id === image)
      : snapshots.filter((s) => s.name === image && s.status === "ready").at(-1);
    if (!saved) return { from: SNAPSHOT_ID.test(image) ? { snapshotId: image } : { templateId: image }, locked: null };
    const spec = saved.defaultSpec;
    const locked = saved.sizeLocked && spec ? { vcpus: spec.vcpus, memMiB: spec.memMiB } : null;
    return { from: { snapshotId: saved.id }, locked };
  }

  /// Waits for an operation to finish, by Instabox's long poll.
  async function settled(op: Operation): Promise<Operation> {
    const deadline = Date.now() + upSeconds * 1000;
    while (op.state !== "succeeded" && op.state !== "failed") {
      if (Date.now() > deadline) throw new Error(`operation ${op.id} still ${op.state} after ${upSeconds}s`);
      op = await api<Operation>("GET", `/v1/operations/${op.id}?wait=25s`);
    }
    return op;
  }

  /// `noHistory` keeps the command, and so any value in its stdin, out of
  /// the sandbox's exec history.
  async function exec(id: string, argv: string[], opts: { stdin?: string; timeoutSeconds?: number } = {}): Promise<ExecResult> {
    const res = await api<{ exitCode: number; stdout?: string; stderr?: string }>(
      "POST",
      `/v1/machines/${id}/exec`,
      { argv, ...(opts.stdin !== undefined && { stdin: opts.stdin }), ...(opts.timeoutSeconds && { timeoutSeconds: opts.timeoutSeconds }), noHistory: true },
    );
    return { exitCode: res.exitCode, stdout: res.stdout ?? "", stderr: res.stderr ?? "" };
  }

  /// Writes one file under the home of the sandbox's user, whole or not at all:
  /// the image starts dray-serve as soon as both files exist.
  async function write(id: string, f: File) {
    const res = await exec(
      id,
      ["sh", "-c", 'p="$HOME/$1"; mkdir -p "$(dirname "$p")" && umask 077 && cat > "$p.tmp" && mv "$p.tmp" "$p"', "sh", f.path],
      { stdin: f.content },
    );
    if (res.exitCode !== 0) throw new Error(`writing ${f.path}: ${res.stderr.trim()}`);
  }

  /// Publishes dray-serve's port and records its URL in the metadata, which
  /// replaces the map whole, so `meta` is what the sandbox should carry.
  async function publish(id: string, meta: Record<string, string>) {
    const port = await api<{ url: string }>("POST", `/v1/machines/${id}/ports`, {
      port: plan.port,
      access: "public",
      name: "dray-serve",
    });
    if (!port.url) throw new Error("public ports are not configured on this Instabox");
    const url = port.url.replace(/^http/, "ws");
    await api("PATCH", `/v1/machines/${id}`, { metadata: { ...meta, [URL_KEY]: url } });
  }

  /// After the answer has gone: waits for the sandbox, then writes `files`
  /// and publishes the port. Instabox takes no files at create, and a port
  /// published before the sandbox runs has no guest behind it to check.
  ///
  /// `mark` names the sandbox in [`MARK`], last: the image starts dray-serve
  /// only once that file says this sandbox's own id, so a serve token or
  /// cloud.json already on the disk it started from (a base, a snapshot) is
  /// never the one it runs on. By then both are the ones written here.
  function finish(op: Operation, meta: Record<string, string>, files: File[], resize: Resize | null = null, mark = files.length > 0) {
    background(async () => {
      try {
        let done = await settled(op);
        if (done.state === "failed") {
          console.error(`instabox ${op.machineId}: ${done.error?.code} ${done.error?.message}`);
          return;
        }
        if (resize) {
          // A plan that sizes no disk (Free's is fixed) refuses it; the size
          // alone still lands, and the disk stays as it came.
          await api("PATCH", `/v1/machines/${op.machineId}`, resize).catch(async (e) => {
            if (!(e instanceof ProviderError && resize.persistentDiskGiB && (e.status === 403 || e.status === 400))) throw e;
            console.error(`instabox ${op.machineId}: disk left as it came: ${e.code}`);
            const { persistentDiskGiB: _, ...spec } = resize;
            if (spec.vcpus) await api("PATCH", `/v1/machines/${op.machineId}`, spec);
          });
          done = await settled(await api<Operation>("POST", `/v1/machines/${op.machineId}/start`, {}));
          if (done.state === "failed") {
            console.error(`instabox ${op.machineId}: start after resize: ${done.error?.code} ${done.error?.message}`);
            return;
          }
        }
        for (const f of files) await write(op.machineId, f);
        if (mark) await write(op.machineId, { path: MARK, content: op.machineId });
        await publish(op.machineId, meta);
      } catch (e) {
        console.error(`instabox ${op.machineId}: setup failed`, e);
      }
    });
  }

  return {
    name: "instabox",

    async list() {
      return (await listCloud()).map(machine);
    },

    /// By id alone, never by name, and only a sandbox carrying Dray Cloud's
    /// metadata, so nothing this key made for anything else is touched.
    async get(id) {
      if (!MACHINE_ID.test(id)) return null;
      const s = await api<Sandbox>("GET", `/v1/machines/${id}`).catch((e) => {
        if (e instanceof ProviderError && e.status === 404) return null;
        throw e;
      });
      return s && s.metadata?.[CLOUD.key] === CLOUD.value && !gone(s) ? machine(s) : null;
    },

    async tagged(tag) {
      const [s] = await listCloud([[TAG, tag]]);
      return s ? machine(s) : null;
    },

    async create(files, tag, options = {}) {
      const meta = tag ? { [CLOUD.key]: CLOUD.value, [TAG]: tag } : { [CLOUD.key]: CLOUD.value };
      const { from, locked } = await source(options.image ?? plan.image);
      const spec = options.spec;
      const respec = spec && locked && (spec.vcpus !== locked.vcpus || spec.memMiB !== locked.memMiB) ? spec : null;
      // Instabox gives a create the disk its size comes with, so another disk
      // is set the way another size is: stopped, resized, then started.
      const disk = options.diskGiB ? { persistentDiskGiB: options.diskGiB } : null;
      const resize: Resize | null = respec || disk ? { ...respec, ...disk } : null;
      const sized = resize ? { desiredState: "stopped" } : spec;
      const body = { ...from, ...sized, metadata: meta, failFast: true };
      let op: Operation;
      try {
        op = await api<Operation>("POST", "/v1/machines", { ...body, autoSuspendAfterSeconds: plan.idleSeconds });
      } catch (e) {
        // A free plan's idle pause is fixed, and any other value is refused
        // with no sandbox made: take the plan's own.
        if (!(e instanceof ProviderError && e.code === "spec_not_allowed")) throw e;
        op = await api<Operation>("POST", "/v1/machines", body);
      }
      finish(op, meta, files, resize);
      return { id: op.machineId, state: "starting", url: null };
    },

    async snapshotState(name) {
      type Saved = { id: string; name: string; status: string };
      const { snapshots } = await api<{ snapshots: Saved[] }>("GET", "/v1/snapshots");
      const s = snapshots.filter((s) => s.name === name).at(-1);
      if (!s) return null;
      return s.status === "ready" ? "ready" : s.status === "failed" ? "failed" : "saving";
    },

    async deleteSnapshot(name) {
      const { snapshots } = await api<{ snapshots: { id: string; name: string }[] }>("GET", "/v1/snapshots");
      for (const s of snapshots.filter((s) => s.name === name)) {
        await api("DELETE", `/v1/snapshots/${s.id}`, undefined, { "X-Confirm-Delete": s.id });
      }
    },

    async resizeDisk(m, gib) {
      await api("PATCH", `/v1/machines/${m.id}`, { persistentDiskGiB: gib });
    },

    /// The workspace's `allowedSpecs`, read at most every ten minutes.
    async sizes() {
      if (sizesRead && Date.now() - sizesRead.at < 600_000) return sizesRead.specs;
      const { orgs } = await api<{ orgs: { allowedSpecs?: Spec[] }[] }>("GET", "/v1/orgs");
      const specs = (orgs[0]?.allowedSpecs ?? []).map(({ vcpus, memMiB }) => ({ vcpus, memMiB }));
      sizesRead = { at: Date.now(), specs };
      return specs;
    },

    async pause(m) {
      if (m.state === "stopped" || m.state === "stopping") return m;
      // Suspend keeps memory too, so the next message wakes it in seconds.
      await api("POST", `/v1/machines/${m.id}/suspend`, {});
      return { ...m, state: "stopping" };
    },

    /// Start takes a stopped sandbox and a suspended one alike.
    async resume(m) {
      await api("POST", `/v1/machines/${m.id}/start`, {});
      return { ...m, state: "starting" };
    },

    async delete(m) {
      // Instabox refuses a delete whose confirm header does not name the sandbox.
      await api("DELETE", `/v1/machines/${m.id}`, undefined, { "X-Confirm-Delete": m.id });
    },

    async keepAwake(m) {
      const ttlSeconds = Math.min(Math.max(plan.idleSeconds, 30), 3600);
      await api("PUT", `/v1/machines/${m.id}/activity-leases/${LEASE}`, { ttlSeconds });
    },

    async snapshot(m, name) {
      // A suspended machine can't be saved (409): it is woken, and saved live
      // when asked again, which the sweep does while no snapshot exists.
      const now = (await api<{ state: string }>("GET", `/v1/machines/${m.id}`)).state;
      if (now === "suspended") await api("POST", `/v1/machines/${m.id}/start`, {});
      if (now !== "running" && now !== "stopped") return { name, state: "saving" as const };
      const s = await api<{ name: string; status: "pending" | "ready" | "failed"; error?: string | { message?: string } }>(
        "POST",
        `/v1/machines/${m.id}/snapshots`,
        { name },
      );
      const state = s.status === "pending" ? "saving" : s.status;
      const error = typeof s.error === "string" ? s.error : s.error?.message;
      return error ? { name: s.name, state, error } : { name: s.name, state };
    },

    async fork(m) {
      // A fork keeps its source's metadata unless given its own, which drops
      // the tag and the source's URL; its files ride the copied disk.
      const meta = { [CLOUD.key]: CLOUD.value };
      const op = await api<Operation>("POST", `/v1/machines/${m.id}/fork`, { metadata: meta });
      // The copied files are its source's, which Dray wrote: marked as its own.
      finish(op, meta, [], null, true);
      return { id: op.machineId, state: "starting", url: null };
    },

    /// Read off the org's per-sandbox bill, the one place Instabox prices a
    /// sandbox's time: compute, disk and egress at list prices.
    async usage(m, window = {}) {
      const query = new URLSearchParams({ q: m.id, limit: "100" });
      if (window.since) query.set("from", window.since);
      if (window.until) query.set("to", window.until);
      type Row = { id: string; runningSeconds: number; computeUSD: number; diskUSD: number; egressUSD: number };
      const res = await api<{ from: string; to: string; machines: Row[] }>("GET", `/v1/usage/machines?${query}`);
      const row = res.machines.find((r) => r.id === m.id);
      return {
        since: res.from,
        until: res.to,
        seconds: row?.runningSeconds ?? 0,
        costUsd: row ? row.computeUSD + row.diskUSD + row.egressUSD : 0,
        running: m.state === "running",
      };
    },

    async savedSnapshot(name) {
      const { snapshots } = await api<{ snapshots: { name: string; status: string; error?: string | null }[] }>("GET", "/v1/snapshots");
      const s = snapshots.filter((s) => s.name === name).at(-1);
      if (!s) return null;
      const state = s.status === "ready" ? "ready" : s.status === "failed" ? "failed" : "saving";
      return s.error ? { name, state, error: s.error } : { name, state };
    },

    async stop(m) {
      if (m.state === "stopped" || m.state === "stopping") return m;
      await api("POST", `/v1/machines/${m.id}/stop`, {});
      return { ...m, state: "stopping" };
    },

    exec: (m, argv, opts) => exec(m.id, argv, opts),
  };
}
