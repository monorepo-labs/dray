import { pool } from "../db.ts";
import { boatProvider } from "./boat.ts";
import { type BoatTokens, checkBoat, looksLikeBoatKey, looksLikeBoatOrg, refreshBoat, revokeBoat } from "./boat-account.ts";
import { PLAN } from "./cloud.ts";
import { type Plan, type Provider, ProviderError } from "./provider.ts";
import { open, seal } from "./vault.ts";

/// A user's own sandbox provider accounts (#1798): Dray makes their task
/// machines there, on their bill. One connection per provider per user, on
/// their Dray account, so every machine and phone they sign in on can use it.
/// The credential is sealed in `sandbox_connection.secret` and opened only to
/// call the provider; nothing here returns, logs or puts it in an error.
/// Plain Node, so tests load it without Next.

export const PROVIDERS = ["boat"] as const;
export type ProviderId = (typeof PROVIDERS)[number];
export const isProviderId = (s: string): s is ProviderId => (PROVIDERS as readonly string[]).includes(s);

/// What a client may see of a connection: never the credential.
export type ConnectionView = {
  provider: ProviderId;
  method: "api_key" | "oauth";
  hint: string | null;
  account: string | null;
  org: string | null;
  scope: string | null;
  checkedAt: Date | null;
  /// The provider's code for why the last check or refresh failed; null while it works.
  lastError: string | null;
  createdAt: Date;
};

type Row = ConnectionView & { secret: string; accessExpiresAt: Date | null };
type OAuthSecret = { access: string; refresh: string };

/// Bound into every seal, so a secret copied onto another row will not open.
const bound = (userId: string, provider: string) => `sandbox:${provider}:${userId}`;

const VIEW = `provider, method, hint, account, org, scope, "checkedAt", "lastError", "createdAt"`;

export async function listConnections(userId: string): Promise<ConnectionView[]> {
  const { rows } = await pool.query<ConnectionView>(
    `select ${VIEW} from sandbox_connection where "userId" = $1 order by provider`,
    [userId],
  );
  return rows;
}

async function save(
  userId: string,
  provider: ProviderId,
  fields: { method: "api_key" | "oauth"; secret: string; hint: string | null; account: string | null; org: string | null; scope: string | null; accessExpiresAt: Date | null; lastError: string | null },
): Promise<ConnectionView> {
  const { rows } = await pool.query<ConnectionView>(
    `insert into sandbox_connection
       (id, "userId", provider, method, secret, hint, account, org, scope, "accessExpiresAt", "lastError", "checkedAt", "createdAt", "updatedAt")
     values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::text, case when $11::text is null then now() end, now(), now())
     on conflict ("userId", provider) do update set
       method = excluded.method, secret = excluded.secret, hint = excluded.hint, account = excluded.account,
       org = excluded.org, scope = excluded.scope, "accessExpiresAt" = excluded."accessExpiresAt",
       "lastError" = excluded."lastError", "checkedAt" = excluded."checkedAt", "createdAt" = now(), "updatedAt" = now()
     returning ${VIEW}`,
    [
      crypto.randomUUID(),
      userId,
      provider,
      fields.method,
      fields.secret,
      fields.hint,
      fields.account,
      fields.org,
      fields.scope,
      fields.accessExpiresAt,
      fields.lastError,
    ],
  );
  return rows[0];
}

/// Drops what a replaced or removed OAuth connection held at the provider.
async function revokeHeld(userId: string, row: { method: string; secret: string; provider: string } | undefined) {
  if (row?.method !== "oauth") return;
  try {
    const { refresh } = JSON.parse(open(row.secret, bound(userId, row.provider))) as OAuthSecret;
    await revokeBoat(refresh);
  } catch {
    // A secret that no longer opens has nothing left to revoke.
  }
}

async function held(userId: string, provider: ProviderId): Promise<Row | undefined> {
  const { rows } = await pool.query<Row>(
    `select ${VIEW}, secret, "accessExpiresAt" from sandbox_connection where "userId" = $1 and provider = $2`,
    [userId, provider],
  );
  return rows[0];
}

