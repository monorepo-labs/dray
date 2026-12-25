import { createContext, useContext, useState, type ReactNode } from "react";

import { invoke, LOCAL, serverOfPath } from "@/lib/transport";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Check,
  ChevronDown,
  Minus,
  ChevronRight,
  CircleDashed,
  CircleSlash,
  Copy,
  ExternalLink,
  GitBranch,
  MinusCircle,
  X,
} from "lucide-react";

import Avatar from "@/components/Avatar";
import IssueLabelChip from "@/components/IssueLabelChip";
import OpenInButton from "@/components/OpenInButton";
import PrStateIcon, { PrStateWord } from "@/components/PrStateIcon";
import Counts from "@/components/changes/Counts";
import { Markdown } from "@/components/chat/Markdown";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { useCopied } from "@/hooks/useCopied";
import type { PrDetailRead } from "@/hooks/usePrDetail";
import type { usePullRequest, PrActing, PrAction } from "@/hooks/usePullRequest";
import { relativeTime } from "@/lib/format";
import { TERMINAL_OPENER } from "@/lib/openWith";
import { openPage } from "@/lib/openPage";
import { IS_LINUX, IS_WINDOWS } from "@/lib/platform";
import { remoteServers } from "@/lib/servers";
import {
  cliFixCommand,
  cliMissing,
  cliOsOf,
  defaultMergeMethod,
  GH_LINUX_PAGE,
  firstLine,
  mergeReadiness,
  mergeVerdict,
  mergeRequestProject,
  stripBotMarkers,
  summarizeChecks,
  threadLabel,
  type CliMissing,
  type Tone,
} from "@/lib/pr";
import { commentKey } from "@/lib/prInbox";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import type {
  MergeMethod,
  PrCheck,
  PrComment,
  PrReviewer,
  PrUnavailable,
  PullRequest,
} from "@/types/events";

/// Everything the panel needs, owned by `App` — see [usePullRequest]. The panel
/// draws it and nothing more, because the tab row above it reads the same data
/// to decide whether to exist and where to sit.
type PrData = ReturnType<typeof usePullRequest>;

type PrPanelProps = PrData & {
  /// The branch this session's work lands on. Null for a session in a
  /// directory that is not a repo.
  branch: string | null;
  /// Where this session runs, which is the directory a terminal opened from
  /// the missing-CLI state lands in — so the command it was opened to paste
  /// runs against this repo.
  cwd: string;
  /// The PR's own words, labels and reviewers, on the pull requests page
  /// alone — see [PrBody].
  detail?: PrDetailRead;
};

export const TONE_TEXT: Record<Tone, string> = {
  ready: "text-accent-add",
  blocked: "text-accent-command",
  conflict: "text-destructive",
  pending: "text-accent-command",
  neutral: "text-muted-foreground",
};

/// What to say when we couldn't ask, in the words of what the reader would do
/// about it. `no_remote` hides the tab outright, so it is here only for the
/// window between a stale render and the tab going away; `no_cli` gets a block
/// of its own below rather than a line, since it is the one of these the reader
/// has never heard of.
const UNAVAILABLE: Record<PrUnavailable["kind"], string> = {
  no_cli: "GitHub CLI (gh) is not installed.",
  not_authenticated: "GitHub CLI is not logged in. Run `gh auth login` to see pull requests here.",
  no_remote: "This directory has no GitHub or GitLab remote.",
  no_glab: "GitLab CLI (glab) is not installed.",
  glab_not_authenticated: "GitLab CLI is not logged in. Run `glab auth login` to see merge requests here.",
  other: "",
};


/// The pull requests opened from this session's branch, one collapsible row
/// each — the shape the changes panel already uses, because the question is the
/// same: a list of things that changed, any one of which can be opened.
///
/// The PR body is absent from a session's tab. There it is the reader's own
/// text, usually the longest thing on the page, and it pushes the checks — the
/// part that changes — below the fold. The pull requests page passes `detail`
/// and draws it, since there the PR is often somebody else's.
export default function PrPanel({
  branch,
  cwd,
  detail,
  prs,
  error,
  loading,
  acting,
  act,
  refresh,
}: PrPanelProps) {
  if (!branch) {
    return <Empty>This session is not on a branch, so it has no pull request.</Empty>;
  }

  // An error only takes the pane when there is nothing to take it from. A
  // refresh that failed against rows already on screen is reported under the
  // header instead, where it can't hide what it failed to update.
  const missing = cliMissing(error);
  if (!prs.length && missing) {
    return <MissingCli kind={missing.kind} host={"detail" in missing ? missing.detail : undefined} cwd={cwd} loading={loading} refresh={refresh} />;
  }
  if (!prs.length && error) {
    return <Empty tone="error">{UNAVAILABLE[error.kind] || errorText(error)}</Empty>;
  }
  if (!prs.length && loading) return <Empty>Looking for a pull request…</Empty>;
  if (!prs.length) {
    return (
      <Empty>
        No pull request for <code className="text-foreground">{branch}</code>.
      </Empty>
    );
  }

  // No header line of its own. The count rides the tab's own badge — the same
  // place the subagent count already sits — and the refresh button belongs to
  // the frame, so a strip repeating the word "pull request" above a list of
  // pull requests was the only thing left on it.
  return (
    <>
      <div className="min-h-0 flex-1 overflow-y-auto pt-0.5">
        {error && (
          <p className="px-3 py-2 text-ui text-destructive">
            {UNAVAILABLE[error.kind] || errorText(error)}
          </p>
        )}

        {prs.map((pr, i) => (
          // Newest first, and the first one open: the backend sorts open PRs
          // ahead of settled ones, so row zero is the one being worked on and
          // opening it costs the reader nothing they didn't want.
          <PrRow
            // The URL, not the number: two repos share numbers, and a row kept
            // across a session switch would carry its armed merge confirm over.
            key={pr.url}
            pr={pr}
            defaultOpen={i === 0}
            collapsible={prs.length > 1}
            acting={acting}
            act={act}
            detail={detail}
          />
        ))}
      </div>
    </>
  );
}

