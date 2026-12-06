import { auth } from "@/lib/auth";
import { appSessionFor, bearer, seenFrom, userForAppToken } from "@/lib/link";
import { overLimit } from "@/lib/rate";

import type { Via } from "./account";
import { isProviderId, type ProviderId } from "./connections";
import { ProviderError } from "./provider";
import { vaultConfigured } from "./vault";

/// The signed-in user's id: a browser signed in to drayhq.com, or a Dray app
/// sending its own `app_session` credential, so any machine the user signs in
/// on reaches the same connections.
export async function signedInUser(req: Request): Promise<string | null> {
  const token = bearer(req);
  if (token) return (await userForAppToken(token))?.id ?? null;
  const session = await auth.api.getSession({ headers: req.headers });
  return session?.user.id ?? null;
}

/// [`signedInUser`] with where the call came from, for the Cloud log: the app
/// and the machine its sign-in named, or `web` for a browser on the site.
export async function signedIn(req: Request): Promise<{ userId: string; via: Via } | null> {
  const token = bearer(req);
  const seen = seenFrom(req);
  if (token) {
    const from = await appSessionFor(token);
    return from && { userId: from.userId, via: { app: from.app, machine: from.name, ...seen } };
  }
  const session = await auth.api.getSession({ headers: req.headers });
  return session ? { userId: session.user.id, via: { app: "web", machine: null, ...seen } } : null;
}

const error = (status: number, error: string, message?: string) =>
  Response.json(message ? { error, message } : { error }, { status });

/// Checks reach the provider with a key the caller chose, so they are counted:
/// enough for a person retrying, too few to test keys in bulk through Dray.
const CHECKS_PER_HOUR = 30;

type Ctx = { params: Promise<{ provider?: string }> };

/// Wraps a connections route: 404 while the vault has no key, 401 signed out,
/// 404 for a provider Dray has no connection for, 429 past the check budget,
/// and a provider's refusal turned into its answer. Any other failure is
/// logged by name alone: a JSON parse error's message quotes its input, which
/// here can be an opened secret.
export function connectionRoute<P extends ProviderId | null = ProviderId>(
  handler: (req: Request, userId: string, provider: P) => Promise<Response>,
  { checks = false } = {},
) {
  return async (req: Request, ctx: Ctx): Promise<Response> => {
    if (!vaultConfigured()) return new Response(null, { status: 404 });
    const named = (await ctx?.params)?.provider;
    if (named !== undefined && !isProviderId(named)) return error(404, "unknown_provider");
    const provider = (named ?? null) as P;
    const userId = await signedInUser(req);
    if (!userId) return error(401, "unauthorized");
    if (checks && (await overLimit(`sandbox-check:${userId}`, CHECKS_PER_HOUR, 3600))) {
      return error(429, "too_many_checks", "Too many checks. Try again in an hour.");
    }
    try {
      return await handler(req, userId, provider);
    } catch (e) {
      if (e instanceof ProviderError) return error(e.status, e.code, e.message);
      console.error(`sandbox connection ${provider ?? "list"}: ${e instanceof Error ? e.name : "error"}`);
      return error(500, "internal");
    }
  };
}
