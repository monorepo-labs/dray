import { type ReactNode, useEffect, useMemo, useState } from "react";

import type { PrSearch } from "@/types/events";
import { compactAge } from "@/lib/stalled";
import { invoke, LOCAL } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar, GithubRepo, Issue, Project, WorkSuggestion } from "@/types/events";

import { Face, Keys, useKeys, wrap } from "./BotSteps";

/// A project the reader may have been working on: an attached one, or a
/// GitHub repo, which may have a copy here.
export type Repo = { name: string; slug: string | null; path: string | null };

/// One thing to start on, as a row draws it and as the bot is told it.
type Row = { lead: ReactNode; title: string; meta: string; prompt: string };

const SPARK = (
  <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden>
    <path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z" fill="#FFFFFF99" />
  </svg>
);
const PENCIL = (
  <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden>
    <path d="M15.6 4.4a2 2 0 0 1 2.8 0l1.2 1.2a2 2 0 0 1 0 2.8L18 10l-4-4zM12.6 7.4l4 4L8 20H4v-4z" fill="#FFFFFF" />
  </svg>
);
const ISSUE = (
  <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden>
    <circle cx="12" cy="12" r="9" fill="none" stroke="#FFFFFF99" strokeWidth="1.8" />
    <circle cx="12" cy="12" r="1.8" fill="#FFFFFF99" />
  </svg>
);
const PULL = (
  <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden fill="none" stroke="#FFFFFF99" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
    <circle cx="6" cy="6" r="2.2" />
    <circle cx="6" cy="18" r="2.2" />
    <circle cx="18" cy="18" r="2.2" />
    <path d="M6 8.2v7.6M18 15.8V9a3 3 0 0 0-3-3h-4M13 4l-2 2 2 2" />
  </svg>
);

/// Attached projects, the one last picked first.
async function readProjects(): Promise<Repo[]> {
  const projects = await invoke<Project[]>("list_projects", {}, LOCAL).catch(() => [] as Project[]);
  const slugOf = (remote?: string) => (remote?.startsWith("github.com/") ? remote.slice("github.com/".length) : null);
  return [...projects]
    .sort((a, b) => b.lastSelected.localeCompare(a.lastSelected))
    .map((p) => ({ name: p.name, slug: slugOf(p.remote), path: p.path }));
}

/// `repos` followed by the reader's GitHub repos it lacks, newest push first.
async function withGithub(repos: Repo[]): Promise<Repo[]> {
  const github = await invoke<GithubRepo[]>("github_repos", {}, LOCAL).catch(() => [] as GithubRepo[]);
  const all = [...repos];
  for (const g of github) {
    if (all.some((r) => r.slug?.toLowerCase() === g.slug.toLowerCase())) continue;
    all.push({ name: g.slug.split("/")[1] ?? g.slug, slug: g.slug, path: g.path });
  }
  return all;
}

/// A suggestion's age, "yesterday" for a day as R4 · 5b words it.
function ideaAge(at: number, now: number): string {
  const age = compactAge(new Date(at * 1000).toISOString(), now);
  return age === "1d" ? "yesterday" : age;
}

