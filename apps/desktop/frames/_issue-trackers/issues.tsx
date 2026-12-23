import { useState, type ReactNode, type Ref } from "react";
import { ChevronDown, GitPullRequest, Plus, RefreshCw } from "lucide-react";

import Avatar from "@/components/Avatar";
import IssueLabelChip from "@/components/IssueLabelChip";
import { PriorityMenu, StatusMenu } from "@/components/IssueMenus";
import IssueStateIcon from "@/components/IssueStateIcon";
import { ListGroup } from "@/components/ListGroup";
import PageSearch from "@/components/PageSearch";
import Segmented from "@/components/Segmented";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type { Issue } from "@/types/events";

import { ISSUES, key, STATES, TRACKERS, type Tracker } from "./data";
import Mark from "./marks";

const FIVE = ["jira", "linear", "github", "gitlab", "trello"].map((id) => TRACKERS[id]);

/// The page's name is the tracker on it, and the way to another. Lists only
/// what is connected, so it reads the same with one tracker or ten.
export function TrackerSwitch({
  trackers = FIVE,
  value,
  onPick,
  open,
  refused,
}: {
  trackers?: Tracker[];
  value: string;
  onPick: (id: string) => void;
  /// Held open for a picture.
  open?: boolean;
  /// One whose saved sign-in stopped working.
  refused?: string;
}) {
  return (
    <DropdownMenu {...(open ? { open: true } : {})} modal={false}>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" className="-ml-1 px-2 text-sm" aria-label={`Tracker: ${TRACKERS[value].name}`}>
          <Mark id={value} />
          {TRACKERS[value].name}
          <ChevronDown className="size-3.5 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-72">
        {trackers.map((t) => (
          <DropdownMenuCheckboxItem key={t.id} checked={t.id === value} onCheckedChange={() => onPick(t.id)} className="gap-2.5 py-1.5">
            <Mark id={t.id} />
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="truncate text-ui">{t.name}</span>
              {t.id === refused ? (
                <span className="text-xs text-destructive">Signed out. Connect it again</span>
              ) : (
                <span className="truncate text-xs text-muted-foreground">{t.account}</span>
              )}
            </span>
          </DropdownMenuCheckboxItem>
        ))}
        <DropdownMenuSeparator />
        <DropdownMenuItem className="gap-2.5 text-ui">
          <Plus />
          Add a tracker
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// Today's switch of marks, cut to what is connected, with a way to add more.
export function TrackerMarks({ trackers = FIVE, value, onPick }: { trackers?: Tracker[]; value: string; onPick: (id: string) => void }) {
  return (
    <span className="flex items-center gap-1">
      <Segmented
        value={value}
        options={trackers.map((t) => ({ value: t.id, label: t.name, content: <Mark id={t.id} className="size-3.5" /> }))}
        onPick={onPick}
        label="Tracker"
      />
      <Tooltip>
        <TooltipTrigger asChild>
          <Button variant="ghost" size="icon-sm" aria-label="Add a tracker" className="text-muted-foreground">
            <Plus className="size-3.5" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>Add a tracker</TooltipContent>
      </Tooltip>
    </span>
  );
}

const PILL = "rounded-full px-2.5 text-ui font-normal";

function Narrow({ label }: { label: string }) {
  return (
    <Button variant="ghost" size="sm" className={cn(PILL, "text-muted-foreground")}>
      {label}
      <ChevronDown className="size-3 opacity-60" />
    </Button>
  );
}

export function IssuesHeader({
  switcher,
  scope: first = "Assigned to me",
  tracker,
  onNew,
  loading = false,
}: {
  switcher: ReactNode;
  scope?: string;
  tracker: string;
  onNew?: () => void;
  loading?: boolean;
}) {
  const [scope, setScope] = useState(first);
  const [text, setText] = useState("");
  return (
    <>
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 px-3 pt-3">
        {switcher}
        {["Assigned to me", "Created", "All"].map((s) => (
          <Button
            key={s}
            variant="ghost"
            size="sm"
            onClick={() => setScope(s)}
            className={cn(PILL, s === scope ? "bg-sidebar-accent text-sidebar-accent-foreground" : "text-muted-foreground")}
          >
            {s}
          </Button>
        ))}
        <div className="flex-1" aria-hidden />
        <div className="flex shrink-0 items-center gap-1">
          <Narrow label="Project" />
          <Narrow label="Type" />
          <Narrow label="Label" />
          <Button variant="ghost" size="icon-sm" aria-label="Refresh" className="text-muted-foreground/60">
            <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
          </Button>
          <Button size="sm" className="ml-1" onClick={onNew}>
            <Plus />
            New issue
          </Button>
        </div>
      </div>
      <PageSearch id="issues-search" active={false} value={text} onChange={setText} placeholder={`Search ${TRACKERS[tracker].name}`} />
    </>
  );
}

const DAY = new Intl.DateTimeFormat("en", { month: "short", day: "numeric", timeZone: "UTC" });

/// `IssuesView`'s own row, whose component it doesn't export.
export function IssueRow({ issue, picked = false, faces = false, onPick }: { issue: Issue; picked?: boolean; faces?: boolean; onPick?: () => void }) {
  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onPick}
      className={cn(
        "flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-left text-ui transition-colors focus-visible:outline-none",
        picked ? "bg-sidebar-accent" : "hover:bg-sidebar-accent/50 focus-visible:ring-2 focus-visible:ring-sidebar-ring",
      )}
    >
      <PriorityMenu issue={issue} priority={issue.priority} />
      <span className="w-18 shrink-0 truncate text-muted-foreground tabular-nums">{key(issue)}</span>
      <StatusMenu issue={issue} state={issue.state} states={STATES} />
      <span className="min-w-0 flex-1 truncate">{issue.title}</span>
      {issue.issueType && (
        <span className="hidden shrink-0 items-center gap-1.5 text-muted-foreground @2xl:inline-flex">
          <IssueLabelChip label={issue.issueType} dot />
          {issue.issueType.name}
        </span>
      )}
      {issue.labels.map((l) => (
        <IssueLabelChip key={l.name} label={l} className="hidden @3xl:inline" />
      ))}
      {issue.pullRequests.length > 0 && (
        <span className="hidden shrink-0 items-center gap-1 rounded-full border border-border px-1.5 py-px text-muted-foreground @md:inline-flex">
          <GitPullRequest className="size-3" />#{issue.pullRequests[0]}
        </span>
      )}
      {faces && issue.assignee && <Avatar src={null} name={issue.assignee.name} className="hidden @lg:flex" />}
      <span className="hidden w-16 shrink-0 text-right text-muted-foreground @sm:inline">{DAY.format(new Date(issue.createdAt))}</span>
    </div>
  );
}

