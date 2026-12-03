import { pool } from "../db.ts";
import { ProviderError } from "./provider.ts";
import { open, seal } from "./vault.ts";

/// The agent logins a user's Cloud machines work as (#1810). Claude's is the
/// token `claude setup-token` prints, which Dray's own server runs for the
/// reader and posts here; it never reaches the app. Plain Node.
///
/// Reads and writes `agent_login`, which is not in schema.ts yet: the table
/// waits on sign-off.

const bound = (userId: string, agent: string) => `agent-login:${userId}:${agent}`;
/// What `claude setup-token` prints: an OAuth token for inference alone.
const CLAUDE_TOKEN = /^sk-ant-oat01-[A-Za-z0-9_-]{20,500}$/;
/// The token's lifetime as setup-token states it.
const YEAR_MS = 365 * 24 * 3600_000;

export type ClaudeLogin = { hint: string | null; createdAt: string; expiresAt: string | null };

/// The reader's Claude login as Settings › Cloud shows it, or null.
export async function claudeLogin(userId: string): Promise<ClaudeLogin | null> {
  const { rows } = await pool.query<{ hint: string | null; createdAt: Date; expiresAt: Date | null }>(
    `select hint, "createdAt", "expiresAt" from agent_login where "userId" = $1 and agent = 'claude'`,
    [userId],
  );
  const r = rows[0];
  return r ? { hint: r.hint, createdAt: r.createdAt.toISOString(), expiresAt: r.expiresAt?.toISOString() ?? null } : null;
}

/// Saves the reader's Claude token, sealed, over any earlier one.
export async function saveClaude(userId: string, body: unknown): Promise<ClaudeLogin> {
  const raw = (body as { token?: unknown } | null)?.token;
  const token = typeof raw === "string" ? raw.trim() : "";
  if (!CLAUDE_TOKEN.test(token)) throw new ProviderError(400, "invalid_token", "That isn't a Claude token.");
  await pool.query(
    `insert into agent_login (id, "userId", agent, secret, hint, "expiresAt", "createdAt", "updatedAt")
     values ($1, $2, 'claude', $3, $4, $5, now(), now())
     on conflict ("userId", agent) do update set secret = excluded.secret, hint = excluded.hint,
       "expiresAt" = excluded."expiresAt", "createdAt" = now(), "updatedAt" = now()`,
    [crypto.randomUUID(), userId, seal(token, bound(userId, "claude")), token.slice(-4), new Date(Date.now() + YEAR_MS)],
  );
  return (await claudeLogin(userId))!;
}

/// Signs Cloud out of Claude for this user.
export async function removeClaude(userId: string): Promise<null> {
  await pool.query(`delete from agent_login where "userId" = $1 and agent = 'claude'`, [userId]);
  return null;
}

/// The user's Claude token, opened, for one of their machines. Null where they
/// have none, or it has lapsed.
export async function claudeTokenFor(userId: string): Promise<string | null> {
  const { rows } = await pool.query<{ secret: string; expiresAt: Date | null }>(
    `select secret, "expiresAt" from agent_login where "userId" = $1 and agent = 'claude'`,
    [userId],
  );
  const r = rows[0];
  if (!r || (r.expiresAt && r.expiresAt.getTime() < Date.now())) return null;
  return open(r.secret, bound(userId, "claude"));
}
