import { ArrowUpRight, Check, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, ClipboardList, Eye, EyeOff, Lock, LockOpen, Plus, Trash2 } from "lucide-react";
import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";

import { openUrl } from "@tauri-apps/plugin-opener";

import AgentIcon from "@/components/AgentIcon";
import { CheckIcon, CloudIcon, FolderIcon, IntegrationsIcon, ServersIcon } from "@/components/DrayIcons";
import GitHubIcon from "@/components/GitHubIcon";
import SettingsHeaderAction, { useOwnSettingsTitle } from "@/components/settings/headerAction";
import OrgBadge from "@/components/settings/OrgBadge";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { DEFAULT_SIZE, githubSlug } from "@/lib/cloud";
import {
  ago,
  type BaseStatus,
  type BuildStep,
  claudeLogin,
  clock,
  cloudApi,
  type CloudApp,
  type CloudLogEntry,
  type CloudAccounts,
  type CloudOrg,
  type CloudProjectConfig,
  type CloudProjectSummary,
  dollars,
  logLine,
  namesOnly,
  type EnvEdit,
  parseDotenv,
  price,
  pageOrg,
  paidPlan,
  pickPageOrg,
  planLine,
  projectRows,
  type ProjectSave,
  refreshCloudAccount,
  takeCloudRoute,
  usageBars,
  useCloudAccount,
  withDetected,
} from "@/lib/cloudAccount";
import { askSignIn } from "@/lib/signInNudge";
import { invoke, LOCAL, serverOfPath } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { Project } from "@/types/events";

/// Settings › Cloud (Paper, "Dray Cloud" page, v2 P1–P4): the org's plan,
/// credits and Cloud projects, and each project's base: the env, setup and
/// apps a Cloud task's machine starts from, and the build that makes it.
///
/// The org is the first one on a plan; picking another waits on its design.
export default function CloudSettings({ projects }: { projects: Project[] }) {
  const { orgs, accounts, error, loading } = useCloudAccount();
  const [open, setOpen] = useState<string | null>(() => takeCloudRoute());
  // Fresh on every open: a plan or project changed on the site since launch shows at once.
  useEffect(() => void refreshCloudAccount(), []);

  if (error === "signed_out") return <SignedOut />;
  if (!orgs) {
    return error ? <Failed message={error} /> : null;
  }
  const org = pageOrg(orgs);
  if (!org) return <NoOrg />;
  if (open) {
    return (
      <ProjectPage
        key={open}
        org={org}
        slug={open}
        checkout={checkoutOf(projects, open)}
        onBack={() => {
          setOpen(null);
          void refreshCloudAccount();
        }}
      />
    );
  }
  return (
    <>
      <OrgPicker orgs={orgs} org={org} />
      {error && <Failed message={error} busy={loading} />}
      <PlanSection org={org} />
      <CreditsSection org={org} />
      <ProjectsSection rows={projectRows(org, orgs, projects)} onOpen={setOpen} />
      <BotsSection org={org} />
      {accounts && <AccountsSection org={org} accounts={accounts} />}
      {org.admin && <ActivitySection org={org} />}
    </>
  );
}

/// How many of the log's lines the page opens on; More takes a page on.
const ACTIVITY_FIRST = 8;
const ACTIVITY_PAGE = 50;

/// The org's Cloud log, for its owners and admins (#1856): who changed which
/// variable or command, built or revealed, when, and from which machine.
function ActivitySection({ org }: { org: CloudOrg }) {
  const [entries, setEntries] = useState<CloudLogEntry[] | null>(null);
  const [next, setNext] = useState<number | null>(null);
  const [shown, setShown] = useState(ACTIVITY_FIRST);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    (from: number | null) => {
      setBusy(true);
      return cloudApi
        .log(org.id, from)
        .then(
          (page) => {
            // By id: a line written since the last page moves every offset on.
            setEntries((have) => {
              const all = from === null ? [] : [...(have ?? [])];
              const ids = new Set(all.map((e) => e.id));
              return [...all, ...page.entries.filter((e) => !ids.has(e.id))];
            });
            setNext(page.next);
            setError(null);
          },
          (e) => setError(String(e)),
        )
        .finally(() => setBusy(false));
    },
    [org.id],
  );
  useEffect(() => {
    setEntries(null);
    setShown(ACTIVITY_FIRST);
    void load(null);
  }, [load]);

  const more = () => {
    const want = shown + ACTIVITY_PAGE;
    setShown(want);
    if ((entries?.length ?? 0) < want && next !== null) void load(next);
  };

  return (
    <SettingsSection title="Activity">
      <SettingsCard>
        {entries === null ? (
          <CardRow title={error ?? "Loading"} dim />
        ) : entries.length === 0 ? (
          <CardRow title="None" dim />
        ) : (
          entries.slice(0, shown).map((e) => {
            const line = logLine(e);
            return (
              <CardRow
                key={e.id}
                title={
                  <>
                    {e.who} <span className="font-normal text-muted-foreground">{line.did}</span>
                  </>
                }
                detail={line.from}
                // Wrapped, not cut: a line's last word can be the one that matters.
                className="[&_.truncate]:whitespace-normal"
              >
                <span className="pr-1 text-xs text-muted-foreground">{ago(e.at)}</span>
              </CardRow>
            );
          })
        )}
        {entries && (entries.length > shown || next !== null) && (
          <div className="flex justify-center p-2">
            <Button variant="ghost" size="sm" disabled={busy} onClick={more}>
              More
            </Button>
          </div>
        )}
      </SettingsCard>
    </SettingsSection>
  );
}

