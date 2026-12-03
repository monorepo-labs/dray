"use client";

import { ChevronDown, Ellipsis } from "lucide-react";
import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";

import { Avatar } from "@/components/site/Avatar";
import { Dropdown, MENU_ITEM } from "@/components/site/Dropdown";
import { BODY, DANGER, ERROR, SECONDARY, SMALL, SURFACE } from "@/components/site/ui";
import { authClient } from "@/lib/auth-client";

const ROLES = ["owner", "admin", "member"] as const;
const roleName = (role: string) => role.slice(0, 1).toUpperCase() + role.slice(1);

type Member = { id: string; name: string; email: string; image: string | null; role: string };

/// One member: who, their role, and for owners and admins a role picker and
/// Remove, which asks once more on the row.
export function MemberRow({
  orgId,
  member,
  you,
  canEdit,
  canMakeOwner,
}: {
  orgId: string;
  member: Member;
  you: boolean;
  canEdit: boolean;
  canMakeOwner: boolean;
}) {
  const router = useRouter();
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();

  const act = (step: () => Promise<{ error: { message?: string } | null }>) =>
    start(async () => {
      const { error } = await step();
      setError(error ? (error.message ?? "That didn't work") : null);
      if (!error) router.refresh();
    });

  const setRole = (role: string) =>
    act(() => authClient.organization.updateMemberRole({ organizationId: orgId, memberId: member.id, role: role as "member" }));
  const remove = () =>
    act(() => authClient.organization.removeMember({ organizationId: orgId, memberIdOrEmail: member.id }));

  return (
    <li className={SURFACE}>
      <div className="flex min-h-18 items-center gap-4 py-3 pr-4 pl-6">
        <Avatar user={member} size={32} />
        <div className="flex min-w-0 flex-1 flex-col">
          <p className={`flex items-baseline gap-2 ${BODY}`}>
            <span className="truncate">{member.name}</span>
            {you && <span className={`text-site-muted ${SMALL}`}>You</span>}
          </p>
          <p className={`truncate text-site-muted ${SMALL}`}>{member.email}</p>
        </div>
        {confirming ? (
          <div className="flex shrink-0 gap-2">
            <button type="button" onClick={() => setConfirming(false)} className={SECONDARY}>
              Cancel
            </button>
            <button type="button" disabled={pending} onClick={remove} className={DANGER}>
              Remove {member.name}
            </button>
          </div>
        ) : (
          <>
            {canEdit ? (
              <label className="relative flex h-8 w-30 shrink-0 items-center">
                <span className="sr-only">Role</span>
                <select
                  value={member.role}
                  disabled={pending}
                  onChange={(e) => setRole(e.target.value)}
                  className={`size-full cursor-pointer appearance-none rounded-md border border-site-line bg-transparent pr-8 pl-3 text-site-text ${SMALL}`}
                >
                  {ROLES.filter((r) => canMakeOwner || r !== "owner" || member.role === "owner").map((r) => (
                    <option key={r} value={r} className="bg-site-menu">
                      {roleName(r)}
                    </option>
                  ))}
                </select>
                <ChevronDown aria-hidden size={14} className="pointer-events-none absolute right-2.5 text-site-muted" />
              </label>
            ) : (
              <span className={`flex h-8 w-30 shrink-0 items-center pl-3 text-site-muted ${SMALL}`}>{roleName(member.role)}</span>
            )}
            {canEdit ? (
              <Dropdown
                label={`${member.name} actions`}
                align="right"
                panelClassName="w-44"
                className="flex size-8 items-center justify-center rounded-md text-site-muted transition-colors hover:bg-site-surface hover:text-site-text"
                trigger={<Ellipsis aria-hidden size={16} />}
              >
                <button type="button" onClick={() => setConfirming(true)} className={`${MENU_ITEM} text-[#FF7A7A]! light:text-[#D93636]!`}>
                  Remove
                </button>
              </Dropdown>
            ) : (
              <span className="size-8 shrink-0" />
            )}
          </>
        )}
      </div>
      {error && <p className={`px-6 pb-3 ${ERROR}`}>{error}</p>}
    </li>
  );
}
