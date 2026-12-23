import { pool } from "@/lib/db";
import { SERVER_LINK_LIVE } from "@/lib/link";

import type { Access } from "./app";

/// Who may use which machine, read from Dray's own tables on every message,
/// so access taken away is gone at the next one.
export const access: Access = {
  async machines(userId) {
    const { rows } = await pool.query<{ id: string; name: string }>(
      `select s.id, s.name from server_access a
         join server s on s.id = a."serverId"
         join member m on m."organizationId" = s."organizationId" and m."userId" = a."userId"
        where a."userId" = $1 and ${SERVER_LINK_LIVE}
        order by s."linkedAt" desc`,
      [userId],
    );
    return rows;
  },
  async linked(serverId) {
    const { rowCount } = await pool.query(`select 1 from server s where s.id = $1 and ${SERVER_LINK_LIVE}`, [serverId]);
    return Boolean(rowCount);
  },
  async name(userId) {
    const { rows } = await pool.query<{ name: string }>(`select name from "user" where id = $1`, [userId]);
    return rows[0]?.name ?? "";
  },
  async role(userId, orgId) {
    const { rows } = await pool.query<{ role: string }>(`select role from member where "userId" = $1 and "organizationId" = $2`, [userId, orgId]);
    return rows[0]?.role ?? null;
  },
};
