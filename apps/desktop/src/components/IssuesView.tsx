import {
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type MutableRefObject,
  type ReactNode,
} from "react";

import { openUrl } from "@tauri-apps/plugin-opener";
import {
  ChevronDown,
  Folder,
  GitPullRequest,
  Plus,
  RefreshCw,
  Shapes,
  SlidersHorizontal,
  Tag,
} from "lucide-react";

import Avatar from "@/components/Avatar";
import { PriorityMenu, StatusMenu } from "@/components/IssueMenus";
import IssueLabelChip from "@/components/IssueLabelChip";
import IssueStateIcon from "@/components/IssueStateIcon";
import { IssueQuickActions, IssueTaskChip } from "@/components/IssueStart";
import { ListGroup, RepoMenu } from "@/components/ListGroup";
import Segmented from "@/components/Segmented";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import PageSearch from "@/components/PageSearch";
import ShortcutKeys from "@/components/ShortcutKeys";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import ConnectDialog from "@/components/trackers/ConnectDialog";
import FirstTracker from "@/components/trackers/FirstTracker";
import NewIssueDialog from "@/components/trackers/NewIssueDialog";
import TrackerSwitch from "@/components/trackers/TrackerSwitch";
import { hotkeysSuspended, useHotkey } from "@/hooks/useHotkey";
import type { Integrations } from "@/hooks/useIntegrations";
import { issueErrorText, refusedText, useIssues } from "@/hooks/useIssues";
import { GROUPS, groupIssues, shortIdentifier } from "@/lib/issue";
import { ISSUE_PAGE } from "@/lib/issuePages";
import { readIssueTracker, setIssueTracker, subscribeIssueTracker, trackerOnPage } from "@/lib/issueTracker";
import {
  canCreate,
  hasPriority,
  isPluginTracker,
  openOrClosed,
  pluginScopes,
  trackerName,
  useTrackerPlugins,
} from "@/lib/trackerPlugins";
import { calendarDay } from "@/lib/format";
import { cn } from "@/lib/utils";
import type {
  Issue,
  IssueGroup,
  IssueLabel,
  IssueQuery,
  IssueRef,
  IssueScope,
  IssueState,
} from "@/types/events";

/// The two questions worth one press, and the second one differs by tracker.
///
/// Linear's list is workspace-wide, so "what did I file" is a real second
/// question and "everything" would be a firehose. **GitHub's is already one
/// repository**, so the useful pair there is what is mine and what is *there* —
/// "Created" narrows a list the reader has already narrowed by hand, to the
/// handful they happened to open themselves, which is a smaller question than
/// anybody opens this page to ask.
const SCOPES: Record<"linear" | "github" | "gitlab", { value: IssueScope; label: string }[]> = {
  linear: [
    { value: "assigned", label: "Assigned to me" },
    { value: "created", label: "Created" },
  ],
  github: [
    { value: "assigned", label: "Assigned to me" },
    { value: "all", label: "All" },
  ],
  gitlab: [
    { value: "assigned", label: "Assigned to me" },
    { value: "created", label: "Created" },
    { value: "all", label: "All" },
  ],
};

/// GitHub's chips with no repository picked, where the list is a search of all
/// of GitHub (#2048). "All" there would be everybody's issues, so the reader's
/// own wide question, what involves them, takes its place and leads.
const ALL_REPOS_SCOPES: { value: IssueScope; label: string }[] = [
  { value: "involved", label: "Involves me" },
  { value: "assigned", label: "Assigned to me" },
];

/// The scope a repository pick lands on: the new chips' first, every time. A
/// scope carried across would be the other view's default worn as a choice.
function scopeForRepo(repo: string | null): IssueScope {
  return (repo ? SCOPES.github : ALL_REPOS_SCOPES)[0].value;
}

/// GitHub's and GitLab's two states, as a switch rather than as two headings.
///
/// **It has exactly two, which is what makes a heading per state the wrong
/// shape there.** Linear's five are a workflow and a page grouped by them says
/// what is moving; GitHub's are open and closed, so the same grouping drew one
/// list under a heading and a permanently-collapsed second heading under it,
/// which is a switch wearing a costume. This is the switch. Closed work is a
/// different question rather than the tail of this one, so asking it swaps the
/// list instead of growing it.
const STATES = [
  { value: "open", label: "Open" },
  { value: "closed", label: "Closed" },
] as const;

/// The two buckets that are read on demand. Taken from [groupIssues]' own list,
/// so their headings and order match the rest of the page.
const SETTLED_KINDS = GROUPS.filter((g) => g.key === "completed" || g.key === "canceled");

