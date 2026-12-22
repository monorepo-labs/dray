import { auth } from "@/lib/auth";
import { open, seal, vaultConfigured } from "@/lib/cloud/vault";
import { bearer, serverForToken } from "@/lib/link";
import { origin } from "@/lib/origin";

import { access } from "./access";
import { slackApi } from "./api";
import { SlackApp } from "./app";
import type { ConnectDeps } from "./connect";
import type { Door } from "./http";
import { POLICY } from "./policy";
import { MemoryStore, type Store } from "./store";

const held = globalThis as { draySlackStore?: MemoryStore };

/// Slack's store. There are no tables yet, so a deployed site has none and
/// every Slack route answers 404. `SLACK_STORE=memory` gives `next dev` one
/// that is gone with the process.
function store(): Store | null {
  if (process.env.NODE_ENV === "production" || process.env.SLACK_STORE !== "memory") return null;
  return (held.draySlackStore ??= new MemoryStore());
}

export type Slack = Door & { connect: ConnectDeps };

/// Everything the routes need, or null while Slack is off here.
export function slack(req: Request): Slack | null {
  const { SLACK_CLIENT_ID: clientId, SLACK_CLIENT_SECRET: clientSecret, SLACK_SIGNING_SECRET: signingSecret } = process.env;
  const kept = store();
  if (!kept || !clientId || !clientSecret || !signingSecret || !vaultConfigured()) return null;
  const site = process.env.SLACK_SITE ?? "https://slack.com";
  const base = { store: kept, seal, open, origin: origin(req) };
  const app = new SlackApp({
    ...base,
    access,
    policy: POLICY,
    slack: (token) => slackApi(site, token),
    secret: signingSecret,
    anywhere: process.env.NODE_ENV !== "production",
  });
  return { app, signingSecret, connect: { ...base, site, clientId, clientSecret, slack: slackApi(site, null) } };
}

export const OFF = () => Response.json({ error: "slack_off" }, { status: 404 });

export async function signedIn(req: Request): Promise<string | null> {
  return (await auth.api.getSession({ headers: req.headers }))?.user.id ?? null;
}

/// To sign in, and back to where they were going.
export function toLogin(req: Request): Response {
  const { pathname, search } = new URL(req.url);
  return new Response(null, { status: 302, headers: { location: `${origin(req)}/login?next=${encodeURIComponent(pathname + search)}` } });
}

/// The linked machine calling, by the credential its link gave it.
export async function machineOf(req: Request): Promise<string | null> {
  const token = bearer(req);
  return token ? ((await serverForToken(token, req))?.id ?? null) : null;
}

export async function jsonOf(req: Request): Promise<Record<string, unknown>> {
  const said = await req.json().catch(() => null);
  return said && typeof said === "object" && !Array.isArray(said) ? said : {};
}
