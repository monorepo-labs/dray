import { type CreateOptions, type File, type Machine, type Plan, type Provider, ProviderError, type State } from "./provider.ts";

/// Dray Cloud on boat: one sandbox per machine, each labelled `dray=cloud` and
/// listed by label, so nothing here keeps state. Calls checked against
/// https://docs.boat.dev/api/v1 and its OpenAPI file.

/// A sandbox as boat answers it. Only the fields Dray Cloud reads; boat sends
/// many more, and a partial one (a fork's or resume's answer) can lack any of
/// these but `id`.
type Sandbox = {
  id: string;
  state?: string;
  labels?: Record<string, string>;
  subdomain?: string | null;
};

const LABEL = { dray: "cloud" };
/// Carries `create`'s tag. A fork is labelled afresh, so it never has one.
const TAG_LABEL = "dray-tag";
const SANDBOX_ID = /^bx_[23456789abcdefghjkmnpqrstuvwxyz]{8}$/;

const STATES: Record<string, State> = {
  init: "starting",
  provisioning: "starting",
  provisioned: "starting",
  cloning: "starting",
  ready: "running",
  idle: "running",
  running: "running",
  archiving: "stopping",
  archived: "stopped",
  error: "error",
  cancelled: "error",
};

const stateOf = (state: string | undefined): State => STATES[state ?? ""] ?? "starting";

export type BoatConfig = {
  apiKey: string;
  apiUrl?: string;
  /// Sent as `X-Boat-Org` where boat reads it: list, create and saved snapshots.
  org?: string;
  plan: Plan;
  /// Runs work after the answer has gone (Next's `after`), for re-hosting the port.
  background: (task: () => Promise<void>) => void;
};