function readOrg(org: unknown): string | null {
  if (org === undefined || org === null || org === "") return null;
  if (typeof org !== "string" || !looksLikeBoatOrg(org.trim())) throw new ProviderError(400, "invalid_org", "That isn't a boat org.");
  return org.trim();
}

/// Checks an API key against the provider and saves it, replacing whatever
/// connection the user had there. A key the provider refuses is never saved.
export async function connectWithKey(userId: string, provider: ProviderId, apiKey: unknown, org: unknown): Promise<ConnectionView> {
  const key = typeof apiKey === "string" ? apiKey.trim() : "";
  if (!looksLikeBoatKey(key)) throw new ProviderError(400, "invalid_key_shape", "That isn't a boat API key. New ones start with boat_.");
  const where = readOrg(org);
  const { account } = await checkBoat(key, where);
  const before = await held(userId, provider);
  const saved = await save(userId, provider, {
    method: "api_key",
    secret: seal(key, bound(userId, provider)),
    hint: key.slice(-4),
    account,
    org: where,
    scope: null,
    accessExpiresAt: null,
    lastError: null,
  });
  await revokeHeld(userId, before);
  return saved;
}

/// Saves what boat's OAuth handed back. A grant that works but leaves boat
/// unsure which org to bill (several picked on the consent page) is still
/// saved, unchecked, so the user can name one with `setOrg`. An earlier grant
/// is not revoked: boat may read revoking it as disconnecting Dray outright,
/// which would take the new grant with it.
export async function connectWithOAuth(userId: string, provider: ProviderId, tokens: BoatTokens): Promise<{ connection: ConnectionView; needsOrg: boolean }> {
  let account: string | null = null;
  let needsOrg = false;
  try {
    ({ account } = await checkBoat(tokens.access, null));
  } catch (e) {
    if (!(e instanceof ProviderError && e.code === "org_refused")) throw e;
    needsOrg = true;
  }
  const connection = await save(userId, provider, {
    method: "oauth",
    secret: seal(JSON.stringify({ access: tokens.access, refresh: tokens.refresh } satisfies OAuthSecret), bound(userId, provider)),
    hint: null,
    account,
    org: null,
    scope: tokens.scope,
    accessExpiresAt: tokens.expiresAt,
    lastError: needsOrg ? "org_refused" : null,
  });
  return { connection, needsOrg };
}

/// Moves an existing connection to another org, checked before it is kept.
export async function setOrg(userId: string, provider: ProviderId, org: unknown): Promise<ConnectionView | null> {
  const where = readOrg(org);
  const credential = await credentialFor(userId, provider);
  if (!credential) return null;
  const { account } = await checkBoat(credential.secret, where);
  const { rows } = await pool.query<ConnectionView>(
    `update sandbox_connection set org = $3, account = coalesce($4, account), "lastError" = null, "checkedAt" = now(), "updatedAt" = now()
      where "userId" = $1 and provider = $2 returning ${VIEW}`,
    [userId, provider, where, account],
  );
  return rows[0] ?? null;
}

/// Keeps the provider's refusal on the row, so a list can say a connection
/// stopped working without asking the provider again. Only a refusal: boat out
/// of reach (5xx) says nothing about the credential.
async function noteRefusal(userId: string, provider: ProviderId, e: unknown) {
  if (!(e instanceof ProviderError) || e.status >= 500) return;
  await pool.query(
    `update sandbox_connection set "lastError" = $3, "checkedAt" = now(), "updatedAt" = now() where "userId" = $1 and provider = $2`,
    [userId, provider, e.code],
  );
}

/// Asks the provider again whether the saved credential works. A refusal is
/// thrown, noted on the row and the connection kept, so the user sees why and
/// can replace it.
export async function testConnection(userId: string, provider: ProviderId): Promise<ConnectionView | null> {
  let account: string | null;
  try {
    const credential = await credentialFor(userId, provider);
    if (!credential) return null;
    ({ account } = await checkBoat(credential.secret, credential.org));
  } catch (e) {
    await noteRefusal(userId, provider, e);
    throw e;
  }
  const { rows } = await pool.query<ConnectionView>(
    `update sandbox_connection set account = coalesce($3, account), "lastError" = null, "checkedAt" = now(), "updatedAt" = now()
      where "userId" = $1 and provider = $2 returning ${VIEW}`,
    [userId, provider, account],
  );
  return rows[0] ?? null;
}

