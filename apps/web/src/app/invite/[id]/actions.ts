"use server";

import { headers } from "next/headers";

import { auth } from "@/lib/auth";

/// Joins the organization. Better Auth checks the invite is pending, unexpired and
/// addressed to the signed-in account, so a forwarded link can't be used.
export async function acceptInvite(invitationId: string): Promise<{ slug: string } | { error: string }> {
  try {
    const answer = (await auth.api.acceptInvitation({ headers: await headers(), body: { invitationId } })) as {
      member: { organizationId: string };
    } | null;
    const org = answer
      ? await auth.api.getFullOrganization({
          headers: await headers(),
          query: { organizationId: answer.member.organizationId },
        })
      : null;
    return { slug: org?.slug ?? "" };
  } catch (e) {
    return { error: (e as { body?: { message?: string } }).body?.message ?? "That invite couldn't be accepted." };
  }
}

export async function declineInvite(invitationId: string): Promise<string | null> {
  try {
    await auth.api.rejectInvitation({ headers: await headers(), body: { invitationId } });
    return null;
  } catch (e) {
    return (e as { body?: { message?: string } }).body?.message ?? "That invite couldn't be declined.";
  }
}
