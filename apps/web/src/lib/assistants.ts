import { timingSafeEqual } from "node:crypto";

import type { PoolClient } from "pg";

import { auth } from "./auth";
import { pool } from "./db";
import { hashSecret, SERVER_LINK_LIVE } from "./link";
import { ASSISTANT_IDLE_DAYS, FULL, MCP_ORIGIN, MCP_RESOURCE, READ } from "./mcp-oauth";

/// How long a server may reach the service on one ticket, and how long the
/// service may pass a person's calls to one server on one permit. The permit's
/// life is the longest someone dropped from an org keeps a way in.
export const TICKET_LIFE_SECS = 10 * 60;
export const PERMIT_LIFE_SECS = 60;

const DEVICE_GRANT = "urn:ietf:params:oauth:grant-type:device_code";
/// Codes one address may ask for in ten minutes.
export const CODES_PER_CALLER = 300;

/// How long an assistant's registration outlives its last use or its sign-out.
const REGISTRATION_DAYS = 90;

/// A JWT the service or a server checks against `/api/auth/jwks`. `use` keeps
/// the two kinds apart, so neither passes for the other.
async function sign(use: "mcp-link" | "mcp-permit", life: number, claims: Record<string, unknown>) {
  const now = Math.floor(Date.now() / 1000);
  const { token } = await auth.api.signJWT({ body: { payload: { use, iat: now, exp: now + life, ...claims } } });
  return token;
}

/// What a linked server shows the service to hold its line open.
export async function serverTicket(serverId: string) {
  return {
    url: MCP_ORIGIN,
    ticket: await sign("mcp-link", TICKET_LIFE_SECS, { sub: serverId, aud: MCP_ORIGIN }),
    expiresIn: TICKET_LIFE_SECS,
  };
}

/// Whether `presented` is the secret this site shares with the service.
export function isService(presented: string | null): boolean {
  const secret = process.env.MCP_SERVICE_SECRET;
  if (!secret || !presented) return false;
  return timingSafeEqual(Buffer.from(hashSecret(secret)), Buffer.from(hashSecret(presented)));
}

export type Reachable = { id: string; name: string; org: string; seenAt: Date };

/// The servers `userId` may use from an assistant: on the allow list, and
/// still a member of its org. Leaving an org leaves the allow-list row behind
/// on purpose, so the membership join is what makes it count. Given a
/// connection, only the ones it reaches.
export async function serversFor(userId: string, connectionId: string | null = null): Promise<Reachable[]> {
  const { rows } = await pool.query<Reachable>(
    `select s.id, s.name, o.name as org, s."lastUsedAt" as "seenAt"
       from server_access a
       join server s on s.id = a."serverId"
       join organization o on o.id = s."organizationId"
      where a."userId" = $1 and s."tokenHash" is not null and ${SERVER_LINK_LIVE}
        and exists (select 1 from member m where m."organizationId" = s."organizationId" and m."userId" = $1)
        and ($2::text is null or exists (select 1 from connection_server p where p."connectionId" = $2 and (p."serverId" is null or p."serverId" = s.id)))
      order by s.name, s.id`,
    [userId, connectionId],
  );
  return rows;
}

/// Who an assistant's token belongs to, what it may do, and a permit for each
/// server it reaches; null for a token that is spent, signed out or not ours.
/// The consent row is the sign-in itself, so a token outliving it is no use.
/// Marks the sign-in used, at most once an hour.
export async function assistantSession(token: string) {
  const { rows } = await pool.query<{
    tokenId: string;
    consentId: string;
    userId: string;
    name: string;
    email: string;
    client: string | null;
    scopes: unknown;
    allowed: unknown;
    resources: unknown;
    refreshId: string | null;
    stale: boolean;
  }>(
    `select t.id as "tokenId", k.id as "consentId", u.id as "userId", u.name, u.email, c.name as client,
            t.scopes, k.scopes as allowed, t.resources, t."refreshId",
            k."updatedAt" < now() - interval '1 hour' as stale
       from "oauthAccessToken" t
       join "oauthConsent" k on k."clientId" = t."clientId" and k."userId" = t."userId"
       join "oauthClient" c on c."clientId" = t."clientId"
       join "user" u on u.id = t."userId"
      where t.token = $1 and t.revoked is null and t."expiresAt" > now() and c.disabled is not true`,
    [storedToken(token)],
  );
  const row = rows[0];
  if (!row) return null;
  const resources = list(row.resources);
  if (resources.length && !resources.includes(MCP_RESOURCE)) return null;
  // Both must say Full: the last yes on the allow page is the one shown on
  // the account page, and an older token must not outrank it.
  const may = (scope: string) => list(row.scopes).includes(scope) && list(row.allowed).includes(scope);
  const access = may(FULL) ? "full" : may(READ) ? "read" : null;
  if (!access) return null;
  if (Math.random() < 0.01) await sweep();
  if (row.stale) {
    await pool.query(`update "oauthConsent" set "updatedAt" = now() where id = $1`, [row.consentId]);
    // One given by link and code has no refresh token; using it is what
    // keeps it.
    if (!row.refreshId)
      await pool.query(
        `update "oauthAccessToken" set "expiresAt" = now() + make_interval(days => $2) where id = $1`,
        [row.tokenId, ASSISTANT_IDLE_DAYS],
      );
  }
  const servers = await Promise.all(
    (await serversFor(row.userId, row.consentId)).map(async (s) => ({
      ...s,
      permit: await sign("mcp-permit", PERMIT_LIFE_SECS, {
        sub: row.userId,
        aud: s.id,
        access,
        name: row.name,
        email: row.email,
      }),
    })),
  );
  return {
    person: { id: row.userId, name: row.name, email: row.email },
    client: row.client ?? "An assistant",
    access,
    servers,
    permitFor: PERMIT_LIFE_SECS,
  };
}

