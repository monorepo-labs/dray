import { Suspense, useRef, useState, type CSSProperties } from "react";
import { RefreshCw } from "lucide-react";

import { DocControls } from "@/components/DocEditing";
import DotTrack from "@/components/DotTrack";
import OpenInButton from "@/components/OpenInButton";
import TabButton from "@/components/TabButton";
import PanelRightIcon from "@/components/icons/PanelRightIcon";
import { Button } from "@/components/ui/button";
import { FILE_OPENER } from "@/lib/openWith";
import ShortcutKeys from "@/components/ShortcutKeys";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { useResizable } from "@/components/ResizeHandle";
import { HAS_SWIPE, useSwipe } from "@/lib/swipe";
import { playSwipeTick } from "@/lib/tick";
import { cn } from "@/lib/utils";

/// The header button that opens and closes the pane. Lives here rather than in
/// `App` so the toggle and the thing it toggles stay in one file, and outside
/// [RightPanel] itself because the pane doesn't exist before a session does —
/// the button has to outlive it. Mirrors `SidebarToggle` on the far side.
export function PanelToggle({ onToggle }: { onToggle: () => void }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        {/* Held back at rest — it's chrome, not content — and brought to full
            strength under the cursor. */}
        <Button
          variant="ghost"
          size="icon-sm"
          onClick={onToggle}
          aria-label="Toggle panel"
          // `shrink-0` because this is the way back out of a pane dragged
          // wide: everything else in that header may give up width or clip,
          // this may not.
          className="shrink-0 text-muted-foreground transition-colors hover:text-foreground"
        >
          <PanelRightIcon className="size-4.5" />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="left">
        Toggle Panel
        <ShortcutKeys ids={["panel.toggle"]} />
      </TooltipContent>
    </Tooltip>
  );
}

/// Which body the right panel is showing. This is the set, not the order —
/// see `tabOrder`.
export const PANEL_TABS = [
  "changes",
  "tasks",
  "more",
  "pr",
  "issue",
  "docs",
  "plan",
] as const;

export type PanelTab = (typeof PANEL_TABS)[number];

export const PANEL_LABELS: Record<PanelTab, string> = {
  changes: "Changes",
  // A bot's children: the work it handed off, waiting, running or done.
  tasks: "Tasks",
  // A catch-all, and named as one on purpose. What is in it — the task list,
  // the runs this session spawned — is what the reader checks rather than
  // works in, and the row cannot grow a tab per answer of that kind. A name
  // describing today's contents ("Activity") would stop being true the first
  // time something static lands here.
  more: "More",
  // Singular, and not "Linear": the panel is about the work's issue whoever
  // tracks it, and a session usually carries one.
  issue: "Issue",
  // Plural where Issue is singular: a session takes up one piece of tracked
  // work and opens as many files as it takes to read it.
  docs: "Docs",
  // Not "Pull Request": the short form is what anyone working on one calls it,
  // and the long one is the widest label in a row of three.
  pr: "PR",
  // Singular: a session is working to one plan, and putting up a second
  // replaces the first.
  plan: "Plan",
};

