import { dropAppCodes } from "./app-auth";
import { pool } from "./db";
import { MCP_ORIGIN } from "./mcp-oauth";

/// Clears every sign-in an account was given before its address was proved:
/// password, GitHub and Google, browsers, apps, assistants, and the codes
/// still on their way to an app. An account already verified is left alone.
/// `keepPassword` is for a reset, which has just set it; `passwordHash` is the
/// one typed for this very step.
export async function startAfresh(
  email: string,
  { keepPassword = false, passwordHash }: { keepPassword?: boolean; passwordHash?: string },
): Promise<void> {
  const db = await pool.connect();
  try {
    await db.query("begin");
    const { rows } = await db.query<{ id: string }>(
      `select id from "user" where email = $1 and not "emailVerified" for no key update`,
      [email.toLowerCase()],
    );
    if (rows[0]) {
      const { id } = rows[0];
      await db.query(`delete from account where "userId" = $1 and not ($2 and "providerId" = 'credential')`, [
        id,
        keepPassword,
      ]);
      if (passwordHash)
        await db.query(
          `insert into account (id, "accountId", "providerId", "userId", password, "createdAt", "updatedAt")
           values ($1, $2, 'credential', $2, $3, now(), now())`,
          [crypto.randomUUID(), id, passwordHash],
        );
      // Sessions first: an app signing in holds the one it came from.
      for (const table of ["session", "app_session"]) await db.query(`delete from ${table} where "userId" = $1`, [id]);
      await dropAppCodes(id, db);
      if (MCP_ORIGIN)
        for (const table of ["deviceCode", "oauthAccessToken", "oauthRefreshToken", "oauthConsent"])
          await db.query(`delete from "${table}" where "userId" = $1`, [id]);
    }
    await db.query("commit");
  } catch (e) {
    await db.query("rollback").catch(() => {});
    throw e;
  } finally {
    db.release();
  }
}