/// What to start on in `repo`: its open issues and the reader's open pull
/// requests there, or failing both, suggestions read off its checkout.
async function readRows(repo: Repo, now: number): Promise<{ issues: Row[]; prs: Row[]; ideas: Row[] }> {
  const [issues, search] = repo.slug
    ? await Promise.all([
        invoke<Issue[]>(
          "list_issues",
          { query: { tracker: "github", teamId: repo.slug, scope: "all", settled: false }, limit: 3 },
          LOCAL,
        ).catch(() => [] as Issue[]),
        invoke<PrSearch>("pr_search", { owner: null, org: null, filter: "author" }, LOCAL).catch(() => null),
      ])
    : [[] as Issue[], null];
  // One line, as R4 · 6 draws the reader's bubble. `owner/repo#N` because two
  // owners can share a repo name, and the checkout where there is one.
  const at = repo.path ? ` (checked out at ${repo.path})` : "";
  const issueRows = issues.slice(0, 3).map((i) => {
    const number = i.identifier.slice(i.identifier.lastIndexOf("#"));
    return { lead: number, title: i.title, meta: compactAge(i.createdAt, now), prompt: `Start on ${repo.slug}${number}${at}: ${i.title}` };
  });
  const prRows = (search?.prs ?? [])
    .filter((p) => p.repo.toLowerCase() === repo.slug?.toLowerCase() && p.mark.state === "OPEN")
    .slice(0, 2)
    .map(({ mark }) => {
      const title = mark.listing?.title ?? mark.headRefName;
      const meta =
        mark.checksState === "FAILING"
          ? "checks failing"
          : mark.isDraft
            ? "draft"
            : mark.reviewDecision === "CHANGES_REQUESTED"
              ? "changes asked"
              : [mark.reviewDecision === "REVIEW_REQUIRED" && "review asked", mark.listing && compactAge(mark.listing.updatedAt, now)]
                  .filter(Boolean)
                  .join(" ");
      return { lead: `#${mark.number}`, title, meta, prompt: `Pick up ${repo.slug}#${mark.number}${at}: ${title}` };
    });
  if (issueRows.length || prRows.length || !repo.path) return { issues: issueRows, prs: prRows, ideas: [] };
  const found = await invoke<WorkSuggestion[]>("work_suggestions", { cwd: repo.path }, LOCAL).catch(() => [] as WorkSuggestion[]);
  const ideas = found.map((s) => ({
    lead: SPARK,
    title: s.title,
    meta: s.at ? `${s.detail} · ${ideaAge(s.at, now)}` : s.detail,
    prompt: `${s.prompt} It's in ${repo.name}, at ${repo.path}.`,
  }));
  return { issues: [], prs: [], ideas };
}

