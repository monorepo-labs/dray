import { pool } from "./db";

export { passKeys, signPass } from "./pass";

export type TeamServer = {
  id: string;
  name: string;
  address: string | null;
  org: { id: string; name: string; slug: string };
  owner: { id: string; name: string; image: string | null } | null;
};

/// Every server in every team the user is in, newest link first.
export async function serversFor(userId: string): Promise<TeamServer[]> {
  const { rows } = await pool.query<{
    id: string;
    name: string;
    address: string | null;
    orgId: string;
    orgName: string;
    orgSlug: string;
    ownerId: string | null;
    ownerName: string | null;
    ownerImage: string | null;
  }>(
    `select s.id, s.name, s.address, o.id as "orgId", o.name as "orgName", o.slug as "orgSlug",
            u.id as "ownerId", u.name as "ownerName", u.image as "ownerImage"
       from server s
       join organization o on o.id = s."organizationId"
       join member m on m."organizationId" = o.id and m."userId" = $1
       left join "user" u on u.id = s."linkedBy"
      order by s."linkedAt" desc`,
    [userId],
  );
  return rows.map((r) => ({
    id: r.id,
    name: r.name,
    address: r.address,
    org: { id: r.orgId, name: r.orgName, slug: r.orgSlug },
    owner: r.ownerId ? { id: r.ownerId, name: r.ownerName ?? "", image: r.ownerImage } : null,
  }));
}

export type TeamMember = { id: string; name: string; email: string; image: string | null; role: string };

/// The org's members, which a linked server keeps as its list of who may in.
export async function membersOf(orgId: string): Promise<TeamMember[]> {
  const { rows } = await pool.query<TeamMember>(
    `select u.id, u.name, u.email, u.image, m.role
       from member m join "user" u on u.id = m."userId"
      where m."organizationId" = $1
      order by m."createdAt"`,
    [orgId],
  );
  return rows;
}

/// Pending invites addressed to this email, for the app to show beside the
/// account. Expired ones are left out rather than deleted.
export async function invitesFor(email: string) {
  const { rows } = await pool.query<{
    id: string;
    role: string;
    orgName: string;
    inviterName: string | null;
  }>(
    `select i.id, i.role, o.name as "orgName", u.name as "inviterName"
       from invitation i
       join organization o on o.id = i."organizationId"
       left join "user" u on u.id = i."inviterId"
      where lower(i.email) = lower($1) and i.status = 'pending' and i."expiresAt" > now()
      order by i."createdAt" desc`,
    [email],
  );
  return rows;
}

/// The teams a user is in, with their role in each.
export async function teamsOf(userId: string) {
  const { rows } = await pool.query<{ id: string; name: string; slug: string; role: string; members: number }>(
    `select o.id, o.name, o.slug, m.role,
            (select count(*)::int from member x where x."organizationId" = o.id) as members
       from member m join organization o on o.id = m."organizationId"
      where m."userId" = $1
      order by m."createdAt"`,
    [userId],
  );
  return rows;
}
