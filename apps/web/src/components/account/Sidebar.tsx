"use client";

import { Check, ChevronsUpDown, Cloud, Plus, Server, Settings, Users } from "lucide-react";
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";

import { flipScheme } from "@/components/home/SchemeToggle";
import { Avatar, OrgMark } from "@/components/site/Avatar";
import { Dropdown, MENU_ITEM, MENU_RULE } from "@/components/site/Dropdown";
import { PlanIcon } from "@/components/site/PlanIcon";
import { Wordmark } from "@/components/Wordmark";
import { authClient } from "@/lib/auth-client";
import { planById, type PlanId } from "@/lib/plans";

type Org = { id: string; slug: string; plan: PlanId };
type User = { name: string; email: string; image: string | null };

const PAGES = [
  { path: "servers", label: "Servers", Icon: Server },
  { path: "members", label: "Members", Icon: Users },
  { path: "cloud", label: "Cloud", Icon: Cloud },
  { path: "settings", label: "Settings", Icon: Settings },
];

/// The web app's left column: wordmark, the org switcher, the org's pages,
/// and the reader's own menu at the foot.
export function Sidebar({ org, orgs, user }: { org: Org; orgs: Org[]; user: User }) {
  const path = usePathname();

  return (
    <aside className="flex shrink-0 flex-col border-site-surface p-4 max-md:border-b md:sticky md:top-0 md:h-screen md:w-60 md:border-r">
      <Link href="/" aria-label="Dray home" className="flex h-10 shrink-0 items-center pl-2.5">
        <Wordmark className="h-[11px] w-auto text-site-text" />
      </Link>

      <OrgSwitcher org={org} orgs={orgs} />

      <nav aria-label="Org" className="mt-6 flex gap-0.5 max-md:overflow-x-auto max-md:[scrollbar-width:none] md:flex-col">
        {PAGES.map(({ path: page, label, Icon }) => {
          const href = `/app/${org.slug}/${page}`;
          const here = path === href;
          return (
            <Link
              key={page}
              href={href}
              aria-current={here ? "page" : undefined}
              className={`flex h-9 shrink-0 items-center gap-2.5 rounded-md px-2.5 text-sm leading-5 font-medium transition-colors ${
                here ? "bg-site-surface text-site-text" : "text-site-muted hover:bg-site-surface hover:text-site-text"
              }`}
            >
              <Icon aria-hidden size={16} strokeWidth={2} />
              {label}
            </Link>
          );
        })}
      </nav>

      <div className="flex-1" />
      <AccountMenu user={user} />
    </aside>
  );
}

/// One org as the switcher draws it: its mark, its address and its plan.
function OrgLine({ org }: { org: Org }) {
  const plan = planById(org.plan);
  return (
    <>
      <OrgMark org={org} />
      <span className="flex min-w-0 flex-1 flex-col text-left">
        <span className="truncate text-sm leading-5 font-medium text-site-text">{org.slug}</span>
        {plan && (
          <span className="flex items-center gap-1 text-[13px] leading-4 text-site-muted">
            <PlanIcon plan={plan.id} size={12} />
            {plan.name}
          </span>
        )}
      </span>
    </>
  );
}

function OrgSwitcher({ org, orgs }: { org: Org; orgs: Org[] }) {
  return (
    <div className="mt-4">
      <Dropdown
        label="Switch organization"
        className="flex h-13 w-full items-center gap-2.5 rounded-md bg-site-surface px-2.5 transition-colors hover:bg-site-raised"
        panelClassName="w-68"
        trigger={
          <>
            <OrgLine org={org} />
            <ChevronsUpDown aria-hidden size={16} className="shrink-0 text-site-muted" />
          </>
        }
      >
        {orgs.map((o) => (
          <Link
            key={o.id}
            href={`/app/${o.slug}/servers`}
            aria-current={o.id === org.id ? "page" : undefined}
            className="flex h-13 shrink-0 items-center gap-2.5 rounded-md px-2.5 transition-colors hover:bg-site-surface aria-[current=page]:bg-site-surface"
          >
            <OrgLine org={o} />
            {o.id === org.id && <Check aria-hidden size={16} className="shrink-0 text-site-text" />}
          </Link>
        ))}
        <div className={MENU_RULE} />
        <Link href="/app/new" className={MENU_ITEM}>
          <Plus aria-hidden size={16} className="text-site-muted" />
          New organization
        </Link>
      </Dropdown>
    </div>
  );
}

function AccountMenu({ user }: { user: User }) {
  const router = useRouter();

  const signOut = async () => {
    await authClient.signOut();
    router.push("/");
    router.refresh();
  };

  return (
    <Dropdown
      label="Account"
      up
      className="flex h-11 w-full items-center gap-2.5 rounded-md px-2.5 transition-colors hover:bg-site-surface"
      panelClassName="w-full"
      trigger={
        <>
          <Avatar user={user} />
          <span className="min-w-0 flex-1 truncate text-left text-[13px] leading-4 text-site-soft">{user.email}</span>
          <ChevronsUpDown aria-hidden size={16} className="shrink-0 text-site-muted" />
        </>
      }
    >
      <Link href="/app/account" className={MENU_ITEM}>
        Account settings
      </Link>
      <button type="button" onClick={flipScheme} className={MENU_ITEM}>
        <span className="light:hidden">Light mode</span>
        <span className="hidden light:inline">Dark mode</span>
      </button>
      <div className={MENU_RULE} />
      <button type="button" onClick={signOut} className={MENU_ITEM}>
        Sign out
      </button>
    </Dropdown>
  );
}
