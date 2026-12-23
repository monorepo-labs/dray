import { Fragment, memo, startTransition, useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";

import AssistantMessage from "@/components/chat/AssistantMessage";
import EventRow from "@/components/chat/EventRow";
import { Replyable } from "@/components/chat/Replies";
import MediaRow from "@/components/chat/MediaRow";
import SubagentRow from "@/components/chat/SubagentRow";
import ToolGroupRow from "@/components/chat/ToolGroupRow";
import UserMessage from "@/components/chat/UserMessage";
import { drawsSameItem, drawsSameTurn, GROUP_MIN, isQueuedPrompt, isToolGroup, rendersRow, segmentMedia, segmentWork, type RowMaps, type SubagentRun, type Turn, type TurnSegment, type WorkItem } from "@/lib/transcript";
import type { FileEdit, ToolResult } from "@/types/events";
import { cn } from "@/lib/utils";

type TurnBlockProps = {
  turn: Turn;
  subagentById: Map<string, SubagentRun>;
  resultByCallId: Map<string, ToolResult>;
  editsByCallId?: Map<string, FileEdit[]>;
  onOpenSubagent: (id: string) => void;
  /// Opens the session that relayed a prompt, for a `user_message` that carries
  /// a sender. Reaches both the turn's own prompt and any queued one inside it.
  onOpenSession: (sessionId: string) => void;
  /// Trails the turn's work inside this block's own stack. The thinking
  /// indicator and the streaming preview both go here rather than after the
  /// block, so they sit at the same gap the committed event will — placing them
  /// outside left them at the between-turn gap, and the content that replaced
  /// them jumped up by the difference.
  footer?: ReactNode;
};

/// How many rendered rows a turn must have before it collapses behind its
/// summary. Fewer than this and the collapse costs a click to reveal less than
/// the summary line it stood in for.
///
/// Separate from `GROUP_MIN` because they answer different questions — that one
/// is how many *calls* make a group, this is how many *rows* make a collapse —
/// but not independent of it: grouping runs first, so a group is already one row
/// by the time this counts. Keeping this at or above `GROUP_MIN` is what stops a
/// run too short to group from collapsing a turn on its own.
const COLLAPSE_MIN = 3;

// Tune either constant freely, but not past the other: this throws on load
// rather than letting the pairing silently reintroduce ungrouped repeats inside
// a collapsed turn.
if (GROUP_MIN > COLLAPSE_MIN) {
  throw new Error(
    `GROUP_MIN (${GROUP_MIN}) must not exceed COLLAPSE_MIN (${COLLAPSE_MIN}) — ` +
      "runs too short to group would still collapse a turn on their own.",
  );
}

function plural(n: number, word: string) {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}

/// The same vocabulary as the turn-level summary, per stretch. "step" is the
/// floor for a segment whose rows are all things the parts don't name
/// (reasoning, edits) — a summary line that says nothing offers nothing.
function segmentLabel(seg: Pick<TurnSegment, "toolCalls" | "messages" | "rows">) {
  const parts: string[] = [];
  if (seg.toolCalls) parts.push(plural(seg.toolCalls, "tool call"));
  if (seg.messages) parts.push(plural(seg.messages, "message"));
  return parts.join(" · ") || plural(seg.rows, "step");
}

/// One turn: the user's prompt, a collapsed summary of the work, and the final
/// answer. Expanding reveals the intermediate steps.
export default memo(function TurnBlock({
  turn,
  subagentById,
  resultByCallId,
  editsByCallId,
  onOpenSubagent,
  onOpenSession,
  footer,
}: TurnBlockProps) {
  // Per segment, not per turn: a stretch of work between queued prompts opens
  // and closes on its own, so peeking at one leaves the others collapsed. Keyed
  // by index, which is stable here — a running turn only ever appends to its
  // last segment or opens a new one after it. A turn without queued prompts is
  // one segment, so this is the old whole-turn toggle in that case.
  const [openSegments, setOpenSegments] = useState<Record<number, boolean>>({});

  const running = turn.completed === null;

  // `finalText` duplicates the turn's last `assistant_text`, so the collapsed
  // view renders it in that message's place rather than alongside it. A running
  // turn has no `finalText` yet, so its work stays visible instead.
  //
  // `rows` rather than `work.length` or the summary counts: a turn whose only
  // work *is* that final message has nothing left to reveal and would offer an
  // empty toggle. See `COLLAPSE_MIN` for why the threshold is what it is.
  const collapsible = !running && turn.rows >= COLLAPSE_MIN;

  // A running turn is cut the same way, so the stretches before a queued prompt
  // already sit in the shape they will finish in and only the stretch being
  // worked on is live.
  let segments = collapsible || running ? segmentWork(turn, running ? resultByCallId : undefined) : [];
  // Too short to fold, a turn watched live keeps the rows it ran in: drawn flat
  // they would all mount again, shutting whatever the reader had opened.
  const [ranHere] = useState(running);
  const settled = ranHere && !running && !collapsible && !turn.work.some((i) => !isToolGroup(i) && isQueuedPrompt(i));
  if (settled) segments = segmentWork(turn);
  // The last message lives in the last segment, so opening that segment is what
  // puts it on screen twice if `finalText` keeps rendering.
  const lastOpen = collapsible && !!openSegments[segments.length - 1];

  const renderItem = (item: WorkItem) => (
    <WorkRow
      key={rowKey(item)}
      item={item}
      subagentById={subagentById}
      resultByCallId={resultByCallId}
      editsByCallId={editsByCallId}
      onOpenSubagent={onOpenSubagent}
      onOpenSession={onOpenSession}
    />
  );

  // Cards sit outside the folds but keep their place against queued prompts:
  // each draws ahead of the first prompt typed after it. Consumed in render
  // order, which is log order.
  let nextCard = 0;
  const cardsBefore = (seq: number) => {
    const out: ReactNode[] = [];
    for (; nextCard < turn.cards.length && turn.cards[nextCard].seq < seq; nextCard++) {
      const card = turn.cards[nextCard];
      out.push(<EventRow key={card.id} event={card} resultByCallId={resultByCallId} />);
    }
    return out;
  };

  return (
    <div className="flex flex-col gap-3">
      {/* A bot's kickoff is Dray's own prompt: its chat opens on the reply. */}
      {turn.prompt && !isKickoff(turn) && <UserMessage {...userProps(turn)} onOpenSession={onOpenSession} />}

      {/* The work is cut at each queued prompt and each stretch collapses
          behind its own summary line — hiding the rows between the prompts
          would bunch them all together at the end, and *when* the reader said
          something is part of what they said. */}
      {segments.length === 0
        ? turn.work.map((item) =>
            !isToolGroup(item) && isQueuedPrompt(item) ? (
              <Fragment key={item.id}>
                {cardsBefore(item.seq)}
                {renderItem(item)}
              </Fragment>
            ) : (
              renderItem(item)
            ),
          )
        : segments.map((seg, i) => {
            const open = !!openSegments[i];
            const toggle = () => setOpenSegments((prev) => ({ ...prev, [i]: !prev[i] }));
            // Same index as the finished turn's last segment, so a fold the
            // reader opened mid-turn is still open when the turn lands.
            if ((running || settled) && i === segments.length - 1) {
              return (
                <LiveWork key={i} items={seg.items} open={open} onToggle={toggle} renderItem={renderItem} />
              );
            }
            // Open, every row draws its own pictures; closed, they would be
            // behind the click, so they are lifted out under the summary.
            const media = open || seg.running ? null : segmentMedia(seg.items, turn.finalText, resultByCallId);
            return (
              <Fragment key={i}>
                {seg.rows > 0 && !seg.running && <SummaryToggle label={segmentLabel(seg)} open={open} onToggle={toggle} />}
                {media && media.length > 0 && <MediaRow media={media} />}
                {(open || seg.running) && seg.items.map(renderItem)}
                {seg.prompt && cardsBefore(seg.prompt.seq)}
                {seg.prompt && renderItem(seg.prompt)}
              </Fragment>
            );
          })}

      {/* Collapsed, this stands in for the turn's last message; with the last
          segment open, that message already rendered above, so it would be a
          duplicate. */}
      {cardsBefore(Infinity)}

      {!lastOpen && collapsible && turn.finalText && (
        <FinalText turn={turn} text={turn.finalText} />
      )}

      {footer}

      {turn.completed && (
        <EventRow
          event={turn.completed}
          resultByCallId={resultByCallId}
          editsByCallId={editsByCallId}
        />
      )}
    </div>
  );
}, drawsTheSame);

type WorkRowProps = RowMaps & Pick<TurnBlockProps, "onOpenSubagent" | "onOpenSession"> & { item: WorkItem };

/// One work item, shared by the expanded walk and a segment's queued prompt so
/// the two views cannot drift on how a row draws. Memoized, or a running turn
/// redraws every row it has on every event, the folded ones included.
const WorkRow = memo(
  function WorkRow({ item, subagentById, resultByCallId, editsByCallId, onOpenSubagent, onOpenSession }: WorkRowProps) {
    if (isToolGroup(item)) {
      return <ToolGroupRow group={item} resultByCallId={resultByCallId} editsByCallId={editsByCallId} />;
    }

    const run = item.payload.type === "tool_call_started" ? subagentById.get(item.payload.callId) : undefined;

    // An `inline` run draws its spawning tool row, which for a harness that
    // reports nothing about the child is the whole run — see `SubagentRun`.
    return run && !run.inline ? (
      <SubagentRow run={run} onOpen={onOpenSubagent} />
    ) : (
      <EventRow event={item} resultByCallId={resultByCallId} editsByCallId={editsByCallId} onOpenSession={onOpenSession} />
    );
  },
  (a, b) =>
    a.onOpenSubagent === b.onOpenSubagent &&
    a.onOpenSession === b.onOpenSession &&
    drawsSameItem(a.item, b.item, a, b),
);

/// A folded turn's last message, which a reply can quote and jump back to: it
/// carries the id of the message it repeats.
function FinalText({ turn, text }: { turn: Turn; text: string }) {
  const last = [...turn.work]
    .reverse()
    .find((item) => !isToolGroup(item) && item.payload.type === "assistant_text" && !item.subagent);
  if (!last || isToolGroup(last)) return <AssistantMessage text={text} />;
  return (
    <Replyable eventId={last.id} text={text}>
      <AssistantMessage text={text} />
    </Replyable>
  );
}

function SummaryToggle({
  label,
  open,
  onToggle,
}: {
  label: string;
  open: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onToggle}
      className="group/turn flex items-center gap-2 text-left text-chat text-muted-foreground"
    >
      <span className="tabular-nums">{label}</span>
      <ChevronRight
        className={cn(
          "size-3 shrink-0 transition-all",
          open ? "rotate-90 opacity-100" : "opacity-0 group-hover/turn:opacity-100",
        )}
      />
    </button>
  );
}