function errorText(error: PrUnavailable): string {
  return error.kind === "other" ? error.detail : "";
}

/// The two states the reader can install or log their way out of, and the only
/// place in the app that says what `gh` is for.
///
/// Muted, not the error tone: nothing failed. They are in a GitHub repo — the
/// backend answers `no_remote` and hides the tab where they are not — and have
/// simply never set up the thing this pane runs on, which nobody could guess.
/// So the pane spends its space on the cure rather than on a complaint.
///
/// **Copied, never run**, which is the whole shape of the two controls. macOS
/// lets no app put text on another's prompt without an Accessibility grant, so
/// the honest offers are "here is the command" and "here is somewhere to paste
/// it" — and a button that ran an install on the reader's behalf would be this
/// app deciding what to execute in their shell. The copy sits *on* the command
/// because that is the thing being taken; the terminal opens at the session's
/// own directory, so what they paste runs against this repo.
///
/// **Recheck rather than "restart Dray"**: `recheck_gh` throws away the cached
/// absence, so an install made on this pane's say-so is found from this pane.
/// It says when it still finds nothing, since a button that redraws the same
/// screen reads as a broken button — the one thing a pane asking for an install
/// cannot afford to look like. The logged-in half has no such answer to give
/// (`gh` is right there; only GitHub knows whether the login took), so it
/// leans on `loading` instead, which is the same promise made quieter.
///
/// `cwd` also names the machine: on a server the command is that server's to
/// run, the recheck asks its `gh`, and no Mac terminal is offered.
export function MissingCli({
  kind,
  host,
  cwd,
  loading,
  refresh,
  lead,
}: {
  kind: CliMissing["kind"];
  /// The GitLab host glab is logged out of, for `glab_not_authenticated`.
  host?: string;
  cwd: string;
  loading: boolean;
  refresh: () => void;
  /// The sentence over the command; the PR panel's by default.
  lead?: ReactNode;
}) {
  const [copied, copy] = useCopied();
  const [checking, setChecking] = useState(false);
  const [stillMissing, setStillMissing] = useState(false);

  const server = serverOfPath(cwd);
  const gitlab = kind === "no_glab" || kind === "glab_not_authenticated";
  const cli = gitlab ? "glab" : "gh";
  const os =
    server === LOCAL
      ? IS_WINDOWS
        ? "windows"
        : IS_LINUX
          ? "linux"
          : "mac"
      : cliOsOf(remoteServers().find((s) => s.id === server)?.kind);
  const command = cliFixCommand(kind, server === LOCAL, host, os);

  const recheck = async () => {
    // Logging in changes nothing about where the CLI is, so that half only
    // asks the forge again — through the recheck, which also forgets glab's
    // host list, read before the login.
    if (kind === "glab_not_authenticated") {
      await invoke("recheck_gh", {}, server).catch(() => {});
      return refresh();
    }
    if (kind !== "no_cli" && kind !== "no_glab") return refresh();

    setChecking(true);
    setStillMissing(false);
    try {
      // A rejection is the bridge failing, which is no answer about `gh` — but
      // it leaves the reader on this same pane either way, so it reads as the
      // miss it is indistinguishable from.
      if (await invoke<boolean>(gitlab ? "recheck_glab" : "recheck_gh", {}, server)) refresh();
      else setStillMissing(true);
    } catch {
      setStillMissing(true);
    } finally {
      setChecking(false);
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 p-6">
      <p className="max-w-64 text-balance text-center text-ui text-muted-foreground">
        {lead ??
          (kind === "no_cli"
            ? "This branch's pull requests belong here. Dray reads them through GitHub's CLI."
            : kind === "no_glab"
              ? "This branch's merge requests belong here. Dray reads them through GitLab's CLI."
              : kind === "glab_not_authenticated"
                ? `GitLab's CLI is here but not logged in${host ? ` to ${host}` : ""}.`
                : "GitHub's CLI is here but not logged in.")}
      </p>

      {/* The copy rides the command rather than sitting with the buttons
          below: it acts on this string and nothing else, where the row under
          it is about where to put it. `pr-1` against `pl-2` — the button
          carries its own padding on the side the text doesn't. */}
      {command && (
        <div className="flex items-center gap-1 rounded-md border border-border py-1 pr-1 pl-2 dark:border-input">
          <code className="font-mono text-code text-foreground">{command}</code>
          <button
            type="button"
            aria-label={`Copy ${command}`}
            onClick={() => void copy(command)}
            className="flex size-6 cursor-pointer items-center justify-center rounded-sm text-muted-foreground transition-colors outline-none hover:bg-sidebar-accent hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
          </button>
        </div>
      )}

      <div className="flex items-center gap-1.5">
        {!command && (
          <Button variant="ghost" size="sm" className="h-6" onClick={() => openPage(GH_LINUX_PAGE)}>
            <ExternalLink className="size-3.5" />
            Guide
          </Button>
        )}
        {/* Opens a terminal and nothing else — see [TERMINAL_OPENER]. Draws
            nothing where no terminal was detected, which on a mac cannot
            happen. */}
        <OpenInButton path={cwd} opener={TERMINAL_OPENER} />
        <Button
          variant="ghost"
          size="sm"
          className="h-6"
          disabled={checking || loading}
          onClick={() => void recheck()}
        >
          {checking || loading ? "Looking…" : "Recheck"}
        </Button>
      </div>

      {stillMissing && (
        <p className="max-w-64 text-balance text-center text-ui text-muted-foreground">
          Still no <code className="text-foreground">{cli}</code> — Dray looks where your login shell
          looks.
        </p>
      )}
    </div>
  );
}

/// One pull request: a row that says what it is and how big it is, opening onto
/// whether it can land, what the checks say, and what was left on it.
function PrRow({
  pr,
  defaultOpen,
  collapsible,
  acting,
  act,
  detail,
}: {
  pr: PullRequest;
  defaultOpen: boolean;
  /// False when this is the only PR on the branch. It is then always open, its
  /// header is a label rather than a control, and the chevron goes: a disclosure
  /// arrow that can only ever point down is an affordance for nothing, and
  /// collapsing the single row leaves the tab showing one line.
  collapsible: boolean;
  acting: PrActing | null;
  act: (number: number, action: PrAction) => Promise<void>;
  detail?: PrDetailRead;
}) {
  const [collapsed, setCollapsed] = useState(!defaultOpen);
  const open = !collapsible || !collapsed;
  const checks = summarizeChecks(pr.checks);
  const openLabel = `Open on ${mergeRequestProject(pr.url) ? "GitLab" : "GitHub"}`;

  const toggle = () => setCollapsed((prev) => !prev);

  return (
    <div className="border-b border-border last:border-b-0">
      {/* A div rather than a button, even though it behaves as one: the link
          inside it is a real button, and a button cannot nest a button. Same
          shape `SessionRow` uses to carry its pin and settle controls. */}
      <div
        {...(collapsible
          ? {
              role: "button",
              tabIndex: 0,
              onClick: toggle,
              onKeyDown: (e: React.KeyboardEvent) => {
                // A control inside the row answers its own keys.
                if (e.target !== e.currentTarget) return;
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  toggle();
                }
              },
            }
          : {})}
        className={cn(
          "flex w-full items-center gap-2 px-3 py-2.5 text-left text-ui",
          collapsible &&
            "cursor-pointer transition-colors hover:bg-sidebar-accent/50 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring",
        )}
      >
        {collapsible && (
          <ChevronRight
            className={cn(
              "size-3.5 shrink-0 text-muted-foreground transition-transform",
              open && "rotate-90",
            )}
          />
        )}
        <PrStateIcon pr={pr} />
        <span className="shrink-0 text-muted-foreground">#{pr.number}</span>
        {/* Whole on the pull requests page, where the pane is about this PR
            and a cut title is the thing the reader came to read. */}
        <span className={cn("min-w-0 flex-1 text-sidebar-foreground", detail ? "line-clamp-3" : "truncate")}>
          {pr.title}
        </span>
        <Counts added={pr.additions} removed={pr.deletions} className="shrink-0" />

        {/* Beside the PR's own name, which is what it points at — and not in
            the readiness block, where it only existed on the states that draw
            one. A merged PR draws none at all now, and this is the button that
            would otherwise have kept that row alive. */}
        <Button
          variant="ghost"
          size="icon-xs"
          className="-mr-1 shrink-0 text-muted-foreground/60 hover:text-muted-foreground"
          aria-label={openLabel}
          title={openLabel}
          onClick={(e) => {
            // The row toggles on click, and this sits inside it.
            e.stopPropagation();
            void openUrl(pr.url);
          }}
        >
          <ExternalLink className="size-3" />
        </Button>
      </div>

      {open && (
        <div className="flex flex-col gap-4 pb-3">
          {/* Nothing left to say about a merged PR's *readiness*: it has no base
              worth naming once the work is on it, and the header already carries
              the merge glyph. The word "Merged" alone was a whole row repeating
              the icon two lines above it. */}
          {detail && <PrBody pr={pr} read={detail} />}

          {pr.state !== "MERGED" && <Readiness pr={pr} acting={acting} act={act} showBase={!detail} />}

          {/* Its branch is another matter, and the one thing nothing else here
              cleans up: settling a session deletes the local branch and the
              worktree, never the remote ref. Drawn on merged and closed alike,
              which is where GitHub puts it too. */}
          {pr.state !== "OPEN" && pr.headRefExists && !pr.isCrossRepository && (
            <BranchCleanup pr={pr} acting={acting} act={act} />
          )}

          <Section
            title="Checks"
            count={
              checks.total
                ? [
                    checks.failed && `${checks.failed} failing`,
                    checks.pending && `${checks.pending} running`,
                    checks.passed && `${checks.passed} passed`,
                  ]
                    .filter(Boolean)
                    .join(" · ")
                : undefined
            }
          >
            {pr.checks.length ? (
              pr.checks.map((check, i) => <CheckRow key={`${check.name}-${i}`} check={check} />)
            ) : (
              <p className="px-3 py-1 text-ui text-muted-foreground">No checks on this branch.</p>
            )}
          </Section>

          <Section title="Comments" count={pr.comments.length || undefined} action={<PickActions />}>
            {pr.comments.length ? (
              // Checks are a dense column of one-line facts; comments are
              // separate things people said, so they get air between them
              // rather than the same tight rhythm.
              <div className="flex flex-col gap-2">
                {pr.comments.map((comment, i) => (
                  <CommentCard
                    key={`${comment.author}-${comment.createdAt}-${i}`}
                    comment={comment}
                  />
                ))}
              </div>
            ) : (
              <p className="px-3 py-1 text-ui text-muted-foreground">Nothing left on it yet.</p>
            )}
          </Section>
        </div>
      )}
    </div>
  );
}