/// As the sign-in plugin keeps a token: its prefix off, hashed.
function storedToken(token: string): string {
  return Buffer.from(hashSecret(token.replace(/^dm[ar]_/, "")), "hex").toString("base64url");
}

/// Answers a token request, asking again where it lost to another one with the
/// same refresh token. The plugin hands the second the first's answer, but only
/// once that is kept; before, it says `invalid_grant`, and the assistant signs out.
export async function answerToken(req: Request, answer: (req: Request) => Promise<Response>): Promise<Response> {
  const again = req.clone();
  const said = await answer(req);
  if (said.status !== 400) return said;
  const token = (await again.clone().formData().catch(() => null))?.get("refresh_token");
  if (typeof token !== "string") return said;
  for (let tries = 0; tries < 20; tries++) {
    const { rows } = await pool.query<{ kept: boolean }>(
      `select "rotationReplayResponse" is not null as kept from "oauthRefreshToken"
        where token = $1 and "rotationReplayExpiresAt" > now()`,
      [storedToken(token)],
    );
    if (!rows[0]) return said;
    if (rows[0].kept) return answer(again);
    await new Promise((r) => setTimeout(r, 100));
  }
  return said;
}

/// A list column, which the plugin's adapter writes as JSON text.
function list(value: unknown): string[] {
  const parsed = typeof value === "string" ? JSON.parse(value) : value;
  return Array.isArray(parsed) ? parsed : [];
}

/// Starts a sign-in by link and code for an agent with no browser. Each gets
/// a client of its own, so two agents of one person are two rows and signing
/// one out leaves the other.
export async function startCode(name: string) {
  await sweep();
  const client = await auth.api.registerOAuthClient({
    body: {
      client_name: name,
      token_endpoint_auth_method: "none",
      application_type: "native",
      grant_types: [DEVICE_GRANT],
    },
  });
  const code = await auth.api.deviceCode({
    body: { client_id: client.client_id, scope: `${READ} ${FULL}`, resource: MCP_RESOURCE },
  });
  const shown = dashed(code.user_code);
  return {
    ...code,
    user_code: shown,
    verification_uri_complete: code.verification_uri_complete?.replace(code.user_code, shown),
    device_code: `${client.client_id}.${code.device_code}`,
  };
}

/// Trades an approved code for one token that lasts while it is used: it sits
/// in a line of the agent's own config, which nothing would refresh.
export async function claimCode(packed: string) {
  const dot = packed.indexOf(".");
  const token = (await auth.api.oauth2Token({
    body: { grant_type: DEVICE_GRANT, client_id: packed.slice(0, dot), device_code: packed.slice(dot + 1) },
  })) as { access_token: string; scope?: string };
  // Off the browser session it was approved in, whose sign-out revokes
  // every token that names it.
  await pool.query(
    `update "oauthAccessToken" set "sessionId" = null, "expiresAt" = now() + make_interval(days => $2) where token = $1`,
    [storedToken(token.access_token), ASSISTANT_IDLE_DAYS],
  );
  return {
    access_token: token.access_token,
    token_type: "Bearer",
    expires_in: ASSISTANT_IDLE_DAYS * 86400,
    scope: token.scope,
  };
}

/// The servers a connection reaches: any its person may use, now and later,
/// or only the ones ticked.
export type Servers = "any" | string[];

/// What a person chose on the allow page.
export type Picked = { readOnly: boolean; servers: Servers };

