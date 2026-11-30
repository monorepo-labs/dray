"use server";

import { revalidatePath } from "next/cache";
import { headers } from "next/headers";
import { redirect } from "next/navigation";

import { auth, inviteUrl } from "@/lib/auth";

type Role = "admin" | "member";

/// Better Auth's own sentence where it refused, which already says what to
/// do ("You are not allowed to invite users to this organization").
function problem(e: unknown): string {
  const message = (e as { body?: { message?: string }; message?: string }).body?.message ?? (e as Error).message;
  return message || "Something went wrong. Try again.";
}

async function act(run: (h: Headers) => Promise<unknown>): Promise<string | null> {
  try {
    await run(await headers());
  } catch (e) {
    return problem(e);
  }
  revalidatePath("/app/[slug]/members", "page");
  return null;
}

/// Invites an email with a role. Answers the link to send by hand, since an
/// email may not go out, or the reason it was refused.
export async function invite(
  organizationId: string,
  email: string,
  role: Role,
): Promise<{ link: string } | { error: string }> {
  const address = email.trim().toLowerCase();
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(address)) return { error: "Enter an email address." };
  try {
    const made = (await auth.api.createInvitation({
      headers: await headers(),
      body: { email: address, role, organizationId, resend: true },
    })) as { id: string };
    revalidatePath("/app/[slug]/members", "page");
    return { link: inviteUrl(made.id) };
  } catch (e) {
    return { error: problem(e) };
  }
}

export async function cancelInvite(invitationId: string) {
  return act((h) => auth.api.cancelInvitation({ headers: h, body: { invitationId } }));
}

export async function setRole(organizationId: string, memberId: string, role: Role) {
  return act((h) => auth.api.updateMemberRole({ headers: h, body: { organizationId, memberId, role } }));
}

/// Takes someone out of the team. Their devices lose every team server
/// within the minute, when each server next reads its member list.
export async function removeMember(organizationId: string, memberId: string) {
  return act((h) => auth.api.removeMember({ headers: h, body: { organizationId, memberIdOrEmail: memberId } }));
}

export async function leaveTeam(organizationId: string): Promise<string | null> {
  const failed = await act((h) => auth.api.leaveOrganization({ headers: h, body: { organizationId } }));
  if (failed) return failed;
  redirect("/app");
}
