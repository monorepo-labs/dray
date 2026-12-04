import { createHash, createHmac, timingSafeEqual } from "node:crypto";
import { appConfigured, GitHubError } from "./github-app.ts";
import { bind, isSlug, mint, readGrant, RepoRefused } from "./github.ts";
import { type Plan, type Provider, ProviderError } from "./provider.ts";

/// Dray Cloud's control plane: one machine per task, rented from a `Provider`
/// and listed from it, so nothing here keeps state. The contract is issue #857.
/// Plain Node, no Next import, so tests can drive it against the fake provider.

export const PLAN: Plan = { image: "dray-cloud", port: 7317, idleSeconds: 900 };

/// Derived, never stored. A machine holds both values from its create on, and
/// forks and resumes keep them, so changing `DRAY_CLOUD_SECRET` strands the
/// whole pool: rotating means deleting every Dray Cloud machine with it.
const derive = (secret: string, what: string) =>
  createHmac("sha256", secret).update(what).digest("hex");

function same(a: string, b: string) {
  const hash = (s: string) => createHash("sha256").update(s).digest();
  return timingSafeEqual(hash(a), hash(b));
}

function bearer(req: Request) {
  const auth = req.headers.get("authorization") ?? "";
  return auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";
}

const error = (status: number, error: string, message?: string) =>
  Response.json(message ? { error, message } : { error }, { status });

export type Cloud = { provider: Provider; serveToken: string; machineSecret: string; grantKey: string };
/// `grant` is a machine's GitHub grant, which its handler checks itself.
type Who = "client" | "machine" | "grant";

/// Builds `route` over a provider picker, which answers null when the
/// deployment names no usable provider.
export function cloudRoute(pick: () => Provider | null) {
  /// Wraps a route: 404 while `DRAY_CLOUD_KEY` is unset, 401 for the wrong
  /// bearer, and the provider's failures turned into an answer. Env is read
  /// per request so a route never caches a value from build time.
  return function route<C>(who: Who, handler: (req: Request, cloud: Cloud, ctx: C) => Promise<Response>) {
    return async (req: Request, ctx: C) => {
      const key = process.env.DRAY_CLOUD_KEY;
      if (!key) return new Response(null, { status: 404 });
      const secret = process.env.DRAY_CLOUD_SECRET;
      const provider = pick();
      if (!secret || !provider) return error(500, "misconfigured");
      const cloud = {
        provider,
        serveToken: derive(secret, "serve-token"),
        machineSecret: derive(secret, "machine"),
        grantKey: derive(secret, "github-grant"),
      };
      if (who !== "grant" && !same(bearer(req), who === "client" ? key : cloud.machineSecret)) {
        return error(401, "unauthorized");
      }
      try {
        return await handler(req, cloud, ctx);
      } catch (e) {
        if (e instanceof RepoRefused) return error(409, "github", e.message);
        if (e instanceof GitHubError) {
          console.error(`github ${e.status}: ${e.message}`);
          return error(502, "github_unavailable", e.message);
        }
        if (!(e instanceof ProviderError)) throw e;
        console.error(`${provider.name} ${e.status} ${e.code}: ${e.message}`);
        // A missing machine, a state conflict and a start limit mean something
        // to the client; anything else is the provider or its key failing.
        const status = [404, 409, 429].includes(e.status) ? e.status : 502;
        return error(status, e.code, e.message);
      }
    };
  };
}

export async function machines({ provider, serveToken }: Cloud) {
  return { token: serveToken, machines: await provider.list() };
}