export function boatProvider({ apiKey, apiUrl, org, plan, background }: BoatConfig): Provider {
  const base = apiUrl || "https://boat.dev/api/v1";

  /// One boat call. A call by sandbox id needs no org.
  async function boat<T>(
    method: string,
    path: string,
    body?: unknown,
    withOrg = false,
    extra: Record<string, string> = {},
  ): Promise<T> {
    const headers: Record<string, string> = {
      Authorization: `Bearer ${apiKey}`,
      "Content-Type": "application/json",
      ...extra,
    };
    if (withOrg && org) headers["X-Boat-Org"] = org;
    const res = await fetch(`${base}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      cache: "no-store",
    }).catch((e: Error) => {
      throw new ProviderError(502, "boat_unreachable", e.message);
    });
    const json = await res.json().catch(() => ({}));
    if (!res.ok) {
      throw new ProviderError(res.status, json.code ?? `http_${res.status}`, json.message ?? res.statusText);
    }
    return json as T;
  }

  /// `url` is null until boat assigns the sandbox its subdomain; a fork's first
  /// answer can come before that.
  const machine = (s: Sandbox, subdomain = s.subdomain): Machine => ({
    id: s.id,
    state: stateOf(s.state),
    url: subdomain ? `wss://${subdomain}-${plan.port}.on.boat.dev` : null,
  });

  async function listLabelled(): Promise<Sandbox[]> {
    const out: Sandbox[] = [];
    let cursor: string | null = null;
    do {
      const query = new URLSearchParams({ label: "dray=cloud", limit: "200" });
      if (cursor) query.set("cursor", cursor);
      const page: { sandboxes: Sandbox[]; pageInfo?: { hasMore: boolean; nextCursor: string | null } } =
        await boat("GET", `/sandboxes?${query}`, undefined, true);
      out.push(...page.sandboxes);
      cursor = page.pageInfo?.hasMore ? page.pageInfo.nextCursor : null;
    } while (cursor);
    // Boat reports a cancelled create once and then forgets it, so it is no machine.
    return out.filter((s) => s.state !== "cancelled");
  }

  const hostedPort = { port: plan.port, public: true, localhost: true };

  /// Hosts the serve port once the sandbox has a machine, after the answer has
  /// gone: boat refuses to host a port on a sandbox still provisioning. Needed
  /// on every create, not only where hosting failed: a create's `localhost`
  /// relay never starts, so the URL answers 502 until the port is hosted again
  /// on the running machine (#1003). A fork takes no hosted ports at all.
  function hostWhenUp(id: string) {
    background(async () => {
      try {
        for (let i = 0; i < 30; i++) {
          const { sandbox } = await boat<{ sandbox: Sandbox }>("GET", `/sandboxes/${id}`);
          const state = stateOf(sandbox.state);
          if (state === "running") {
            await boat("POST", `/sandboxes/${id}/host`, hostedPort);
            return;
          }
          if (state !== "starting") return;
          await new Promise((r) => setTimeout(r, 2000));
        }
        console.error(`boat ${id}: still starting after 60s, port ${plan.port} not hosted`);
      } catch (e) {
        console.error(`boat ${id}: hosting port ${plan.port} failed`, e);
      }
    });
  }

  return {
    name: "boat",

    async list() {
      return (await listLabelled()).map((s) => machine(s));
    },

    /// Read off the label list rather than `GET /sandboxes/{id}`, so a sandbox
    /// this key made for anything else is never touched.
    async get(id) {
      if (!SANDBOX_ID.test(id)) return null;
      const s = (await listLabelled()).find((s) => s.id === id);
      return s ? machine(s) : null;
    },

    async tagged(tag) {
      const s = (await listLabelled()).find((s) => s.labels?.[TAG_LABEL] === tag);
      return s ? machine(s) : null;
    },

    /// Boat names no sizes here, so `spec` is not read.
    async create(files: File[], tag?: string, options: CreateOptions = {}) {
      const image = options.image ?? plan.image;
      if (!image) throw new ProviderError(500, "no_image", "No machine image is set for this boat account.");
      const res = await boat<{ sandbox: Sandbox; hostedPorts?: { url?: string }[] }>(
        "POST",
        "/sandboxes",
        {
          from: image,
          noEnv: true,
          labels: tag ? { ...LABEL, [TAG_LABEL]: tag } : LABEL,
          ttlSeconds: plan.idleSeconds,
          hostedPorts: [hostedPort],
          files,
        },
        true,
      );
      hostWhenUp(res.sandbox.id);
      // A fresh create can answer before its subdomain is assigned; the hosted
      // port's URL already carries it.
      const fromUrl = res.hostedPorts?.[0]?.url?.match(/^https:\/\/([a-z0-9-]+)-\d+\.on\.boat\.dev/)?.[1];
      return machine(res.sandbox, res.sandbox.subdomain ?? fromUrl);
    },

    async pause(m) {
      const res = await boat<{ sandbox?: Sandbox | null }>("POST", `/sandboxes/${m.id}/stop`);
      return { ...m, state: stateOf(res.sandbox?.state ?? "archiving") };
    },

    async resume(m) {
      const res = await boat<{ sandbox?: Sandbox | null }>("POST", `/sandboxes/${m.id}/resume`, {
        ttlSeconds: plan.idleSeconds,
      });
      // Boat keeps a hosted port across a resume, so this is only a repair: a
      // create whose hosting failed gets a second chance on its next start.
      hostWhenUp(m.id);
      return { ...m, state: stateOf(res.sandbox?.state ?? "provisioning") };
    },

    async delete(m) {
      // Boat refuses a delete whose confirm header does not name the sandbox.
      await boat("DELETE", `/sandboxes/${m.id}`, undefined, false, { "X-Ascii-Confirm-Delete": m.id });
    },

    async keepAwake(m) {
      await boat("PATCH", `/sandboxes/${m.id}`, { ttlSeconds: plan.idleSeconds });
    },

    async snapshot(m, name) {
      const res = await boat<{ snapshot: { name: string; status: "saving" | "ready" | "failed"; error?: string } }>(
        "POST",
        "/saved-snapshots",
        { sandboxId: m.id, name },
        true,
      );
      const { status, error } = res.snapshot;
      return error ? { name: res.snapshot.name, state: status, error } : { name: res.snapshot.name, state: status };
    },

    async fork(m) {
      // The fork never takes the source's labels, so it is labelled again, and
      // the source's serve token and cloud.json ride its disk.
      const res = await boat<{ id: string; status?: string; sandbox?: Sandbox | null }>(
        "POST",
        `/sandboxes/${m.id}/fork`,
        { labels: LABEL, ttlSeconds: plan.idleSeconds },
      );
      const forked = res.sandbox ?? { id: res.id, state: "provisioning" };
      hostWhenUp(forked.id);
      return machine(forked);
    },

    async usage(m, window = {}) {
      const query = new URLSearchParams();
      if (window.since) query.set("since", window.since);
      if (window.until) query.set("until", window.until);
      const q = query.size ? `?${query}` : "";
      const res = await boat<{ since: string; until: string; seconds: number; dollars: number; running: boolean }>(
        "GET",
        `/sandboxes/${m.id}/usage${q}`,
      );
      return { since: res.since, until: res.until, seconds: res.seconds, costUsd: res.dollars, running: res.running };
    },
  };
}
