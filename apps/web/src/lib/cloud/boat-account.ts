import { ProviderError } from "./provider.ts";

/// A user's own boat account (#1798): checking a credential they hand Dray,
/// and boat's OAuth ("Sign in with boat", docs.boat.dev/oauth-apps). Nothing
/// here stores anything; `connections.ts` does. No credential is ever put in
/// an error or a log line.

const API = () => process.env.BOAT_API_URL || "https://boat.dev/api/v1";
/// OAuth lives beside the API, not under it.
const OAUTH = () => process.env.BOAT_OAUTH_URL || "https://boat.dev/api/boat/oauth2";

/// New keys start `boat_`; older `box_` ones still work. A refresh token
/// (`boatrt_`) is not a key.
const KEY = /^(boat|box)_[A-Za-z0-9_-]{8,256}$/;
export const looksLikeBoatKey = (s: string) => KEY.test(s);

/// A boat org as a key's account names it: an id or a name, or `personal`.
const ORG = /^[A-Za-z0-9_. -]{1,100}$/;
export const looksLikeBoatOrg = (s: string) => ORG.test(s);

const ORG_REFUSALS = new Set(["api_key_org_mismatch", "not_org_member", "org_required", "ambiguous_org"]);

type BoatAnswer ={ status: number; json: { code?: string; message?: string; user?: { login?: string; accountStatus?: string } } };

async function get(path: string, credential: string, org: string | null): Promise<BoatAnswer> {
  const headers: Record<string, string> = { Authorization: `Bearer ${credential}` };
  if (org) headers["X-Boat-Org"] = org;
  const res = await fetch(`${API()}${path}`, { headers, cache: "no-store" }).catch(() => null);
  if (!res) throw new ProviderError(502, "provider_unreachable", "Couldn't reach boat. Try again in a moment.");
  return { status: res.status, json: await res.json().catch(() => ({})) };
}

/// Checks a credential against boat and answers whose it is. Two calls:
/// `/me` for the login, which needs `account.read`, and a one-row list of
/// Dray's sandboxes in `org`, which is what every machine call needs and so
/// the check that matters. A key scoped without `account.read` still passes,
/// with no login to show.
export async function checkBoat(credential: string, org: string | null): Promise<{ account: string | null }> {
  const me = await get("/me", credential, null);
  if (me.status === 401) throw new ProviderError(400, "invalid_key", "Boat didn't accept that key.");
  if (me.json.code === "api_key_expired") throw new ProviderError(400, "expired_key", "That boat key has expired.");
  const status = me.json.user?.accountStatus;
  if (status === "suspended" || status === "closed") {
    throw new ProviderError(400, "account_unusable", `That boat account is ${status}.`);
  }
  const account = me.status === 200 ? me.json.user?.login ?? null : null;

  const list = await get("/sandboxes?label=dray%3Dcloud&limit=1", credential, org);
  if (list.status === 200) return { account };
  if (list.status === 401) throw new ProviderError(400, "invalid_key", "Boat didn't accept that key.");
  const code = list.json.code ?? `http_${list.status}`;
  // `not_org_member` is what real boat answered an unknown org with; the
  // other three are from its docs.
  if (ORG_REFUSALS.has(code)) {
    throw new ProviderError(400, "org_refused", org ? `That key can't use the boat org “${org}”.` : "Boat wants an org named for that key.");
  }
  if (list.status === 403) throw new ProviderError(400, "missing_scope", "That key can't list sandboxes. Give it the sandbox scopes.");
  throw new ProviderError(502, "provider_error", `Boat answered ${list.status} (${code}).`);
}

/// What boat's OAuth asks for: everything `boat.ts` calls on a machine, and no
/// more. `sandbox.delete-own` rather than `sandbox.delete`, so Dray can only
/// delete what it made; `exec`, files and prompts are never asked for.
export const BOAT_SCOPES = [
  "account.read",
  "sandbox.read",
  "sandbox.create",
  "sandbox.resume",
  "sandbox.fork",
  "sandbox.update",
  "sandbox.stop",
  "sandbox.delete-own",
  "host",
  "snapshot.read",
].join(" ");

/// The OAuth app Dray registered with boat, or null until one exists. Its
/// redirect URI must be `<site>/api/sandbox-connections/boat/oauth/callback`.
export function boatOAuthApp(): { clientId: string; clientSecret: string } | null {
  const clientId = process.env.BOAT_OAUTH_CLIENT_ID;
  const clientSecret = process.env.BOAT_OAUTH_CLIENT_SECRET;
  return clientId && clientSecret ? { clientId, clientSecret } : null;
}

export function boatAuthorizeUrl(
  app: { clientId: string },
  redirect: string,
  state: string,
  challenge: string,
): string {
  const query = new URLSearchParams({
    response_type: "code",
    client_id: app.clientId,
    redirect_uri: redirect,
    scope: BOAT_SCOPES,
    state,
    code_challenge: challenge,
    code_challenge_method: "S256",
  });
  return `${OAUTH()}/authorize?${query}`;
}

export type BoatTokens = { access: string; refresh: string; expiresAt: Date; scope: string };

/// One call to boat's token endpoint. A refused grant (`invalid_grant`) means
/// the user must connect again, so it is a 401 the caller can say so with.
async function token(form: Record<string, string>): Promise<BoatTokens> {
  const app = boatOAuthApp();
  if (!app) throw new ProviderError(404, "oauth_unavailable", "Boat sign-in isn't set up.");
  const res = await fetch(`${OAUTH()}/token`, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ ...form, client_id: app.clientId, client_secret: app.clientSecret }),
    cache: "no-store",
  }).catch(() => null);
  if (!res) throw new ProviderError(502, "provider_unreachable", "Couldn't reach boat. Try again in a moment.");
  const json = await res.json().catch(() => ({}));
  if (!res.ok || typeof json.access_token !== "string" || typeof json.refresh_token !== "string") {
    if (json.error === "invalid_grant") {
      throw new ProviderError(401, "reconnect", "Boat ended Dray's access. Connect boat again.");
    }
    throw new ProviderError(502, "provider_error", `Boat's sign-in answered ${res.status} (${json.error ?? "no error"}).`);
  }
  const expiresIn = Number(json.expires_in) > 0 ? Number(json.expires_in) : 3600;
  return {
    access: json.access_token,
    refresh: json.refresh_token,
    expiresAt: new Date(Date.now() + expiresIn * 1000),
    scope: typeof json.scope === "string" ? json.scope : "",
  };
}

export const boatCodeForTokens = (code: string, redirect: string, verifier: string) =>
  token({ grant_type: "authorization_code", code, redirect_uri: redirect, code_verifier: verifier });

/// Boat rotates the refresh token on every use and ends the whole connection
/// when an old one comes back, so only one caller may refresh at a time.
export const refreshBoat = (refresh: string) => token({ grant_type: "refresh_token", refresh_token: refresh });

/// Best effort: the connection is gone on Dray's side whatever boat answers.
export async function revokeBoat(refresh: string): Promise<void> {
  const app = boatOAuthApp();
  if (!app) return;
  await fetch(`${OAUTH()}/revoke`, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body: new URLSearchParams({ token: refresh, client_id: app.clientId, client_secret: app.clientSecret }),
    cache: "no-store",
  }).catch(() => null);
}