/// Answers a browser sign-in for the signed-in reader, and says where the
/// browser goes next. `query` is the page's own, signed by the plugin, which
/// checks it here. The picks are written before the assistant gets its code.
export async function answerQuery(query: string, allow: boolean, { readOnly, servers }: Picked, headers: Headers) {
  const asked = new URLSearchParams(query);
  const scope = (asked.get("scope") ?? "")
    .split(" ")
    .filter((s) => !(readOnly && s === FULL))
    .join(" ");
  const session = await auth.api.getSession({ headers });
  if (allow && session) await dropLeftovers(session.user.id, asked.get("client_id") ?? "");
  if (allow && session) await openConnection(session.user.id, asked.get("client_id") ?? "");
  const { url } = await auth.api.oauth2Consent({ headers, body: { accept: allow, scope, oauth_query: query } });
  if (allow && session) {
    const id = await connectionOf(session.user.id, asked.get("client_id") ?? "");
    // Its scopes again, or two pages allowed at once leave one page's access
    // with the other's servers.
    if (id) await pickServers(session.user.id, id, servers, scope.split(" "));
  }
  return url;
}

/// Drops tokens no connection stands behind, before a new one does: a refresh
/// in flight at a sign-out writes its token after the sign-out's delete. One
/// [`openConnection`] made for an allow that then failed stands behind none.
async function dropLeftovers(userId: string, clientId: string, db: Pick<PoolClient, "query"> = pool) {
  for (const table of ["oauthAccessToken", "oauthRefreshToken"])
    await db.query(
      `delete from "${table}" where "userId" = $1 and "clientId" = $2
          and not exists (select 1 from "oauthConsent" where "userId" = $1 and "clientId" = $2 and scopes <> '[]')`,
      [userId, clientId],
    );
}

/// Makes the connection the plugin is about to look for, reaching nothing yet.
/// Left to itself, two allows at once each find none and add one. The id is
/// the pair itself, so only one of two inserts lands.
async function openConnection(userId: string, clientId: string) {
  await pool.query(
    `insert into "oauthConsent" (id, "clientId", "userId", scopes, "createdAt", "updatedAt")
     select $1, c."clientId", $2, '[]', now(), now() from "oauthClient" c
      where c."clientId" = $3
        and not exists (select 1 from "oauthConsent" k where k."clientId" = $3 and k."userId" = $2)
     on conflict (id) do nothing`,
    [hashSecret(`${userId} ${clientId}`), userId, clientId],
  );
}

/// The connection `userId` already has with a client, if any. One
/// [`openConnection`] made for an allow that then failed is none yet.
async function connectionOf(userId: string, clientId: string): Promise<string | null> {
  const { rows } = await pool.query<{ id: string }>(
    `select id from "oauthConsent" where "userId" = $1 and "clientId" = $2 and scopes <> '[]'`,
    [userId, clientId],
  );
  return rows[0]?.id ?? null;
}

/// The servers the allow page offers, and what it starts on: any of them, or
/// on a reconnect what was chosen before.
export async function offeredServers(userId: string, clientId: string | null = null) {
  const connection = clientId && (await connectionOf(userId, clientId));
  const servers = (await serversFor(userId)).map(({ id, name, org }) => ({ id, name, org }));
  if (!connection) return { servers, chosen: "any" as const };
  const chosen = await chosenFor(connection);
  // One ticked in an org they are out of for now isn't theirs to see.
  return { servers, chosen: chosen === "any" ? chosen : chosen.filter((id) => servers.some((s) => s.id === id)) };
}

async function chosenFor(connectionId: string): Promise<Servers> {
  const { rows } = await pool.query<{ id: string | null }>(
    `select distinct "serverId" as id from connection_server where "connectionId" = $1`,
    [connectionId],
  );
  return asServers(rows.map((r) => r.id));
}

/// A connection's rows as a choice: the one naming no server is any of them.
function asServers(ids: (string | null)[]): Servers {
  return ids.includes(null) ? "any" : ids.filter((id) => id !== null);
}

/// Sets what one of `userId`'s connections reaches, and may do where `scopes`
/// is given, and says whether the connection is theirs. Bites on its next call.
/// Of ticked servers only ones they can reach now are touched: a tick behind an
/// org they were dropped from comes back with them.
export async function pickServers(userId: string, connectionId: string, servers: Servers, scopes?: string[]): Promise<boolean> {
  const reachable = (await serversFor(userId)).map((s) => s.id);
  return inTransaction(async (db) => {
    // Written first, which locks it: two picks at once would each miss the
    // other's rows, and both stay.
    const mine = await db.query(
      `update "oauthConsent" set scopes = coalesce($3, scopes) where id = $1 and "userId" = $2`,
      [connectionId, userId, scopes ? JSON.stringify(scopes) : null],
    );
    if (mine.rowCount) await writePick(db, connectionId, reachable, servers);
    return !!mine.rowCount;
  });
}