/// How a reviewer's state reads beside their name, in GitHub's own words.
const REVIEWER: Record<PrReviewer["state"], { word: string; tone: string }> = {
  requested: { word: "awaiting review", tone: "text-accent-command" },
  approved: { word: "approved", tone: "text-accent-add" },
  changes_requested: { word: "requested changes", tone: "text-destructive" },
  commented: { word: "commented", tone: "text-muted-foreground" },
};

/// What the pull requests page says about a PR before whether it can land:
/// who opened it and where it goes, its labels and reviewers, then its
/// description — the issue pane's `IssueBody`, in the same order and type.
function PrBody({ pr, read }: { pr: PullRequest; read: PrDetailRead }) {
  const { detail, loading, error } = read;
  const body = detail ? stripBotMarkers(detail.body) : "";

  return (
    <div className="flex flex-col gap-3 px-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-ui text-muted-foreground">
        <PrStateWord pr={pr} />
        <span className="flex items-center gap-1.5">
          <Avatar src={detail?.authorAvatar ?? null} name={pr.author || "?"} />
          {pr.author || "Someone"} opened this
          {detail?.createdAt && ` ${relativeTime(detail.createdAt)}`}
        </span>
        <span>
          {pr.changedFiles} {pr.changedFiles === 1 ? "file" : "files"}
        </span>
        {pr.updatedAt && <span>Updated {relativeTime(pr.updatedAt)}</span>}
      </div>

      {/* Base first, the way GitHub writes it: the head merges into it. */}
      <div className="flex min-w-0 items-center gap-1.5 text-ui text-muted-foreground">
        <GitBranch className="size-3.5 shrink-0" />
        <code className="shrink-0 rounded bg-muted px-1 font-mono text-code text-foreground">{pr.baseRefName}</code>
        <span aria-label="from">←</span>
        <code className="min-w-0 truncate rounded bg-muted px-1 font-mono text-code text-foreground">
          {pr.headRefName}
        </code>
      </div>

      {detail && detail.labels.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {detail.labels.map((label) => (
            <IssueLabelChip key={label.name} label={label} className="text-ui" />
          ))}
        </div>
      )}

      {detail && detail.reviewers.length > 0 && (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 text-ui">
          {detail.reviewers.map((reviewer) => (
            <span key={reviewer.name} className="flex items-center gap-1.5">
              <Avatar src={reviewer.avatar} name={reviewer.name} />
              <span className="text-foreground">{reviewer.name}</span>
              <span className={REVIEWER[reviewer.state].tone}>{REVIEWER[reviewer.state].word}</span>
            </span>
          ))}
        </div>
      )}

      {detail ? (
        body ? (
          <div className="text-chat">
            <Markdown>{body}</Markdown>
          </div>
        ) : (
          <p className="text-ui text-muted-foreground">No description.</p>
        )
      ) : error ? (
        <p className="text-ui text-destructive">
          {UNAVAILABLE[error.kind] || errorText(error) || "Could not read the description."}
        </p>
      ) : (
        loading && <p className="text-ui text-muted-foreground">Reading the description…</p>
      )}
    </div>
  );
}

