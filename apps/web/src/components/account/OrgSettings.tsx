"use client";

import { useRouter } from "next/navigation";
import { useState, useTransition } from "react";

import { leaveTeam } from "@/app/app/[slug]/members/actions";
import { GitHubGlyph } from "@/components/GitHubGlyph";
import { BODY, DANGER, ERROR, INPUT, PRIMARY, SECONDARY, SMALL, SURFACE } from "@/components/site/ui";
import { authClient } from "@/lib/auth-client";

import { AddressInput, orgProblem } from "./OrgForm";
import { SectionTitle } from "./PageHeader";

type Org = { id: string; name: string; slug: string };

const ROW = `flex min-h-18 items-center gap-6 px-6 py-4 ${SURFACE}`;

/// The org's settings: name and address for owners and admins, Leave for
/// anyone but an owner, Delete for the owner alone and never on their only
/// org. Better Auth enforces each of these again; the page only hides what
/// would be refused.
export function OrgSettings({
  org,
  isOwner,
  canManage,
  onlyOrg,
  github,
}: {
  org: Org;
  isOwner: boolean;
  canManage: boolean;
  onlyOrg: boolean;
  github: GitHubOwner[];
}) {
  const leave = !isOwner;
  const remove = isOwner && !onlyOrg;
  return (
    <>
      <Details org={org} canManage={canManage} />
      <GitHubRow github={github} canManage={canManage} />
      {(leave || remove) && (
        <section className="flex flex-col gap-4">
          <SectionTitle>{leave && remove ? "Leave or delete" : leave ? "Leave" : "Delete"}</SectionTitle>
          <div className="flex flex-col gap-0.5 sm:flex-row">
            {leave && <LeaveOrg org={org} />}
            {remove && <DeleteOrg org={org} />}
          </div>
        </section>
      )}
    </>
  );
}

function Details({ org, canManage }: { org: Org; canManage: boolean }) {
  const router = useRouter();
  const [name, setName] = useState(org.name);
  const [slug, setSlug] = useState(org.slug);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const unchanged = name.trim() === org.name && slug === org.slug;

  const save = async (e: React.FormEvent) => {
    e.preventDefault();
    const problem = orgProblem(name, slug);
    if (problem) return setError(problem);
    setBusy(true);
    const { error } = await authClient.organization.update({
      organizationId: org.id,
      data: { name: name.trim(), slug },
    });
    setBusy(false);
    if (error) return setError(error.message ?? "Couldn't save.");
    setError(null);
    if (slug !== org.slug) router.replace(`/app/${slug}/settings`);
    router.refresh();
  };

  return (
    <section className="flex flex-col gap-4">
      <SectionTitle>Organization</SectionTitle>
      <form onSubmit={save} className="flex flex-col gap-0.5">
        <label className={`${ROW} max-sm:flex-col max-sm:items-stretch max-sm:gap-2`}>
          <span className={`w-40 shrink-0 ${BODY}`}>Name</span>
          <input
            value={name}
            disabled={!canManage}
            maxLength={80}
            onChange={(e) => setName(e.target.value)}
            className={INPUT}
          />
        </label>
        <label className={`${ROW} max-sm:flex-col max-sm:items-stretch max-sm:gap-2`}>
          <span className={`w-40 shrink-0 ${BODY}`}>Address</span>
          <AddressInput value={slug} onChange={setSlug} disabled={!canManage} />
        </label>
        {canManage && (
          <div className={`${ROW} justify-end`}>
            {error && <p className={`mr-auto ${ERROR}`}>{error}</p>}
            <button type="submit" disabled={busy || unchanged} className={PRIMARY}>
              Save
            </button>
          </div>
        )}
      </form>
    </section>
  );
}

/// A GitHub user or org the org holds, as Settings › Cloud linked it, with
/// GitHub's page for its install of the Dray app where there is one.
type GitHubOwner = { login: string; installed: boolean; manageUrl: string | null };

/// The org's GitHub owners, one row each, or one row saying there are none.
/// Linking happens in Dray, where the owner is proved.
function GitHubRow({ github, canManage }: { github: GitHubOwner[]; canManage: boolean }) {
  return (
    <section className="flex flex-col gap-4">
      <SectionTitle>GitHub</SectionTitle>
      <ul className="flex flex-col gap-0.5">
        {github.length === 0 ? (
          <li className={`flex min-h-18 items-center gap-3 px-6 ${SURFACE}`}>
            <GitHubGlyph className="size-5 shrink-0" />
            <p className={`min-w-0 flex-1 truncate ${BODY}`}>GitHub</p>
            <span className="size-2 shrink-0 rounded-full bg-site-text/30" />
            <span className={`text-site-muted ${SMALL}`}>Not connected</span>
          </li>
        ) : (
          github.map((g) => (
            <li key={g.login} className={`flex min-h-18 items-center gap-3 px-6 ${SURFACE}`}>
              <GitHubGlyph className="size-5 shrink-0" />
              <p className={`min-w-0 flex-1 truncate ${BODY}`}>{g.login}</p>
              <span className={`size-2 shrink-0 rounded-full ${g.installed ? "bg-site-online" : "bg-site-text/30"}`} />
              <span className={`text-site-muted ${SMALL}`}>{g.installed ? "Connected" : "App not installed"}</span>
              {canManage && g.manageUrl && (
                <a href={g.manageUrl} target="_blank" rel="noopener noreferrer" className={`ml-3 ${SECONDARY}`}>
                  Manage
                </a>
              )}
            </li>
          ))
        )}
      </ul>
    </section>
  );
}

function LeaveOrg({ org }: { org: Org }) {
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();

  const leave = () => start(async () => setError(await leaveTeam(org.id)));

  return (
    <div className={`flex flex-1 flex-col justify-center ${SURFACE}`}>
      <div className="flex min-h-18 items-center justify-between gap-4 px-6">
        <p className={BODY}>Leave {org.slug}</p>
        <button type="button" disabled={pending} onClick={leave} className={SECONDARY}>
          Leave
        </button>
      </div>
      {error && <p className={`px-6 pb-4 ${ERROR}`}>{error}</p>}
    </div>
  );
}

/// Delete asks for the org's address typed out before it goes.
function DeleteOrg({ org }: { org: Org }) {
  const router = useRouter();
  const [confirming, setConfirming] = useState(false);
  const [typed, setTyped] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const remove = async () => {
    setBusy(true);
    const { error } = await authClient.organization.delete({ organizationId: org.id });
    if (error) {
      setError(error.message ?? "Couldn't delete.");
      return setBusy(false);
    }
    router.push("/app");
    router.refresh();
  };

  return (
    <div className={`flex flex-1 flex-col justify-center ${SURFACE}`}>
      <div className="flex min-h-18 items-center justify-between gap-4 px-6">
        <p className={BODY}>Delete {org.slug}</p>
        {!confirming && (
          <button type="button" onClick={() => setConfirming(true)} className={DANGER}>
            Delete
          </button>
        )}
      </div>
      {confirming && (
        <div className="flex gap-2 px-6 pb-4">
          <input
            value={typed}
            autoFocus
            onChange={(e) => setTyped(e.target.value)}
            placeholder={org.slug}
            aria-label={`Type ${org.slug} to delete it`}
            className={INPUT}
          />
          <button type="button" onClick={remove} disabled={busy || typed !== org.slug} className={DANGER}>
            Delete
          </button>
        </div>
      )}
      {error && <p className={`px-6 pb-4 ${ERROR}`}>{error}</p>}
    </div>
  );
}
