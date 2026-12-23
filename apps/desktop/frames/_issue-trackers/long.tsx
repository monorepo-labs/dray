import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";

import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import type { Issue } from "@/types/events";

import { MANY, NOW } from "./data";
import { IssueRow, IssuesHeader, Scroll, StatusGroups, TrackerSwitch } from "./issues";
import { IssuesWindow } from "./shell";

const DAY = 86_400_000;
const MONTH = new Intl.DateTimeFormat("en", { month: "long", timeZone: "UTC" });

/// Headings that only ever grow at the end, as pages come newest first.
function when(issue: Issue): string {
  const days = Math.floor(NOW / DAY) - Math.floor(Date.parse(issue.createdAt) / DAY);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return "This week";
  return MONTH.format(new Date(issue.createdAt));
}

export type FootState = "loading" | "failed" | "end";

export function Foot({ state, shown }: { state: FootState; shown: number }) {
  return (
    <div className="flex h-12 items-center gap-2 px-3 text-ui text-muted-foreground">
      {state === "loading" && (
        <>
          <Spinner className="size-3.5" />
          Loading more
        </>
      )}
      {state === "failed" && (
        <>
          <span className="text-destructive">Jira: Too many requests. Try again in 30 seconds.</span>
          <Button variant="outline" size="sm">
            Retry
          </Button>
        </>
      )}
      {state === "end" && `That's all ${shown}`}
    </div>
  );
}

export function DateGroups({ issues }: { issues: Issue[] }) {
  const groups: [string, Issue[]][] = [];
  for (const issue of issues) {
    const name = when(issue);
    if (groups.at(-1)?.[0] !== name) groups.push([name, []]);
    groups.at(-1)![1].push(issue);
  }
  return (
    <>
      {groups.map(([name, rows]) => (
        <section key={name} className="mb-1.5">
          <h2 className="sticky top-0 z-10 bg-background px-3 py-1.5 text-ui font-medium">{name}</h2>
          {rows.map((issue) => (
            <IssueRow key={issue.id} issue={issue} faces />
          ))}
        </section>
      ))}
    </>
  );
}

function Page({ children }: { children: ReactNode }) {
  const [tracker, setTracker] = useState("jira");
  return (
    <IssuesWindow>
      <div className="flex min-h-0 flex-1 flex-col">
        <IssuesHeader tracker={tracker} scope="All" switcher={<TrackerSwitch value={tracker} onPick={setTracker} />} />
        {children}
      </div>
    </IssuesWindow>
  );
}

/// Newest first, and the next 100 arrive as the reader nears the end.
export function LongByDate() {
  const [shown, setShown] = useState(100);
  const list = useRef<HTMLDivElement>(null);
  const loading = useRef(false);
  const more = shown < MANY.length;
  // Opens where the first page ends, which is the part worth looking at.
  useLayoutEffect(() => {
    if (list.current) list.current.scrollTop = list.current.scrollHeight;
  }, []);
  useEffect(() => {
    const el = list.current;
    if (!el || !more) return;
    const onScroll = () => {
      if (loading.current || el.scrollTop + el.clientHeight < el.scrollHeight - 200) return;
      loading.current = true;
      setTimeout(() => {
        loading.current = false;
        setShown((n) => Math.min(n + 100, MANY.length));
      }, 900);
    };
    // Not on mount: the frame holds still until it is scrolled.
    el.addEventListener("wheel", onScroll, { passive: true });
    return () => el.removeEventListener("wheel", onScroll);
  }, [more, shown]);
  return (
    <Page>
      <Scroll ref={list}>
        <DateGroups issues={MANY.slice(0, shown)} />
        <Foot state={more ? "loading" : "end"} shown={shown} />
      </Scroll>
    </Page>
  );
}

/// Today's status headings kept. A new page lands in every group at once, so
/// it is asked for by hand, from a bar that never scrolls away.
export function LongByStatus() {
  const [shown, setShown] = useState(100);
  return (
    <Page>
      <Scroll>
        <StatusGroups issues={MANY.slice(0, shown)} faces />
      </Scroll>
      <div className="flex h-11 shrink-0 items-center gap-3 border-t border-border px-3 text-ui text-muted-foreground">
        <span className="flex-1">{shown < MANY.length ? `The newest ${shown} are loaded` : `That's all ${shown}`}</span>
        {shown < MANY.length && (
          <Button variant="outline" size="sm" onClick={() => setShown((n) => Math.min(n + 100, MANY.length))}>
            Load 100 more
          </Button>
        )}
      </div>
    </Page>
  );
}