/// Forgets the connection, and revokes an OAuth grant at the provider. Machines
/// already made there stay the user's, on their account.
export async function removeConnection(userId: string, provider: ProviderId): Promise<boolean> {
  const { rows } = await pool.query<{ method: string; secret: string; provider: string }>(
    `delete from sandbox_connection where "userId" = $1 and provider = $2 returning method, secret, provider`,
    [userId, provider],
  );
  await revokeHeld(userId, rows[0]);
  return rows.length > 0;
}

/// Refresh this long before an access token lapses, so a call never carries
/// one that dies on the way.
const EARLY_MS = 2 * 60 * 1000;

/// The credential to call the provider with, opened. An OAuth access token
/// near its end is refreshed first, under a row lock: boat rotates refresh
/// tokens and ends the whole connection when a used one comes back, so two
/// requests refreshing at once would disconnect the user.
async function credentialFor(userId: string, provider: ProviderId): Promise<{ secret: string; org: string | null } | null> {
  const row = await held(userId, provider);
  if (!row) return null;
  const b = bound(userId, provider);
  if (row.method === "api_key") return { secret: open(row.secret, b), org: row.org };
  const fresh = (r: Pick<Row, "accessExpiresAt">) => !!r.accessExpiresAt && r.accessExpiresAt.getTime() - Date.now() > EARLY_MS;
  if (fresh(row)) return { secret: (JSON.parse(open(row.secret, b)) as OAuthSecret).access, org: row.org };

  const client = await pool.connect();
  try {
    await client.query("begin");
    const { rows } = await client.query<Row>(
      `select secret, org, "accessExpiresAt" from sandbox_connection
        where "userId" = $1 and provider = $2 and method = 'oauth' for update`,
      [userId, provider],
    );
    const locked = rows[0];
    if (!locked) {
      await client.query("rollback");
      return null;
    }
    const tokens = JSON.parse(open(locked.secret, b)) as OAuthSecret;
    // Another request refreshed while this one waited on the lock.
    if (fresh(locked)) {
      await client.query("commit");
      return { secret: tokens.access, org: locked.org };
    }
    const next = await refreshBoat(tokens.refresh);
    await client.query(
      `update sandbox_connection set secret = $3, scope = $4, "accessExpiresAt" = $5, "updatedAt" = now()
        where "userId" = $1 and provider = $2`,
      [userId, provider, seal(JSON.stringify({ access: next.access, refresh: next.refresh } satisfies OAuthSecret), b), next.scope, next.expiresAt],
    );
    await client.query("commit");
    return { secret: next.access, org: locked.org };
  } catch (e) {
    await client.query("rollback").catch(() => {});
    throw e;
  } finally {
    client.release();
  }
}

/// The plan for machines on a user's own account. `BOAT_BYO_IMAGE` is a share
/// code (`bsh_…`) for Dray's saved image: a user's account cannot start from
/// Dray's snapshot by name, only through a code Dray's account shares.
export function byoPlan(): Plan {
  return { ...PLAN, image: process.env.BOAT_BYO_IMAGE ?? "" };
}

/// The user's own provider account as a Dray Cloud `Provider`, or null with no
/// connection there. Built per request, since an OAuth token lives an hour.
export async function providerForUser(
  userId: string,
  provider: ProviderId,
  background: (task: () => Promise<void>) => void,
): Promise<Provider | null> {
  const credential = await credentialFor(userId, provider).catch(async (e) => {
    await noteRefusal(userId, provider, e);
    throw e;
  });
  if (!credential) return null;
  return boatProvider({
    apiKey: credential.secret,
    apiUrl: process.env.BOAT_API_URL,
    org: credential.org ?? undefined,
    plan: byoPlan(),
    background,
  });
}
