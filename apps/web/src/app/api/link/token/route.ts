import type { PoolClient } from "pg";

import { pool } from "@/lib/db";
import { hashSecret, LINK_LIFE_SECS, serverSecret } from "@/lib/link";

function refuse(error: string, status = 400) {
  return Response.json({ error }, { status });
}

/// A server polls with its device code. Pending until someone approves at
/// /link; then it is handed its own credential, and the server row is made, or
/// moved where it already existed. A server that lost that answer and asks
/// again within the code's life gets the same one. RFC 8628's error names.
export async function POST(req: Request) {
  const body = (await req.json().catch(() => null)) as { deviceCode?: unknown } | null;
  if (typeof body?.deviceCode !== "string") return refuse("invalid_request");

  const token = serverSecret(body.deviceCode);
  const db = await pool.connect();
  try {
    await db.query("begin");
    // `for update` so two polls racing can't both claim one approval.
    const { rows } = await db.query<{
      id: string;
      name: string;
      serverId: string | null;
      serverTokenHash: string | null;
      organizationId: string | null;
      approvedBy: string | null;
      denied: boolean;
      expired: boolean;
      manages: boolean;
    }>(
      `select id, name, "serverId", "serverTokenHash", "organizationId", "approvedBy", denied, "expiresAt" < now() as expired,
              exists (select 1 from member m where m."organizationId" = l."organizationId"
                        and m."userId" = l."approvedBy" and (m.role like '%owner%' or m.role like '%admin%')) as manages
         from server_link l where "deviceCodeHash" = $1 for update`,
      [hashSecret(body.deviceCode)],
    );
    const link = rows[0];
    if (!link) return await done(db, await linked(db, token));
    if (link.denied) {
      await db.query(`delete from server_link where id = $1`, [link.id]);
      return await done(db, refuse("access_denied"));
    }
    // Before the approved branch: a code changes nothing past its life,
    // approved or not.
    if (link.expired) {
      await db.query(`delete from server_link where id = $1`, [link.id]);
      return await done(db, refuse("expired_token"));
    }
    if (!link.organizationId || !link.approvedBy) return await done(db, refuse("authorization_pending"));
    // Approved, then taken off the org before the server collected it.
    if (!link.manages) {
      await db.query(`delete from server_link where id = $1`, [link.id]);
      return await done(db, refuse("access_denied"));
    }

    const held = link.serverId
      ? (
          await db.query<{ organizationId: string; tokenHash: string | null }>(
            `select "organizationId", "tokenHash" from server where id = $1 for update`,
            [link.serverId],
          )
        ).rows[0]
      : undefined;
    // Read under the row lock: another code's claim may have replaced the
    // credential this code was made with, and then this one is stale.
    if (held && held.tokenHash !== link.serverTokenHash) {
      await db.query(`delete from server_link where id = $1`, [link.id]);
      return await done(db, refuse("expired_token"));
    }
    let serverId: string;
    if (held) {
      serverId = link.serverId!;
      const moved = held.organizationId !== link.organizationId;
      // A move takes the box's name, since the new org never named it; a
      // relink in place keeps whatever the org renamed it to.
      await db.query(
        `update server set "organizationId" = $2, "tokenHash" = $3, "linkedBy" = $4, "linkedAt" = now(), "lastUsedAt" = now()
           ${moved ? ", name = $5" : ""} where id = $1`,
        [serverId, link.organizationId, hashSecret(token), link.approvedBy, ...(moved ? [link.name] : [])],
      );
      // The old org loses access with the server; a relink in place keeps
      // everyone already on the list.
      if (moved) await db.query(`delete from server_access where "serverId" = $1`, [serverId]);
    } else {
      serverId = crypto.randomUUID();
      await db.query(
        `insert into server (id, "organizationId", name, "linkedBy", "linkedAt", "tokenHash")
         values ($1, $2, $3, $4, now(), $5)`,
        [serverId, link.organizationId, link.name, link.approvedBy, hashSecret(token)],
      );
    }
    await db.query(
      `insert into server_access (id, "serverId", "userId") values ($1, $2, $3)
       on conflict ("serverId", "userId") do nothing`,
      [crypto.randomUUID(), serverId, link.approvedBy],
    );
    await db.query(`delete from server_link where id = $1`, [link.id]);
    return await done(db, await linked(db, token));
  } catch (e) {
    await db.query("rollback").catch(() => {});
    throw e;
  } finally {
    db.release();
  }
}

/// The credential with the server and org it was just claimed for, or
/// `expired_token` where it is good for nothing by now.
async function linked(db: PoolClient, token: string) {
  const { rows } = await db.query<{ id: string; name: string; orgId: string; orgName: string; orgSlug: string }>(
    `select s.id, s.name, o.id as "orgId", o.name as "orgName", o.slug as "orgSlug"
       from server s join organization o on o.id = s."organizationId"
      where s."tokenHash" = $1 and s."linkedAt" > now() - make_interval(secs => $2)`,
    [hashSecret(token), LINK_LIFE_SECS],
  );
  const row = rows[0];
  if (!row) return refuse("expired_token");
  return Response.json({
    token,
    server: { id: row.id, name: row.name },
    org: { id: row.orgId, name: row.orgName, slug: row.orgSlug },
  });
}

/// Commits what was changed, a claim or a spent link's deletion, and answers.
async function done(db: PoolClient, answer: Response) {
  await db.query("commit");
  return answer;
}
