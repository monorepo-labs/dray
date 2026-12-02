import { pool } from "@/lib/db";
import { bearer, hashSecret, linkedAnswer, serverForToken } from "@/lib/link";
import { membersOf, passKeys } from "@/lib/team";

const UNLINKED = () => Response.json({ error: "invalid_token" }, { status: 401 });

/// What a teammate's app may be sent to: the server's own relay address, or
/// another `wss://` one it was told to use. Anything else is dropped.
function readAddress(raw: string): string | null {
  const value = raw.trim();
  if (!value) return null;
  try {
    const url = new URL(value);
    return url.protocol === "wss:" && !url.username && !url.password && value.length <= 200 ? url.toString() : null;
  } catch {
    return null;
  }
}

/// Where a linked server stands: its row, its org, and what it needs to let
/// teammates in — the org's members, who linked it, and the keys passes are
/// signed with. A server sends `Dray-Address` with its Remote access address,
/// or empty while that is off, and the row keeps it for teammates' apps. A
/// 401 means it was unlinked, here or on the Servers page, and should forget
/// its credential.
export async function GET(req: Request) {
  const token = bearer(req);
  const row = token ? await serverForToken(token) : null;
  if (!row) return UNLINKED();
  const reported = req.headers.get("dray-address");
  if (reported !== null) {
    const address = readAddress(reported);
    if (address !== row.address) await pool.query(`update server set address = $1 where id = $2`, [address, row.id]);
  }
  return Response.json({
    ...linkedAnswer(row),
    ownerId: row.linkedBy,
    members: (await membersOf(row.orgId)).map(({ id, name, image, role }) => ({ id, name, image, role })),
    passKeys: passKeys(),
  });
}

/// `dray logout`: the server unlinks itself. Deleting the row takes the
/// credential and the allow list with it, as unlinking on the site does.
export async function DELETE(req: Request) {
  const token = bearer(req);
  if (!token) return UNLINKED();
  const { rowCount } = await pool.query(`delete from server where "tokenHash" = $1`, [hashSecret(token)]);
  return rowCount ? new Response(null, { status: 204 }) : UNLINKED();
}