async function writePick(db: PoolClient, connectionId: string, reachable: string[], servers: Servers) {
  const any = servers === "any";
  const keep = any ? [null] : reachable.filter((id) => servers.includes(id));
  await db.query(
    `with dropped as (
       delete from connection_server
        where "connectionId" = $1
          and ($4::bool or "serverId" is null or ("serverId" = any($2) and "serverId" <> all($3)))
     )
     insert into connection_server (id, "connectionId", "serverId")
     select gen_random_uuid()::text, $1, x from unnest($3::text[]) x
       -- Held, so one unlinked meanwhile is left out rather than failing the rest.
       left join lateral (select id from server where id = x for key share) s on true
      where $4 or (s.id is not null
        and not exists (select 1 from connection_server where "connectionId" = $1 and "serverId" = x))`,
    [connectionId, reachable, keep, any],
  );
}

/// What someone who opened a code's link is asked to allow, and null for a
/// code that is wrong, late, answered, or already opened by someone else.
export async function openCode(userCode: string, headers: Headers) {
  const seen = await auth.api.deviceVerify({ headers, query: { user_code: bare(userCode) } }).catch(() => null);
  const clientId = seen && "client_id" in seen ? seen.client_id : null;
  if (!seen || seen.status !== "pending" || !clientId) return null;
  const client = await clientNamed(clientId);
  return client && { code: dashed(seen.user_code), client: client.name };
}

/// As the plugin keeps it: no dash, and capitals however it was typed.
const bare = (code: string) => code.replace(/[^a-z0-9]/gi, "").toUpperCase();
/// As it is shown, ABCD-EFGH, by the agent and the page alike, since the two
/// are compared by eye.
const dashed = (code: string) => code.replace(/^(\w{4})(\w{4})$/, "$1-$2");

/// Answers a code for the signed-in reader. The consent row is written here:
/// the plugin keeps one only for a sign-in that came through a browser, and
/// it is what the account page lists and signs out.
export async function answerCode(
  shown: string,
  allow: boolean,
  { readOnly, servers }: Picked,
  headers: Headers,
) {
  const session = await auth.api.getSession({ headers });
  if (!session || !(await openCode(shown, headers))) return false;
  const userCode = bare(shown);
  if (!allow) {
    await auth.api.deviceDeny({ headers, body: { userCode } });
    return true;
  }
  const scopes = readOnly ? [READ] : [READ, FULL];
  const reachable = (await serversFor(session.user.id)).map((s) => s.id);
  return inTransaction(async (db) => {
    // The code is approved here, not by the plugin, so one allowed on two
    // pages at once takes one page's choices whole.
    const { rows } = await db.query<{ clientId: string }>(
      `update "deviceCode" set scope = $3, status = 'approved'
        where "userCode" = $1 and "userId" = $2 and status = 'pending' and "expiresAt" > now()
        returning "oauthClientId" as "clientId"`,
      [userCode, session.user.id, scopes.join(" ")],
    );
    if (!rows[0]) return false;
    const whose = [rows[0].clientId, session.user.id, JSON.stringify(scopes)];
    // Locked, or two codes of one client allowed at once are two connections.
    await db.query(`select 1 from "oauthClient" where "clientId" = $1 for update`, [rows[0].clientId]);
    await dropLeftovers(session.user.id, rows[0].clientId, db);
    const before = await db.query<{ id: string }>(
      `update "oauthConsent" set scopes = $3, "updatedAt" = now() where "clientId" = $1 and "userId" = $2 returning id`,
      whose,
    );
    const id = before.rows[0]?.id ?? crypto.randomUUID();
    if (!before.rows[0])
      await db.query(
        `insert into "oauthConsent" (id, "clientId", "userId", scopes, "createdAt", "updatedAt")
         values ($4, $1, $2, $3, now(), now())`,
        [...whose, id],
      );
    await writePick(db, id, reachable, servers);
    return true;
  });
}

/// A client as the allow page shows it. Marked as just seen, or [`sweep`]
/// could take an old one away while its page is open. Not one that is a web
/// address: there the date is when the plugin last checked that address.
export async function clientNamed(clientId: string): Promise<{ name: string } | null> {
  const { rows } = await pool.query<{ name: string | null }>(
    `update "oauthClient" set "updatedAt" = case when "clientDiscoveryId" is null then now() else "updatedAt" end
      where "clientId" = $1 returning name`,
    [clientId],
  );
  return rows[0] ? { name: rows[0].name?.trim().slice(0, 80) || "An assistant" } : null;
}