/// Every issue the reader could pick up.
///
/// A page rather than a panel: the right-hand panel answers "what is *this*
/// session about", and this answers "what is there to work on" — which has no
/// session to hang off and is the thing you look at before there is one.
///
/// Clicking a row opens it in the pane beside the list, where its status and
/// its priority can be moved. Everything else about an issue — its text, its
/// people, its conversation — is still the tracker's to edit, and ⌘-clicking a
/// row is the shortcut there.
export default function IssuesView({
  active,
  integrations,
  onAddTracker,
  picked,
  onPick,
  refreshRef,
}: {
  /// The page is the thing on screen. Hidden pages do not read, for the reason
  /// the right panel's own `active` exists.
  active: boolean;
  /// What is connected, and the ways to connect more.
  integrations: Integrations;
  /// Opens Settings where trackers are added.
  onAddTracker: () => void;
  /// The issue whose detail the pane beside this is showing, so the row can
  /// say which one it is. Owned by `App`, because the pane is.
  picked: IssueRef | null;
  /// `null` closes the pane.
  onPick: (issue: IssueRef | null) => void;
  /// Where this page hands its refresh up, so ⌘R can reach it. `App` owns the
  /// chord — it has to pick between this page and the right panel, and only it
  /// knows which one the reader is looking at.
  refreshRef?: MutableRefObject<(() => void) | null>;
}) {
  const pick = useSyncExternalStore(subscribeIssueTracker, readIssueTracker);
  // Subscribed, since a plugin added while the page is up changes the chips.
  useTrackerPlugins();
  const rows = integrations.onIssues;
  const here = trackerOnPage(pick, rows);
  const tracker = here?.id ?? pick;
  const signedOut = !!here && !here.account && !here.reading;
  const [writing, setWriting] = useState(false);
  const [signingIn, setSigningIn] = useState(false);

  const {
    issues,
    settled,
    filters,
    query,
    setQuery,
    loading,
    loaded,
    unavailable,
    more,
    missing,
    loadingMore,
    moreFailed,
    loadMore,
    refresh,
  } = useIssues(active && !!here && !signedOut, tracker);

  // Kept current rather than set once: `refresh` is re-made whenever the hook
  // re-runs, and a handle captured at mount would close over a stale one.
  useEffect(() => {
    if (!refreshRef) return;
    refreshRef.current = refresh;
    return () => {
      refreshRef.current = null;
    };
  }, [refreshRef, refresh]);

  const set = (patch: Partial<IssueQuery>) => setQuery({ ...query, ...patch });

  /// The workflow a row's status menu offers, which belongs to the issue's own
  /// team. Read once per connection with the filter options rather than per
  /// issue — a team's states are the same answer for every row it owns, so
  /// asking for them on the list read would repeat one workflow a hundred times
  /// down the wire. Empty until that read lands, which draws a plain glyph.
  const statesFor = (issue: Issue) =>
    (issue.team && filters?.teamStates[issue.team]) || [];
  const plugin = isPluginTracker(tracker);
  const flat = openOrClosed(tracker);
  /// No repository picked, so each row names its own.
  const allRepos = flat && !query.teamId;
  const scopes = plugin
    ? pluginScopes(tracker)
    : tracker === "github" && allRepos
      ? ALL_REPOS_SCOPES
      : SCOPES[tracker as keyof typeof SCOPES];

  // **The row the keys act on: the open one, or the one last opened.** Kept
  // after the pane shuts, so ⌘E and Return have something to reopen, and synced
  // during render so a pick from elsewhere — a tag clicked in a prompt — moves
  // it on the same frame. The whole ref, not its identifier, since a tagged
  // issue need not be in the list to be reopened.
  const [cursor, setCursor] = useState<IssueRef | null>(picked);
  if (picked && picked !== cursor) setCursor(picked);
  const listRef = useRef<HTMLDivElement>(null);
  const issueById = (id: string | null) =>
    issues.find((issue) => issue.identifier === id) ??
    settled.issues.find((issue) => issue.identifier === id);

  // ⌘E here is the pane's toggle, and `App` gives the chord up while this page
  // is on screen: only this side knows which row to put back.
  useHotkey(
    "panel.toggle",
    () => {
      onPick(picked ? null : cursor);
    },
    { enabled: active },
  );

  // ↑/↓ step the rows and Return opens one, with or without a row picked.
  // Plain keys rather than registry chords, the Files tree's reading: they are
  // the list's own navigation. Answered only from the page body or the list,
  // so the search box, menus and the pane keep their own arrows. Rows are read
  // off the DOM, which is the one place that already knows draw order and
  // which groups are folded.
  const navigate = useRef<(e: KeyboardEvent) => void>(() => {});
  navigate.current = (e) => {
    if (e.defaultPrevented || hotkeysSuspended()) return;
    if (e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
    const list = listRef.current;
    const target = e.target as HTMLElement;
    if (!list || (target !== document.body && !list.contains(target))) return;

    if (e.key === "Enter") {
      // A focused row answers Return itself.
      if (target !== document.body || !cursor) return;
      e.preventDefault();
      return onPick(cursor);
    }
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const rows = [...list.querySelectorAll<HTMLElement>("[data-issue]")];
    if (rows.length === 0) return;
    e.preventDefault();
    // From the focused row where there is one, so a row tabbed to steps on
    // from itself.
    const from = target.closest<HTMLElement>("[data-issue]")?.dataset.issue ?? cursor?.identifier;
    const at = rows.findIndex((row) => row.dataset.issue === from);
    const down = e.key === "ArrowDown";
    const next = rows[at < 0 ? (down ? 0 : rows.length - 1) : at + (down ? 1 : -1)] ?? rows[at];
    // Focus follows, so Return on the focused row opens this one and not the
    // row clicked last.
    next.focus({ preventScroll: true });
    next.scrollIntoView({ block: "nearest" });
    const issue = issueById(next.dataset.issue!);
    if (!issue) return;
    setCursor(issue);
    // An open pane follows the selection; a shut one waits for Return.
    if (picked) onPick(issue);
  };
  useEffect(() => {
    if (!active) return;
    const onKeyDown = (e: KeyboardEvent) => navigate.current(e);
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [active]);

  // Not GitHub's or GitLab's, which draw their rows flat under the state switch.
  const groups = useMemo(() => groupIssues(issues), [issues]);
  const settledGroups = useMemo(() => groupIssues(settled.issues), [settled.issues]);

  // Nothing until it is known what is connected: a first screen drawn for a
  // frame at launch reads as having lost the reader's trackers.
  if (!integrations.integrations) {
    if (!integrations.failed) return null;
    return (
      <Notice text="Couldn't read your issue trackers." detail={integrations.failed} action="Retry" onPress={() => void integrations.read()} />
    );
  }
  if (!here) return <FirstTracker integrations={integrations} onConnected={setIssueTracker} />;

  const name = trackerName(tracker);
  const connect = signingIn && (
    <ConnectDialog offer={{ id: tracker, name }} integrations={integrations} onClose={() => setSigningIn(false)} onConnected={refresh} />
  );
  if (signedOut) {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="flex shrink-0 items-center px-3 pt-3">
          <TrackerSwitch rows={rows} value={tracker} onAdd={onAddTracker} />
        </div>
        <Notice text={`${name} is signed out.`} action="Connect it again" onPress={() => setSigningIn(true)} />
        {connect}
      </div>
    );
  }

  const row = (issue: Issue) => (
    <IssueRow
      key={issue.id}
      issue={issue}
      picked={issue.identifier === cursor?.identifier}
      showRepo={allRepos}
      scopedToMe={query.scope === "assigned"}
      states={statesFor(issue)}
      onPick={onPick}
    />
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {/* **Wraps, and nothing in it shrinks.** Every control here is a pill
          whose width is its own text, so a row that will not wrap has only one
          way to fit them — squeeze them — which broke "Assigned to me" over two
          lines and pushed the repository and label controls off the pane where
          the panel was open. `ml-auto` still holds the narrowing group to the
          right edge of the first line, and starts at the left of the second
          — see the spacer below. */}
      <div className="@container flex shrink-0 flex-wrap items-center gap-1.5 px-3 pt-3">
        {/* First in the row, because it changes what every other control in it
            means: the scopes and the filters narrow *within* a tracker. */}
        <TrackerSwitch rows={rows} value={tracker} onAdd={onAddTracker} />

        {scopes.length > 1 && scopes.map((scope) => (
          // Chips rather than a menu, because these are the two questions worth
          // one press: what is mine to do, and what did I ask for. Everything
          // that narrows *within* an answer is behind the control beside them.
          <button
            key={scope.value}
            type="button"
            onClick={() => set({ scope: scope.value })}
            className={cn(
              "shrink-0 whitespace-nowrap rounded-full px-2.5 py-1 text-ui transition-colors",
              query.scope === scope.value
                ? "bg-sidebar-accent text-sidebar-accent-foreground"
                : "text-muted-foreground hover:text-foreground",
            )}
          >
            {scope.label}
          </button>
        ))}

        {flat && (
          <Segmented
            value={query.settled ? "closed" : "open"}
            options={STATES}
            onPick={(state) => set({ settled: state === "closed" })}
            label="Issue state"
            className="ml-1"
          />
        )}

        {/* **What the page *is* stays left; what narrows it goes right.** The
            chips answer "whose issues" and are a pick out of a fixed pair; the
            controls over here each carry a value of their own and grow as wide
            as it is, so interleaved they pushed the chips a different distance
            from the edge on every repository. Refresh closes the group and is
            *inside* it: left as a sibling it was the one thing narrow enough to
            fit on its own, so a row an icon's width too long wrapped a lone
            spinner onto a second line under a first that still looked full.

            **The repository is a control on the row, not a row in a menu.**
            Under GitHub it decides what the list is — every repository's issues
            or one's — and buried behind the sliders icon it was both invisible
            when set and unfindable when not. */}
        {/* A growing spacer rather than `ml-auto` on the group, and the
            difference is what happens on the *second* line. `ml-auto` is the
            group's own margin, so it right-aligns it wherever it lands and a
            wrapped group hung off the right edge with the whole line empty
            beside it. This is a flex item of its own at `flex-basis: 0`, so it
            counts for nothing when the browser decides where to break and then
            eats whatever the first line has left — which puts the group at the
            right while it fits and at the left once it does not. */}
        <div className="flex-1" aria-hidden />

        <div className="flex max-w-full shrink-0 flex-wrap items-center gap-1.5">
          {tracker === "github" && (
              <RepoMenu
                repo={query.teamId}
                repos={filters?.teams ?? []}
                // The label and type go with it: both belong to the
                // repository, so a pick carried across would narrow the new
                // list by a name it has never heard of and draw nothing, with a
                // lit control as the only clue why.
                onPick={(teamId) =>
                  set({ teamId, label: null, issueType: null, scope: scopeForRepo(teamId) })
                }
                placeholder="All repositories"
                anyLabel="All repositories"
              />
          )}
          {tracker === "gitlab" && (
            <RepoMenu
              gitlab
              repo={query.teamId}
              repos={filters?.teams ?? []}
              onPick={(teamId) => set({ teamId, label: null, issueType: null })}
              placeholder="Project"
              anyLabel="All projects"
              heading="Project"
            />
          )}
          {plugin && (
            <NarrowMenu
              title="Project"
              anyText="All projects"
              icon={<Folder className="size-3.5" />}
              value={query.projectId}
              options={filters?.projects ?? []}
              // The label and type go with it, being one project's own.
              onPick={(projectId) => set({ projectId, label: null, issueType: null })}
            />
          )}
          {tracker !== "linear" && (
            <>
              <NarrowMenu
                title="Type"
                anyText="Any type"
                icon={<Shapes className="size-3.5" />}
                value={query.issueType}
                options={named(filters?.issueTypes)}
                onPick={(issueType) => set({ issueType })}
              />
              <NarrowMenu
                title="Label"
                anyText="All labels"
                icon={<Tag className="size-3.5" />}
                value={query.label}
                options={named(filters?.labels)}
                onPick={(label) => set({ label })}
              />
            </>
          )}

          {tracker === "linear" && <FilterMenu query={query} filters={filters} onChange={set} />}

          {/* Last, and it narrows nothing — same corner and same chord as the
              right panel's, which is the point: the chord means "re-read what I
              am looking at", and never a specific thing. */}
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label="Refresh"
                className="text-muted-foreground/60 hover:text-muted-foreground"
                onClick={refresh}
              >
                <RefreshCw className={cn("size-3.5", loading && "animate-spin")} />
              </Button>
            </TooltipTrigger>
            <TooltipContent side="left">
              Refresh
              <ShortcutKeys ids={["panel.refresh"]} />
            </TooltipContent>
          </Tooltip>

          {rows.some((r) => r.account && canCreate(r.id)) && (
            <Button size="sm" aria-label="New issue" onClick={() => setWriting(true)}>
              <Plus />
              New<span className="-ml-0.5 @max-lg:hidden">issue</span>
            </Button>
          )}
        </div>
      </div>

      <PageSearch
        id="issues-search"
        active={active}
        value={query.text ?? ""}
        onChange={(text) => set({ text: text || null })}
        placeholder={`Search ${name}`}
      />

      {/* Under the header rather than over the rows: a failed refresh leaves
          what was already read on screen, and this says the answer is stale. */}
      {unavailable &&
        (unavailable.kind === "unauthorized" ? (
          <div className="flex items-center gap-3 border-b border-border px-3 py-2 text-ui">
            <p className="min-w-0 flex-1 text-destructive">{flat ? issueErrorText(unavailable, tracker) : refusedText(tracker)}</p>
            <Button variant="outline" size="sm" onClick={() => setSigningIn(true)}>
              Connect it again
            </Button>
          </div>
        ) : (
          <p className="border-b border-border px-3 py-2 text-ui text-destructive">{issueErrorText(unavailable, tracker)}</p>
        ))}
      {missing.map((why) => (
        <p key={why} className="border-b border-border px-3 py-2 text-ui text-muted-foreground">
          {why}
        </p>
      ))}

      {/* A container, so the rows' chips drop by the list's width rather than
          the window's: with the pane open the list is narrow in a wide window,
          and viewport breakpoints kept every chip and left the title a letter. */}
      <div ref={listRef} className="@container min-h-0 flex-1 overflow-y-auto">
            {/* Nothing else while the first read is out — not even the settled
                headings, which are the one part of this list that can be drawn
                without an answer and so were the only thing on screen. A page
                whose finished work appears first, and whose open work arrives
                second, reads as a workspace with nothing left to do. */}
            {!loaded && <p className="px-3 py-2 text-ui text-muted-foreground">Reading…</p>}

            {loaded && issues.length === 0 && !loading && (
              <p className="px-3 py-4 text-ui text-muted-foreground">
                {emptyText(query, plugin)}
              </p>
            )}

            {/* **No headings under GitHub or GitLab**, since the switch above already
                says which of their two states is on screen and a lone "Open" over
                every row is that sentence a second time. Linear keeps them: its
                five are a workflow, and the split between what is moving and
                what is waiting is most of what the page is for. */}
            {loaded &&
              (flat
                ? issues.map(row)
                : groups.map((group) => (
                    <ListGroup
                      key={group.key}
                      icon={<IssueStateIcon kind={group.key} />}
                      label={group.label}
                      count={group.issues.length}
                    >
                      {group.issues.map(row)}
                    </ListGroup>
                  )))}

            {/* Done and Cancelled are always here and always start closed.
                Finished work is most of a workspace and almost never what the
                page was opened for — but it is what the reader wants when they
                want it, and a filter they have to find first is worse than a
                heading they can see. Nothing is fetched until one is opened:
                the headings cost a round trip only when somebody asks a
                question of them. */}
            {loaded &&
              !flat &&
              SETTLED_KINDS.map(({ key, label }) => {
                const group = settledGroups.find((g) => g.key === key);

                return (
                  <ListGroup
                    key={key}
                    icon={<IssueStateIcon kind={key} />}
                    label={label}
                    count={settled.loaded ? (group?.issues.length ?? 0) : null}
                    collapsedByDefault
                    onFirstOpen={settled.request}
                  >
                    {settled.loading && !settled.loaded ? (
                      <p className="px-3 py-2 text-ui text-muted-foreground">Reading…</p>
                    ) : group ? (
                      group.issues.map(row)
                    ) : (
                      <p className="px-3 py-2 text-ui text-muted-foreground">Nothing here.</p>
                    )}
                    {settled.more && (
                      <Button variant="ghost" size="sm" className="mx-0.5 text-muted-foreground" disabled={settled.loadingMore} onClick={settled.loadMore}>
                        {settled.loadingMore && <Spinner className="size-3" />}
                        Load {ISSUE_PAGE} more
                      </Button>
                    )}
                  </ListGroup>
                );
              })}
      </div>

      {/* Never scrolls away: a page lands in every group at once, so it is
          asked for by hand rather than by reaching the end. */}
      {loaded && (more || issues.length > ISSUE_PAGE) && (
        <LoadMore shown={issues.length} more={more} loading={loadingMore} failed={moreFailed && issueErrorText(moreFailed, tracker)} onLoad={loadMore} />
      )}

      {writing && (
        <NewIssueDialog
          rows={rows}
          tracker={tracker}
          place={plugin ? query.projectId : query.teamId}
          onClose={() => setWriting(false)}
          onCreated={(issue) => {
            setIssueTracker(issue.tracker);
            onPick(issue);
          }}
        />
      )}
      {connect}
    </div>
  );
}

/// What an empty list says, in the words of the question it answered.
function emptyText({ text, settled, scope, teamId, tracker }: IssueQuery, plugin: boolean): string {
  if (text) return "No issue matches that.";
  const state = settled ? "closed" : "open";
  if (scope === "all") return plugin || (tracker === "gitlab" && !teamId) ? `No ${state} issues.` : `No ${state} issues in this repository.`;
  if (scope === "involved") return `Nothing ${state} involves you.`;
  if (scope === "created") return `Nothing you filed is ${state}.`;
  return settled ? "Nothing closed is assigned to you." : "Nothing assigned to you.";
}

/// The page with nothing to list, and the press that mends it.
function Notice({ text, detail, action, onPress }: { text: string; detail?: string; action: string; onPress: () => void }) {
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 px-6 text-center text-ui">
      <p>{text}</p>
      {detail && <p className="max-w-md break-words text-muted-foreground">{detail}</p>}
      <Button variant="outline" size="sm" onClick={onPress}>
        {action}
      </Button>
    </div>
  );
}