/// Which tabs exist, and in what order.
///
/// The PR tab leads wherever it is drawn, and its place does not move with the
/// pull request's state. It used to: merging one sent the tab to the end, so
/// the row reshuffled under the cursor at the exact moment the reader was
/// looking at what they had just done, and ⌘⌥[ / ⌘⌥] then stepped a different
/// order than the one they had learned. A tab's position is where it is found,
/// not a ranking.
///
/// Which tab the pane *opens* onto still follows the PR's state — see `App`'s
/// `defaultTab`. That one can change freely, because it decides a first look
/// rather than where the eye goes back to.
///
/// The PR tab is absent entirely for a session that has no PR to show — see
/// `prTabVisible`. A tab whose only content is "there is nothing here" is one
/// the eye has to skip past on every session that will never have one.
export function tabOrder({
  pr,
  docs,
  issue,
  more,
  plan,
  tasks,
}: {
  pr: boolean;
  /// At least one markdown file is open in the pane — see
  /// [useDocs](../hooks/useDocs.ts). Absent otherwise, for the PR tab's reason.
  docs: boolean;
  issue: boolean;
  /// This session has something for the catch-all tab: a task list, a subagent
  /// or a background task. Absent otherwise, for the PR tab's reason — a tab
  /// holding only empty sections is one the eye skips past.
  more: boolean;
  /// The agent has put a plan up in this session — see [plan](../lib/plan.ts).
  /// Absent otherwise, for the PR tab's reason: most sessions never plan.
  plan?: boolean;
  /// The session is a bot's chat. Drawn even with nothing handed off yet, and
  /// in place of PR and Changes: a bot's folder holds its notes, not work to
  /// review or land. Its tasks' PRs show on their rows in the Tasks tab.
  tasks?: boolean;
}): readonly PanelTab[] {
  const tabs: PanelTab[] = tasks ? ["tasks"] : pr ? ["pr", "changes"] : ["changes"];
  // After Changes, which is what keeps Issue immediately before More.
  if (docs) tabs.push("docs");
  // Immediately before More wherever it is drawn, so the row's order is the
  // same one ⌘⌥[ steps whether or not a session has an issue on it.
  if (issue) tabs.push("issue");
  // Before More: a plan is what the session agreed to do, which belongs with
  // the work rather than with the catch-all.
  if (plan) tabs.push("plan");
  // Last, always. A catch-all has no business ahead of a tab that names what
  // is in it, and keeping it at the end means a section arriving later moves
  // nothing in the row.
  if (more) tabs.push("more");

  return tabs;
}

const BASE_TABS = tabOrder({ pr: false, docs: false, issue: false, more: false });

type RightPanelProps = {
  /// Closed hides the pane rather than unmounting it — its state, caches, and
  /// rendered diffs survive, so reopening is one class flip instead of a
  /// remount that refetches and re-highlights everything it just showed.
  open: boolean;
  tab: PanelTab;
  onTabChange: (tab: PanelTab) => void;
  /// The tab row, as `tabOrder` answers it.
  tabs?: readonly PanelTab[];
  /// A number drawn after a tab's label, muted: a bot's task total on Tasks.
  counts?: Partial<Record<PanelTab, number>>;
  /// Re-reads whatever the active tab is showing, drawn at the far end of the
  /// tab row. One button rather than one per panel: it means the same thing
  /// everywhere, so it belongs to the frame and always sits in the same place.
  /// Absent for a tab with nothing to re-read.
  refresh?: { onRefresh: () => void; loading: boolean } | null;
  /// Where this session's agent runs, for the button that hands it to an editor
  /// or Finder. In the tab row rather than in the Changes body because the
  /// working directory belongs to the *session*, not to one tab's answer about
  /// it — a reader on the PR tab wanting their editor should not have to go via
  /// Changes to find the way there.
  ///
  /// Absent on the issues page, which is showing somebody else's issue and has
  /// no working directory of its own.
  cwd?: string | null;
  /// Drawn at the far end of the top strip, ahead of Open and Refresh. For an
  /// action belonging to whatever the pane is showing rather than to one tab —
  /// nothing passes one today.
  actions?: React.ReactNode;
  /// Keys the pane's width, so each session keeps the width it was dragged
  /// to and one never dragged opens at the default. Absent on the issues page,
  /// which has one width of its own.
  widthKey?: string;
  /// A word in the top strip in place of the tab row.
  ///
  /// For a pane with one thing in it and no second thing to switch to. A row of
  /// one tab is a control that cannot do anything, and the keycaps beside it
  /// name a chord that would step between one place and itself — but an empty
  /// strip is worse than either, since it reads as chrome that failed to load.
  /// So the row keeps its height, loses its controls, and says what the pane is.
  heading?: string;
  /// Switches the tabs with the sidebar's dot track at the foot of the pane, a
  /// tap or a swipe, rather than a row of words at its top, which then goes:
  /// each view's own section headings already say what it is. A bot's
  /// pane: its views are few and stable, and words at the top read as a second
  /// tab row over a chat that already has one.
  switcher?: boolean;
  /// Which side of the chat column the pane stands on — the reader's pick in
  /// Settings › Appearance. The border and the drag strip face the chat.
  side?: PanelSide;
  children: React.ReactNode;
};