/// The assistants signed in as `userId`, last used first, each with
/// the servers it reaches. Only this is kept of any of them: nothing says what one asked or which server it reached.
export async function assistantsOf(userId: string) {
  const { rows } = await pool.query<{
    id: string;
    name: string | null;
    allowed: unknown;
    servers: (string | null)[];
    connectedAt: Date;
    usedAt: Date;
  }>(
    `select k.id, c.name, k.scopes as allowed, k."createdAt" as "connectedAt", k."updatedAt" as "usedAt",
            array(select distinct p."serverId" from connection_server p where p."connectionId" = k.id) as servers
       from "oauthConsent" k join "oauthClient" c on c."clientId" = k."clientId"
      where k."userId" = $1
        and (exists (select 1 from "oauthRefreshToken" r
                      where r."clientId" = k."clientId" and r."userId" = $1 and r.revoked is null and r."expiresAt" > now())
          or exists (select 1 from "oauthAccessToken" t
                      where t."clientId" = k."clientId" and t."userId" = $1 and t.revoked is null and t."expiresAt" > now()))
      order by k."updatedAt" desc`,
    [userId],
  );
  return rows.map(({ allowed, name, servers, ...row }) => ({
    ...row,
    servers: asServers(servers),
    name: name?.trim().slice(0, 80) || "An assistant",
    access: list(allowed).includes(FULL) ? ("full" as const) : ("read" as const),
  }));
}

/// Signs one of `userId`'s assistants out: the consent goes with every token
/// under it, so its next call is refused.
export async function signOutAssistant(userId: string, id: string): Promise<boolean> {
  return inTransaction(async (db) => {
    const { rows } = await db.query<{ clientId: string }>(
      `delete from "oauthConsent" where id = $1 and "userId" = $2 returning "clientId"`,
      [id, userId],
    );
    if (rows[0]) {
      const whose = [rows[0].clientId, userId];
      await db.query(`delete from "oauthAccessToken" where "clientId" = $1 and "userId" = $2`, whose);
      await db.query(`delete from "oauthRefreshToken" where "clientId" = $1 and "userId" = $2`, whose);
      await db.query(`update "oauthClient" set "updatedAt" = now() where "clientId" = $1 and "clientDiscoveryId" is null`, [
        rows[0].clientId,
      ]);
    }
    return rows.length > 0;
  });
}

async function inTransaction<T>(run: (db: PoolClient) => Promise<T>): Promise<T> {
  const db = await pool.connect();
  try {
    await db.query("begin");
    const out = await run(db);
    await db.query("commit");
    return out;
  } catch (e) {
    await db.query("rollback");
    throw e;
  } finally {
    db.release();
  }
}

/// Clears what is spent: lapsed tokens, sign-ins nobody finished, and the
/// clients registered for them. A trail of old tokens would say when each
/// assistant was used, which is not kept.
async function sweep() {
  await pool.query(`delete from "oauthAccessToken" where "expiresAt" < now()`);
  await pool.query(
    `delete from "oauthRefreshToken" where "expiresAt" < now() or revoked < now() - interval '1 day'`,
  );
  await pool.query(`delete from "deviceCode" where "expiresAt" < now()`);
  await pool.query(
    `with gone as (
       delete from "oauthConsent" k where k."updatedAt" < now() - interval '1 day'
          and not exists (select 1 from "oauthRefreshToken" r where r."clientId" = k."clientId" and r."userId" = k."userId")
          and not exists (select 1 from "oauthAccessToken" t where t."clientId" = k."clientId" and t."userId" = k."userId")
       returning k."clientId", k."updatedAt"
     ), used as (select "clientId", max("updatedAt") as at from gone group by "clientId")
     update "oauthClient" c set "updatedAt" = greatest(c."updatedAt", used.at)
       from used where c."clientId" = used."clientId" and c."clientDiscoveryId" is null`,
  );
  // An assistant keeps its client id and signs in with it again, so one that
  // was connected stays a while. One nobody opened is never dated later than
  // it was made.
  await pool.query(
    `delete from "oauthClient" c
      where greatest(c."createdAt", c."updatedAt") < now() - make_interval(days => case when c."updatedAt" > c."createdAt" then ${REGISTRATION_DAYS} else 1 end)
        and not exists (select 1 from "oauthConsent" k where k."clientId" = c."clientId")`,
  );
}
