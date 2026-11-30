import type { Metadata } from "next";

import { Avatar } from "@/components/account/AppNav";
import { InviteForm, MemberActions, PendingInvite } from "@/components/account/Members";
import { LEAD, MUTED, ROWS, TITLE } from "@/components/account/styles";
import { inviteUrl } from "@/lib/auth";
import { pool } from "@/lib/db";
import { loadOrg } from "@/lib/session";

export const metadata: Metadata = { title: "Members - Dray" };

/// Who is in the team and in what role. Owners and admins invite, change
/// roles and remove; everyone else can leave. A member uses every server
/// linked here, so removing someone is how their access ends.
export default async function MembersPage({ params }: { params: Promise<{ slug: string }> }) {
  const { org, session, canManage } = await loadOrg((await params).slug);
  const { rows: invites } = canManage
    ? await pool.query<{ id: string; email: string; role: string; expiresAt: Date }>(
        `select id, email, role, "expiresAt" from invitation
          where "organizationId" = $1 and status = 'pending' and "expiresAt" > now()
          order by "createdAt" desc`,
        [org.id],
      )
    : { rows: [] };

  return (
    <>
      <h1 className={TITLE}>Members</h1>
      <p className={LEAD}>
        People in {org.name}. Members can use every server linked to it from their own Dray apps, with no pairing code.
      </p>
      {canManage && <InviteForm orgId={org.id} />}
      <ul className={`mt-8 ${ROWS}`}>
        {org.members.map((m) => (
          <li key={m.id} className="flex items-center gap-3 px-4 py-3">
            <Avatar user={m.user} size={28} />
            <div className="min-w-0 flex-1">
              <p className="truncate text-[15px]">
                {m.user.name}
                {m.userId === session.user.id && <span className={MUTED}> (you)</span>}
              </p>
              <p className={`truncate text-[13px] ${MUTED}`}>{m.user.email}</p>
            </div>
            <MemberActions
              orgId={org.id}
              member={{ id: m.id, role: m.role }}
              isMe={m.userId === session.user.id}
              canManage={canManage}
            />
          </li>
        ))}
      </ul>
      {invites.length > 0 && (
        <>
          <p className={`mt-10 text-[15px]`}>Waiting to join</p>
          <ul className={`mt-3 ${ROWS}`}>
            {invites.map((i) => (
              <PendingInvite
                key={i.id}
                invite={{
                  id: i.id,
                  email: i.email,
                  role: i.role,
                  link: inviteUrl(i.id),
                  expires: `Works until ${i.expiresAt.toLocaleDateString("en-US", { dateStyle: "medium", timeZone: "UTC" })}`,
                }}
              />
            ))}
          </ul>
        </>
      )}
    </>
  );
}
