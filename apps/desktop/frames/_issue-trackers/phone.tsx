import { useState, type ReactNode } from "react";
import { Check, ChevronDown, ChevronLeft, CircleEllipsis, ExternalLink, Plus, Search, X } from "lucide-react";

import Avatar from "@/components/Avatar";
import IssueLabelChip from "@/components/IssueLabelChip";
import IssueStateIcon, { IssuePriorityIcon } from "@/components/IssueStateIcon";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { TooltipProvider } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { Issue } from "@/types/events";

import { BUILT_IN, ISSUES, key, MANY, NOW, PLUGINS, TRACKERS, type Tracker } from "./data";
import Mark from "./marks";

/// The iPhone app's own sizes (Theme.swift): 20 titles, 17 headlines, 16 rows,
/// 15 supporting lines, 13 meta; 14pt card corners, 48pt capsule buttons.
const T = {
  title: "text-xl leading-[26px] font-semibold",
  headline: "text-[17px] leading-[22px] font-semibold",
  body: "text-base leading-[22px]",
  subhead: "text-[15px] leading-5",
  footnote: "text-[13px] leading-[18px]",
};
const MACHINE = "Maya's MacBook";

export function Phone({ children, over }: { children: ReactNode; over?: ReactNode }) {
  return (
    <TooltipProvider>
      <div
        className="relative flex h-[874px] w-[402px] flex-col overflow-hidden bg-background text-foreground"
        style={{ fontFamily: "-apple-system, BlinkMacSystemFont, sans-serif" }}
      >
        <div className="flex h-[54px] shrink-0 items-end justify-between px-9 pb-1.5 text-[17px] font-semibold" aria-hidden>
          <span>9:41</span>
          <span className="flex items-center gap-1.5">
            <span className="flex items-end gap-0.5">
              {[4, 6, 8, 11].map((h) => (
                <span key={h} className="w-[3px] rounded-[1px] bg-foreground" style={{ height: h }} />
              ))}
            </span>
            <span className="flex h-3 w-6 rounded-[4px] border border-foreground/50 p-px">
              <span className="w-4/5 rounded-[2px] bg-foreground" />
            </span>
          </span>
        </div>
        {children}
        {over}
        <span className="absolute bottom-2 left-1/2 z-20 h-[5px] w-36 -translate-x-1/2 rounded-full bg-foreground" aria-hidden />
      </div>
    </TooltipProvider>
  );
}

function Round({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Button variant="secondary" aria-label={label} className="size-11 rounded-full [&_svg:not([class*='size-'])]:size-5">
      {children}
    </Button>
  );
}

function Nav({ back = false, title, right }: { back?: boolean; title: ReactNode; right?: ReactNode }) {
  return (
    <div className="relative flex h-14 shrink-0 items-center justify-between px-4">
      <Round label={back ? "Back" : "Close"}>{back ? <ChevronLeft /> : <X />}</Round>
      <span className={cn("absolute left-1/2 -translate-x-1/2", T.headline)}>{title}</span>
      {right}
    </div>
  );
}

function Tile({ id }: { id: string }) {
  return (
    <span className="flex size-10 shrink-0 items-center justify-center rounded-xl bg-muted">
      <Mark id={id} className="size-5" />
    </span>
  );
}

function PickRow({ tracker, ready }: { tracker: Tracker; ready: boolean }) {
  return (
    <div className="flex min-h-16 items-center gap-3 px-3.5 py-2.5">
      <Tile id={tracker.id} />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className={T.body}>{tracker.name}</span>
        {(tracker.by || tracker.signedIn) && (
          <span className={cn("truncate text-muted-foreground", T.footnote)}>{tracker.by ? `Plugin by ${tracker.by}` : tracker.signedIn}</span>
        )}
      </span>
      <Button variant="secondary" className={cn("h-[34px] rounded-full px-3.5", T.subhead, "font-semibold")}>
        {ready ? "Use" : "Connect"}
      </Button>
    </div>
  );
}