/// GitHub's green, on both halves of the split button.
///
/// The primary fill is a near-white on this palette, which made the least
/// reversible control on the pane also the brightest thing on it. Green is what
/// the same button is on GitHub, so it is recognisable before it is read.
export const MERGE_FILL =
  "bg-accent-merge text-accent-merge-foreground hover:bg-accent-merge-hover shadow-none";

/// Kept clickable-looking while a write is in flight.
///
/// `disabled` is still set — the guard against a second click is the point —
/// but its 50% fade is dropped. A button that dims and keeps its label says
/// only "not now"; one that spins and renames itself to the verb in progress
/// says what it is doing, which is the question during the two seconds a merge
/// takes. The base sets `disabled:pointer-events-none`, so the cursor already
/// stops promising a click without any help here.
const BUSY = "disabled:opacity-100";

/// Whether `kind` on this pull request is the write in flight. One flag for
/// the whole list drew a spinner and its own verb on every row's button, so
/// merging one pull request read "Reopening…" on the closed one below it.
function isBusy(acting: PrActing | null, pr: PullRequest, kind: PrAction["kind"]): boolean {
  return acting?.number === pr.number && acting.kind === kind;
}

/// The verb, while it is happening.
function busyLabel(kind: PrAction["kind"]): string {
  return {
    merge: "Merging…",
    reopen: "Reopening…",
    ready: "Marking ready…",
    delete_branch: "Deleting…",
  }[kind];
}

