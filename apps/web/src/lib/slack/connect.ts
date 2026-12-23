import { randomBytes, timingSafeEqual } from "node:crypto";

import { type Call, SlackError } from "./api.ts";
import { quiet } from "./app.ts";
import type { Store } from "./store.ts";

/// Adding Dray to a workspace, and connecting a person's Slack self to their
/// Dray account. Both send the browser to Slack and take it back with a code.
///
/// Who somebody is in Slack is always Slack's own word for the browser in
/// front of us, never a link's: a link naming a Slack person could be sent to
/// somebody else, whose machines that person would then be given.

export const SCOPES = [
  "app_mentions:read",
  "chat:write",
  "chat:write.customize",
  "reactions:write",
  // To read a thread at the moment Dray is mentioned in it. No channel event
  // is subscribed to.
  "channels:history",
  "groups:history",
];

const LIFE_MS = 10 * 60 * 1000;
export const COOKIE = "dray_slack";
const BOUND = "slack-state";
const TEAM = /^T[A-Z0-9]{1,31}$/;

export type ConnectDeps = {
  store: Store;
  site: string;
  clientId: string;
  clientSecret: string;
  origin: string;
  /// Slack's API with no token: both exchanges carry the client's secret.
  slack: Call;
  seal: (plain: string, bound: string) => string;
  open: (sealed: string, bound: string) => string;
  now?: () => number;
};

type State = { kind: "install" | "connect"; state: string; userId: string; orgId?: string; until: number };

/// How it went, as the page the browser lands on says it.
export type Result = "added" | "connected" | "cancelled" | "failed" | "expired" | "other_org" | "whole_org" | "not_added";

function away(d: ConnectDeps, to: URL, held: Omit<State, "until" | "state">): Response {
  const state = randomBytes(24).toString("base64url");
  to.searchParams.set("client_id", d.clientId);
  to.searchParams.set("state", state);
  const sealed = d.seal(JSON.stringify({ ...held, state, until: (d.now ?? Date.now)() + LIFE_MS } satisfies State), BOUND);
  return new Response(null, { status: 302, headers: { location: to.toString(), "set-cookie": cookie(d, sealed, LIFE_MS / 1000) } });
}

function cookie(d: ConnectDeps, value: string, age: number) {
  const secure = d.origin.startsWith("https:") ? "; Secure" : "";
  return `${COOKIE}=${value}; Path=/api/slack; Max-Age=${age}; HttpOnly; SameSite=Lax${secure}`;
}

function landed(d: ConnectDeps, result: Result): Response {
  return new Response(null, { status: 302, headers: { location: `${d.origin}/slack?result=${result}`, "set-cookie": cookie(d, "", 0) } });
}

/// Sends an org's owner or admin, already checked, to add Dray to a workspace.
export function startInstall(d: ConnectDeps, userId: string, orgId: string): Response {
  const to = new URL(`${d.site}/oauth/v2/authorize`);
  to.searchParams.set("scope", SCOPES.join(","));
  to.searchParams.set("redirect_uri", `${d.origin}/api/slack/install/callback`);
  return away(d, to, { kind: "install", userId, orgId });
}

export function startConnect(d: ConnectDeps, userId: string, team: string | null): Response {
  const to = new URL(`${d.site}/openid/connect/authorize`);
  to.searchParams.set("response_type", "code");
  // Who they are, and neither name nor email.
  to.searchParams.set("scope", "openid");
  to.searchParams.set("redirect_uri", `${d.origin}/api/slack/connect/callback`);
  if (team && TEAM.test(team)) to.searchParams.set("team", team);
  return away(d, to, { kind: "connect", userId });
}

/// The state this browser left with, where it matches the one Slack brought
/// back and the same Dray account is still signed in.
function heldState(d: ConnectDeps, req: Request, kind: State["kind"], userId: string | null): State | null {
  const sealed = new RegExp(`(?:^|;\\s*)${COOKIE}=([^;]+)`).exec(req.headers.get("cookie") ?? "")?.[1];
  if (!sealed || !userId) return null;
  try {
    const held = JSON.parse(d.open(sealed, BOUND)) as State;
    const given = Buffer.from(new URL(req.url).searchParams.get("state") ?? "");
    const wanted = Buffer.from(held.state);
    const same = given.length === wanted.length && timingSafeEqual(given, wanted);
    return same && held.kind === kind && held.userId === userId && held.until > (d.now ?? Date.now)() ? held : null;
  } catch {
    return null;
  }
}

async function finish(d: ConnectDeps, req: Request, kind: State["kind"], userId: string | null, take: (code: string, held: State) => Promise<Result>) {
  const held = heldState(d, req, kind, userId);
  if (!held) return landed(d, "expired");
  const params = new URL(req.url).searchParams;
  const code = params.get("code");
  if (!code) return landed(d, params.get("error") === "access_denied" ? "cancelled" : "failed");
  try {
    return landed(d, await take(code, held));
  } catch (e) {
    quiet(kind)(e);
    return landed(d, "failed");
  }
}

export function finishInstall(d: ConnectDeps, req: Request, userId: string | null, managesOrg: (orgId: string) => Promise<boolean>): Promise<Response> {
  return finish(d, req, "install", userId, async (code, held) => {
    // Asked again: they may have lost the role while Slack had them.
    if (!held.orgId || !(await managesOrg(held.orgId))) return "failed";
    const said = await d.slack("oauth.v2.access", {
      client_id: d.clientId,
      client_secret: d.clientSecret,
      code,
      redirect_uri: `${d.origin}/api/slack/install/callback`,
    });
    if (said.is_enterprise_install) return "whole_org";
    const team = said.team?.id;
    if (!TEAM.test(team) || !said.access_token || !said.bot_user_id) throw new SlackError("malformed");
    const before = await d.store.workspace(team);
    // Whoever may add an app in Slack must not thereby take over another
    // org's defaults.
    if (before && before.orgId !== held.orgId) return "other_org";
    await d.store.putWorkspace({
      team,
      name: String(said.team.name ?? ""),
      orgId: held.orgId,
      addedBy: held.userId,
      botUser: said.bot_user_id,
      token: d.seal(said.access_token, `slack:${team}`),
    });
    if (said.authed_user?.id) await d.store.putPerson({ team, user: said.authed_user.id, userId: held.userId });
    return "added";
  });
}

export function finishConnect(d: ConnectDeps, req: Request, userId: string | null): Promise<Response> {
  return finish(d, req, "connect", userId, async (code, held) => {
    const said = await d.slack("openid.connect.token", {
      client_id: d.clientId,
      client_secret: d.clientSecret,
      code,
      redirect_uri: `${d.origin}/api/slack/connect/callback`,
    });
    // Straight from Slack over TLS, which is what vouches for it: OpenID
    // Connect Core 3.1.3.7 lets a client skip the signature then.
    const claims = JSON.parse(Buffer.from(String(said.id_token).split(".")[1] ?? "", "base64url").toString());
    const [team, user] = [claims["https://slack.com/team_id"], claims["https://slack.com/user_id"]];
    if (claims.aud !== d.clientId || !TEAM.test(team) || !user) throw new SlackError("malformed");
    if (!(await d.store.workspace(team))) return "not_added";
    await d.store.putPerson({ team, user, userId: held.userId });
    return "connected";
  });
}
