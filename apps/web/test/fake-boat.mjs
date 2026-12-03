import { createHash } from "node:crypto";
import { createServer } from "node:http";

/// A stand-in for boat's API (https://docs.boat.dev/api/v1), enough for the
/// Dray Cloud control plane. It refuses what boat's OpenAPI file refuses —
/// an unknown body key, a missing bearer, a bad file entry — so a call drifting
/// from the spec fails here rather than in production.

const CREATE_KEYS = new Set([
  "type", "ttlSeconds", "labels", "env", "environment", "noEnv", "snapshots", "monitoring",
  "failFast", "count", "setupScript", "name", "visibility", "hostedPorts", "files", "org", "teamId", "from",
]);
const FORK_KEYS = new Set(["labels", "failFast", "monitoring", "env", "environment", "noEnv", "type", "ttlSeconds"]);
const RESUME_KEYS = new Set(["failFast", "type", "env", "environment", "noEnv", "ttlSeconds"]);
const HOST_KEYS = new Set(["port", "public", "localhost", "title"]);
const PATCH_KEYS = new Set(["name", "ttlSeconds", "subdomain"]);
const STOP_KEYS = new Set(["force"]);
const SAVE_KEYS = new Set(["sandboxId", "name"]);
const USAGE_KEYS = new Set(["since", "until"]);
const SAVED_NAME = /^[a-z0-9][a-z0-9-]{0,62}$/;
const RUNNING = new Set(["ready", "idle", "running"]);

const words = ["frazil", "pneuma", "rallye", "otter", "swift", "harbor", "lumen", "quill"];
const alphabet = "23456789abcdefghjkmnpqrstuvwxyz";