/// The head branch, and the one button that removes it.
///
/// Only ever drawn where the branch is still on the remote (`headRefExists`),
/// because deleting a ref twice is a 422 rather than a no-op — so the guard is
/// the row existing, not the call being safe to repeat. And never for a fork's
/// branch, which is not this repo's to delete; the backend refuses those too,
/// so this decides whether to *offer* rather than whether it is allowed.
///
/// The branch is named here and nowhere else on the pane: the header carries
/// the *session's* branch, which for a PR opened from another checkout is a
/// different string, and this is the one action where deleting the wrong one
/// cannot be undone from this window.
function BranchCleanup({
  pr,
  acting,
  act,
}: {
  pr: PullRequest;
  acting: PrActing | null;
  act: (number: number, action: PrAction) => Promise<void>;
}) {
  const [confirming, setConfirming] = useState(false);
  const busy = isBusy(acting, pr, "delete_branch");

  return (
    <section className="flex min-h-7 items-center gap-2 px-3">
      <p className="min-w-0 truncate text-ui text-muted-foreground" title={pr.headRefName}>
        <span className="text-muted-foreground/50">branch</span> {pr.headRefName}
      </p>

      <div className="ml-auto flex shrink-0 items-center gap-1.5">
        {confirming ? (
          <>
            <Button variant="ghost" size="sm" onClick={() => setConfirming(false)}>
              Cancel
            </Button>
            <Button
              variant="destructive"
              size="sm"
              className={BUSY}
              disabled={!!acting}
              onClick={() => {
                setConfirming(false);
                void act(pr.number, { kind: "delete_branch" });
              }}
            >
              Delete branch
            </Button>
          </>
        ) : (
          // The confirm above closes on its own click, so this is the button
          // on screen while the delete runs and the one that says so.
          <Button
            variant="outline"
            size="sm"
            className={BUSY}
            disabled={!!acting}
            onClick={() => setConfirming(true)}
          >
            {busy && <Spinner />}
            {busy ? busyLabel("delete_branch") : "Delete branch"}
          </Button>
        )}
      </div>
    </section>
  );
}

export const METHOD_LABEL: Record<MergeMethod, string> = {
  squash: "Squash and merge",
  merge: "Create a merge commit",
  rebase: "Rebase and merge",
};

/// What each one does to the base branch's history, in the one line that
/// actually distinguishes them. Spelled out in the menu rather than left to be
/// known: this is the only irreversible choice on the pane.
export const METHOD_DETAIL: Record<MergeMethod, string> = {
  squash: "All commits become one new commit on the base.",
  merge: "Every commit is kept, plus a merge commit joining the two histories.",
  rebase: "Each commit is replayed onto the base. Linear history, new SHAs.",
};