/// How many of a running turn's newest rows stay on screen. Older ones fold
/// behind the summary line the finished turn draws, so a long turn stops
/// growing down the screen and lands already in its finished shape.
const LIVE_ROWS = 5;

/// How long a row stays laid out after leaving the window. The slide takes
/// 300ms, and one row after another restarts it, so this is well past any row
/// still on its way out.
const PARK_AFTER_MS = 2000;

/// How many parked rows are kept ready behind the fold, so it opens at once.
/// Not all of them: WebKit restyles every row each time one comes or goes
/// beside them, which froze the window on a turn of a thousand calls. They are
/// mounted a few at a time, so opening a chat does not wait on them.
const READY_ROWS = 200;
const READY_STEP = 6;
const READY_EVERY_MS = 80;

/// How many rows an opening fold draws under its summary at once, then at the
/// least each time after: all of a long turn's would hold the window still.
const FILL_ROWS = 40;

const rowKey = (item: WorkItem) => (isToolGroup(item) ? item.key : item.id);

/// Whether a row would lose something by leaving layout: a scroll position, or
/// an opened diff, which holds one of its own.
function holdsScroll(row: Element): boolean {
  return [...row.querySelectorAll("*")].some((el) => el.shadowRoot || el.scrollTop || el.scrollLeft);
}