function LoadMore({ shown, more, loading, failed, onLoad }: { shown: number; more: boolean; loading: boolean; failed: string | null; onLoad: () => void }) {
  return (
    <div className="flex h-11 shrink-0 items-center gap-3 border-t border-border px-3 text-ui text-muted-foreground">
      {loading ? (
        <span className="flex flex-1 items-center gap-2">
          <Spinner className="size-3.5" />
          Loading more
        </span>
      ) : failed ? (
        <span className="min-w-0 flex-1 truncate text-destructive">{failed}</span>
      ) : (
        <span className="flex-1 tabular-nums">{more ? `${shown} loaded` : `${shown} issues`}</span>
      )}
      {more && !loading && (
        <Button variant="outline" size="sm" onClick={onLoad}>
          {failed ? "Retry" : `Load ${ISSUE_PAGE} more`}
        </Button>
      )}
    </div>
  );
}

type Narrowing = { id: string; name: string; color?: string };

/// Labels and types are picked by name, having no id of their own.
const named = (labels: IssueLabel[] = []): Narrowing[] => labels.map((l) => ({ id: l.name, ...l }));

/// One way to narrow the list, wearing its value.
///
/// Its own control rather than a row in the sliders menu, like `RepoMenu`
/// above: a narrowing set on a previous visit is what an empty-looking list is
/// usually explained by, and a lit glyph says a filter is on without saying
/// which. Draws nothing while there is nothing to pick from.
function NarrowMenu({
  title,
  anyText,
  icon,
  value,
  options,
  onPick,
}: {
  title: string;
  anyText: string;
  icon: ReactNode;
  value: string | null;
  options: Narrowing[];
  onPick: (id: string | null) => void;
}) {
  if (!options.length) return null;
  const picked = options.find((option) => option.id === value);
  const dot = (option: Narrowing) => option.color !== undefined && <IssueLabelChip label={{ name: option.name, color: option.color }} dot />;

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <button
          type="button"
          className={cn(
            "flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full px-2.5 py-1 text-ui transition-colors",
            value
              ? "bg-sidebar-accent text-sidebar-accent-foreground"
              : "text-muted-foreground hover:text-foreground",
          )}
        >
          {(picked && dot(picked)) || icon}
          <span className="max-w-40 truncate">{picked?.name ?? value ?? title}</span>
          <ChevronDown className="size-3 opacity-60" />
        </button>
      </DropdownMenuTrigger>

      <DropdownMenuContent align="end" className="max-h-96 w-56 overflow-y-auto">
        <DropdownMenuLabel>{title}</DropdownMenuLabel>
        <DropdownMenuCheckboxItem checked={!value} onCheckedChange={() => onPick(null)}>
          {anyText}
        </DropdownMenuCheckboxItem>
        {options.map((option) => (
          <DropdownMenuCheckboxItem
            key={option.id}
            checked={value === option.id}
            // One axis, one value: picking another replaces this, and the row
            // already on is what clears it — the shape every menu here takes.
            onCheckedChange={(on) => onPick(on ? option.id : null)}
          >
            <span className="flex min-w-0 items-center gap-1.5">
              {dot(option)}
              <span className="truncate">{option.name}</span>
            </span>
          </DropdownMenuCheckboxItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// Linear's team and project, behind one control.
///
/// A menu rather than more chips: these narrow *within* whichever chip is on,
/// and four more controls across the header would be four things to read past
/// on every visit to change none of them.
///
/// A team or project list with one entry is not offered at all — a filter whose
/// only option is "the one you already have" is a control that cannot do
/// anything, and this is a solo tool often pointed at a single team.
function FilterMenu({
  query,
  filters,
  onChange,
}: {
  query: IssueQuery;
  filters: { teams: IssueGroup[]; projects: IssueGroup[] } | null;
  onChange: (patch: Partial<IssueQuery>) => void;
}) {
  const teams = filters && filters.teams.length > 1 ? filters.teams : [];
  const projects = filters && filters.projects.length > 1 ? filters.projects : [];
  const narrowed = !!query.teamId || !!query.projectId;

  // Nothing left to narrow by. A trigger that opens an empty menu is worse than
  // no trigger, and a single-team workspace is the ordinary case here.
  if (!teams.length && !projects.length) return null;

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          aria-label="Filters"
          // Lit while something is on, so a list narrowed by a filter set on a
          // previous visit says so rather than reading as an empty workspace.
          className={cn(
            narrowed ? "text-foreground" : "text-muted-foreground/60 hover:text-muted-foreground",
          )}
        >
          <SlidersHorizontal className="size-3.5" />
        </Button>
      </DropdownMenuTrigger>

      <DropdownMenuContent align="end" className="w-56">
        {teams.length > 0 && (
          <>
            <DropdownMenuLabel>Team</DropdownMenuLabel>
            <DropdownMenuCheckboxItem
              checked={!query.teamId}
              onCheckedChange={() => onChange({ teamId: null })}
            >
              All teams
            </DropdownMenuCheckboxItem>
            {teams.map((team) => (
              <DropdownMenuCheckboxItem
                key={team.id}
                checked={query.teamId === team.id}
                // Picking one clears the other, so the menu is a radio group
                // spelled with checkmarks — the shape the rest of the app's
                // menus use, and one filter per axis is what the backend takes.
                onCheckedChange={(on) => onChange({ teamId: on ? team.id : null })}
              >
                {team.name}
              </DropdownMenuCheckboxItem>
            ))}
          </>
        )}

        {projects.length > 0 && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuLabel>Project</DropdownMenuLabel>
            <DropdownMenuCheckboxItem
              checked={!query.projectId}
              onCheckedChange={() => onChange({ projectId: null })}
            >
              All projects
            </DropdownMenuCheckboxItem>
            {projects.map((project) => (
              <DropdownMenuCheckboxItem
                key={project.id}
                checked={query.projectId === project.id}
                onCheckedChange={(on) => onChange({ projectId: on ? project.id : null })}
              >
                {project.name}
              </DropdownMenuCheckboxItem>
            ))}
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/// One issue. The whole row opens it in the pane beside this one.
///
/// It used to open the tracker in a browser, and that was a trip taken for
/// something the app already had: the pane draws the description, the people,
/// the attachments and the conversation from the same key this list was read
/// with. Linear is still one click away — the pane's own row carries the
/// button — but it is the second thing offered rather than the first.
///
/// Hover offers Start task and Send to bot ([IssueQuickActions]). The page is
/// workspace-wide, so a task runs in the checkout of the issue's repository,
/// cloned into `~/dray` where there is none; a Linear issue names no
/// repository, so its Start task waits for a project picked in the pane.
function IssueRow({
  issue,
  picked,
  showRepo = false,
  scopedToMe,
  states,
  onPick,
}: {
  issue: Issue;
  picked: boolean;
  /// The list spans repositories, so the row names its own.
  showRepo?: boolean;
  /// Whether the list this row is in was narrowed to the reader's own issues,
  /// which is what makes the assignee's face a second copy of the chip above.
  scopedToMe: boolean;
  /// The statuses this issue's team offers. Empty until the filters read lands,
  /// which leaves the glyph a plain one.
  states: IssueState[];
  onPick: (issue: Issue) => void;
}) {
  return (
    // A div behaving as a button, the shape `IssuePanel`'s own row uses. This
    // was a real `button` back when the only thing inside it was one span
    // pretending to be one; it now carries two menu triggers as well, and three
    // focusable controls nested in a `button` is invalid markup whose keyboard
    // behaviour assistive tech is free to collapse into the row's own action.
    <div
      role="button"
      tabIndex={0}
      data-issue={issue.identifier}
      // ⌘-click leaves for the tracker, the same modifier the transcript's link
      // dialog uses to mean "out there, not here". An ordinary click still opens
      // the pane, which is what this row is for — Linear is the shortcut.
      onClick={(e) => {
        if (e.metaKey || e.ctrlKey) {
          if (issue.url) void openUrl(issue.url);
          return;
        }
        onPick(issue);
      }}
      // A control inside the row answers its own keys, or Enter on a status menu
      // opens it and picks the row underneath in one press.
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        onPick(issue);
      }}
      className={cn(
        "group flex w-full cursor-pointer items-center gap-2 px-3 py-2 text-left text-ui transition-colors",
        "focus-visible:outline-none",
        // No ring on the selected row: the keys move focus with the selection,
        // and the fill already says which row it is.
        picked
          ? "bg-sidebar-accent"
          : "hover:bg-sidebar-accent/50 focus-visible:ring-2 focus-visible:ring-sidebar-ring",
      )}
    >
      {/* Always drawn, "no priority" included. A glyph that appears on only
          some rows shifts every title beside it, and a ragged left edge reads
          as disorder rather than as information.

          **Absent entirely on GitHub, where there is no priority field at
          all.** Not a glyph reading "none" on every row — that says the issues
          are unprioritized, where the truth is that the tracker has no such
          question — and not a menu, which could only refuse every pick. The
          rows are all the same width without it, so nothing goes ragged. */}
      {hasPriority(issue.tracker) && <PriorityMenu issue={issue} priority={issue.priority} />}

      {/* The number alone under GitHub, the slug saying itself over and over
          otherwise — the repository goes by the title when the list spans
          several. Narrower for it, or the width a `DRA-123` needs sits as a gap
          beside every `#108` on a page that has already dropped the priority
          glyph. */}
      <span
        className={cn(
          "shrink-0 truncate text-muted-foreground tabular-nums",
          openOrClosed(issue.tracker) ? "w-10" : isPluginTracker(issue.tracker) ? "w-18" : "w-16",
        )}
      >
        {shortIdentifier(issue.identifier)}
      </span>

      {/* The status glyph repeats the heading the row is already gathered
          under, and it earns that repetition by being a *control*: moving an
          issue to In Progress is the commonest thing anybody does on this page,
          and sending them into the pane to do it made the list a place you only
          read from. Same order as the panel's own header — priority, then the
          identifier, then status — so the two surfaces read as one.

          **Absent under GitHub**, where that bargain stops paying. Linear's six
          states make the glyph a reading as well as a control — which of the
          six this row is on — where GitHub has two and the switch above has
          already picked one, so every glyph in the list says the same word the
          control at the top of it does. Closing an issue moves to the Details
          pane, which carries the same menu. */}
      {!openOrClosed(issue.tracker) && (
        <StatusMenu issue={issue} state={issue.state} states={states} />
      )}

      {/* A column of its own before the title: after it, the row's tail (PR
          chip, faces) is a different width on every row and the name wandered. */}
      {showRepo && (
        <span className="hidden w-24 shrink-0 truncate text-muted-foreground @md:inline">
          {issue.team?.split("/").pop()}
        </span>
      )}

      <span className="min-w-0 flex-1 truncate">{issue.title}</span>

      {/* Spans, not buttons: the row is a `role="button"`, and a real button
          nested in it is invalid markup. Its slot is reserved whether or not it
          is drawn, so revealing it never shifts the row under the cursor, and
          hidden by opacity rather than `display` so the keyboard still reaches
          it. It stays up while an action runs or its menu is open. A narrow
          list has no width to reserve: the title takes it until then. */}
      <span
        className={cn(
          "pointer-events-none opacity-0 group-hover:pointer-events-auto group-hover:opacity-100",
          "focus-within:pointer-events-auto focus-within:opacity-100",
          "has-[.row-busy]:pointer-events-auto has-[.row-busy]:opacity-100",
          "has-[[data-state=open]]:pointer-events-auto has-[[data-state=open]]:opacity-100",
          "@max-lg:w-0 @max-lg:overflow-hidden @max-lg:group-hover:w-auto @max-lg:focus-within:w-auto",
          "@max-lg:has-[.row-busy]:w-auto @max-lg:has-[[data-state=open]]:w-auto",
        )}
      >
        <IssueQuickActions issue={issue} />
      </span>

      {/* Who filed it, GitHub's rows alone. It is the person field that always
          has an answer there — an issue is assigned to nobody far more often
          than not — and the row has the width for it, having given up the
          priority slot and the status glyph. A Linear row has both of those and
          an assignee besides, so a fourth thing about people would be the
          crowded end of a row that is already saying enough. */}
      {openOrClosed(issue.tracker) && issue.author && (
        <span className="hidden shrink-0 items-center gap-1.5 text-muted-foreground @lg:flex">
          <Avatar src={issue.author.avatar} name={issue.author.name} className="size-3.5" />
          <span className="max-w-24 truncate">{issue.author.name}</span>
        </span>
      )}

      {/* The type as dot and name rather than a chip, so a `Bug` type beside a
          `bug` label reads as two facts and not one drawn twice. */}
      {issue.issueType && (
        <span className="hidden shrink-0 items-center gap-1.5 text-muted-foreground @2xl:inline-flex">
          <IssueLabelChip label={issue.issueType} dot />
          {issue.issueType.name}
        </span>
      )}
      {/* The first few labels, in their own colours. A label is most of what
          a GitHub issue says about itself before you open it — bug, docs,
          good first issue — and the panel beside this one already draws them,
          so a list that does not is the list asking to be clicked through.
          Capped, and dropped on a narrow pane: past three they stop being
          information and start being a second title. */}
      {issue.labels.slice(0, 3).map((label) => (
        <IssueLabelChip key={label.name} label={label} className="hidden @3xl:inline" />
      ))}

      {issue.project && (
        <span className="hidden shrink-0 rounded-full border border-border px-1.5 py-px text-muted-foreground @3xl:inline">
          {issue.project}
        </span>
      )}

      {/* Work already under way, both trackers. It is the one thing on the row
          that is not about the issue at all but about somebody having started
          on it, which is what the reader scanning a list is looking for — and
          on Linear it is the only signal there, the status glyph saying In
          Progress whether a PR exists or not.

          Inert, like the labels and the project chip beside it: a single number
          could open that PR and a count could not, and a chip that is a link on
          some rows and text on others is worse than one that is never a link.
          ⌘-click on the row still leaves for the tracker, where they are
          listed. */}
      {/* Tasks linked to it, the PR chip's shape with a task's mark. */}
      <IssueTaskChip issue={issue} className="hidden @md:inline-flex" />
      {issue.pullRequests.length > 0 && (
        <span className="hidden shrink-0 items-center gap-1 rounded-full border border-border px-1.5 py-px text-muted-foreground @md:inline-flex">
          <GitPullRequest className="size-3" />
          {issue.pullRequests.length === 1
            ? `#${issue.pullRequests[0]}`
            : `${issue.pullRequests.length} PRs`}
        </span>
      )}

      {/* Who has it. Unassigned draws nothing rather than a placeholder head:
          the question is "whose is this", and a row with no answer should read
          as quiet, not as somebody with no face.

          **And nothing at all under "Assigned to me"**, where the answer is the
          reader on every row — their own face down the edge of a list they
          asked for by name says only what the lit chip above it already does.
          The creator beside it is a different person and stays. */}
      {!scopedToMe && issue.assignee && (
        <Avatar
          src={issue.assignee.avatar}
          name={issue.assignee.name}
          className="hidden @lg:flex"
        />
      )}

      {/* **When it was filed, not when it last moved.** "Updated" is a fact
          about the conversation rather than about the work, and on a tracker
          anything automated touches it says more about the bots than about the
          issue. The opened issue's own header still reports the last move,
          which is where that question is actually asked.

          The least of what the row says and the first thing to go when it is
          narrow — the identifier and the title are what it is read for. */}
      <span className="hidden w-16 shrink-0 text-right text-muted-foreground @sm:inline">
        {calendarDay(issue.createdAt)}
      </span>
    </div>
  );
}