/// Starts the fake. `key` is the bearer it accepts (`keys` takes more), `org`
/// the `X-Boat-Org` it expects on list and create, `images` what a create may
/// start `from`. With `oauth: {clientId, clientSecret}` it also plays boat's
/// OAuth server, rotating refresh tokens and counting any reused one, the
/// thing that ends a real connection. Every call lands in `calls`.
export async function fakeBoat({ key, org, pageSize = 2, login = "octo", images = ["dray-cloud"], oauth }) {
  const sandboxes = new Map();
  const saved = new Map();
  const calls = [];
  const keys = new Set([key]);
  const codes = new Map();
  const refreshes = new Map();
  const grants = { issued: 0, refreshed: 0, reused: 0, revoked: [] };
  let n = 0;
  let drops = 0;
  let clock = Date.parse("2026-11-01T00:00:00Z");
  const now = () => new Date((clock += 1000)).toISOString();
  const mint = () => {
    n++;
    let id = "bx_";
    for (let i = 0; i < 8; i++) id += alphabet[(n * 7 + i * 3) % alphabet.length];
    return id;
  };

  function add(fields) {
    const id = mint();
    const s = {
      id,
      name: `Sandbox ${n}`,
      state: "provisioning",
      labels: {},
      subdomain: `${words[n % words.length]}-${words[(n + 3) % words.length]}-${n}`,
      createdAt: now(),
      stoppedAt: null,
      dataExpiredAt: null,
      ttlSeconds: 3600,
      hosted: [],
      desktopAvailable: false,
      snapshotAvailable: false,
      ...fields,
    };
    sandboxes.set(id, s);
    return s;
  }

  const view = ({ hosted, files, owner, ...s }) => s;

  function issue(scope) {
    grants.issued++;
    const access = `boat_oauth${grants.issued}${"a".repeat(16)}`;
    const refresh = `boatrt_${grants.issued}${"r".repeat(16)}`;
    keys.add(access);
    refreshes.set(refresh, { access, scope, used: false });
    return { access_token: access, token_type: "Bearer", expires_in: 3600, refresh_token: refresh, scope };
  }

  /// Boat's token and revoke endpoints, form-encoded as boat takes them.
  function oauthCall(res, path, raw) {
    const form = new URLSearchParams(raw);
    const fail = (status, error) => ok(res, status, { error, error_description: error });
    if (path.endsWith("/revoke")) {
      const held = refreshes.get(form.get("token"));
      grants.revoked.push(form.get("token"));
      if (held) keys.delete(held.access);
      refreshes.delete(form.get("token"));
      return ok(res, 200, {});
    }
    if (!oauth || form.get("client_id") !== oauth.clientId || form.get("client_secret") !== oauth.clientSecret) {
      return fail(401, "invalid_client");
    }
    if (form.get("grant_type") === "authorization_code") {
      const held = codes.get(form.get("code"));
      codes.delete(form.get("code"));
      const proof = createHash("sha256").update(form.get("code_verifier") ?? "").digest("base64url");
      if (!held || held.redirect !== form.get("redirect_uri") || held.challenge !== proof) return fail(400, "invalid_grant");
      return ok(res, 200, issue(held.scope));
    }
    if (form.get("grant_type") === "refresh_token") {
      const held = refreshes.get(form.get("refresh_token"));
      if (!held) return fail(400, "invalid_grant");
      if (held.used) {
        grants.reused++;
        return fail(400, "invalid_grant");
      }
      held.used = true;
      grants.refreshed++;
      // The old access token stops at once.
      keys.delete(held.access);
      return ok(res, 200, issue(held.scope));
    }
    return fail(400, "unsupported_grant_type");
  }
  const ok = (res, status, body) => {
    res.writeHead(status, { "Content-Type": "application/json" });
    res.end(JSON.stringify(body));
  };
  const fail = (res, status, code, message = code) =>
    ok(res, status, { ok: false, type: "sandbox.error", status, code, message, error: { code, message, status }, requestId: "req_fake" });
  const unknown = (body, allowed) => Object.keys(body ?? {}).find((k) => !allowed.has(k));

  const server = createServer(async (req, res) => {
    let raw = "";
    for await (const chunk of req) raw += chunk;
    const url = new URL(req.url, "http://boat");
    const path = url.pathname.replace(/^\/api\/v1/, "");
    let body;
    try {
      body = raw && !url.pathname.startsWith("/api/boat/oauth2/") ? JSON.parse(raw) : undefined;
    } catch {
      return fail(res, 400, "invalid_json");
    }
    const call = { method: req.method, path, query: url.search, body, org: req.headers["x-boat-org"] };
    calls.push(call);
    res.on("finish", () => (call.status = res.statusCode));
    if (drops > 0) {
      drops--;
      return req.socket.destroy();
    }

    if (url.pathname.startsWith("/api/boat/oauth2/") && req.method === "POST") return oauthCall(res, url.pathname, raw);

    const bearer = (req.headers.authorization ?? "").replace(/^Bearer /, "");
    if (!keys.has(bearer)) return fail(res, 401, "unauthorized");
    // A key made for one org is refused any other; with none named, boat
    // takes the active wallet, which this fake answers only for `org`.
    const named = req.headers["x-boat-org"];
    const orgRefused = () =>
      named === org ? false : named ? fail(res, 403, "api_key_org_mismatch") : fail(res, 400, "wrong_org");

    if (path === "/me" && req.method === "GET") {
      return ok(res, 200, { ok: true, type: "user.info", user: { id: "u_1", login, accountStatus: "active" } });
    }

    if (path === "/sandboxes" && req.method === "GET") {
      if (orgRefused() !== false) return;
      const known = new Set(["org", "limit", "cursor", "sort", "state", "name", "namePrefix", "stoppedBefore", "dataExpired", "label", "include"]);
      const bad = [...url.searchParams.keys()].find((k) => !known.has(k));
      if (bad) return fail(res, 400, "invalid_query", bad);
      const labels = url.searchParams.getAll("label").map((l) => l.split("="));
      const all = [...sandboxes.values()]
        .filter((s) => labels.every(([k, v]) => s.labels[k] === v))
        .reverse();
      const start = Number(url.searchParams.get("cursor") ?? 0);
      const page = all.slice(start, start + pageSize);
      const hasMore = start + pageSize < all.length;
      return ok(res, 200, {
        ok: true,
        type: "sandbox.list",
        sandboxes: page.map(view),
        pageInfo: { nextCursor: hasMore ? String(start + pageSize) : null, hasMore, limit: pageSize },
      });
    }

    if (path === "/sandboxes" && req.method === "POST") {
      if (orgRefused() !== false) return;
      const bad = unknown(body, CREATE_KEYS);
      if (bad) return fail(res, 400, "invalid_request", bad);
      if (body.from && !images.includes(body.from)) return fail(res, 404, "snapshot_not_found");
      for (const f of body.files ?? []) {
        if (typeof f.path !== "string" || typeof f.content !== "string") return fail(res, 400, "invalid_files");
      }
      for (const p of body.hostedPorts ?? []) {
        if (unknown(p, HOST_KEYS) || typeof p.port !== "number") return fail(res, 400, "invalid_hosted_ports");
      }
      const s = add({ labels: body.labels ?? {}, ttlSeconds: body.ttlSeconds, files: body.files ?? [], noEnv: body.noEnv, from: body.from, owner: bearer });
      s.hosted = (body.hostedPorts ?? []).map((p) => ({ ...p }));
      return ok(res, 202, {
        ok: true,
        type: "sandbox.created",
        status: "provisioning",
        ttlSeconds: s.ttlSeconds,
        // A fresh create can answer before its subdomain is assigned.
        sandbox: { ...view(s), subdomain: null },
        hostedPorts: s.hosted.map((p) => ({
          port: p.port,
          url: `https://${s.subdomain}-${p.port}.on.boat.dev`,
          access: p.public ? "public" : "private",
          isProtected: !p.public,
          localhost: !!p.localhost,
        })),
      });
    }

    if (path === "/saved-snapshots" && req.method === "POST") {
      const bad = unknown(body, SAVE_KEYS);
      if (bad) return fail(res, 400, "invalid_request", bad);
      if (typeof body?.name !== "string" || !SAVED_NAME.test(body.name)) return fail(res, 400, "invalid_name");
      const source = sandboxes.get(body.sandboxId);
      if (!source) return fail(res, 404, "not_found");
      const snapshot = { name: body.name, status: "saving", sourceSandboxId: source.id, createdAt: now() };
      saved.set(body.name, snapshot);
      return ok(res, 202, { ok: true, type: "snapshot.saved.saving", status: "saving", snapshot });
    }

    const m = path.match(/^\/sandboxes\/(bx_[a-z0-9]{8})(?:\/(fork|resume|stop|host|usage))?$/);
    const s = m && sandboxes.get(m[1]);
    if (!s) return fail(res, 404, "not_found");
    const action = m[2];

    if (!action && req.method === "GET") {
      // Each read moves a starting sandbox on, so a poll ends.
      if (s.state === "provisioning") s.state = "ready";
      return ok(res, 200, { ok: true, type: "sandbox.info", sandbox: view(s) });
    }
    if (!action && req.method === "DELETE") {
      // Boat takes a delete only where the confirm header names the sandbox.
      if (req.headers["x-ascii-confirm-delete"] !== s.id) return fail(res, 409, "delete_confirmation_required");
      sandboxes.delete(s.id);
      return ok(res, 202, {
        ok: true,
        type: "sandbox.deleting",
        operation: { id: `bdop_${"0".repeat(32)}`, kind: "sandbox", targetId: s.id, reason: "explicit", status: "pending" },
      });
    }
    if (!action && req.method === "PATCH") {
      const bad = unknown(body, PATCH_KEYS);
      if (bad) return fail(res, 400, "invalid_request", bad);
      if (body.ttlSeconds !== undefined) s.ttlSeconds = body.ttlSeconds;
      return ok(res, 200, { ok: true, type: "sandbox.updated", sandbox: view(s) });
    }
    if (action === "usage" && req.method === "GET") {
      const bad = [...url.searchParams.keys()].find((k) => !USAGE_KEYS.has(k));
      if (bad) return fail(res, 400, "invalid_query", bad);
      const seconds = s.usedSeconds ?? 0;
      return ok(res, 200, {
        ok: true,
        type: "sandbox.usage",
        sandboxId: s.id,
        sandboxType: "default",
        billingMultiplier: 1,
        since: url.searchParams.get("since") ?? s.createdAt,
        until: url.searchParams.get("until") ?? now(),
        seconds,
        dollars: seconds / 100000,
        secondsPerDollar: 100000,
        running: RUNNING.has(s.state),
      });
    }
    if (req.method !== "POST") return fail(res, 405, "method_not_allowed");

    if (action === "fork") {
      const bad = unknown(body, FORK_KEYS);
      if (bad) return fail(res, 400, "invalid_request", bad);
      // The fork takes the disk, never the source's labels or hosted ports.
      const f = add({ labels: body?.labels ?? {}, ttlSeconds: body?.ttlSeconds ?? 3600, forkOf: s.id });
      return ok(res, 202, { ok: true, type: "sandbox.forking", id: f.id, status: "forking", sandbox: { ...view(f), subdomain: null } });
    }
    if (action === "resume") {
      const bad = unknown(body, RESUME_KEYS);
      if (bad) return fail(res, 400, "invalid_request", bad);
      if (s.dataExpiredAt) return fail(res, 409, "snapshot_data_expired");
      if (body?.ttlSeconds !== undefined) s.ttlSeconds = body.ttlSeconds;
      s.state = "provisioning";
      s.stoppedAt = null;
      return ok(res, 202, { ok: true, type: "sandbox.resuming", id: s.id, status: "resuming", sandbox: view(s) });
    }
    if (action === "stop") {
      const bad = unknown(body, STOP_KEYS);
      if (bad) return fail(res, 400, "invalid_request", bad);
      if (s.state === "archived") return ok(res, 200, { ok: true, type: "sandbox.stopped", id: s.id, status: "archived", sandbox: view(s) });
      s.state = "archiving";
      return ok(res, 202, { ok: true, type: "sandbox.stopping", id: s.id, status: "archiving", sandbox: view(s) });
    }
    if (action === "host") {
      const bad = unknown(body, HOST_KEYS);
      if (bad || typeof body?.port !== "number") return fail(res, 400, "invalid_request", bad);
      if (!RUNNING.has(s.state)) return fail(res, 400, "machine_not_running");
      s.hosted = [...s.hosted.filter((p) => p.port !== body.port), { ...body }];
      return ok(res, 200, { ok: true, type: "port.hosted", success: true, port: body.port, url: `https://${s.subdomain}-${body.port}.on.boat.dev`, access: body.public ? "public" : "private", isProtected: !body.public, localhost: !!body.localhost });
    }
    return fail(res, 404, "not_found");
  });

  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  return {
    url: `http://127.0.0.1:${server.address().port}/api/v1`,
    oauthUrl: `http://127.0.0.1:${server.address().port}/api/boat/oauth2`,
    sandboxes,
    saved,
    calls,
    add,
    now,
    /// Hangs up on the next call without answering, the way a refused
    /// connection or a dropped socket looks to fetch.
    dropNext: () => drops++,
    keys,
    grants,
    /// Live refresh tokens; clearing it is boat ending every grant.
    refreshes,
    /// What boat's consent page does once the user allows: a one-time code
    /// for the authorize URL Dray sent the browser to.
    authorize(href) {
      const q = new URL(href).searchParams;
      if (!oauth || q.get("client_id") !== oauth.clientId || q.get("code_challenge_method") !== "S256") {
        throw new Error(`bad authorize request: ${href}`);
      }
      const code = `code_${codes.size + grants.issued}_${Math.random().toString(36).slice(2)}`;
      codes.set(code, { challenge: q.get("code_challenge"), redirect: q.get("redirect_uri"), scope: q.get("scope") });
      return code;
    },
    close: () => new Promise((r) => server.close(r)),
  };
}