/// Whether it can land, where it lands, and the button that lands it — one row.
///
/// The three were three stacked lines and did not need to be: the verdict is
/// two words, the base is two more, and the button belongs beside the verdict
/// it depends on rather than under it. `detail` is the one part that still
/// wraps to its own line, because it is a sentence and only appears when
/// something is wrong.
function Readiness({
  pr,
  acting,
  act,
  showBase,
}: {
  pr: PullRequest;
  acting: PrActing | null;
  act: (number: number, action: PrAction) => Promise<void>;
  /// Off where [PrBody] already names base and head.
  showBase: boolean;
}) {
  const [method, setMethod] = useState<MergeMethod>(() => defaultMergeMethod(pr));
  const [confirming, setConfirming] = useState(false);

  const readiness = mergeReadiness(pr);
  // GitHub's verdict, not the words beside it: a check it does not require
  // still running leaves the merge open, and the button at full strength.
  const ready = mergeVerdict(pr) === "ready";

  return (
    <section className="px-3">
      <div className="flex min-h-7 items-center gap-2">
        <p className={cn("shrink-0 text-ui font-medium", TONE_TEXT[readiness.tone])}>
          {readiness.label}
        </p>

        {/* The base only. The head is this session's own branch, named in the
            window header two inches away, so repeating it spends space saying
            what the reader already knows — where the work is *going* is the
            half that isn't on screen anywhere else, and the half that tells two
            PRs from one branch apart. */}
        {pr.state === "OPEN" && showBase && (
          <p className="min-w-0 truncate text-ui text-muted-foreground">
            <span className="text-muted-foreground/50">into</span> {pr.baseRefName}
          </p>
        )}

        <div className="ml-auto flex shrink-0 items-center gap-1.5">
          {pr.state === "CLOSED" && (
            <Button
              variant="outline"
              size="sm"
              className={BUSY}
              disabled={!!acting}
              onClick={() => void act(pr.number, { kind: "reopen" })}
            >
              {isBusy(acting, pr, "reopen") && <Spinner />}
              {isBusy(acting, pr, "reopen") ? busyLabel("reopen") : "Reopen"}
            </Button>
          )}

          {pr.state === "OPEN" &&
            (pr.isDraft ? (
              <Button
                variant="outline"
                size="sm"
                className={BUSY}
                disabled={!!acting}
                onClick={() => void act(pr.number, { kind: "ready" })}
              >
                {isBusy(acting, pr, "ready") && <Spinner />}
                {isBusy(acting, pr, "ready") ? busyLabel("ready") : "Ready for review"}
              </Button>
            ) : confirming ? (
              <>
                <Button variant="ghost" size="sm" onClick={() => setConfirming(false)}>
                  Cancel
                </Button>
                <Button
                  size="sm"
                  className={cn(MERGE_FILL, "shadow-(--shadow-button)")}
                  disabled={!!acting}
                  onClick={() => {
                    setConfirming(false);
                    void act(pr.number, { kind: "merge", method });
                  }}
                >
                  Confirm {METHOD_LABEL[method].toLowerCase()}
                </Button>
              </>
            ) : (
              // One green rectangle with a seam, not two buttons pushed
              // together: the shadow and the radius belong to the pair, so they
              // sit here and each half drops its own. The seam is an inset
              // shadow on the right half — a border would be a line of a third
              // colour across a single fill.
              <div
                className={cn(
                  "flex items-center rounded-[min(var(--radius-md),12px)] shadow-(--shadow-button)",
                  // The not-ready dim, which is about the PR rather than about
                  // a write in flight — those two must not stack, or a merge
                  // started from a not-ready PR fades twice.
                  !ready && !acting && "opacity-60",
                )}
              >
                {/* Not `disabled`: a disabled button explains nothing and can't
                    be hovered for the reason. It stays clickable at reduced
                    strength and the verdict beside it is the answer — the same
                    bargain the update row's install button makes.

                    No icon. The label already says "merge", and the glyph was
                    the widest thing in a button that only ever names one of
                    three near-identical actions. */}
                <Button
                  size="sm"
                  className={cn(MERGE_FILL, BUSY, "rounded-r-none")}
                  disabled={!!acting}
                  title={ready ? undefined : "This pull request is not ready to merge"}
                  onClick={() => setConfirming(true)}
                >
                  {isBusy(acting, pr, "merge") && <Spinner />}
                  {isBusy(acting, pr, "merge") ? busyLabel("merge") : METHOD_LABEL[method]}
                </Button>

                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <Button
                      size="sm"
                      className={cn(
                        MERGE_FILL,
                        BUSY,
                        "rounded-l-none px-1.5 shadow-(--accent-merge-seam)",
                      )}
                      disabled={!!acting}
                      aria-label="Merge method"
                    >
                      <ChevronDown />
                    </Button>
                  </DropdownMenuTrigger>

                  {/* Ends flush with the button, which sits at the pane's right
                      edge — aligned to its start the menu would open off the
                      window. Wide enough for the descriptions to sit on one or
                      two lines: at the menu's default width each was five
                      lines, and the menu was taller than the panel. */}
                  <DropdownMenuContent align="end" className="w-80">
                    {(["squash", "merge", "rebase"] as const).map((value) => (
                      <DropdownMenuItem
                        key={value}
                        onSelect={() => setMethod(value)}
                        className="flex-col items-start gap-0"
                      >
                        <span className="flex w-full items-center">
                          {METHOD_LABEL[value]}
                          {method === value && <Check className="ml-auto size-3.5" />}
                        </span>
                        <span className="text-ui text-muted-foreground">
                          {METHOD_DETAIL[value]}
                        </span>
                      </DropdownMenuItem>
                    ))}
                  </DropdownMenuContent>
                </DropdownMenu>
              </div>
            ))}
        </div>
      </div>

      {readiness.detail && (
        <p className="mt-0.5 text-ui text-muted-foreground">{readiness.detail}</p>
      )}
    </section>
  );
}

function Section({
  title,
  count,
  action,
  children,
}: {
  title: string;
  count?: string | number;
  /// Drawn at the header's far end.
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section>
      <h3 className="flex items-baseline gap-2 px-3 pb-1 text-ui text-sidebar-foreground">
        {title}
        {count !== undefined && <span className="text-muted-foreground">{count}</span>}
        {action && <span className="ml-auto flex items-baseline gap-2">{action}</span>}
      </h3>
      {children}
    </section>
  );
}

const CHECK_ICON: Record<PrCheck["state"], { Icon: typeof Check; tone: string }> = {
  success: { Icon: Check, tone: "text-accent-add" },
  failure: { Icon: X, tone: "text-destructive" },
  // Spins, because a running check is the one row on this pane that is going to
  // change on its own — and the poll that changes it is invisible otherwise.
  pending: { Icon: CircleDashed, tone: "text-accent-command animate-spin [animation-duration:3s]" },
  skipped: { Icon: MinusCircle, tone: "text-muted-foreground" },
  cancelled: { Icon: CircleSlash, tone: "text-muted-foreground" },
  neutral: { Icon: MinusCircle, tone: "text-muted-foreground" },
};

/// A running check's glyph alone, for a row or card that says "checks
/// running" without the words.
export function ChecksRunningIcon({ className }: { className?: string }) {
  const { Icon, tone } = CHECK_ICON.pending;
  return <Icon role="img" aria-label="Checks running" className={cn("size-3.5 shrink-0", tone, className)} />;
}