/// The first screen on a phone: the desktop's list, for the machine it signs in on.
export function PhonePick({ over }: { over?: ReactNode }) {
  return (
    <Phone over={over}>
      <Nav title="Issues" />
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-4 pt-5 pb-10">
        <h1 className={cn("px-1", T.title)}>Pick your issue tracker</h1>
        <div className="flex shrink-0 flex-col divide-y divide-border rounded-[14px] bg-card">
          {[...BUILT_IN, ...PLUGINS.slice(0, 4)].map((t) => (
            <PickRow key={t.id} tracker={t} ready={t.id === "github" || t.id === "gitlab"} />
          ))}
        </div>
        <Button variant="ghost" className={cn("h-11 self-center rounded-full text-muted-foreground", T.subhead)}>
          Show 2 more
        </Button>
      </div>
    </Phone>
  );
}

/// Raised over the list before a plugin is added on the computer.
export function PhoneAddSheet({ tracker }: { tracker: Tracker }) {
  return (
    <>
      <div className="absolute inset-0 bg-black/55" aria-hidden />
      <div className="absolute inset-x-0 bottom-0 z-10 flex flex-col gap-5 rounded-t-[28px] border-t border-border bg-popover backdrop-blur-2xl px-5 pt-3 pb-11">
        <span className="h-[5px] w-9 self-center rounded-full bg-muted-foreground/50" aria-hidden />
        <div className="flex items-center gap-3">
          <Tile id={tracker.id} />
          <span className="flex flex-col">
            <span className={T.headline}>Connect {tracker.name}</span>
            <span className={cn("flex h-[18px] items-center text-muted-foreground", T.footnote)}>
              by {tracker.by}
              <Button variant="ghost" aria-label={`Open the source of the ${tracker.name} plugin`} className="-my-3 -ml-2.5 size-11 text-muted-foreground">
                <ExternalLink className="size-3.5" />
              </Button>
            </span>
          </span>
        </div>
        <Button className={cn("h-12 rounded-full", T.headline)}>Add and continue</Button>
      </div>
    </>
  );
}

/// The keys, typed on the phone and kept on the computer. Back from the
/// tracker's page with a token copied, the empty field offers to paste it.
export function PhoneSignIn({ tracker, given }: { tracker: Tracker; given: Record<string, string> }) {
  const fields = tracker.fields ?? [];
  const next = fields.find((f) => !given[f.id])?.id;
  return (
    <Phone>
      <Nav back title={`Connect ${tracker.name}`} />
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-4 pt-4 pb-10">
        {fields.map((f) => (
          <div key={f.id} className="flex flex-col gap-2">
            <div className="flex h-7 items-center justify-between px-1">
              <span className={cn("font-semibold", T.subhead)}>{f.label}</span>
              {f.link && (
                <Button variant="ghost" className={cn("-mr-2 h-11 px-2 text-accent-mention hover:text-accent-mention", T.subhead)}>
                  Get it
                  <ExternalLink />
                </Button>
              )}
            </div>
            <div className="relative">
              <Input
                aria-label={f.label}
                type={f.secret ? "password" : "text"}
                defaultValue={given[f.id] ?? ""}
                className={cn("h-[50px] rounded-[14px] border-0 bg-muted px-3.5 md:text-base dark:bg-muted", T.body)}
              />
              {f.secret && f.id === next && (
                <Button className={cn("absolute top-2 right-2 h-[34px] rounded-full px-3.5", T.subhead, "font-semibold")}>Paste</Button>
              )}
            </div>
          </div>
        ))}
        <Button className={cn("mt-1 h-12 shrink-0 rounded-full", T.headline)} disabled={!!next}>
          Connect
        </Button>
      </div>
    </Phone>
  );
}

const GROUPS = [
  ["started", "In Progress"],
  ["unstarted", "Todo"],
  ["backlog", "Backlog"],
] as const;

