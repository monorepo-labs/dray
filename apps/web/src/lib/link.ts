import { createHash, randomBytes, randomInt } from "node:crypto";

import { pool } from "./db";

/// How long a code waits for approval, and how often a server asks.
export const LINK_LIFE_SECS = 10 * 60;
export const POLL_SECS = 3;

/// Readable off a terminal and typed on a phone: no 0/O, 1/I/L, U. The same
/// alphabet the server's own MCP pairing codes use.
const ALPHABET = "ABCDEFGHJKMNPQRSTVWXYZ23456789";

/// What the database keeps of a secret a server holds.
export function hashSecret(secret: string): string {
  return createHash("sha256").update(secret).digest("hex");
}

/// A long random secret, prefixed so a leaked one says what it is.
export function newSecret(prefix: string): string {
  return prefix + randomBytes(32).toString("base64url");
}

/// The credential a device code is traded for. Made from the code, so a server
/// that lost the answer asks again and gets the same one, with nothing kept
/// that could make it: the table holds only the code's own hash.
export function serverSecret(deviceCode: string): string {
  return `drs_${createHash("sha256").update(`server-link:${deviceCode}`).digest("base64url")}`;
}

/// Eight characters, stored without the dash.
export function newUserCode(): string {
  return Array.from({ length: 8 }, () => ALPHABET[randomInt(ALPHABET.length)]).join("");
}

/// A typed code as stored: case, dashes and spaces dropped.
export function normalizeCode(typed: string): string {
  return typed.replace(/[^a-z0-9]/gi, "").toUpperCase();
}

/// `ABCD-EFGH`, as the server prints it.
export function showCode(code: string): string {
  return `${code.slice(0, 4)}-${code.slice(4)}`;
}

/// The bearer token on a request from a linked server.
export function bearer(req: Request): string | null {
  const header = req.headers.get("authorization") ?? "";
  return header.startsWith("Bearer ") ? header.slice(7).trim() || null : null;
}

/// How long a server's link lasts unused. Unlike an app's, it renews on use:
/// a running server checks in a few times a day, so only one that stopped
/// running, or lost the site, lapses.
export const SERVER_IDLE_DAYS = 90;

/// SQL that holds for a `server` row `s` used inside the idle window.
export const SERVER_LINK_LIVE = `s."lastUsedAt" > now() - make_interval(days => ${SERVER_IDLE_DAYS})`;

/// The server row a credential belongs to, with its org, while its link is
/// live. Given the request, marks the link used, at most once an hour.
export async function serverForToken(token: string, seen?: Request) {
  const { rows } = await pool.query<{
    id: string;
    name: string;
    orgId: string;
    orgName: string;
    orgSlug: string;
    stale: boolean;
  }>(
    `select s.id, s.name, o.id as "orgId", o.name as "orgName", o.slug as "orgSlug",
            s."lastUsedAt" < now() - interval '1 hour' as stale
       from server s join organization o on o.id = s."organizationId"
      where s."tokenHash" = $1 and ${SERVER_LINK_LIVE}`,
    [hashSecret(token)],
  );
  if (!rows[0]) return null;
  const { stale, ...row } = rows[0];
  if (seen && stale) await pool.query(`update server set "lastUsedAt" = now() where id = $1`, [row.id]);
  return row;
}

/// Unlinks a server whose link lapsed unused, answering whether `token` was
/// one, so the server can be told why rather than just that it was refused.
export async function dropLapsedServer(token: string): Promise<boolean> {
  const { rowCount } = await pool.query(`delete from server s where s."tokenHash" = $1 and not (${SERVER_LINK_LIVE})`, [
    hashSecret(token),
  ]);
  return Boolean(rowCount);
}

/// Who an app is signed in as.
/// `providers` lists the Google and GitHub sign-ins linked to the account,
/// oldest first; an email-only account has none.
export type AppUser = {
  id: string;
  name: string;
  email: string;
  username: string | null;
  githubLogin: string | null;
  image: string | null;
  providers: string[];
};

/// How long an app credential is good for, counted from sign-in. Never
/// renewed on use, or a leaked one would live as long as it kept being used.
export const APP_TOKEN_LIFE_DAYS = 90;

/// SQL that holds for an `app_session` row `a` still inside its life.
export const APP_TOKEN_LIVE = `a."createdAt" > now() - make_interval(days => ${APP_TOKEN_LIFE_DAYS})`;

/// The apps that sign in, as `/api/app/authorize` takes them.
export const APP_KINDS = ["desktop", "ios", "android", "cli"] as const;
export type AppKind = (typeof APP_KINDS)[number];

/// The caller's address and rough place, as Vercel's edge reports them.
/// Both null in local dev, where no edge sits in front.
export function seenFrom(req: Request): { ip: string | null; location: string | null } {
  const h = req.headers;
  const ip = h.get("x-forwarded-for")?.split(",")[0]?.trim() || null;
  let city = h.get("x-vercel-ip-city");
  try {
    city = city && decodeURIComponent(city);
  } catch {}
  const place = [city, h.get("x-vercel-ip-country")].filter(Boolean).join(", ");
  return { ip, location: place || null };
}

/// The account an app credential belongs to, while it is inside its life.
/// Takes the caller's client where it reads inside a transaction that made
/// the row. Given the request, marks the credential used, at most once an
/// hour so a once-a-minute check costs one write an hour.
export async function userForAppToken(
  token: string,
  db: { query: typeof pool.query } = pool,
  seen?: Request,
): Promise<AppUser | null> {
  const { rows } = await db.query<AppUser & { sessionId: string; stale: boolean }>(
    `select u.id, u.name, u.email, u.username, u."githubLogin", u.image,
            array(select l."providerId" from "account" l
                   where l."userId" = u.id and l."providerId" in ('github', 'google')
                   order by l."createdAt") as providers,
            a.id as "sessionId",
            (a."lastUsedAt" is null or a."lastUsedAt" < now() - interval '1 hour') as stale
       from app_session a join "user" u on u.id = a."userId"
      where a."tokenHash" = $1 and ${APP_TOKEN_LIVE}`,
    [hashSecret(token)],
  );
  if (!rows[0]) return null;
  const { sessionId, stale, ...user } = rows[0];
  if (seen && stale) {
    const { ip, location } = seenFrom(seen);
    await db.query(
      `update app_session set "lastUsedAt" = now(), ip = coalesce($2, ip), location = coalesce($3, location)
        where id = $1`,
      [sessionId, ip, location],
    );
  }
  return user;
}

/// Whose app credential `token` is, and which app and machine signed in with
/// it, while it is inside its life. For the Cloud log, which names where an
/// act came from.
export async function appSessionFor(token: string): Promise<{ userId: string; name: string; app: string } | null> {
  const { rows } = await pool.query<{ userId: string; name: string; app: string }>(
    `select a."userId", a.name, a.app from app_session a where a."tokenHash" = $1 and ${APP_TOKEN_LIVE}`,
    [hashSecret(token)],
  );
  return rows[0] ?? null;
}

/// What a server is told about where it is linked.
export function linkedAnswer(row: NonNullable<Awaited<ReturnType<typeof serverForToken>>>) {
  return {
    server: { id: row.id, name: row.name },
    org: { id: row.orgId, name: row.orgName, slug: row.orgSlug },
  };
}
