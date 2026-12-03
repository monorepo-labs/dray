import type { Metadata } from "next";

import { MemberRow } from "@/components/account/MemberRow";
import { PageHeader } from "@/components/account/PageHeader";
import { loadOrg } from "@/lib/session";

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  return { title: `Members - ${(await params).slug} - Dray` };
}

/// Who is in the org and in what role. Owners and admins change roles and
/// remove people; Better Auth checks each change again.
export default async function MembersPage({ params }: { params: Promise<{ slug: string }> }) {
  const { org, session, canManage, isOwner } = await loadOrg((await params).slug);

  return (
    <>
      <PageHeader title="Members" />
      <ul className="flex flex-col gap-0.5">
        {org.members.map((m) => (
          <MemberRow
            key={m.id}
            orgId={org.id}
            member={{
              id: m.id,
              name: m.user.name,
              email: m.user.email,
              image: m.user.image ?? null,
              role: m.role.split(",")[0],
            }}
            you={m.userId === session.user.id}
            // An admin can't touch an owner; only an owner makes another.
            canEdit={canManage && m.userId !== session.user.id && (isOwner || m.role !== "owner")}
            canMakeOwner={isOwner}
          />
        ))}
      </ul>
    </>
  );
}
