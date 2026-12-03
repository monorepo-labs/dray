import type { Metadata } from "next";

import { InviteButton, InviteRow, MemberRow } from "@/components/account/MemberRow";
import { PageHeader } from "@/components/account/PageHeader";
import { inviteUrl } from "@/lib/auth";
import { pool } from "@/lib/db";
import { loadOrg } from "@/lib/session";

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  return { title: `Members - ${(await params).slug} - Dray` };
}

/// Who is in the org and in what role, then who is invited and not in yet.
/// Owners and admins invite, change roles and remove; Better Auth checks
/// each change again.
export default async function MembersPage({ params }: { params: Promise<{ slug: string }> }) {
  const { org, session, canManage } = await loadOrg((await params).slug);
  const { rows: invites } = canManage
    ? await pool.query<{ id: string; email: string; role: string; createdAt: Date }>(
        `select id, email, role, "createdAt" from invitation
          where "organizationId" = $1 and status = 'pending' and "expiresAt" > now()
          order by "createdAt" desc`,
        [org.id],
      )
    : { rows: [] };

  return (
    <>
      <PageHeader title="Members">{canManage && <InviteButton orgId={org.id} />}</PageHeader>
      <ul className="flex flex-col gap-0.5">
        {org.members.map((m) => {
          const role = m.role.split(",")[0];
          const you = m.userId === session.user.id;
          return (
            <MemberRow
              key={m.id}
              orgId={org.id}
              member={{ id: m.id, name: m.user.name, email: m.user.email, image: m.user.image ?? null, role }}
              you={you}
              // Owners are changed by nobody here, and nobody changes themselves.
              canEdit={canManage && !you && role !== "owner"}
            />
          );
        })}
        {invites.map((i) => (
          <InviteRow
            key={i.id}
            orgId={org.id}
            invite={{
              id: i.id,
              email: i.email,
              role: i.role,
              link: inviteUrl(i.id),
              invited: `Invited ${i.createdAt.toLocaleDateString("en-US", { month: "short", day: "numeric", timeZone: "UTC" })}`,
            }}
          />
        ))}
      </ul>
    </>
  );
}