function CheckRow({ check }: { check: PrCheck }) {
  const { Icon, tone } = CHECK_ICON[check.state];

  // The whole row opens the log rather than a link inside it: a check is one
  // fact and one destination, and a 12px target inside a row that does nothing
  // is the harder thing to hit. No hover fill — a check row is a fact with a
  // link on it, not a list item to pick from, and a band sweeping the pane on
  // every pass of the cursor made a short static list feel like a menu.
  return (
    <button
      type="button"
      disabled={!check.url}
      onClick={() => check.url && void openUrl(check.url)}
      className={cn(
        "flex w-full items-center gap-2 px-3 py-1 text-left text-ui",
        check.url ? "cursor-pointer" : "cursor-default",
      )}
    >
      {/* State first, in a column the eye can run down; the reporter's mark
          second, where it reads as who is saying so. The state is why anyone
          looks at this list, so it keeps the left edge. */}
      <Icon className={cn("size-3.5 shrink-0", tone)} />
      <Avatar src={check.avatar} name={check.name} />
      <span className="truncate text-sidebar-foreground">{check.name}</span>
      {check.workflow && (
        <span className="max-w-1/2 shrink-0 truncate text-muted-foreground">{check.workflow}</span>
      )}
    </button>
  );
}

/// Which comments the reader has picked to send to an agent, on the pull
/// requests page. Absent everywhere else, so the session's PR tab draws no
/// boxes.
export type CommentPick = {
  picked: ReadonlySet<string>;
  toggle: (key: string) => void;
  /// How many unresolved threads (and change-asking reviews) there are to tick.
  unresolved: number;
  selectUnresolved: () => void;
  clear: () => void;
};
export const CommentPickContext = createContext<CommentPick | null>(null);

/// The Comments header's end on the pull requests page: what is selected for
/// the task's prompt, and a shortcut to every unresolved thread. Nothing
/// elsewhere, where there are no boxes.
function PickActions() {
  const pick = useContext(CommentPickContext);
  if (!pick) return null;
  const n = pick.picked.size;
  const link = "text-muted-foreground transition-colors hover:text-foreground";
  return (
    <>
      {n > 0 && (
        <>
          <span className="text-muted-foreground">{n} selected</span>
          <button type="button" className={link} onClick={pick.clear}>
            Clear
          </button>
        </>
      )}
      {pick.unresolved > 0 && n === 0 && (
        <Tooltip>
          <TooltipTrigger asChild>
            <button type="button" className={link} onClick={pick.selectUnresolved}>
              Select unresolved
            </button>
          </TooltipTrigger>
          <TooltipContent>Tick every unresolved review thread, so the task gets them</TooltipContent>
        </Tooltip>
      )}
    </>
  );
}

/// The box that picks one comment, beside its row. A button wearing a checkbox's
/// role rather than an input: the row next to it is a button too, and the app
/// has no checkbox of its own to match.
function PickBox({ comment }: { comment: PrComment }) {
  const pick = useContext(CommentPickContext);
  if (!pick) return null;
  const key = commentKey(comment);
  const on = pick.picked.has(key);
  // A review whose thread is picked says so while it is folded shut.
  const partly = !on && comment.replies.some((r) => r.path && pick.picked.has(commentKey(r)));
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          role="checkbox"
          aria-checked={on}
          aria-label={on ? "Unpick for the agent" : "Pick for the agent"}
          onClick={() => pick.toggle(key)}
          className={cn(
            "flex size-3.5 shrink-0 items-center justify-center rounded-sm border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sidebar-ring",
            on || partly
              ? "border-transparent bg-primary text-primary-foreground"
              : "border-border hover:border-muted-foreground",
          )}
        >
          {on && <Check className="size-2.5" strokeWidth={3} />}
          {partly && <Minus className="size-2.5" strokeWidth={3} />}
        </button>
      </TooltipTrigger>
      <TooltipContent>{on ? "Picked for the agent" : "Pick for the agent"}</TooltipContent>
    </Tooltip>
  );
}

/// What a review's verdict is called, in the words GitHub uses. A plain comment
/// gets none — "commented" beside a comment is the row saying its own type.
const VERDICT: Record<PrComment["kind"], { word?: string; tone?: string }> = {
  comment: {},
  approved: { word: "approved", tone: "text-accent-add" },
  changes_requested: { word: "requested changes", tone: "text-destructive" },
  reviewed: { word: "reviewed", tone: "text-muted-foreground" },
};

