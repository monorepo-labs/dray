import type { File, Machine, Plan, Provider, Spec, State, Usage } from "./provider.ts";
import { ProviderError } from "./provider.ts";

/// An in-memory provider for tests. Machines start `starting` and stay there
/// until a test moves them with `set`; `tick` runs a fake clock that meters
/// every running machine. Every call lands in `calls`.

type Held = Machine & { spec?: Spec; diskGiB?: number; files: File[]; image: string; seconds: number; awake: number; forkOf?: string; tag?: string };
export type Call = { op: string; id?: string; arg?: unknown };

export function fakeProvider(plan: Plan) {
  const held = new Map<string, Held>();
  const images = new Set([plan.image]);
  const saving = new Set<string>();
  const calls: Call[] = [];
  let n = 0;
  let clock = Date.parse("2026-11-01T00:00:00Z");
  let failure: ProviderError | null = null;

  const view = ({ id, state, url }: Held): Machine => ({ id, state, url });

  /// Logs the call, throws a queued failure, and finds the machine it names.
  function enter(op: string, id?: string, arg?: unknown) {
    calls.push({ op, id, arg });
    if (failure) {
      const e = failure;
      failure = null;
      throw e;
    }
    if (id === undefined) return undefined;
    const m = held.get(id);
    if (!m) throw new ProviderError(404, "not_found", `no machine ${id}`);
    return m;
  }

  function add(image: string, files: File[], forkOf?: string): Held {
    n++;
    const m: Held = { id: `m_${n}`, state: "starting", url: `wss://fake-${n}.test`, files, image, seconds: 0, awake: 0, forkOf };
    held.set(m.id, m);
    return m;
  }

  const provider: Provider = {
    name: "fake",

    async list() {
      enter("list");
      return [...held.values()].map(view);
    },

    async get(id) {
      enter("get", undefined, id);
      const m = held.get(id);
      return m ? view(m) : null;
    },

    async create(files, tag, options = {}) {
      enter("create", undefined, files);
      const m = add(options.image ?? plan.image, files);
      m.spec = options.spec;
      m.diskGiB = options.diskGiB ?? 20;
      m.tag = tag;
      return view(m);
    },

    async tagged(tag) {
      enter("tagged", undefined, tag);
      const m = [...held.values()].find((m) => m.tag === tag);
      return m ? view(m) : null;
    },

    async pause(m) {
      const h = enter("pause", m.id)!;
      h.state = "stopping";
      return view(h);
    },

    async resume(m) {
      const h = enter("resume", m.id)!;
      if (h.state !== "stopped") throw new ProviderError(409, "not_stopped", `${m.id} is ${h.state}`);
      h.state = "starting";
      return view(h);
    },

    async delete(m) {
      enter("delete", m.id);
      held.delete(m.id);
    },

    async keepAwake(m) {
      enter("keepAwake", m.id)!.awake++;
    },

    async snapshot(m, name) {
      enter("snapshot", m.id, name);
      images.add(name);
      return { name, state: saving.has(name) ? "saving" : "ready" };
    },

    async snapshotState(name) {
      enter("snapshotState", undefined, name);
      return saving.has(name) ? "saving" : images.has(name) ? "ready" : null;
    },

    async deleteSnapshot(name) {
      enter("deleteSnapshot", undefined, name);
      images.delete(name);
    },

    async resizeDisk(m, gib) {
      enter("resizeDisk", m.id, gib)!.diskGiB = gib;
    },

    async fork(m) {
      const h = enter("fork", m.id)!;
      return view(add(h.image, h.files, h.id));
    },

    async usage(m, window = {}): Promise<Usage> {
      const h = enter("usage", m.id, window)!;
      return {
        since: window.since ?? new Date(0).toISOString(),
        until: window.until ?? new Date(clock).toISOString(),
        seconds: h.seconds,
        costUsd: h.seconds / 100_000,
        running: h.state === "running",
      };
    },
  };

  return {
    provider,
    calls,
    /// What the fake holds behind a machine: its files, image, meter and keep-awakes.
    held: (id: string) => held.get(id),
    set(id: string, state: State) {
      held.get(id)!.state = state;
    },
    /// Advances the clock; every running machine's meter moves with it.
    tick(seconds: number) {
      clock += seconds * 1000;
      for (const m of held.values()) if (m.state === "running") m.seconds += seconds;
    },
    /// The next call throws this, the way a provider refusing or out of reach does.
    failNext(e: ProviderError) {
      failure = e;
    },
    images,
    /// Snapshots under these names read `saving` until taken out; the rest are ready at once.
    saving,
  };
}