export type PanelSide = "left" | "right";

/// One tab's body, kept mounted while the other tab is showing. Same reasoning
/// as `open` above: switching tabs used to unmount the changes list, so coming
/// back re-ran every fetch and every Shiki pass. The wrapper repeats the
/// aside's flex column so bodies written as direct flex children keep working.
export function TabBody({ active, children }: { active: boolean; children: React.ReactNode }) {
  return (
    <div className={cn("min-h-0 flex-1 flex-col", active ? "flex" : "hidden")}>
      {children}
    </div>
  );
}

/// Mounts `children` the first time `when` holds and keeps them mounted after,
/// so a lazily imported view costs nothing at launch and still hides rather
/// than unmounts once it has been opened.
export function MountOnce({ when, children }: { when: boolean; children: React.ReactNode }) {
  const [seen, setSeen] = useState(when);
  if (when && !seen) setSeen(true);
  return seen || when ? <Suspense fallback={null}>{children}</Suspense> : null;
}

/// The panel's floor, and what the crew counts on it holding when it judges
/// whether there is room to stand beside the chat.
export const PANEL_MIN = 320;

/// The frame every right-hand inspector shares: one border, one row of tabs.
/// Bodies render inside it and own no chrome of their own, so adding a third
/// view is a tab and a component rather than another panel competing for the
/// same slot.
///
/// No close button: [PanelToggle] and ⌘E both close it, and a third affordance
/// for the same action inside the thing it dismisses is the one the eye has to
/// skip past on every read.
///
/// No titlebar spacer either, unlike the main column. This pane reaches the top
/// of the window and its tab row is what sits there; the traffic lights are on
/// the far side, so nothing needs clearing.
export default function RightPanel({
  open,
  tab,
  onTabChange,
  tabs = BASE_TABS,
  counts,
  refresh,
  cwd,
  actions,
  heading,
  switcher = false,
  widthKey,
  side = "right",
  children,
}: RightPanelProps) {
  // 32rem, the width this pane opened at before it could be dragged.
  const { style, handle } = useResizable({
    // ponytail: one key per session, never pruned; ~60 bytes each, sweep on
    // delete if localStorage ever gets tight.
    storageKey: widthKey ? `ade.rightPanelWidth.${widthKey}` : "ade.rightPanelWidth",
    initial: 512,
    min: PANEL_MIN,
    edge: side === "left" ? "right" : "left",
    label: "Resize the panel",
    // Dropped while closed, for the sidebar's reason: this pane hides rather
    // than unmounting, so it would go on holding width the sidebar could not
    // bid for while nothing of it is on screen.
    pane: open ? "panel" : undefined,
  });

  // Not for one view, which a switcher would only offer back to itself.
  const switches = switcher && tabs.length > 1;
  // No view names in the strip, and no Open in, which lives in the Files view
  // alone: each view's sections name themselves. With nothing else to hold —
  // a Refresh, on a doc or issue view — the strip goes too, or its empty band
  // pushes every view down.
  const quiet = !heading && (switcher || (tabs.length === 1 && tabs[0] === "tasks"));
  const bare = quiet && !refresh && !actions;
  // Wraps, as the sidebar's does: a tap has no direction, so a dead end at the
  // last view would just look broken.
  const step = (delta: -1 | 1) => {
    if (!switches) return;
    playSwipeTick();
    onTabChange(tabs[(tabs.indexOf(tab) + delta + tabs.length) % tabs.length]);
  };
  const asideRef = useRef<HTMLElement>(null);
  useSwipe(asideRef, step);

  return (
    <aside
      ref={asideRef}
      // The switcher's height, which a view's scroller pads its end by so the
      // last row can scroll clear of the dots floating over it.
      style={{ ...style, "--panel-foot": switches ? "30px" : "0px" } as CSSProperties}
      className={cn(
        // No border of its own: it sits in a card, whose ring is the edge.
        "relative shrink-0 flex-col bg-sidebar",
        // Conditional `flex` rather than `flex` plus `hidden`: both set
        // `display`, so stacking them leaves the winner to stylesheet order.
        open ? "flex" : "hidden",
      )}
    >
      {handle}
      {!bare && (
        <div
          // `overflow-hidden` for the reason the app header carries it: this
          // pane can be dragged narrow, and what runs out of room has to clip
          // at its own edge rather than draw over the transcript beside it.
          className="flex h-[34px] shrink-0 items-center gap-0.5 overflow-hidden px-2 pt-1.5"
          data-tauri-drag-region="deep"
        >
          {heading ? (
            // Padded to sit where a tab's label would, so the pane's first line
            // lands on the same baseline whichever frame it is wearing.
            <span className="px-2 py-1 text-ui font-medium">{heading}</span>
          ) : quiet ? null : (
            // A wrapping row clipped to one line, which sheds the keycaps when
            // they stop fitting and never a tab sooner — the CSS answer to a
            // question a resize observer would otherwise have to measure.
            //
            // Flex breaks a line between items, never through one, so the caps go
            // whole where `overflow-hidden` alone would leave half of one on
            // screen. `h-full` on **both** items is what holds the line open: a
            // line is only as tall as what is left on it, so caps carrying the
            // height alone took it with them when they wrapped and the second
            // line surfaced in the slack. `content-start` pins the first line to
            // the top, or two lines would centre and clip the tabs.
            <div className="flex h-full min-w-0 flex-wrap content-start items-center gap-0.5 overflow-hidden">
              {/* Their own scroll, so a row still too long after the caps have
                  gone gives way here rather than pushing Open and Refresh past
                  the edge: those are reached for by position, where a tab can
                  still be scrolled to. */}
              <div className="flex h-full min-w-0 items-center gap-0.5 overflow-x-auto">
                {tabs.map((value) => (
                  <TabButton
                    key={value}
                    active={tab === value}
                    onClick={() => onTabChange(value)}
                  >
                    {PANEL_LABELS[value]}
                    <TabCount n={counts?.[value]} />
                  </TabButton>
                ))}
              </div>

              {/* Beside the tabs rather than at the far end, and with no label:
                  next to the thing it acts on, the caps read as belonging to the
                  row without a word saying so. Drawn at all — rather than hidden
                  in a tooltip the way the rest of the app's shortcuts are —
                  because a chord for a row of two or three tabs is one nobody
                  goes looking for.

                  Last in the row and the only thing allowed to wrap: the hint is
                  the one element here that does nothing, so it is the one to give
                  up — but only when the row cannot afford it, never at a tab
                  count guessed in advance.

                  Three caps, not four: `[ ]` is one key with two ends rather than
                  two alternatives, so splitting it reads as a chord wanting
                  both. */}
              {/* `dark:` on the opacity, because holding a keycap back means
                  different things in the two modes. Opacity fades the group toward
                  the page, and a cap's fill is a veil running the page's opposite
                  way: in dark it moves from white toward black and the box softens,
                  which is what was wanted. In light it moves from black toward
                  white and the glyphs wash out while the box stays — a hint that is
                  somehow both faint and still the loudest thing in the row. So
                  light takes no opacity at all; the caps there are already quieter
                  than their dark twins, `--muted` being a black veil on a near-white
                  page rather than a white one on near-black. */}
              {/* Not for one tab, which the chord would step onto itself. */}
              {tabs.length > 1 && (
                <ShortcutKeys ids={["panel.tab.prev", "panel.tab.next"]} className="ml-1.5 h-full shrink-0 dark:opacity-50" />
              )}
            </div>
          )}

          <div className="ml-auto flex shrink-0 items-center gap-1">
            <PanelActions actions={actions} cwd={quiet ? undefined : cwd} refresh={refresh} />
          </div>
        </div>
      )}

      {children}

      {switches && <PanelSwitcher count={tabs.length} activeIndex={tabs.indexOf(tab)} onStep={step} />}
    </aside>
  );
}