/// One entry on the timeline, collapsed until opened.
///
/// All of them, including reviews: a list where some rows are open and some are
/// closed reads as an accident rather than a rule, and the first line each one
/// shows is enough to decide which is worth the click. The verdict — approved,
/// requested changes — is carried by a coloured word in the closed row, so the
/// one thing worth knowing without opening anything is already there.
///
/// The author's picture stands in for the icon that used to sit here. It says
/// who in the same space, and a column of identical speech bubbles said nothing
/// at all.
///
/// A review opens onto what it said and every file comment it left, so the
/// timeline stays a list of things people did rather than one of every sentence
/// they wrote. A row that only holds file comments has no body at all, and is
/// then the only thing naming who left them.
function CommentCard({ comment }: { comment: PrComment }) {
  const { word, tone } = VERDICT[comment.kind];
  const body = stripBotMarkers(comment.body);
  const replies = comment.replies;

  const [open, setOpen] = useState(false);
  // The body stays under the author's name, a box's width further in.
  const picking = useContext(CommentPickContext) !== null;
  const expandable = Boolean(body) || replies.length > 0;
  const preview = !open && Boolean(body);
  const count = !open && replies.length > 0;

  return (
    <article className="px-3">
      <div className="flex items-center gap-1.5">
      <PickBox comment={comment} />
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        disabled={!expandable}
        className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 py-0.5 text-left text-ui disabled:cursor-default"
      >
        <ChevronRight
          className={cn(
            "size-3 shrink-0 text-muted-foreground/60 transition-transform",
            open && "rotate-90",
            !expandable && "invisible",
          )}
        />
        <Avatar src={comment.avatar} name={comment.author} />
        <span className="min-w-0 truncate text-sidebar-foreground">{comment.author}</span>
        {word && <span className={cn("shrink-0", tone)}>{word}</span>}

        {/* Where the note hangs, which for an inline comment is most of what it
            is about. The preview gives way first, since a half-clipped
            filename names nothing; past that it is cut before the time is. */}
        {comment.path && (
          <span className="min-w-0 truncate font-mono text-muted-foreground" title={comment.path}>
            {threadLabel(comment.path)}
          </span>
        )}
        {comment.resolved && <span className="shrink-0 text-muted-foreground/60">resolved</span>}

        {/* Closed, the first line stands in for the body — a row that says only
            who wrote it makes the reader open every one to find the one that
            matters. */}
        {preview && (
          <span className="min-w-0 flex-1 truncate text-muted-foreground">{firstLine(body)}</span>
        )}

        {/* The preview is the only thing here that flexes, so whatever comes
            first after it takes the push to the right edge in its place. */}
        {count && (
          <span className={cn("shrink-0 text-muted-foreground", !preview && "ml-auto")}>
            {replies.length} {replies.length === 1 ? "reply" : "replies"}
          </span>
        )}

        <span className={cn("shrink-0 text-muted-foreground", !preview && !count && "ml-auto")}>
          {relativeTime(comment.createdAt)}
        </span>
      </button>
      </div>

      {open && (
        <div className={cn("mb-1 mt-1 flex flex-col gap-2", picking ? "pl-11" : "pl-6")}>
          {/* Bot comments carry tables, badges and preview links, so this is
              real markdown rather than text — a Vercel comment rendered flat is
              a wall of pipe characters. */}
          {body && <Markdown className="text-ui">{body}</Markdown>}

          <Nest comments={replies} />
        </div>
      )}
    </article>
  );
}

/// What is folded inside a row: a review's file comments, or a file comment's
/// replies.
///
/// Indented and hung off a rule. Space alone was not enough — anything drawn at
/// the body's own margin reads as another comment, and this pane is already a
/// stack of comments — so the rule is what says these belong to the row above
/// rather than to the PR. Nothing here collapses: it is already behind one
/// disclosure, and a second click to read a two-line reply is a click to find
/// out there was nothing to find.
function Nest({ comments }: { comments: PrComment[] }) {
  if (!comments.length) return null;

  return (
    <div className="flex flex-col gap-3 border-l border-border pl-3">
      {comments.map((comment, i) => (
        <Nested key={`${comment.author}-${comment.createdAt}-${i}`} comment={comment} />
      ))}
    </div>
  );
}

/// One of them, with whatever is folded inside it.
///
/// It names its author for the reason the timeline row does — a thread is two
/// people talking, and a wall of bodies says nothing about who is answering
/// whom — but at a smaller mark and a muted name, so what was said and what it
/// was said *to* are told apart before either is read. A file comment leads
/// with the file, which is what makes one worth opening at all.
function Nested({ comment }: { comment: PrComment }) {
  const body = stripBotMarkers(comment.body);

  return (
    <div className="flex flex-col gap-0.5">
      <div className="flex items-center gap-1.5 text-ui">
        {/* A thread is the one unit inside a review worth sending on its own. */}
        {comment.path && <PickBox comment={comment} />}
        {comment.path && (
          <span className="min-w-0 truncate font-mono text-sidebar-foreground" title={comment.path}>
            {threadLabel(comment.path)}
          </span>
        )}
        <Avatar src={comment.avatar} name={comment.author} className="size-3.5 text-[8px]" />
        <span className="min-w-0 truncate text-muted-foreground">{comment.author}</span>
        {comment.resolved && <span className="shrink-0 text-muted-foreground/60">resolved</span>}
        <span className="shrink-0 text-muted-foreground/60">
          {relativeTime(comment.createdAt)}
        </span>
      </div>
      {body && <Markdown className="text-ui">{body}</Markdown>}
      <Nest comments={comment.replies} />
    </div>
  );
}

function Empty({
  children,
  tone = "muted",
}: {
  children: React.ReactNode;
  tone?: "muted" | "error";
}) {
  return (
    <div className="flex min-h-0 flex-1 items-center justify-center p-6">
      <p
        className={cn(
          "max-w-72 text-balance text-center text-ui",
          tone === "error" ? "text-destructive" : "text-muted-foreground",
        )}
      >
        {children}
      </p>
    </div>
  );
}
