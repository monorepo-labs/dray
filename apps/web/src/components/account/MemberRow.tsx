"use client";

import { ChevronDown, Ellipsis, Plus } from "lucide-react";
import { useState, useTransition } from "react";

import { cancelInvite, invite, removeMember, setRole } from "@/app/app/[slug]/members/actions";
import { Avatar } from "@/components/site/Avatar";
import { Dropdown, MENU_ITEM } from "@/components/site/Dropdown";
import { BODY, DANGER, ERROR, INPUT, LABEL, PRIMARY, SECONDARY, SMALL, SURFACE } from "@/components/site/ui";

type Role = "admin" | "member";
const roleName = (role: string) => role.slice(0, 1).toUpperCase() + role.slice(1);

const ROW = "flex min-h-18 items-center gap-4 py-3 pr-4 pl-6";
const SLOT = "flex h-8 w-30 shrink-0 items-center";
const MORE =
  "flex size-8 items-center justify-center rounded-md text-site-muted transition-colors hover:bg-site-surface hover:text-site-text";
const DANGER_ITEM = `${MENU_ITEM} text-[#FF7A7A]! light:text-[#D93636]!`;

/// Member or Admin, as a small select. Owner is never offered: an org's
/// owner is whoever made it.
function RoleSelect({ value, disabled, onChange }: { value: string; disabled?: boolean; onChange: (role: Role) => void }) {
  return (
    <label className={`relative ${SLOT}`}>
      <span className="sr-only">Role</span>
      <select
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value as Role)}
        className={`size-full cursor-pointer appearance-none rounded-md border border-site-line bg-transparent pr-8 pl-3 text-site-text ${SMALL}`}
      >
        <option value="member" className="bg-site-menu">
          Member
        </option>
        <option value="admin" className="bg-site-menu">
          Admin
        </option>
      </select>
      <ChevronDown aria-hidden size={14} className="pointer-events-none absolute right-2.5 text-site-muted" />
    </label>
  );
}

/// Copies `text`, and says so on the button for a moment.
function useCopy() {
  const [copied, setCopied] = useState(false);
  const copy = (text: string) =>
    void navigator.clipboard.writeText(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    });
  return { copied, copy };
}

type Member = { id: string; name: string; email: string; image: string | null; role: string };

/// One member: who, their role, and for owners and admins a role picker and
/// Remove, which asks once more on the row.
export function MemberRow({ orgId, member, you, canEdit }: { orgId: string; member: Member; you: boolean; canEdit: boolean }) {
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();
  const run = (action: () => Promise<string | null>) => start(async () => setError(await action()));

  return (
    <li className={SURFACE}>
      <div className={ROW}>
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
            <button type="button" disabled={pending} onClick={() => run(() => removeMember(orgId, member.id))} className={DANGER}>
              Remove {member.name}
            </button>
          </div>
        ) : (
          <>
            {canEdit ? (
              <RoleSelect value={member.role} disabled={pending} onChange={(role) => run(() => setRole(orgId, member.id, role))} />
            ) : (
              <span className={`${SLOT} pl-3 text-site-muted ${SMALL}`}>{roleName(member.role)}</span>
            )}
            {canEdit ? (
              <Dropdown label={`${member.name} actions`} align="right" panelClassName="w-44" className={MORE} trigger={<Ellipsis aria-hidden size={16} />}>
                <button type="button" onClick={() => setConfirming(true)} className={DANGER_ITEM}>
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

/// An invite not yet taken: Copy link, since an email may not go out, and
/// Resend and Cancel in its menu.
export function InviteRow({
  orgId,
  invite: pending,
}: {
  orgId: string;
  invite: { id: string; email: string; role: string; link: string; invited: string };
}) {
  const [error, setError] = useState<string | null>(null);
  const [busy, start] = useTransition();
  const { copied, copy } = useCopy();

  const resend = () =>
    start(async () => {
      const answer = await invite(orgId, pending.email, pending.role === "admin" ? "admin" : "member");
      setError("error" in answer ? answer.error : null);
    });

  return (
    <li className={SURFACE}>
      <div className={ROW}>
        <Avatar user={{ name: pending.email }} size={32} outline />
        <div className="flex min-w-0 flex-1 flex-col">
          <p className={`truncate ${BODY}`}>{pending.email}</p>
          <p className={`truncate text-site-muted ${SMALL}`}>
            {pending.invited} · {roleName(pending.role)}
          </p>
        </div>
        <button type="button" onClick={() => copy(pending.link)} className={`${SECONDARY} h-8! w-30 px-0!`}>
          {copied ? "Copied" : "Copy link"}
        </button>
        <Dropdown label={`${pending.email} actions`} align="right" panelClassName="w-44" className={MORE} trigger={<Ellipsis aria-hidden size={16} />}>
          <button type="button" disabled={busy} onClick={resend} className={MENU_ITEM}>
            Resend
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={() => start(async () => setError(await cancelInvite(pending.id)))}
            className={DANGER_ITEM}
          >
            Cancel invite
          </button>
        </Dropdown>
      </div>
      {error && <p className={`px-6 pb-3 ${ERROR}`}>{error}</p>}
    </li>
  );
}

/// Invite, in the page's header: an email and a role, then the link to copy,
/// since the email may not go out.
export function InviteButton({ orgId }: { orgId: string }) {
  const [role, setRoleChoice] = useState<Role>("member");
  const [link, setLink] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();
  const { copied, copy } = useCopy();

  return (
    <Dropdown
      label="Invite"
      align="right"
      keepOpen
      className={PRIMARY}
      panelClassName="w-[400px] max-w-[calc(100vw-40px)] gap-3! p-4!"
      trigger={
        <>
          <Plus aria-hidden size={16} strokeWidth={2} />
          Invite
        </>
      }
    >
      <form
        className="flex flex-col gap-3"
        action={(form) =>
          start(async () => {
            const answer = await invite(orgId, String(form.get("email")), role);
            if ("error" in answer) {
              setError(answer.error);
              setLink(null);
            } else {
              setError(null);
              setLink(answer.link);
            }
          })
        }
      >
        <label className="flex flex-col gap-2">
          <span className={LABEL}>Email</span>
          <input name="email" type="email" required autoFocus className={INPUT} />
        </label>
        <div className="flex items-end gap-2">
          <div className="flex flex-col gap-2">
            <span aria-hidden className={LABEL}>
              Role
            </span>
            <RoleSelect value={role} onChange={setRoleChoice} />
          </div>
          <div className="flex-1" />
          <button type="submit" disabled={pending} className={PRIMARY}>
            Invite
          </button>
        </div>
      </form>
      {error && <p className={ERROR}>{error}</p>}
      {link && (
        <div className="flex items-center gap-2 border-t border-site-surface pt-3">
          <p className={`min-w-0 flex-1 truncate text-site-muted ${SMALL}`}>{link}</p>
          <button type="button" onClick={() => copy(link)} className={SECONDARY}>
            {copied ? "Copied" : "Copy link"}
          </button>
        </div>
      )}
    </Dropdown>
  );
}
