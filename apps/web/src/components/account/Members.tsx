"use client";

import { useState, useTransition } from "react";

import { cancelInvite, invite, leaveTeam, removeMember, setRole } from "@/app/app/[slug]/members/actions";

import { DANGER, ERROR, INPUT, LABEL, MUTED, PRIMARY, SECONDARY } from "./styles";

type Role = "admin" | "member";

/// An email and a role. Every invite answers its link, shown to copy, since
/// the email may not go out.
export function InviteForm({ orgId }: { orgId: string }) {
  const [role, setRoleChoice] = useState<Role>("member");
  const [link, setLink] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [pending, start] = useTransition();

  return (
    <div className="mt-8">
      <form
        className="flex flex-col gap-2 sm:flex-row"
        action={(form) =>
          start(async () => {
            const answer = await invite(orgId, String(form.get("email")), role);
            if ("error" in answer) {
              setError(answer.error);
              setLink(null);
            } else {
              setError(null);
              setLink(answer.link);
              setCopied(false);
            }
          })
        }
      >
        <input name="email" type="email" required placeholder="Email address" aria-label="Email address" className={INPUT} />
        <select
          value={role}
          onChange={(e) => setRoleChoice(e.target.value as Role)}
          aria-label="Role"
          className={`${INPUT} sm:w-36`}
        >
          <option value="member">Member</option>
          <option value="admin">Admin</option>
        </select>
        <button type="submit" disabled={pending} className={`${PRIMARY} shrink-0`}>
          {pending ? "Inviting…" : "Invite"}
        </button>
      </form>
      {error && <p className={`mt-2 ${ERROR}`}>{error}</p>}
      {link && (
        <div className="mt-3 flex items-center gap-2">
          <p className={`min-w-0 flex-1 truncate font-mono text-[12px] ${MUTED}`}>{link}</p>
          <button
            type="button"
            className={SECONDARY}
            onClick={() => navigator.clipboard.writeText(link).then(() => setCopied(true))}
          >
            {copied ? "Copied" : "Copy link"}
          </button>
        </div>
      )}
    </div>
  );
}

/// One invite still waiting, with its link to copy and Cancel.
export function PendingInvite({
  invite: pending,
}: {
  invite: { id: string; email: string; role: string; link: string; expires: string };
}) {
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [busy, start] = useTransition();
  return (
    <li className="px-4 py-3">
      <div className="flex items-center gap-3">
        <div className="min-w-0 flex-1">
          <p className="truncate text-[15px]">{pending.email}</p>
          <p className={`truncate text-[13px] ${MUTED}`}>Invited as {pending.role}. {pending.expires}.</p>
        </div>
        <button
          type="button"
          className={SECONDARY}
          onClick={() => navigator.clipboard.writeText(pending.link).then(() => setCopied(true))}
        >
          {copied ? "Copied" : "Copy link"}
        </button>
        <button
          type="button"
          disabled={busy}
          className={DANGER}
          onClick={() => start(async () => setError(await cancelInvite(pending.id)))}
        >
          Cancel
        </button>
      </div>
      {error && <p className={`mt-2 ${ERROR}`}>{error}</p>}
    </li>
  );
}

/// What an owner or admin can change on another member's row, and the
/// reader's own Leave.
export function MemberActions({
  orgId,
  member,
  isMe,
  canManage,
}: {
  orgId: string;
  member: { id: string; role: string };
  isMe: boolean;
  canManage: boolean;
}) {
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [busy, start] = useTransition();
  const owner = member.role.split(",").includes("owner");
  const run = (action: () => Promise<string | null>) => start(async () => setError(await action()));

  let controls: React.ReactNode = <span className={LABEL}>{member.role.split(",").join(", ")}</span>;
  if (isMe && !owner) {
    controls = (
      <>
        <span className={LABEL}>{member.role}</span>
        <button
          type="button"
          disabled={busy}
          className={DANGER}
          onClick={() => (confirming ? run(() => leaveTeam(orgId)) : setConfirming(true))}
          onBlur={() => setConfirming(false)}
        >
          {confirming ? "Really leave?" : "Leave"}
        </button>
      </>
    );
  } else if (canManage && !isMe && !owner) {
    controls = (
      <>
        <select
          value={member.role}
          disabled={busy}
          aria-label="Role"
          onChange={(e) => run(() => setRole(orgId, member.id, e.target.value as Role))}
          className={`${INPUT} h-10 w-28`}
        >
          <option value="member">Member</option>
          <option value="admin">Admin</option>
        </select>
        <button
          type="button"
          disabled={busy}
          className={DANGER}
          onClick={() => (confirming ? run(() => removeMember(orgId, member.id)) : setConfirming(true))}
          onBlur={() => setConfirming(false)}
        >
          {confirming ? "Really remove?" : "Remove"}
        </button>
      </>
    );
  }
  return (
    <div className="flex shrink-0 flex-col items-end gap-1">
      <div className="flex items-center gap-2">{controls}</div>
      {error && <p className={ERROR}>{error}</p>}
    </div>
  );
}