/// Which org the page shows, beside its title (Paper v2 · P1).
function OrgPicker({ orgs, org }: { orgs: CloudOrg[]; org: CloudOrg }) {
  return (
    <SettingsHeaderAction>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="outline" size="sm" className="ml-auto max-w-64 gap-1.5 pr-2 pl-1.5">
            <OrgBadge org={org} />
            <span className="truncate">{org.slug}</span>
            <ChevronDown className="text-muted-foreground" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-66">
          {orgs.map((o) => (
            <DropdownMenuItem key={o.id} onSelect={() => pickPageOrg(o.id)} className="gap-2 text-ui">
              <OrgBadge org={o} />
              <span className="min-w-0 flex-1 truncate">{o.slug}</span>
              <span className="shrink-0 pl-3 text-xs text-muted-foreground">{planLine(o)}</span>
              {o.id === org.id && <Check className="size-3.5" />}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </SettingsHeaderAction>
  );
}

/// A checkout of `slug` to read its setup from, This Mac's first.
function checkoutOf(projects: Project[], slug: string): Project | null {
  const all = projects.filter((p) => githubSlug(p.remote)?.toLowerCase() === slug.toLowerCase());
  return all.find((p) => serverOfPath(p.path) === LOCAL) ?? all[0] ?? null;
}

const repoName = (slug: string) => slug.split("/")[1] ?? slug;

function Outward({ children, onClick, primary }: { children: ReactNode; onClick: () => void; primary?: boolean }) {
  return (
    <Button variant={primary ? "default" : "outline"} size="sm" onClick={onClick}>
      {children}
      <ArrowUpRight className={primary ? undefined : "text-muted-foreground"} />
    </Button>
  );
}

function SignedOut() {
  return (
    <SettingsCard>
      <CardRow icon={<IconTile dim><CloudIcon /></IconTile>} title="Signed out" dim>
        <Button size="sm" onClick={askSignIn}>
          Sign in
        </Button>
      </CardRow>
    </SettingsCard>
  );
}

function NoOrg() {
  return (
    <SettingsCard>
      <CardRow icon={<IconTile dim><CloudIcon /></IconTile>} title="No organization" dim />
    </SettingsCard>
  );
}

function Failed({ message, busy }: { message: string; busy?: boolean }) {
  return (
    <div className="flex items-center gap-2 px-1">
      <p className="min-w-0 flex-1 text-ui break-words text-destructive">{message}</p>
      <Button variant="outline" size="sm" disabled={busy} onClick={() => void refreshCloudAccount()}>
        Retry
      </Button>
    </div>
  );
}

const shortDate = (iso: string) => new Date(iso).toLocaleDateString(undefined, { month: "short", day: "numeric" });

function PlanSection({ org }: { org: CloudOrg }) {
  const plan = org.plan;
  if (!plan || !paidPlan(org)) {
    return (
      <SettingsSection title="Plan">
        <SettingsCard>
          <CardRow icon={<IconTile dim><CloudIcon /></IconTile>} title={plan?.name ?? "No plan"} dim>
            <Outward primary onClick={() => void openUrl(org.links.manage)}>
              Choose a plan
            </Outward>
          </CardRow>
        </SettingsCard>
      </SettingsSection>
    );
  }
  const spent = org.usage.reduce((sum, d) => sum + d.cents, 0);
  const hours = Math.round(org.usage.reduce((sum, d) => sum + d.seconds, 0) / 3600);
  const allowance = plan.centsPerHour ? Math.round(plan.includedCents / plan.centsPerHour) : 0;
  const bars = usageBars(plan, org.usage);
  const peak = Math.max(1, ...bars.map((b) => b ?? 0));
  const today = bars.indexOf(null) < 0 ? bars.length - 1 : bars.indexOf(null) - 1;
  return (
    <SettingsSection title="Plan">
      <SettingsCard>
        <CardRow
          icon={<IconTile><CloudIcon /></IconTile>}
          title={`${plan.name} · ${price(plan.priceCents)}`}
          detail={`${dollars(plan.includedCents).replace(/\.00$/, "")} of Cloud included · Renews ${shortDate(plan.periodEnd)}`}
        >
          <Outward onClick={() => void openUrl(org.links.manage)}>Manage</Outward>
        </CardRow>
        <div className="flex flex-col gap-3 p-3">
          <div className="flex items-baseline gap-1 text-ui">
            <span className="text-2xl font-semibold tracking-[-0.02em]">{hours.toLocaleString("en-US")} h</span>
            <span className="text-muted-foreground">/ {allowance.toLocaleString("en-US")} h</span>
            <span className="flex-1" />
            <span className="font-medium">{dollars(spent)}</span>
            <span className="text-muted-foreground">/ {dollars(plan.includedCents)}</span>
          </div>
          <div className="h-1.5 overflow-hidden rounded-[3px] bg-foreground/10">
            <div
              className="h-full rounded-[3px] bg-foreground"
              style={{ width: `${Math.min(100, (spent / Math.max(1, plan.includedCents)) * 100)}%` }}
            />
          </div>
          <div className="flex flex-col gap-1 pt-1">
            <div className="flex h-8 items-end gap-1" aria-hidden>
              {bars.map((seconds, i) => (
                <div
                  key={i}
                  className={cn(
                    "flex-1 rounded-xs",
                    seconds === null ? "bg-foreground/10" : i === today ? "bg-foreground" : "bg-muted-foreground/50",
                  )}
                  style={{ height: seconds ? `${Math.max(4, Math.round((seconds / peak) * 32))}px` : "2px" }}
                />
              ))}
            </div>
            <div className="flex text-[11px] leading-3.5 text-muted-foreground">
              <span className="flex-1">{shortDate(plan.periodStart)}</span>
              <span>{shortDate(plan.periodEnd)}</span>
            </div>
          </div>
        </div>
      </SettingsCard>
    </SettingsSection>
  );
}

/// A coin, from the Credits row in Paper. The $ is cut through, as
/// `DrayIcons` cuts its holes, so it shows the tile behind in either theme.
function CoinIcon() {
  const mask = `coin-${useId().replace(/[^\w-]/g, "")}`;
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden>
      <mask id={mask}>
        <rect width="24" height="24" fill="#fff" />
        <path
          d="M14.8 9.2c-.4-.9-1.5-1.4-2.8-1.4-1.6 0-2.8.8-2.8 2s1.2 1.6 2.8 2c1.6.4 2.8.9 2.8 2.1s-1.2 2.1-2.8 2.1c-1.3 0-2.4-.5-2.9-1.4M12 6v1.8M12 16v2"
          fill="none"
          stroke="#000"
          strokeWidth="1.8"
          strokeLinecap="round"
        />
      </mask>
      <circle cx="12" cy="12" r="10" mask={`url(#${mask})`} />
    </svg>
  );
}

function CreditsSection({ org }: { org: CloudOrg }) {
  return (
    <SettingsSection title="Credits">
      <SettingsCard>
        <CardRow icon={<IconTile><CoinIcon /></IconTile>} title={dollars(org.creditsCents)} detail="Balance">
          <Outward primary onClick={() => void openUrl(org.links.credits)}>
            Add credits
          </Outward>
        </CardRow>
      </SettingsCard>
    </SettingsSection>
  );
}

/// The base's state as a mark, in one 16px slot so the buttons line up.
function StatusMark({ status }: { status: BaseStatus }) {
  return (
    <span className="flex w-4 shrink-0 justify-center">
      {status === "ready" ? (
        <CheckIcon className="size-4 text-accent-add" />
      ) : status === "out_of_date" ? (
        <span className="size-2.5 rounded-full bg-accent-command" />
      ) : status === "failed" ? (
        <FailedIcon className="size-4 text-destructive" />
      ) : status === "building" ? (
        <Spinner className="size-3.5 text-muted-foreground" />
      ) : (
        <span className="size-3.5 rounded-full border-[1.5px] border-muted-foreground/50" />
      )}
    </span>
  );
}

function FailedIcon({ className }: { className?: string }) {
  const mask = `failed-${useId().replace(/[^\w-]/g, "")}`;
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className={className}>
      <mask id={mask}>
        <rect width="24" height="24" fill="#fff" />
        <path d="m8.5 8.5 7 7m0-7-7 7" fill="none" stroke="#000" strokeWidth="2.6" strokeLinecap="round" />
      </mask>
      <circle cx="12" cy="12" r="10" mask={`url(#${mask})`} />
    </svg>
  );
}

function rowDetail(p: CloudProjectSummary): ReactNode {
  switch (p.status) {
    case "ready":
      return [`${p.apps} ${p.apps === 1 ? "app" : "apps"}`, p.builtAt && `Base ${ago(p.builtAt)}`]
        .filter(Boolean)
        .join(" · ");
    case "out_of_date":
      return ["Out of date", p.builtAt && `Base ${ago(p.builtAt)}`].filter(Boolean).join(" · ");
    case "building":
      return ["Building base", p.build?.step, p.build && clock(Date.now() - Date.parse(p.build.startedAt))].filter(Boolean).join(" · ");
    case "failed":
      return <span className="text-destructive">{["Build failed", p.build?.detail].filter(Boolean).join(" · ")}</span>;
    default:
      return "Not set up";
  }
}

const ACTION: Record<BaseStatus, string> = {
  ready: "Edit",
  out_of_date: "Rebuild",
  building: "View",
  failed: "Fix",
  not_set_up: "Set up",
};

function ProjectsSection({ rows, onOpen }: { rows: CloudProjectSummary[]; onOpen: (slug: string) => void }) {
  // A running build's clock moves on its own.
  const [, tick] = useState(0);
  const building = rows.some((r) => r.status === "building");
  useEffect(() => {
    if (!building) return;
    const id = setInterval(() => tick((n) => n + 1), 1000);
    const poll = setInterval(() => void refreshCloudAccount(), 5000);
    return () => {
      clearInterval(id);
      clearInterval(poll);
    };
  }, [building]);
  return (
    <SettingsSection
      title={
        <span className="flex items-center gap-1.5">
          Projects
          <span className="font-normal text-muted-foreground/70">{rows.length}</span>
        </span>
      }
    >
      <SettingsCard>
        {rows.length === 0 ? (
          <CardRow icon={<IconTile dim><FolderIcon /></IconTile>} title="No projects" dim />
        ) : (
          rows.map((p) => (
            <CardRow
              key={p.slug}
              icon={<IconTile dim={p.status === "not_set_up"}><FolderIcon /></IconTile>}
              title={repoName(p.slug)}
              detail={rowDetail(p)}
            >
              <StatusMark status={p.status} />
              <Button
                variant={p.status === "not_set_up" ? "default" : "outline"}
                size="sm"
                className="w-18"
                onClick={() => onOpen(p.slug)}
              >
                {ACTION[p.status]}
              </Button>
            </CardRow>
          ))
        )}
      </SettingsCard>
    </SettingsSection>
  );
}

/// Who a Cloud machine works as: the Claude login its agents use, the
/// reader's GitHub account, and the Dray GitHub App on the org's owners.
/// The size a bot's Cloud task gets when its `dray session new --machine
/// cloud` names none. Kept by This Mac's app, which starts those machines.
function BotsSection({ org }: { org: CloudOrg }) {
  const sizes = org.sizes ?? [];
  const [size, setSize] = useState<string | null>(null);
  useEffect(() => {
    void invoke<string | null>("cloud_bot_size", {}, LOCAL).then(setSize, () => {});
  }, []);
  if (!sizes.length) return null;
  const current = sizes.find((z) => z.id === (size ?? DEFAULT_SIZE)) ?? sizes.find((z) => z.id === DEFAULT_SIZE);
  const pick = (id: string) => {
    setSize(id);
    void invoke("set_cloud_bot_size", { size: id }, LOCAL).catch(() => {});
  };
  return (
    <SettingsSection title="Bots">
      <SettingsCard>
        <CardRow icon={<IconTile><ServersIcon /></IconTile>} title="Machine size">
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline" size="sm" className="gap-1">
                {current?.name}
                <ChevronDown className="size-3.5" strokeWidth={2.4} />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-52">
              {sizes.map((z) => (
                <DropdownMenuItem key={z.id} disabled={!z.allowed} className="gap-3 text-ui" onSelect={() => pick(z.id)}>
                  <span className="flex-1">{z.name}</span>
                  <CheckIcon className={cn("size-3.5", z.id !== current?.id && "invisible")} />
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        </CardRow>
      </SettingsCard>
    </SettingsSection>
  );
}

function AccountsSection({ org, accounts }: { org: CloudOrg; accounts: CloudAccounts }) {
  const [signingIn, setSigningIn] = useState(false);
  const [signingOut, setSigningOut] = useState(false);
  const signOut = () => {
    setSigningOut(true);
    void claudeLogin
      .signOut()
      .then(() => refreshCloudAccount())
      .finally(() => setSigningOut(false));
  };
  return (
    <SettingsSection title="Accounts">
      <SettingsCard>
        <CardRow
          icon={<IconTile><AgentIcon harness="claude_code" brand className="size-4" /></IconTile>}
          title="Claude"
          detail={accounts.claude ? "Signed in" : "Not signed in"}
        >
          {accounts.claude ? (
            <Button variant="outline" size="sm" disabled={signingOut} onClick={signOut}>
              Sign out
            </Button>
          ) : (
            <Button variant="outline" size="sm" onClick={() => setSigningIn(true)}>
              Sign in
            </Button>
          )}
        </CardRow>
        <ClaudeSignIn open={signingIn} onClose={() => setSigningIn(false)} />
        <CardRow
          icon={<IconTile><GitHubIcon className="size-4" /></IconTile>}
          title="GitHub"
          detail={accounts.github ?? "Not linked"}
        >
          <Button variant="outline" size="sm" onClick={() => void openUrl(accounts.manage)}>
            {accounts.github ? "Change" : "Link"}
          </Button>
        </CardRow>
        {org.integration.length === 0 ? (
          <CardRow icon={<IconTile dim><IntegrationsIcon /></IconTile>} title="GitHub Integration" detail="Not installed" dim />
        ) : (
          org.integration.map((owner) => (
            <CardRow
              key={owner.login}
              icon={<IconTile><IntegrationsIcon /></IconTile>}
              title="GitHub Integration"
              detail={<IntegrationDetail login={owner.login} installed={owner.installed} repos={owner.repos} />}
            >
              {owner.url && <Outward onClick={() => void openUrl(owner.url!)}>Manage</Outward>}
            </CardRow>
          ))
        )}
      </SettingsCard>
    </SettingsSection>
  );
}

/// "pennant-hq · 3 repos", the count opening the list.
function IntegrationDetail({ login, installed, repos }: { login: string; installed: boolean; repos: string[] }) {
  if (!installed) return <span>{login} · Not installed</span>;
  return (
    <span className="flex items-center gap-1">
      {login} ·
      <DropdownMenu>
        <DropdownMenuTrigger
          disabled={repos.length === 0}
          className="flex cursor-pointer items-center gap-0.5 font-medium text-foreground outline-none disabled:cursor-default"
        >
          {repos.length} {repos.length === 1 ? "repo" : "repos"}
          {repos.length > 0 && <ChevronDown className="size-3" strokeWidth={2.4} />}
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="max-h-72 overflow-y-auto">
          {repos.map((repo) => (
            <DropdownMenuItem key={repo} className="text-ui" onSelect={() => void openUrl(`https://github.com/${repo}`)}>
              {repo}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </span>
  );
}

/// One project: its setup to edit, or its base building or failed.
function ProjectPage({
  org,
  slug,
  checkout,
  onBack,
}: {
  org: CloudOrg;
  slug: string;
  checkout: Project | null;
  onBack: () => void;
}) {
  useOwnSettingsTitle(true);
  const [config, setConfig] = useState<CloudProjectConfig | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [editing, setEditing] = useState(false);

  const load = useCallback(
    () =>
      cloudApi.project(org.id, slug).then(
        (c) => {
          setConfig(c);
          setError(null);
        },
        (e) => setError(String(e)),
      ),
    [org.id, slug],
  );
  useEffect(() => void load(), [load]);

  const status = config?.status ?? "not_set_up";
  const showBase = !editing && !!config?.build && (status === "building" || status === "failed");
  useEffect(() => {
    if (status !== "building") return;
    const id = setInterval(() => void load(), 2000);
    return () => clearInterval(id);
  }, [status, load]);

  const run = (p: Promise<CloudProjectConfig>) =>
    p.then(
      (c) => {
        setConfig(c);
        setEditing(false);
        setError(null);
      },
      (e) => setError(String(e)),
    );

  const branch = config?.branch || "main";
  const heading = (actions: ReactNode) => (
    <div className="flex flex-col gap-2">
      <button
        type="button"
        onClick={onBack}
        className="flex h-5 cursor-pointer items-center gap-1 self-start text-ui text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <ChevronLeft className="size-3" strokeWidth={2.4} />
        Cloud
      </button>
      <div className="flex items-center gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <h1 className="truncate text-lg font-semibold">{repoName(slug)}</h1>
          <span className="truncate text-ui text-muted-foreground">
            {slug} · {branch}
          </span>
        </div>
        {actions}
      </div>
    </div>
  );

  if (!config) {
    return (
      <>
        {heading(null)}
        {error && <p className="px-1 text-ui break-words text-destructive">{error}</p>}
      </>
    );
  }

  if (namesOnly(config)) return <NamesView slug={slug} config={config} heading={heading} />;

  if (showBase && config.build) {
    return (
      <BaseView
        config={config}
        heading={heading}
        error={error}
        onCancel={() => void run(cloudApi.cancel(org.id, slug))}
        onRetry={() => void run(cloudApi.build(org.id, slug))}
        onEdit={() => setEditing(true)}
      />
    );
  }

  return (
    <SetupView
      org={org}
      slug={slug}
      config={config}
      checkout={checkout}
      heading={heading}
      error={error}
      onSkip={onBack}
      onSave={(body) =>
        cloudApi.save(org.id, slug, body).then(onBack, (e) => setError(String(e)))
      }
      onBuild={(body) => void run(cloudApi.save(org.id, slug, body).then(() => cloudApi.build(org.id, slug)))}
    />
  );
}

/// A section heading with a count and actions at its end, as Paper draws the
/// setup page's: tighter to its card than `SettingsSection`'s.
function Heading({ title, count, children }: { title: string; count?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex h-8 shrink-0 items-center gap-1.5 pl-1 text-ui">
      <span className="font-medium text-muted-foreground">{title}</span>
      {count !== undefined && <span className="text-muted-foreground/70">{count}</span>}
      <span className="flex-1" />
      {children}
    </div>
  );
}

function Detected() {
  return (
    <span className="flex shrink-0 items-center gap-1 text-[11px] leading-3.5 text-muted-foreground">
      <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className="size-3">
        <path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z" />
      </svg>
      Detected
    </span>
  );
}

/// A command field: the input with Detected at its end while the value is
/// still the one read off the checkout.
function Field({
  label,
  value,
  detected,
  onChange,
}: {
  label: string;
  value: string;
  detected: boolean;
  onChange: (next: string) => void;
}) {
  return (
    <div className="flex h-12 shrink-0 items-center gap-2 px-3">
      <span className="w-14 shrink-0 text-ui text-muted-foreground">{label}</span>
      <div className="relative min-w-0 flex-1">
        <Input
          aria-label={label}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          spellCheck={false}
          className={cn("bg-card", detected && "pr-20")}
        />
        {detected && (
          <span className="pointer-events-none absolute inset-y-0 right-2.5 flex items-center">
            <Detected />
          </span>
        )}
      </div>
    </div>
  );
}

const MASK = "••••••••••••••••";

function SetupView({
  org,
  slug,
  config,
  checkout,
  heading,
  error,
  onSkip,
  onSave,
  onBuild,
}: {
  org: CloudOrg;
  slug: string;
  config: CloudProjectConfig;
  checkout: Project | null;
  heading: (actions: ReactNode) => ReactNode;
  error: string | null;
  onSkip: () => void;
  onSave: (body: ProjectSave) => Promise<unknown>;
  onBuild: (body: ProjectSave) => void;
}) {
  const [setup, setSetup] = useState<ProjectSave>(() => withDetected(config, null).setup);
  const [detected, setDetected] = useState<Set<string>>(new Set());
  const [revealed, setRevealed] = useState<Record<string, string> | null>(null);
  const [shown, setShown] = useState<Set<string>>(new Set());
  const [openApps, setOpenApps] = useState<Set<string>>(new Set());
  const [pasting, setPasting] = useState(false);
  const [busy, setBusy] = useState(false);
  const touched = useRef(false);

  // Read the checkout once; the saved setup wins wherever it says anything.
  useEffect(() => {
    if (!checkout) return;
    let live = true;
    cloudApi.detect(checkout.path, serverOfPath(checkout.path)).then(
      (found) => {
        if (!live || touched.current) return;
        const next = withDetected(config, found);
        setSetup({ ...next.setup, branch: config.branch });
        setDetected(next.detected);
        setOpenApps(new Set(next.setup.apps.filter((a) => a.enabled).slice(0, 1).map((a) => a.path)));
      },
      () => {},
    );
    return () => {
      live = false;
    };
  }, [checkout, config]);

  const edit = (change: (s: ProjectSave) => ProjectSave, undetect?: string) => {
    touched.current = true;
    setSetup(change);
    if (undetect) {
      setDetected((d) => {
        const next = new Set(d);
        next.delete(undetect);
        return next;
      });
    }
  };

  const setApp = (path: string, change: Partial<CloudApp>, undetect?: string) =>
    edit((s) => ({ ...s, apps: s.apps.map((a) => (a.path === path ? { ...a, ...change } : a)) }), undetect);

  const setEnv = (index: number, change: Partial<EnvEdit>) =>
    edit((s) => ({ ...s, env: s.env.map((e, i) => (i === index ? { ...e, ...change } : e)) }));

  const addEnv = (vars: EnvEdit[]) =>
    edit((s) => {
      const env = [...s.env];
      for (const v of vars) {
        const at = env.findIndex((e) => e.name === v.name);
        // A pasted value replaces the row's; its sensitive mark is the row's to keep.
        if (at >= 0) env[at] = { ...v, ...(env[at].sensitive && { sensitive: true }) };
        else env.push(v);
      }
      return { ...s, env };
    });

  const reveal = async (name: string) => {
    let values = revealed;
    if (!values) {
      values = (await cloudApi.reveal(org.id, slug).catch(() => ({ env: {} }))).env;
      setRevealed(values);
    }
    setShown((s) => {
      const next = new Set(s);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  const body = (): ProjectSave => ({
    ...setup,
    branch: setup.branch || config.branch || "main",
    env: setup.env
      .filter((e) => e.name.trim())
      .map((e) => ({ name: e.name.trim(), value: e.value, ...(e.sensitive && { sensitive: true }) })),
  });
  const changed = config.changed && !config.changed.mine ? config.changed : null;

  const save = () => {
    setBusy(true);
    void onSave(body()).finally(() => setBusy(false));
  };

  return (
    <>
      {heading(
        <>
          <Button variant="ghost" size="sm" onClick={onSkip}>
            Skip
          </Button>
          <Button variant="outline" disabled={busy} onClick={save}>
            Save
          </Button>
          <Button disabled={busy} onClick={() => onBuild(body())}>
            Build base
          </Button>
        </>,
      )}
      {/* Under the button it is about: a build runs these commands as the reader's own. */}
      {changed && (
        <p className="-mt-3 px-1 text-right text-xs text-muted-foreground">
          Setup changed by <span className="font-medium text-foreground">{changed.by}</span>, {ago(changed.at)}. Read it before you build.
        </p>
      )}
      {error && <p className="px-1 text-ui break-words text-destructive">{error}</p>}

      <section className="flex flex-col">
        <Heading title="Environment" count={setup.env.length}>
          <Button variant="ghost" size="sm" onClick={() => setPasting(true)}>
            <ClipboardList />
            Paste .env
          </Button>
          <Button variant="ghost" size="sm" onClick={() => addEnv([{ name: "", value: "" }])}>
            <Plus />
            Add
          </Button>
        </Heading>
        <SettingsCard>
          {setup.env.length === 0 ? (
            <CardRow title="None" dim />
          ) : (
            setup.env.map((v, i) => {
              const saved = v.value === null;
              // Saved as sensitive: closed for good, whatever this page sends.
              const sealed = !!config.sensitive?.includes(v.name);
              const hidden = saved && sealed;
              const visible = !hidden && shown.has(v.name);
              const value = saved ? (visible ? (revealed?.[v.name] ?? "") : "") : (v.value ?? "");
              return (
                <div key={i} className="flex h-12 shrink-0 items-center gap-2 pr-2 pl-3">
                  {saved ? (
                    <span className="w-46 shrink-0 truncate text-ui">{v.name}</span>
                  ) : (
                    <Input
                      aria-label="Name"
                      value={v.name}
                      autoFocus={!v.name}
                      onChange={(e) => setEnv(i, { name: e.target.value.replace(/[^A-Za-z0-9_]/g, "") })}
                      spellCheck={false}
                      className="w-46 shrink-0 bg-card"
                    />
                  )}
                  <div className="relative min-w-0 flex-1">
                    <Input
                      aria-label={v.name || "Value"}
                      type={visible || !saved ? "text" : "password"}
                      value={value}
                      placeholder={hidden ? "Sensitive. Type to replace" : saved && !visible ? MASK : undefined}
                      onChange={(e) => setEnv(i, { value: e.target.value })}
                      spellCheck={false}
                      className={cn("bg-card", !hidden && "pr-8")}
                    />
                    {saved && !hidden && (
                      <button
                        type="button"
                        aria-label={visible ? "Hide" : "Show"}
                        onClick={() => void reveal(v.name)}
                        className="absolute inset-y-0 right-2 flex cursor-pointer items-center text-muted-foreground hover:text-foreground"
                      >
                        {visible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                      </button>
                    )}
                  </div>
                  <SensitiveToggle on={sealed || !!v.sensitive} sealed={sealed} onToggle={() => setEnv(i, { sensitive: !v.sensitive })} />
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Remove ${v.name}`}
                    onClick={() => edit((s) => ({ ...s, env: s.env.filter((_, j) => j !== i) }))}
                    className="text-muted-foreground/70"
                  >
                    <Trash2 />
                  </Button>
                </div>
              );
            })
          )}
        </SettingsCard>
      </section>

      <section className="flex flex-col">
        <Heading title="Setup" />
        <SettingsCard>
          <Field
            label="Runtime"
            value={setup.runtime}
            detected={detected.has("runtime")}
            onChange={(runtime) => edit((s) => ({ ...s, runtime }), "runtime")}
          />
          <Field
            label="Install"
            value={setup.install}
            detected={detected.has("install")}
            onChange={(install) => edit((s) => ({ ...s, install }), "install")}
          />
        </SettingsCard>
      </section>

      <section className="flex flex-col">
        <Heading title="Apps" count={[setup.apps.length, setup.workspace].filter((x) => x !== null && x !== "").join(" · ")}>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              const path = `app-${setup.apps.length + 1}`;
              edit((s) => ({ ...s, apps: [...s.apps, { name: "", path, enabled: true, build: "", test: "" }] }));
              setOpenApps((o) => new Set(o).add(path));
            }}
          >
            <Plus />
            Add
          </Button>
        </Heading>
        <SettingsCard>
          {setup.apps.length === 0 ? (
            <CardRow title="None" dim />
          ) : (
            setup.apps.map((app) => (
              <AppRow
                key={app.path}
                app={app}
                open={openApps.has(app.path)}
                detected={detected}
                onToggleOpen={() =>
                  setOpenApps((o) => {
                    const next = new Set(o);
                    if (next.has(app.path)) next.delete(app.path);
                    else next.add(app.path);
                    return next;
                  })
                }
                onChange={(change, key) => setApp(app.path, change, key)}
              />
            ))
          )}
        </SettingsCard>
      </section>

      <PasteEnv
        open={pasting}
        onClose={() => setPasting(false)}
        onAdd={(vars) => {
          addEnv(vars);
          setPasting(false);
        }}
      />
    </>
  );
}

/// A variable's Sensitive mark, as Vercel has it (#1856): once saved, its
/// value goes to a build's machine and is shown to nobody again, the org's
/// owners included. One way: `sealed` is a variable saved so, whose lock no
/// longer moves, since the site keeps it whatever a save says.
function SensitiveToggle({ on, sealed, onToggle }: { on: boolean; sealed: boolean; onToggle: () => void }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        {/* `aria-disabled`, not `disabled`: a disabled button opens no tooltip. */}
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label="Sensitive"
          aria-pressed={on}
          aria-disabled={sealed}
          onClick={() => !sealed && onToggle()}
          className={cn(on ? "text-foreground" : "text-muted-foreground/70", sealed && "cursor-default hover:bg-transparent")}
        >
          {on ? <Lock /> : <LockOpen />}
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        {sealed
          ? "Sensitive. It can be replaced or removed, never shown."
          : on
            ? "Sensitive: once saved, nobody can read it back"
            : "Mark sensitive: once saved, nobody can read it back"}
      </TooltipContent>
    </Tooltip>
  );
}

const BASE_WORD: Record<BaseStatus, string> = {
  ready: "Base ready",
  out_of_date: "Base out of date",
  building: "Building base",
  failed: "Build failed",
  not_set_up: "Not set up",
};

/// A project for a member who can't push to its repo and doesn't run the org
/// (#1856): where its base stands and what its variables are called. The site
/// sends them no value, command or build output, so there is nothing to edit.
function NamesView({ slug, config, heading }: { slug: string; config: CloudProjectConfig; heading: (actions: ReactNode) => ReactNode }) {
  return (
    <>
      {heading(
        <span className="flex h-6 shrink-0 items-center gap-1.5 text-ui text-muted-foreground">
          <StatusMark status={config.status} />
          {BASE_WORD[config.status]}
        </span>,
      )}
      <SettingsCard>
        <CardRow
          icon={<IconTile dim><Lock className="size-4" /></IconTile>}
          title="You can see this project's variable names"
          detail={`Its values, setup and builds are for people who can push to ${slug} on GitHub, and this organization's owners and admins.`}
          className="[&_.truncate]:whitespace-normal"
        />
      </SettingsCard>
      <section className="flex flex-col">
        <Heading title="Environment" count={config.env.length} />
        <SettingsCard>
          {config.env.length === 0 ? (
            <CardRow title="None" dim />
          ) : (
            config.env.map((name) => (
              <div key={name} className="flex h-12 shrink-0 items-center gap-2 px-3 text-ui">
                <span className="min-w-0 flex-1 truncate">{name}</span>
                {config.sensitive?.includes(name) && (
                  <span className="flex shrink-0 items-center gap-1 text-xs text-muted-foreground">
                    <Lock className="size-3" />
                    Sensitive
                  </span>
                )}
              </div>
            ))
          )}
        </SettingsCard>
      </section>
    </>
  );
}

function AppRow({
  app,
  open,
  detected,
  onToggleOpen,
  onChange,
}: {
  app: CloudApp;
  open: boolean;
  detected: Set<string>;
  onToggleOpen: () => void;
  onChange: (change: Partial<CloudApp>, undetect?: string) => void;
}) {
  const fresh = !app.name;
  const summary = [app.build && "build", app.test && "test"].filter(Boolean).join(" · ");
  return (
    <div className={cn("flex flex-col", open && "pb-1")}>
      <div className="flex h-12 shrink-0 items-center gap-2.5 px-3">
        <Switch checked={app.enabled} onCheckedChange={(enabled) => onChange({ enabled })} aria-label={app.name || "App"} />
        {fresh ? (
          <Input
            aria-label="Name"
            autoFocus
            placeholder="Name"
            onBlur={(e) => e.target.value && onChange({ name: e.target.value })}
            className="h-7 w-32 bg-card"
          />
        ) : (
          <>
            <span className={cn("text-ui font-medium", !app.enabled && "text-muted-foreground")}>{app.name}</span>
            <span className="min-w-0 truncate text-ui text-muted-foreground">{app.path === "." ? "" : app.path}</span>
          </>
        )}
        <span className="flex-1" />
        {!open && app.enabled && summary && <span className="text-ui text-muted-foreground">{summary}</span>}
        <button
          type="button"
          aria-label={open ? "Collapse" : "Expand"}
          aria-expanded={open}
          onClick={onToggleOpen}
          className="flex cursor-pointer items-center text-muted-foreground hover:text-foreground"
        >
          {open ? <ChevronUp className="size-3.5" strokeWidth={2.4} /> : <ChevronDown className="size-3.5" strokeWidth={2.4} />}
        </button>
      </div>
      {open && (
        <>
          <Field
            label="Build"
            value={app.build}
            detected={detected.has(`${app.path}:build`)}
            onChange={(build) => onChange({ build }, `${app.path}:build`)}
          />
          <Field
            label="Test"
            value={app.test}
            detected={detected.has(`${app.path}:test`)}
            onChange={(test) => onChange({ test }, `${app.path}:test`)}
          />
        </>
      )}
    </div>
  );
}

/// Signs Cloud in to Claude: the local server starts `claude setup-token`,
/// the reader opens its link, signs in, and pastes the code it shows here.
function ClaudeSignIn({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [url, setUrl] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const finished = useRef(false);

  useEffect(() => {
    if (!open) return;
    finished.current = false;
    setUrl(null);
    setCode("");
    setError(null);
    let live = true;
    claudeLogin.start().then(
      (r) => live && setUrl(r.url),
      (e) => live && setError(String(e)),
    );
    return () => {
      live = false;
      // A sign-in left open would keep claude waiting on this server.
      if (!finished.current) void claudeLogin.cancel();
    };
  }, [open]);

  const submit = () => {
    if (!code.trim() || busy) return;
    setBusy(true);
    setError(null);
    claudeLogin.finish(code.trim()).then(
      () => {
        finished.current = true;
        void refreshCloudAccount();
        onClose();
      },
      (e) => {
        setError(String(e));
        // setup-token takes one code; a fresh link for the next try.
        setUrl(null);
        setCode("");
        void claudeLogin.start().then((r) => setUrl(r.url), (e2) => setError(`${e} · ${e2}`));
      },
    ).finally(() => setBusy(false));
  };

  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent showClose className="sm:max-w-100">
        <DialogHeader>
          <DialogTitle>Sign in to Claude</DialogTitle>
        </DialogHeader>
        <form
          className="flex flex-col gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <Button type="button" variant="outline" disabled={!url} onClick={() => url && void openUrl(url)}>
            {url ? <ArrowUpRight /> : <Spinner className="size-3.5" />}
            Open Claude
          </Button>
          <Input
            aria-label="Code"
            placeholder="Code"
            autoComplete="off"
            spellCheck={false}
            value={code}
            disabled={!url || busy}
            onChange={(e) => setCode(e.target.value)}
          />
          {error && <p className="text-ui break-words text-destructive">{error}</p>}
          <div className="flex justify-end gap-2">
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!url || !code.trim() || busy}>
              {busy && <Spinner className="size-3.5" />}
              Sign in
            </Button>
          </div>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function PasteEnv({ open, onClose, onAdd }: { open: boolean; onClose: () => void; onAdd: (vars: EnvEdit[]) => void }) {
  const [text, setText] = useState("");
  const vars = useMemo(() => parseDotenv(text), [text]);
  useEffect(() => {
    if (!open) setText("");
  }, [open]);
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogContent showClose className="sm:max-w-120">
        <DialogHeader>
          <DialogTitle>Paste .env</DialogTitle>
        </DialogHeader>
        <textarea
          aria-label=".env"
          autoFocus
          value={text}
          onChange={(e) => setText(e.target.value)}
          spellCheck={false}
          rows={8}
          className="w-full resize-none rounded-lg border border-input bg-transparent px-2.5 py-2 text-ui outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
        />
        <div className="flex justify-end gap-2">
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button disabled={vars.length === 0} onClick={() => onAdd(vars)}>
            {vars.length ? `Add ${vars.length}` : "Add"}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}

function StepMark({ state }: { state: BuildStep["state"] }) {
  if (state === "done") return <CheckIcon className="size-4 shrink-0 text-accent-add" />;
  if (state === "failed") return <FailedIcon className="size-4 shrink-0 text-destructive" />;
  if (state === "running") return <Spinner className="size-4 shrink-0 text-muted-foreground" />;
  return (
    <span className="flex size-4 shrink-0 items-center justify-center">
      <span className="size-3.5 rounded-full border-[1.5px] border-dashed border-muted-foreground/40" />
    </span>
  );
}

/// Lines from the first error on, in a failed build, are the reason.
function failedFrom(log: string[]): number {
  const at = log.findIndex((line) => /\b(error|failed|ELIFECYCLE)\b/i.test(line));
  return at < 0 ? log.length : at;
}

function BaseView({
  config,
  heading,
  error,
  onCancel,
  onRetry,
  onEdit,
}: {
  config: CloudProjectConfig;
  heading: (actions: ReactNode) => ReactNode;
  error: string | null;
  onCancel: () => void;
  onRetry: () => void;
  onEdit: () => void;
}) {
  const build = config.build!;
  const failed = config.status === "failed";
  const [, tick] = useState(0);
  useEffect(() => {
    if (failed) return;
    const id = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(id);
  }, [failed]);
  const total = (build.endedAt ? Date.parse(build.endedAt) : Date.now()) - Date.parse(build.startedAt);
  const redFrom = failed ? failedFrom(build.log) : build.log.length;
  const enabled = config.apps.filter((a) => a.enabled);

  return (
    <>
      {heading(
        failed ? (
          <span className="flex h-6 shrink-0 items-center gap-1.5 rounded-xl bg-destructive/10 px-2 text-xs font-medium text-destructive">
            <FailedIcon className="size-3" />
            Failed
          </span>
        ) : (
          <>
            <span className="flex h-6 shrink-0 items-center gap-1.5 rounded-xl bg-foreground/5 px-2 text-xs font-medium">
              <Spinner className="size-3 text-muted-foreground" />
              Building
            </span>
            <Button variant="outline" onClick={onCancel}>
              Cancel
            </Button>
          </>
        ),
      )}
      {error && <p className="px-1 text-ui break-words text-destructive">{error}</p>}

      <section className="flex flex-col">
        <Heading title="Base">{!failed && <span className="pr-2 text-ui text-muted-foreground">{clock(total)}</span>}</Heading>
        <div className="flex flex-col rounded-xl bg-card pt-1">
          {build.steps.map((step) => (
            <div key={step.name} className="flex h-10 shrink-0 items-center gap-2.5 px-3 text-ui">
              <StepMark state={step.state} />
              <span
                className={cn(
                  "w-24 shrink-0 truncate",
                  step.state === "waiting" && "text-muted-foreground/70",
                  step.state === "running" && "font-medium",
                  step.state === "failed" && "font-medium text-destructive",
                )}
              >
                {step.name}
              </span>
              <span className={cn("min-w-0 flex-1 truncate", step.state === "waiting" ? "text-muted-foreground/70" : "text-muted-foreground")}>
                {step.detail}
              </span>
              {step.ms !== null && <span className="shrink-0 text-muted-foreground/70">{clock(step.ms)}</span>}
            </div>
          ))}
          {build.log.length > 0 && (
            <div className="mx-2 mb-2 flex flex-col gap-0.5 rounded-[10px] bg-(--surface-sheet) px-3 py-2.5 text-xs ring-1 ring-border">
              {build.log.map((line, i) => (
                <span key={i} className={cn("break-words whitespace-pre-wrap", i >= redFrom ? "text-destructive" : "text-muted-foreground")}>
                  {line}
                </span>
              ))}
            </div>
          )}
          {failed && (
            <div className="flex justify-end gap-2 px-2 pb-2">
              <Button variant="outline" onClick={onEdit}>
                Edit config
              </Button>
              <Button onClick={onRetry}>Retry</Button>
            </div>
          )}
        </div>
      </section>

      <section className="flex flex-col">
        <Heading title="Config" />
        <SettingsCard>
          {[
            ["Environment", `${config.env.length} ${config.env.length === 1 ? "variable" : "variables"}`],
            ["Setup", [config.runtime.split(" · ")[0], config.install.split(" ").slice(0, 2).join(" ")].filter(Boolean).join(" · ")],
            ["Apps", enabled.map((a) => a.name).join(" · ")],
          ].map(([label, value]) => (
            <button
              key={label}
              type="button"
              onClick={onEdit}
              className="flex h-12 shrink-0 cursor-pointer items-center gap-2 px-3 text-left text-ui outline-none first:rounded-t-xl last:rounded-b-xl hover:bg-(--veil-raised) focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              <span className="font-medium">{label}</span>
              <span className="flex-1" />
              <span className="truncate text-muted-foreground">{value}</span>
              <ChevronRight className="size-3.5 shrink-0 text-muted-foreground/70" strokeWidth={2.4} />
            </button>
          ))}
        </SettingsCard>
      </section>
    </>
  );
}
