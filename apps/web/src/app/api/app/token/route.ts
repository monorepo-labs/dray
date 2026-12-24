import { claimAppCode } from "@/lib/app-auth";
import { createPersonalOrg } from "@/lib/auth";
import { pool } from "@/lib/db";
import { APP_TOKEN_LIVE, type AppUser, hashSecret, newSecret, seenFrom, userForAppToken } from "@/lib/link";

function refuse(error: string, status = 400) {
  return Response.json({ error }, { status });
}

/// The oldest org this account owns or administers.
async function managedOrg(userId: string): Promise<string | null> {
  const { rows } = await pool.query<{ id: string }>(
    `select m."organizationId" as id from member m
      where m."userId" = $1 and (m.role like '%owner%' or m.role like '%admin%')
      order by m."createdAt" limit 1`,
    [userId],
  );
  return rows[0]?.id ?? null;
}

/// Makes the account a personal org, as sign-up does, and answers it.
async function personalOrg(userId: string): Promise<string | null> {
  const { rows } = await pool.query<{ id: string; name: string; email: string }>(
    `select id, name, email from "user" where id = $1`,
    [userId],
  );
  if (!rows[0]) return null;
  await createPersonalOrg(rows[0]);
  return managedOrg(userId);
}

/// The app's server trades the code `/api/app/authorize` sent back, with the
/// PKCE verifier only it holds, for two credentials: the app's, saying who
/// signed in, and the machine's own, linking it to that account's org. A
/// machine already linked sends its credential, so its row is re-keyed in
/// place rather than doubled. Answers in `/api/link/token`'s shape.
export async function POST(req: Request) {
  const body = (await req.json().catch(() => null)) as { code?: unknown; verifier?: unknown; held?: unknown } | null;
  if (typeof body?.code !== "string" || typeof body.verifier !== "string") return refuse("invalid_request");
  const claim = await claimAppCode(body.code, body.verifier);
  if (!claim) return refuse("invalid_grant");
  // A machine joins an org its account runs. One that runs none, such as a
  // team's plain member who deleted their own org, gets a personal one
  // again, as at sign-up, rather than being kept out of the app.
  const orgId = (await managedOrg(claim.userId)) ?? (await personalOrg(claim.userId));
  if (!orgId) return refuse("no_org", 409);

  const db = await pool.connect();
  try {
    await db.query("begin");
    // Locked until the sign-in is in, so whatever ends that session and then
    // this account's app sign-ins finds this one too. A code from before
    // `sessionId` was kept names none.
    if (
      claim.sessionId &&
      !(
        await db.query(`select 1 from session where id = $1 and "userId" = $2 and "expiresAt" > now() for share`, [
          claim.sessionId,
          claim.userId,
        ])
      ).rowCount
    ) {
      await db.query("rollback");
      return refuse("invalid_grant");
    }
    const token = newSecret("drs_");
    const held =
      typeof body.held === "string"
        ? (
            await db.query<{ id: string; organizationId: string; manages: boolean }>(
              `select s.id, s."organizationId",
                      exists (select 1 from member m where m."organizationId" = s."organizationId"
                                and m."userId" = $2 and (m.role like '%owner%' or m.role like '%admin%')) as manages
                 from server s where s."tokenHash" = $1 for update`,
              [hashSecret(body.held), claim.userId],
            )
          ).rows[0]
        : undefined;
    let serverId: string;
    if (held?.manages) {
      // Already linked to an org this account runs: keep it there.
      serverId = held.id;
      await db.query(`update server set "tokenHash" = $2, "linkedBy" = $3, "linkedAt" = now(), "lastUsedAt" = now() where id = $1`, [
        serverId,
        hashSecret(token),
        claim.userId,
      ]);
    } else if (held) {
      // Linked somewhere this account doesn't run: move it, and the old org
      // loses access with it, as `/api/link/token` does.
      serverId = held.id;
      await db.query(
        `update server set "organizationId" = $2, "tokenHash" = $3, "linkedBy" = $4, "linkedAt" = now(), "lastUsedAt" = now(), name = $5
          where id = $1`,
        [serverId, orgId, hashSecret(token), claim.userId, claim.name],
      );
      await db.query(`delete from server_access where "serverId" = $1`, [serverId]);
    } else {
      serverId = crypto.randomUUID();
      await db.query(
        `insert into server (id, "organizationId", name, "linkedBy", "linkedAt", "tokenHash")
         values ($1, $2, $3, $4, now(), $5)`,
        [serverId, orgId, claim.name, claim.userId, hashSecret(token)],
      );
    }
    await db.query(
      `insert into server_access (id, "serverId", "userId") values ($1, $2, $3)
       on conflict ("serverId", "userId") do nothing`,
      [crypto.randomUUID(), serverId, claim.userId],
    );
    const appToken = newSecret("dra_");
    // Sign-ins are rare enough to carry the sweep, so a refused credential's
    // row, with where it was used from, doesn't outlive its 90 days for long.
    await db.query(`delete from app_session a where not (${APP_TOKEN_LIVE})`);
    const { ip, location } = seenFrom(req);
    await db.query(
      `insert into app_session (id, "userId", "tokenHash", name, app, "createdAt", "lastUsedAt", ip, location)
       values ($1, $2, $3, $4, $5, now(), now(), $6, $7)`,
      [crypto.randomUUID(), claim.userId, hashSecret(appToken), claim.name, claim.app, ip, location],
    );
    const user: AppUser | null = await userForAppToken(appToken, db);
    const { rows } = await db.query<{ name: string; orgId: string; orgName: string; orgSlug: string }>(
      `select s.name, o.id as "orgId", o.name as "orgName", o.slug as "orgSlug"
         from server s join organization o on o.id = s."organizationId" where s.id = $1`,
      [serverId],
    );
    await db.query("commit");
    const row = rows[0];
    return Response.json({
      token,
      server: { id: serverId, name: row.name },
      org: { id: row.orgId, name: row.orgName, slug: row.orgSlug },
      account: { token: appToken, user },
    });
  } catch (e) {
    await db.query("rollback").catch(() => {});
    throw e;
  } finally {
    db.release();
  }
}