/// A new machine for one task, created from the saved image. Never shared,
/// so a task's checkout, agents and memory are its own. `origin` is where the
/// machine heartbeats back to. With `{repo}` in `body` and the GitHub App set
/// up, the machine is bound to that repo for GitHub tokens (#1792), its grant
/// tagged on the machine so it dies with it. Without the app it starts as
/// before, so Cloud keeps working until the app exists: public repos clone,
/// nothing pushes.
export async function startMachine({ provider, serveToken, machineSecret, grantKey }: Cloud, origin: string, body?: unknown) {
  const repo = (body as { repo?: unknown } | null)?.repo;
  if (repo !== undefined && repo !== null && !isSlug(repo)) return error(400, "invalid_repo");
  let github: Awaited<ReturnType<typeof bind>> | undefined;
  if (repo && appConfigured()) {
    // Until machines belong to accounts (#1016), the shared key acts for one.
    const owner = process.env.DRAY_CLOUD_OWNER;
    if (!owner) return error(500, "misconfigured", "DRAY_CLOUD_OWNER is unset");
    github = await bind(owner, repo, grantKey);
  }
  const cloudJson = {
    url: `${origin}/api/cloud`,
    secret: machineSecret,
    ...(github && { github: { grant: github.grant, author: github.author } }),
  };
  const machine = await provider.create(
    [
      { path: ".dray/serve-token", content: serveToken },
      { path: ".dray/cloud.json", content: JSON.stringify(cloudJson) },
    ],
    github?.nonce,
  );
  return Response.json({ machine });
}

/// Trades a machine's grant for a token on its one repo. Only a machine up
/// under the grant's tag may: a stopped or deleted one's grant is dead.
export async function githubToken({ provider, grantKey }: Cloud, req: Request) {
  if (!appConfigured()) return new Response(null, { status: 404 });
  const grant = readGrant(bearer(req), grantKey);
  if (!grant) return error(401, "unauthorized");
  const alive = async (tag: string) => {
    const m = await provider.tagged(tag);
    return m?.state === "starting" || m?.state === "running";
  };
  return Response.json(await mint(grant, alive));
}

/// The Claude login of the user a machine's grant names, for that machine's
/// agents to hold in memory. Same checks as a GitHub token: only a machine up
/// under the grant's tag. 404 where the user has signed Cloud into no Claude.
export async function claudeToken({ provider, grantKey }: Cloud, req: Request) {
  const grant = readGrant(bearer(req), grantKey);
  if (!grant) return error(401, "unauthorized");
  const m = await provider.tagged(grant.n);
  if (m?.state !== "starting" && m?.state !== "running") return error(401, "unauthorized");
  // Loaded here, so the plane's tests run without Postgres.
  const { claudeTokenFor } = await import("./agent-login.ts");
  const token = await claudeTokenFor(grant.u);
  return token ? Response.json({ token }) : error(404, "not_signed_in", "Sign Cloud in to Claude in Settings › Cloud.");
}

export async function resumeMachine({ provider }: Cloud, id: string) {
  const m = await provider.get(id);
  if (!m) return error(404, "not_found");
  if (m.state === "running" || m.state === "starting") return Response.json({ machine: m });
  return Response.json({ machine: await provider.resume(m) });
}

export async function stopMachine({ provider }: Cloud, id: string) {
  const m = await provider.get(id);
  if (!m) return error(404, "not_found");
  return Response.json({ machine: await provider.pause(m) });
}

/// Deletes a settled task's machine for good. One already gone answers the
/// same, so the app can ask again after a failure without reading the list.
export async function deleteMachine({ provider }: Cloud, id: string) {
  const m = await provider.get(id);
  if (m) await provider.delete(m);
  return new Response(null, { status: 204 });
}

/// A busy machine pushes its auto-pause out again; an idle one lets it run.
/// The body's `sandbox` names the machine: the wire predates this seam.
export async function heartbeat({ provider }: Cloud, req: Request) {
  const body = await req.json().catch(() => null);
  if (typeof body?.sandbox !== "string" || typeof body?.busy !== "boolean") {
    return error(400, "invalid_body");
  }
  if (body.busy) {
    const m = await provider.get(body.sandbox);
    if (m && (m.state === "starting" || m.state === "running")) await provider.keepAwake(m);
  }
  return new Response(null, { status: 204 });
}