export function Scroll({ ref, children }: { ref?: Ref<HTMLDivElement>; children: ReactNode }) {
  return (
    <div ref={ref} className="@container min-h-0 flex-1 overflow-y-auto">
      {children}
    </div>
  );
}

const GROUPS = [
  ["started", "In Progress"],
  ["unstarted", "Todo"],
  ["backlog", "Backlog"],
] as const;

export function StatusGroups({ issues, picked, faces, onPick }: { issues: Issue[]; picked?: string; faces?: boolean; onPick?: (issue: Issue) => void }) {
  return (
    <>
      {GROUPS.map(([kind, label]) => {
        const rows = issues.filter((i) => i.state.kind === kind);
        return (
          <ListGroup key={kind} icon={<IssueStateIcon kind={kind} />} label={label} count={rows.length}>
            {rows.map((issue) => (
              <IssueRow key={issue.id} issue={issue} faces={faces} picked={issue.identifier === picked} onPick={() => onPick?.(issue)} />
            ))}
          </ListGroup>
        );
      })}
      {(["completed", "canceled"] as const).map((kind) => (
        <ListGroup key={kind} icon={<IssueStateIcon kind={kind} />} label={kind === "completed" ? "Done" : "Cancelled"} count={null} collapsedByDefault>
          <p className="px-3 py-2 text-ui text-muted-foreground">Nothing here.</p>
        </ListGroup>
      ))}
    </>
  );
}

/// The page as it reads day to day: one tracker's issues under its name.
export function IssuesPage({
  open,
  refused,
  marks = false,
  picked,
  onNew,
}: {
  open?: boolean;
  refused?: string;
  marks?: boolean;
  picked?: string;
  onNew?: () => void;
}) {
  const [tracker, setTracker] = useState("jira");
  const [at, setAt] = useState(picked);
  const Switch = marks ? TrackerMarks : TrackerSwitch;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <IssuesHeader tracker={tracker} onNew={onNew} switcher={<Switch value={tracker} onPick={setTracker} {...(marks ? {} : { open, refused })} />} />
      <Scroll>
        <StatusGroups issues={ISSUES} picked={at} onPick={(i) => setAt(i.identifier)} />
      </Scroll>
    </div>
  );
}
