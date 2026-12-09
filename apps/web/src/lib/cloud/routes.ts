import { after } from "next/server";
import { advanceBuilds } from "./account.ts";
import { boatProvider } from "./boat.ts";
import { answer, archived, bearer, botGithubToken, type Cloud, githubToken, heartbeat, machineRoute, PLAN, sweep } from "./cloud.ts";
import { signedInUser } from "./connection-routes";
import { instaboxProvider } from "./instabox.ts";
import type { Provider } from "./provider.ts";
import { r2FromEnv } from "./r2.ts";
import { origin } from "../origin.ts";

import { resumeByToken, wakeDue } from "./machines.ts";

export { deleteMachine, listMachines, resumeMachine, startMachine } from "./machines.ts";

/// The provider this deployment names in `DRAY_CLOUD_PROVIDER` (boat when
/// unset), or null when it is unknown or its key is missing. `background`
/// runs a provider's after-the-answer work: Next's `after` in a request.
function providerFromEnv(background: (task: () => Promise<void>) => void = after): Provider | null {
  switch (process.env.DRAY_CLOUD_PROVIDER || "boat") {
    case "boat":
      if (!process.env.BOAT_API_KEY) return null;
      return boatProvider({
        apiKey: process.env.BOAT_API_KEY,
        apiUrl: process.env.BOAT_API_URL,
        org: process.env.BOAT_ORG,
        plan: PLAN,
        background,
      });
    case "instabox":
      if (!process.env.INSTABOX_API_KEY) return null;
      return instaboxProvider({
        apiKey: process.env.INSTABOX_API_KEY,
        apiUrl: process.env.INSTABOX_API_URL,
        plan: PLAN,
        background,
      });
    default:
      return null;
  }
}

/// The provider for base builds, which run inside an `after` of their own:
/// one nested in it is not allowed, so its background work just runs.
export const buildProvider = () =>
  providerFromEnv((task) => {
    void task();
  });

/// Dray Cloud as this deployment has it, or null without a provider or
/// `DRAY_CLOUD_SECRET`. Env is read per request, so nothing is cached from build.
export function cloudFromEnv(): Cloud | null {
  const provider = providerFromEnv();
  const secret = process.env.DRAY_CLOUD_SECRET;
  return provider && secret ? { provider, secret, r2: r2FromEnv() } : null;
}

const error = (status: number, error: string, message?: string) =>
  Response.json(message ? { error, message } : { error }, { status });

/// Wraps a route the signed-in user calls: 404 where Cloud isn't set up, 401
/// signed out, and a refusal turned into its answer.
export function userRoute<P>(handler: (req: Request, cloud: Cloud, userId: string, params: P) => Promise<unknown>) {
  return async (req: Request, ctx: { params: Promise<P> }) => {
    const cloud = cloudFromEnv();
    if (!cloud) return new Response(null, { status: 404 });
    const userId = await signedInUser(req);
    if (!userId) return error(401, "unauthorized");
    const params = (await ctx?.params) ?? ({} as P);
    return answer(cloud.provider.name, async () => Response.json(await handler(req, cloud, userId, params)));
  };
}

export const heartbeatRoute = machineRoute(cloudFromEnv, heartbeat);
export const archivedRoute = machineRoute(cloudFromEnv, archived);
export const botGithubTokenRoute = machineRoute(cloudFromEnv, botGithubToken);

export async function githubTokenRoute(req: Request) {
  const cloud = cloudFromEnv();
  if (!cloud) return new Response(null, { status: 404 });
  return answer(cloud.provider.name, () => githubToken(cloud, req));
}

/// Vercel's cron, with its `CRON_SECRET`: every user's machines, and every
/// base build in flight.
export async function sweepRoute(req: Request) {
  const cloud = cloudFromEnv();
  const secret = process.env.CRON_SECRET;
  if (!cloud || !secret) return new Response(null, { status: 404 });
  if (bearer(req) !== secret) return error(401, "unauthorized");
  return answer(cloud.provider.name, async () => {
    await sweep(cloud);
    await advanceBuilds(buildProvider());
    return new Response(null, { status: 204 });
  });
}

/// Vercel's minute cron, with its `CRON_SECRET`: wakes paused bots for their
/// routines. Apart from the sweep, since it reads one table and the sweep
/// lists every provider machine.
export async function wakeRoute(req: Request) {
  const cloud = cloudFromEnv();
  const secret = process.env.CRON_SECRET;
  if (!cloud || !secret) return new Response(null, { status: 404 });
  if (bearer(req) !== secret) return error(401, "unauthorized");
  return answer(cloud.provider.name, async () => {
    await wakeDue(cloud, new URL(req.url).origin);
    return new Response(null, { status: 204 });
  });
}

/// A machine's own wake for a client holding its serve token (`resumeByToken`).
export async function tokenResumeRoute(req: Request) {
  const cloud = cloudFromEnv();
  if (!cloud) return new Response(null, { status: 404 });
  const body = await req.json().catch(() => null);
  return answer(cloud.provider.name, async () =>
    Response.json(await resumeByToken(cloud, bearer(req), body?.sandbox, origin(req))),
  );
}
