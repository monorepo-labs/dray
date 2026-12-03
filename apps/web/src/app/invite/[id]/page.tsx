import type { Metadata } from "next";

import { InviteAnswer } from "@/components/account/InviteAnswer";
import { Card, Cards, Heading, Label, OrgIcon } from "@/components/account/SignInParts";
import { SignInShell } from "@/components/account/SignInShell";
import { pool } from "@/lib/db";
import { requireSession } from "@/lib/session";

export const metadata: Metadata = { title: "Join an organization - Dray" };

/// Where an invite link lands. Signed out, it goes through sign-in and comes
/// back. Only the invited address can accept; anyone else is told which
/// account to sign in with, naming both.
export default async function InvitePage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  const session = await requireSession(`/invite/${id}`);
  const { rows } = await pool.query<{
    email: string;
    role: string;
    status: string;
    live: boolean;
    orgName: string;
    orgSlug: string;
    inviter: string | null;
    member: boolean;
  }>(
    `select i.email, i.role, i.status, i."expiresAt" > now() as live, o.name as "orgName", o.slug as "orgSlug",
            u.name as inviter,
            exists (select 1 from member m where m."organizationId" = i."organizationId" and m."userId" = $2) as member
       from invitation i
       join organization o on o.id = i."organizationId"
       left join "user" u on u.id = i."inviterId"
      where i.id = $1`,
    [id, session.user.id],
  );
  const invite = rows[0];

  let body;
  if (!invite || invite.status === "canceled" || invite.status === "rejected" || (!invite.live && invite.status === "pending")) {
    body = (
      <>
        <Label danger>This invite has ended</Label>
        <Heading>Ask whoever invited you for a new one.</Heading>
      </>
    );
  } else if (invite.member) {
    body = (
      <>
        <Label>Already in</Label>
        <Heading>You&apos;re in {invite.orgName}.</Heading>
        <Cards>
          <Card icon={<OrgIcon />} label={`Open ${invite.orgName}`} corner href={`/app/${invite.orgSlug}/members`} />
        </Cards>
      </>
    );
  } else if (invite.email.toLowerCase() !== session.user.email.toLowerCase()) {
    body = (
      <>
        <Label danger>This invite is for someone else</Label>
        <Heading>
          It was sent to {invite.email}, and you&apos;re signed in as {session.user.email}. Sign out, then sign in as{" "}
          {invite.email} to accept it.
        </Heading>
      </>
    );
  } else {
    body = (
      <InviteAnswer
        id={id}
        orgName={invite.orgName}
        inviter={invite.inviter}
        role={invite.role === "admin" ? "an admin" : "a member"}
      />
    );
  }
  return <SignInShell>{body}</SignInShell>;
}