function PhoneIssues({ issues = ISSUES, scope = "Assigned to me", foot, children }: { issues?: Issue[]; scope?: string; foot?: ReactNode; children?: ReactNode }) {
  const age = (at: string) => {
    const hours = Math.round((NOW - Date.parse(at)) / 3_600_000);
    return hours < 24 ? `${hours}h` : `${Math.round(hours / 24)}d`;
  };
  return (
    <Phone over={children}>
      <Nav
        title={
          <Button variant="ghost" className={cn("h-11 gap-2 rounded-full px-3", T.headline)}>
            <Mark id="jira" className="size-5" />
            Jira
            <ChevronDown className="size-4 opacity-60" />
          </Button>
        }
        right={
          <span className="flex gap-2">
            <Round label="Search">
              <Search />
            </Round>
            <Round label="Filters">
              <CircleEllipsis />
            </Round>
          </span>
        }
      />
      <div className="flex gap-2 px-4 py-2">
        {["Assigned to me", "Created", "All"].map((s) => (
          <Button key={s} variant={s === scope ? "secondary" : "ghost"} className={cn("h-[34px] rounded-full px-3.5 font-normal", T.subhead, s !== scope && "text-muted-foreground")}>
            {s}
          </Button>
        ))}
      </div>
      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-2 [scrollbar-width:none] [&::-webkit-scrollbar]:hidden [&>*]:shrink-0">
        {GROUPS.map(([kind, label]) => (
          <section key={kind}>
            <h2 className={cn("flex items-center gap-1.5 px-3 pt-4 pb-1 text-muted-foreground", T.footnote)}>
              <IssueStateIcon kind={kind} />
              {label}
              <span className="tabular-nums">{issues.filter((i) => i.state.kind === kind).length}</span>
            </h2>
            {issues.filter((i) => i.state.kind === kind).map((issue) => (
              <div key={issue.id} className="flex items-start gap-2.5 px-3 py-2.5">
                <IssueStateIcon kind={issue.state.kind} color={issue.state.color} className="mt-1" />
                <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <span className={T.body}>{issue.title}</span>
                  <span className={cn("flex items-center gap-1.5 text-muted-foreground", T.footnote)}>
                    <span className="tabular-nums">{key(issue)}</span>
                    <IssuePriorityIcon priority={issue.priority} />
                    {issue.issueType && <IssueLabelChip label={issue.issueType} dot />}
                    {issue.issueType?.name}
                  </span>
                </span>
                <span className={cn("flex flex-col items-end gap-1 text-muted-foreground", T.footnote)}>
                  {age(issue.createdAt)}
                  <Avatar src={null} name={issue.author?.name ?? ""} />
                </span>
              </div>
            ))}
          </section>
        ))}
      </div>
      {foot}
    </Phone>
  );
}

/// Past 100 issues: the desktop's bar, clear of the home indicator.
export function PhoneLong() {
  const [shown, setShown] = useState(100);
  const more = shown < MANY.length;
  return (
    <PhoneIssues
      issues={MANY.slice(0, shown)}
      scope="All"
      foot={
        <div className="flex shrink-0 items-center justify-between border-t border-border px-4 pt-2.5 pb-8">
          <span className={cn("text-muted-foreground tabular-nums", T.subhead)}>{more ? `${shown} loaded` : `${shown} issues`}</span>
          {more ? (
            <Button variant="secondary" className={cn("h-11 rounded-full px-4", T.subhead, "font-semibold")} onClick={() => setShown((n) => Math.min(n + 100, MANY.length))}>
              Load 100 more
            </Button>
          ) : (
            <span className="h-11" />
          )}
        </div>
      }
    />
  );
}

/// The tracker is the page's title here too, and its menu adds another.
export function PhoneSwitch() {
  const rows = ["jira", "linear", "github", "trello"].map((id) => TRACKERS[id]);
  return (
    <PhoneIssues>
      <div className="absolute inset-0 bg-black/30" aria-hidden />
      <div className="absolute top-[112px] left-1/2 z-10 flex w-[290px] -translate-x-1/2 flex-col rounded-[24px] border border-border bg-popover p-2 shadow-lg backdrop-blur-xl">
        {rows.map((t, i) => (
          <Button key={t.id} variant="ghost" className="h-14 justify-start gap-3 rounded-[16px] px-3 font-normal">
            <Mark id={t.id} className="size-5" />
            <span className="flex min-w-0 flex-1 flex-col items-start">
              <span className={T.body}>{t.name}</span>
              <span className={cn("max-w-full truncate text-muted-foreground", T.footnote)}>{t.account?.split(", as ")[0]}</span>
            </span>
            {i === 0 && <Check className="size-5" />}
          </Button>
        ))}
        <Button variant="ghost" className={cn("h-12 justify-start gap-3 rounded-[16px] px-3 font-normal", T.body)}>
          <Plus className="size-5" />
          Add a tracker
        </Button>
      </div>
    </PhoneIssues>
  );
}
