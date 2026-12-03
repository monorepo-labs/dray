import { createHash, randomBytes } from "node:crypto";

import { auth } from "@/lib/auth";
import { pool } from "@/lib/db";
import { hashSecret, newSecret } from "@/lib/link";
import { origin } from "@/lib/origin";

import { boatAuthorizeUrl, boatCodeForTokens, boatOAuthApp } from "./boat-account";
import { connectWithOAuth } from "./connections";
import { ProviderError } from "./provider";
import { vaultConfigured } from "./vault";

/// Connecting boat by OAuth (#1798), in the browser: start sends the signed-in
/// user to boat's consent page, the callback saves what boat hands back. The
/// state and PKCE verifier sit in Better Auth's `verification` table, keyed by
/// the state's hash, for ten minutes and one use.

const STATE_LIFE_SECS = 10 * 60;
const PATH = "/api/sandbox-connections/boat/oauth";
/// Where the browser lands after. A page for it is the design work's.
const DONE = "/app/account";

const redirectUri = (req: Request) => `${origin(req)}${PATH}/callback`;
const usable = (provider: string) => provider === "boat" && !!boatOAuthApp() && vaultConfigured();
const browserUser = async (req: Request) => (await auth.api.getSession({ headers: req.headers }))?.user.id ?? null;

export async function startOAuth(req: Request, provider: string): Promise<Response> {
  const app = boatOAuthApp();
  if (!app || !usable(provider)) return new Response(null, { status: 404 });
  const userId = await browserUser(req);
  if (!userId) return Response.redirect(`${origin(req)}/login?next=${encodeURIComponent(PATH)}`, 302);
  const state = newSecret("");
  const verifier = randomBytes(32).toString("base64url");
  await pool.query(
    `insert into verification (id, identifier, value, "expiresAt", "createdAt", "updatedAt")
     values ($1, $2, $3, now() + make_interval(secs => $4), now(), now())`,
    [crypto.randomUUID(), `sandbox-oauth:${hashSecret(state)}`, JSON.stringify({ userId, verifier }), STATE_LIFE_SECS],
  );
  const challenge = createHash("sha256").update(verifier).digest("base64url");
  return Response.redirect(boatAuthorizeUrl(app, redirectUri(req), state, challenge), 302);
}

export async function finishOAuth(req: Request, provider: string): Promise<Response> {
  if (!usable(provider)) return new Response(null, { status: 404 });
  const params = new URL(req.url).searchParams;
  const done = (result: string, error?: string) => {
    const to = new URL(DONE, origin(req));
    to.searchParams.set("sandbox", "boat");
    to.searchParams.set("result", result);
    if (error) to.searchParams.set("error", error);
    return Response.redirect(to.toString(), 302);
  };

  const { rows } = await pool.query<{ value: string; live: boolean }>(
    `delete from verification where identifier = $1 returning value, "expiresAt" > now() as live`,
    [`sandbox-oauth:${hashSecret(params.get("state") ?? "")}`],
  );
  if (!rows[0]?.live) return done("failed", "invalid_state");
  const held = JSON.parse(rows[0].value) as { userId: string; verifier: string };
  // The state names who started; finishing in another account's browser
  // would hand that account the grant.
  if ((await browserUser(req)) !== held.userId) return done("failed", "wrong_user");
  if (params.get("error")) return done(params.get("error") === "access_denied" ? "cancelled" : "failed", params.get("error")!);
  const code = params.get("code");
  if (!code) return done("failed", "no_code");

  try {
    const tokens = await boatCodeForTokens(code, redirectUri(req), held.verifier);
    const { needsOrg } = await connectWithOAuth(held.userId, "boat", tokens);
    return done(needsOrg ? "needs_org" : "connected");
  } catch (e) {
    if (e instanceof ProviderError) return done("failed", e.code);
    console.error(`boat oauth: ${e instanceof Error ? e.name : "error"}`);
    return done("failed", "internal");
  }
}
