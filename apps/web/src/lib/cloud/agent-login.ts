import { pool } from "../db.ts";
import { ProviderError } from "./provider.ts";
import { open, seal } from "./vault.ts";

/// What a user's Cloud machines run agents on (#1858). Claude runs on the
/// user's own Anthropic API key: theirs to make, billed to them, and theirs
/// to revoke. A Claude subscription login is never kept or handed on here,
/// since Anthropic's terms bar a third party from storing or moving one. The
/// key is sealed, leaves the server only for one of that user's machines,
/// and is never answered back to an app. Plain Node.
///
/// `agent_login` rows named `claude` are the subscription tokens Cloud kept
/// before this rule. Nothing reads or writes them now; deleting them is a
/// decision of its own.
const AGENT = "anthropic";

const bound = (userId: string) => `agent-login:${userId}:${AGENT}`;
/// A key from the Anthropic Console. An admin key (`sk-ant-admin…`) runs an
/// organization, not a model, and an `sk-ant-oat…` token is a subscription
/// login: neither is one.
const API_KEY = /^sk-ant-api\d{2}-[A-Za-z0-9_-]{20,500}$/;

export type AnthropicKey = { hint: string; createdAt: string };

/// The reader's Anthropic key as Settings › Cloud shows it: its last four
/// characters and when it was saved, or null.
export async function anthropicKey(userId: string): Promise<AnthropicKey | null> {
  const { rows } = await pool.query<{ hint: string | null; createdAt: Date }>(
    `select hint, "createdAt" from agent_login where "userId" = $1 and agent = $2`,
    [userId, AGENT],
  );
  const r = rows[0];
  return r ? { hint: r.hint ?? "", createdAt: r.createdAt.toISOString() } : null;
}

/// Saves the reader's Anthropic API key, sealed, over any earlier one.
export async function saveAnthropicKey(userId: string, body: unknown): Promise<AnthropicKey> {
  const raw = (body as { key?: unknown } | null)?.key;
  const key = typeof raw === "string" ? raw.trim() : "";
  if (!API_KEY.test(key)) throw new ProviderError(400, "invalid_key", "That isn't an Anthropic API key.");
  await pool.query(
    `insert into agent_login (id, "userId", agent, secret, hint, "createdAt", "updatedAt")
     values ($1, $2, $3, $4, $5, now(), now())
     on conflict ("userId", agent) do update set secret = excluded.secret, hint = excluded.hint,
       "expiresAt" = null, "createdAt" = now(), "updatedAt" = now()`,
    [crypto.randomUUID(), userId, AGENT, seal(key, bound(userId)), key.slice(-4)],
  );
  return (await anthropicKey(userId))!;
}

/// Forgets the reader's Anthropic API key. Their machines stop getting it
/// within minutes; the key itself is theirs to revoke at Anthropic.
export async function removeAnthropicKey(userId: string): Promise<null> {
  await pool.query(`delete from agent_login where "userId" = $1 and agent = $2`, [userId, AGENT]);
  return null;
}

/// The user's Anthropic API key, opened, for one of their machines. Null
/// where they have saved none.
export async function anthropicKeyFor(userId: string): Promise<string | null> {
  const { rows } = await pool.query<{ secret: string }>(`select secret from agent_login where "userId" = $1 and agent = $2`, [userId, AGENT]);
  return rows[0] ? open(rows[0].secret, bound(userId)) : null;
}