/// R4 · 5 and 5b: what the bot should start on, from the project the reader
/// was last in. Esc skips it.
export function FirstTask({
  name,
  avatar,
  onStart,
}: {
  name: string;
  avatar: Avatar;
  /// The task picked, with the project it is in, or none for the reader's own
  /// words; `null` skips.
  onStart: (pick: { prompt: string | null; repo: Repo | null } | null) => void;
}) {
  const [repos, setRepos] = useState<Repo[] | null>(null);
  const [repo, setRepo] = useState<Repo | null>(null);
  const [rows, setRows] = useState<{ issues: Row[]; prs: Row[]; ideas: Row[] } | null>(null);
  const [at, setAt] = useState(0);
  const [switching, setSwitching] = useState(false);

  // An attached project shows at once; listing GitHub repos takes seconds and
  // only decides the page when nothing is attached.
  useEffect(() => {
    void (async () => {
      const projects = await readProjects();
      if (projects.length) {
        setRepos(projects);
        setRepo(projects[0]);
      }
      const list = await withGithub(projects);
      setRepos(list);
      if (!projects.length) {
        setRepo(list[0] ?? null);
        if (!list.length) setRows({ issues: [], prs: [], ideas: [] });
      }
    })();
  }, []);
  useEffect(() => {
    if (!repo) return;
    let gone = false;
    setRows(null);
    setAt(0);
    void readRows(repo, Date.now()).then((found) => !gone && setRows(found));
    return () => {
      gone = true;
    };
  }, [repo]);

  const own: Row = { lead: PENCIL, title: `Or tell ${name} what to do`, meta: "", prompt: "" };
  const all = useMemo(() => (rows ? [...rows.issues, ...rows.prs, ...rows.ideas, own] : []), [rows, name]);
  const start = (i: number) => {
    const row = all[i];
    if (row) onStart({ prompt: row.prompt || null, repo });
  };
  useKeys({
    ArrowUp: () => all.length && setAt((n) => wrap(n - 1, all.length)),
    ArrowDown: () => all.length && setAt((n) => wrap(n + 1, all.length)),
    Enter: () => start(at),
    Escape: () => (switching ? setSwitching(false) : onStart(null)),
  });

  const row = (r: Row, i: number) => (
    <button
      key={i}
      type="button"
      tabIndex={-1}
      onMouseEnter={() => setAt(i)}
      onClick={() => start(i)}
      className={cn("flex h-10 w-full shrink-0 items-center gap-4 text-left transition-opacity", i !== at && "opacity-55")}
    >
      <span className="flex w-12 shrink-0 text-[15px] leading-5 text-white/40">{r.lead}</span>
      <span className={cn("min-w-0 flex-1 truncate text-[20px] leading-7", r.prompt ? "text-white" : "text-white/60")}>{r.title}</span>
      {r.meta && <span className="shrink-0 text-[13px] leading-[18px] text-white/40">{r.meta}</span>}
      <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden className={cn("shrink-0", i !== at && "invisible")}>
        <path d="M5 12h14M13 6l6 6-6 6" fill="none" stroke="#FFFFFF" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    </button>
  );
  const group = (icon: ReactNode, label: string) => (
    <div className="flex h-7 w-full items-center gap-2 pl-16 text-[13px] leading-[18px] text-white/60">
      {icon}
      {label}
    </div>
  );
  const issuesAt = 0;
  const prsAt = rows?.issues.length ?? 0;
  const ideasAt = prsAt + (rows?.prs.length ?? 0);

  return (
    <>
      <div className="ob-in flex flex-col items-center pt-16">
        <div className="relative flex h-10 w-[min(960px,calc(100%-48px))] items-center gap-4">
          <Face avatar={avatar} size={40} />
          <h1 className="min-w-0 truncate text-[clamp(24px,3.6vw,36px)] leading-10 font-light tracking-[-0.03em]">
            {repo ? (
              <>
                You were working on{" "}
                <button
                  type="button"
                  tabIndex={-1}
                  onClick={() => setSwitching((s) => !s)}
                  className="underline decoration-white/30 decoration-1 underline-offset-[6px] hover:decoration-white/70"
                >
                  {repo.name}
                </button>
                .{" "}
              </>
            ) : null}
            <span className="text-white/40">What should I start on?</span>
          </h1>
          {switching && repos && (
            <div className="absolute top-12 left-14 z-10 flex max-h-[360px] w-[320px] flex-col overflow-y-auto rounded-xl bg-[#1C1C1C] p-1 shadow-[0_8px_32px_#000a]">
              {repos.slice(0, 20).map((r) => (
                <button
                  key={r.slug ?? r.path}
                  type="button"
                  tabIndex={-1}
                  onClick={() => {
                    setSwitching(false);
                    setRepo(r);
                  }}
                  className={cn(
                    "flex h-9 shrink-0 items-center justify-between gap-3 rounded-lg px-3 text-left text-[15px] hover:bg-white/10",
                    r === repo ? "text-white" : "text-white/70",
                  )}
                >
                  <span className="truncate">{r.name}</span>
                  {r.slug && <span className="truncate text-[12px] text-white/30">{r.slug.split("/")[0]}</span>}
                </button>
              ))}
            </div>
          )}
        </div>
        <div className="mt-12 flex w-[min(960px,calc(100%-48px))] flex-col">
          {!rows && <p className="ob-in pl-16 text-[15px] leading-5 text-white/30">Looking{repo ? ` at ${repo.name}` : ""}…</p>}
          {rows && (
            <div className="ob-in flex flex-col">
              {rows.issues.length > 0 && (
                <>
                  {group(ISSUE, "Open issues")}
                  {rows.issues.map((r, i) => row(r, issuesAt + i))}
                </>
              )}
              {rows.prs.length > 0 && (
                <>
                  {rows.issues.length > 0 && <div className="h-8 shrink-0" />}
                  {group(PULL, "Your open pull requests")}
                  {rows.prs.map((r, i) => row(r, prsAt + i))}
                </>
              )}
              {rows.ideas.map((r, i) => row(r, ideasAt + i))}
              {all.length > 1 && <div className="h-3 shrink-0" />}
              {row(own, all.length - 1)}
            </div>
          )}
        </div>
      </div>
      <Keys
        keys={[
          { caps: ["↑", "↓"], label: "Pick" },
          { caps: ["↵"], label: "Start", onClick: () => start(at) },
          { caps: ["esc"], label: "Not now", bright: true, onClick: () => onStart(null) },
        ]}
      />
    </>
  );
}