type LiveView = {
  offset: number;
  /// Unset until the first measure, before anything has painted.
  height?: number;
  /// The rows above `next` are parked: out of layout, or the browser lays out
  /// and paints every clipped row again for each new one, with the rest moved
  /// down by `top`, the height they had. By key, since rows joining a group and
  /// older ones read in above move every index. `next` is the first row where
  /// nothing is parked.
  parked: { next?: string; top: number };
};

/// The stretch of a running turn being worked on. Until it holds more than
/// `LIVE_ROWS` rows it draws them as they come. Past that the window over them
/// slides rather than snapping, so a row leaving it scrolls up under the
/// summary line and fades out. Rows vary in height, so the window is measured:
/// its top is the oldest row still shown, its height everything below that.
///
/// Rows long past the window are parked, and so are those already past it when
/// they arrive: the turn opened mid-run, or older rows read in above. Only the
/// newest `READY_ROWS` of them stay mounted, and any the reader clicked in, or
/// what they opened would be shut. Nothing on screen moves for any of it.
function LiveWork({
  items,
  open,
  onToggle,
  renderItem,
}: {
  items: WorkItem[];
  open: boolean;
  onToggle: () => void;
  renderItem: (item: WorkItem) => ReactNode;
}) {
  const innerRef = useRef<HTMLDivElement>(null);
  const rows = items.filter(rendersRow);
  const keys = rows.map(rowKey);
  const hidden = rows.slice(0, Math.max(0, rows.length - LIVE_ROWS));
  const [view, setView] = useState<LiveView>(() => ({ offset: 0, parked: { next: keys[hidden.length], top: 0 } }));
  const [touched] = useState(() => new Set<string>());

  const windowed = !open && hidden.length > 0;
  const next = keys.findIndex((key) => key === view.parked.next);
  // Short of the row held, or that row gone: rows joined a group, and one
  // parked is back in the window.
  const regrouped = windowed && (next < 0 || next > hidden.length);

  const [ready, setReady] = useState(hidden.length ? 0 : READY_ROWS);
  // Open, the rows kept ready follow on from a gap still being filled. Its far
  // edge is held by key: rows landing below must not move it. Set by the click
  // and never while rendering: a fill still waiting there has React undo the
  // reset and ask for it again until it gives up.
  const [fill, setFill] = useState<{ rows: number; to?: string } | null>(null);
  const toggle = () => {
    setFill(open ? null : { rows: FILL_ROWS, to: keys[Math.max(0, hidden.length - ready)] });
    onToggle();
  };
  const filled = fill?.rows ?? 0;
  const edge = open && fill ? keys.findIndex((key) => key === fill.to) : 0;
  const tail = edge > filled ? edge : 0;
  const gap = tail > 0;
  useEffect(() => {
    if (!gap) return;
    const timer = setTimeout(() =>
      startTransition(() => setFill((f) => f && { ...f, rows: f.rows + Math.max(FILL_ROWS, f.rows >> 2) })),
    );
    return () => clearTimeout(timer);
  }, [gap, filled]);

  const parked = !windowed ? tail : regrouped ? hidden.length : next;
  const filling = windowed && ready < Math.min(parked, READY_ROWS);
  useEffect(() => {
    if (!filling) return;
    const timer = setTimeout(
      () => startTransition(() => setReady((n) => (n + READY_STEP < drawn.current.parked ? n + READY_STEP : READY_ROWS))),
      READY_EVERY_MS,
    );
    return () => clearTimeout(timer);
  }, [filling, ready]);

  const drawn = useRef({ windowed, regrouped, parked, keys, filled, top: 0 });
  // How many rows were out of the window, and since when.
  const left = useRef<{ at: number; count: number }[]>([]);
  // Where the newest rows last sat, which a regrouping has to keep them at.
  const sat = useRef(new Map<string, number>());
  // The first row past the gap, and where it sat as of the last fill.
  const seam = useRef<{ key: string; at: number; filled: number } | null>(null);

  const measure = useCallback(() => {
    const inner = innerRef.current;
    if (!inner) return;
    const { windowed, regrouped, parked, keys, filled } = drawn.current;
    const count = Math.max(0, keys.length - LIVE_ROWS);
    // Off the end, since the parked rows kept mounted sit ahead of the rest.
    const rowAt = (i: number) => inner.children[inner.children.length - keys.length + i];
    // Off its rect and not `offsetTop`, which rounds: half a pixel lost here
    // shifts every row still on screen.
    const box = inner.getBoundingClientRect();
    const inFlow = (i: number) => rowAt(i).getBoundingClientRect().top - box.top;

    let above = windowed ? drawn.current.top : 0;
    if (regrouped && box.height > 0) {
      const i = keys.findIndex((key, i) => i >= parked && sat.current.has(key));
      if (i >= 0) above = sat.current.get(keys[i])! - inFlow(i);
    }
    const offset = keys.length ? Math.round(above + inFlow(count)) : 0;
    const height = Math.round(above + box.height) - offset;

    const now = performance.now();
    // Nothing slides out of a window only now going up, so none of it waits.
    if (!windowed) left.current = [{ at: -Infinity, count }];
    else if (left.current[left.current.length - 1]?.count !== count) left.current.push({ at: now, count });
    while (left.current.length > 1 && left.current[1].at <= now - PARK_AFTER_MS) left.current.shift();

    let to = parked;
    sat.current.clear();
    // In a pane that is hidden nothing has a height or a scroll to read.
    if (windowed && box.height > 0) {
      const gone = left.current[0].at <= now - PARK_AFTER_MS ? Math.min(left.current[0].count, count) : 0;
      while (to < gone && !holdsScroll(rowAt(to))) to++;
      for (let i = Math.max(parked, count - LIVE_ROWS); i < keys.length; i++) sat.current.set(keys[i], above + inFlow(i));
    }
    const top = to > parked || (!windowed && to > 0) ? above + inFlow(to) : above;
    const last = seam.current;
    seam.current = !windowed && parked > 0 ? { key: keys[parked], at: inFlow(parked), filled } : null;
    // Rows filled in above a reader who is past the gap must not move the view.
    // After every read above, since it moves what they are read off.
    if (!windowed && last && last.filled !== filled) {
      const i = keys.indexOf(last.key);
      const scroller = inner.closest(".overflow-y-auto");
      const grown = i >= parked ? inFlow(i) - last.at : 0;
      if (scroller && box.top + last.at < scroller.getBoundingClientRect().top) scroller.scrollTop += grown;
    }

    setView((v) =>
      v.offset === offset && v.height === height && v.parked.next === keys[to] && v.parked.top === top
        ? v
        : { offset, height, parked: { next: keys[to], top } },
    );
  }, []);

  useLayoutEffect(() => {
    drawn.current = { windowed, regrouped, parked, keys, filled, top: view.parked.top };
    measure();
  });
  // A window going up on a mount or a closing fold has no earlier position to
  // slide from. With the transition on, measuring's forced style pass makes it
  // animate from the top, replaying every row each time a session opens.
  const slides = useRef(false);
  useLayoutEffect(() => {
    slides.current = !open;
  });
  // A row growing on its own — expanded, or a message wrapping as the pane
  // narrows — moves the window too, and no render of this one says so.
  useEffect(() => {
    const observer = new ResizeObserver(measure);
    if (innerRef.current) observer.observe(innerRef.current);
    return () => observer.disconnect();
  }, [measure]);

  let toolCalls = 0;
  let messages = 0;
  for (const item of hidden) {
    if (isToolGroup(item)) toolCalls += item.calls.length;
    else if (item.payload.type === "tool_call_started") toolCalls += 1;
    else if (item.payload.type === "assistant_text") messages += 1;
  }

  return (
    <>
      {hidden.length > 0 && (
        <SummaryToggle
          label={segmentLabel({ toolCalls, messages, rows: hidden.length })}
          open={open}
          onToggle={toggle}
        />
      )}
      {/* Clipped only while a window is up: a row's own overflow — a table's
          copy menu hangs below its box — must reach past the edge otherwise.
          The fade is the design: the oldest row shown is the next to leave. */}
      <div
        className={cn(
          "transition-[height] duration-300 ease-out",
          windowed && "overflow-hidden [mask-image:linear-gradient(to_bottom,transparent,black_3rem)]",
        )}
        style={windowed ? { height: view.height } : undefined}
      >
        <div
          ref={innerRef}
          // The slide runs only while windowed: opening the fold drops the clip
          // at once, and rows still sliding back down would spill over the
          // summary above for the length of it.
          className={cn("relative flex flex-col gap-3", windowed && slides.current && "transition-transform duration-300 ease-out")}
          style={windowed ? { top: view.parked.top, transform: `translateY(${-view.offset}px)` } : undefined}
        >
          {rows.map(
            (item, i) =>
              (i >= parked - (windowed ? ready : 0) || (open && i < filled) || touched.has(keys[i])) && (
                // A row above the window is clipped, not gone: `inert` keeps focus
                // out of it, or tabbing in would scroll this box under the transform.
                <div
                  key={keys[i]}
                  inert={windowed && i < hidden.length}
                  hidden={windowed && i < parked}
                  onClickCapture={() => touched.add(keys[i])}
                >
                  {renderItem(item)}
                </div>
              ),
          )}
        </div>
      </div>
    </>
  );
}

/// Whether a turn would draw what it drew last time — its callbacks and footer
/// by identity, its data by [`drawsSameTurn`].
function drawsTheSame(a: TurnBlockProps, b: TurnBlockProps): boolean {
  return (
    a.footer === b.footer &&
    a.onOpenSubagent === b.onOpenSubagent &&
    a.onOpenSession === b.onOpenSession &&
    drawsSameTurn(a, b)
  );
}

function isKickoff(turn: Turn): boolean {
  const payload = turn.prompt?.payload;
  return payload?.type === "user_message" && !!payload.kickoff;
}

/// `prompt` is always a `user_message` here — the grouping only opens a turn on
/// one — but the payload union has to be narrowed for the props to typecheck.
function userProps(turn: Turn) {
  const payload = turn.prompt?.payload;
  return payload?.type === "user_message"
    ? {
        eventId: turn.prompt?.id,
        text: payload.text,
        images: payload.images,
        issues: payload.issues,
        from: payload.from,
        cwd: payload.cwd,
        replyTo: payload.replyTo,
      }
    : { text: "" };
}