/// The foot of a bot's pane: the sidebar project switcher's dot track, alone.
/// The heading names the view, so the dots carry no label of their own. The
/// whole band is one tap target that steps on and wraps, as the sidebar's
/// does; the chord and a swipe over the pane step it too.
function PanelSwitcher({
  count,
  activeIndex,
  onStep,
}: {
  count: number;
  activeIndex: number;
  onStep: (delta: -1 | 1) => void;
}) {
  return (
    <Tooltip delayDuration={400}>
      <TooltipTrigger asChild>
        <div
          role="button"
          tabIndex={0}
          aria-label="Next panel view"
          onClick={() => onStep(1)}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              onStep(1);
            }
          }}
          // Over the view rather than below it, so what scrolls under the dots
          // fades out instead of being cut off at a hard edge.
          className="absolute inset-x-0 bottom-0 z-10 flex h-(--panel-foot) cursor-pointer items-center justify-center bg-linear-to-t from-sidebar to-transparent select-none focus-visible:outline-none"
        >
          <DotTrack count={count} activeIndex={activeIndex} />
        </div>
      </TooltipTrigger>
      <TooltipContent side="top" className="flex items-center gap-1.5 px-1.5">
        <ShortcutKeys ids={["panel.tab.prev", "panel.tab.next"]} />
        {HAS_SWIPE && "or swipe the panel"}
      </TooltipContent>
    </Tooltip>
  );
}

function TabCount({ n }: { n: number | undefined }) {
  return n === undefined ? null : <span className="ml-1.5 text-muted-foreground tabular-nums">{n}</span>;
}

/// Re-reads what the pane shows. In the strip, or inside a view where the pane
/// has no strip, as in a bot's.
export function RefreshButton({ onRefresh, loading }: { onRefresh: () => void; loading: boolean }) {
  return (
    // A real tooltip rather than the `title` this used to carry: the chord has
    // to be shown somewhere, and the app puts shortcuts in tooltips everywhere
    // else.
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          className="text-muted-foreground/60 hover:text-muted-foreground"
          onClick={onRefresh}
          aria-label="Refresh"
        >
          <RefreshCw className={cn("size-3", loading && "animate-spin")} />
        </Button>
      </TooltipTrigger>
      <TooltipContent side="left">
        Refresh
        <ShortcutKeys ids={["panel.refresh"]} />
      </TooltipContent>
    </Tooltip>
  );
}

/// The buttons at the pane's far end — the reader's own action, Open, Refresh.
/// Shared by the pane's own strip and the titlebar, which draws them when the
/// pane has none.
export function PanelActions({
  actions,
  cwd,
  refresh,
  file,
  docStore,
}: Pick<RightPanelProps, "actions" | "cwd" | "refresh"> & {
  /// A file to open in place of `cwd`, through the file opener's own pick.
  file?: { path: string; line?: number };
  /// The docs store holding `file`'s draft, where it is markdown in Files.
  docStore?: string;
}) {
  return (
    <>
    {actions}

    {file && docStore && <DocControls store={docStore} path={file.path} />}

    {/* Gone entirely on Subagents, which has nothing to re-read. It
        reserved its width back when the keycaps sat to its right and
        would have slid on that one tab; with them anchored to the tabs
        there is nothing left to hold still, and an empty box on the far
        edge is a slot for a button the reader is not waiting for. */}
    {refresh && <RefreshButton {...refresh} />}

    {/* After Refresh, and outside the tab row's own logic: it acts on the
        session rather than on whatever tab is open. */}
    {file ? (
      <OpenInButton path={file.path} opener={FILE_OPENER} line={file.line} />
    ) : (
      cwd && <OpenInButton path={cwd} />
    )}
    </>
  );
}
