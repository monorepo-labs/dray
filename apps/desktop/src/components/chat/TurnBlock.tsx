import { Fragment, memo, startTransition, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";

import AssistantMessage from "@/components/chat/AssistantMessage";
import EventRow from "@/components/chat/EventRow";
import { Replyable } from "@/components/chat/Replies";
import MediaRow from "@/components/chat/MediaRow";
import SubagentRow from "@/components/chat/SubagentRow";
import ToolGroupRow from "@/components/chat/ToolGroupRow";
import UserMessage from "@/components/chat/UserMessage";
import { WORK_ROW } from "@/lib/heldPlace";
import { cutChunks, heldRow, newCut, type Chunk } from "@/lib/liveChunks";
import { PictureRootContext } from "@/lib/pictureRoot";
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
  // they would all mount again, shutting whatever the reader had opened. One
  // stopped with nothing drawn has none, and an empty stack still takes a gap.
  const [ranHere] = useState(running);
  const settled = ranHere && !running && turn.rows > 0 && !collapsible && !turn.work.some((i) => !isToolGroup(i) && isQueuedPrompt(i));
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

      {/* Always here, so what it holds coming and going never leaves the fold
          last: WebKit restyles an element whole when it becomes or stops being
          the last child, and an open fold is a long turn's every row. */}
      <div className="contents">{footer}</div>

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

/// How long a slide runs: `duration-300` below.
const SLIDE_MS = 300;

/// How many parked chunks are kept ready behind the fold, so it opens at once,
/// and how often one more is mounted, or opening a chat would wait on them. Not
/// all of them: WebKit walks the whole document after every change to it, the
/// parked rows included.
const READY_CHUNKS = 6;
const WARM_EVERY_MS = 60;

/// How many chunks an opening fold draws at once under its summary, then at
/// the least each time while any of the rest are not mounted yet.
const FILL_CHUNKS = 2;

const rowKey = (item: WorkItem) => (isToolGroup(item) ? item.key : item.id);

/// Whether a row would lose something by leaving layout: a scroll position, or
/// an opened diff, which holds one of its own.
function holdsScroll(row: Element): boolean {
  return [...row.querySelectorAll("*")].some((el) => el.shadowRoot || el.scrollTop || el.scrollLeft);
}

const NONE: ReadonlySet<number> = new Set();

/// The row `back` from the end, since a parked chunk may not be mounted.
function rowOf(inner: Element, back: number): Element {
  let chunk = inner.lastElementChild!;
  for (; back > chunk.childElementCount; chunk = chunk.previousElementSibling!) back -= chunk.childElementCount;
  return chunk.children[chunk.childElementCount - back];
}

type LiveView = {
  offset: number;
  /// Whether the window moves to this over time, which it does for a row
  /// arriving and nothing else.
  eases?: boolean;
  /// Unset until the first measure, before anything has painted.
  height?: number;
  /// The newest row then.
  last?: string;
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
/// Only a row arriving moves it: one above the window changing height, as a
/// screenshot does once its size is known, is taken up in `top`, or the rows on
/// screen would drop back by that much and roll down again.
///
/// Rows long past the window are parked, and so are those already past it when
/// they arrive: the turn opened mid-run, or older rows read in above. Only the
/// newest `READY_CHUNKS` of them are mounted, and any the reader has had open:
/// clicked in, they would shut, and taking a long fold's rows out as it closed
/// froze the window. Nothing on screen moves for any of it.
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
  const chat = useContext(PictureRootContext);
  const boxRef = useRef<HTMLDivElement>(null);
  const innerRef = useRef<HTMLDivElement>(null);
  const rows = items.filter(rendersRow);
  const keys = rows.map(rowKey);
  const hidden = rows.slice(0, Math.max(0, rows.length - LIVE_ROWS));
  const [view, setView] = useState<LiveView>(() => ({ offset: 0, parked: { next: keys[hidden.length], top: 0 } }));
  const [cut] = useState(newCut);
  const chunks = cutChunks(cut, keys, hidden.length);

  const windowed = !open && hidden.length > 0;
  const next = keys.findIndex((key) => key === view.parked.next);
  // Short of the row held, or that row gone: rows joined a group, and one
  // parked is back in the window.
  const regrouped = windowed && (next < 0 || next > hidden.length);

  const [mounted] = useState(() => new Set<number>());
  const [kept] = useState(() => new Set<number>());
  // Chunks an open fold has yet to draw, in order. Set by the click and never
  // while rendering: a fill still waiting there has React undo the reset and
  // ask for it again until it gives up.
  const [veiled, setVeiled] = useState(NONE);
  const toggle = () => {
    if (open) {
      setVeiled(NONE);
      park();
    } else {
      const above = chunks.filter((c) => c.to <= hidden.length).map((c) => c.id);
      const near = above.length - READY_CHUNKS;
      setVeiled(new Set(above.filter((id, i) => i >= FILL_CHUNKS && (i < near || !mounted.has(id)))));
    }
    onToggle();
  };
  let tail = 0;
  if (open) for (const c of chunks) if (veiled.has(c.id)) tail = c.to;
  const gap = tail > 0;
  useEffect(() => {
    if (!gap) return;
    let timer = 0;
    // Past the next paint, or what is drawn already waits on this too.
    const frame = requestAnimationFrame(() => {
      timer = window.setTimeout(() => {
        // Those already mounted only have to be shown, which costs least at once.
        if ([...veiled].every((id) => mounted.has(id))) setVeiled(NONE);
        else startTransition(() => setVeiled(new Set([...veiled].slice(Math.max(FILL_CHUNKS, kept.size >> 2)))));
      });
    });
    return () => {
      cancelAnimationFrame(frame);
      clearTimeout(timer);
    };
  }, [gap, veiled, mounted, kept]);

  const parked = !windowed ? tail : regrouped ? hidden.length : next;
  const isPast = (c: Chunk) => (windowed ? c.to <= parked : veiled.has(c.id));
  const ready = chunks.filter(isPast).slice(-READY_CHUNKS);
  const [warm, setWarm] = useState<number>();
  let cold: number | undefined;
  if (windowed) for (const c of ready) if (c.id !== warm && !mounted.has(c.id)) cold = c.id;
  const isDrawn = (c: Chunk) =>
    !isPast(c) || c.id === warm || (mounted.has(c.id) && (open || kept.has(c.id) || ready.includes(c)));
  useEffect(() => {
    if (cold === undefined) return;
    const timer = setTimeout(() => startTransition(() => setWarm(cold)), WARM_EVERY_MS);
    return () => clearTimeout(timer);
  }, [cold]);

  const newest = rows[rows.length - 1];
  const said = !!newest && !isToolGroup(newest) && newest.payload.type === "assistant_text";
  const drawn = useRef({ windowed, parked, keys, veiled, said, top: 0 });
  // How many rows were out of the window, and since when.
  const left = useRef<{ at: number; count: number }[]>([]);
  // Where the newest rows last sat, and the window's top among them: rows on
  // screen stay there through a regrouping or a change of height above them.
  const sat = useRef(new Map<string, number>());
  const satTop = useRef(0);
  // The newest row as last measured, and when it arrived: never, for one there
  // as the chat was opened or shown.
  const arrival = useRef<{ key?: string; at: number }>({ at: -Infinity });
  // The first row past the gap, and where it sat as of the last fill.
  const seam = useRef<{ key: string; at: number; veiled: ReadonlySet<number> } | null>(null);

  const measure = useCallback(() => {
    const inner = innerRef.current;
    // In a pane that is hidden nothing has a height or a scroll to read. What
    // lands meanwhile is there when the pane is shown, not arriving then.
    if (!inner?.getClientRects().length) {
      arrival.current = { at: -Infinity };
      return;
    }
    const { windowed, parked, keys, veiled, said } = drawn.current;
    const count = Math.max(0, keys.length - LIVE_ROWS);
    const rowAt = (i: number) => rowOf(inner, keys.length - i);
    // Off its rect and not `offsetTop`, which rounds: half a pixel lost here
    // shifts every row still on screen.
    const box = inner.getBoundingClientRect();
    const inFlow = (i: number) => rowAt(i).getBoundingClientRect().top - box.top;

    let above = windowed ? drawn.current.top : 0;
    const at = windowed ? heldRow(keys, parked, sat.current, satTop.current) : -1;
    if (at >= 0) {
      const held = sat.current.get(keys[at])! - inFlow(at);
      // Rounding alone would never settle.
      if (Math.abs(held - above) > 0.01) above = held;
    }
    const offset = keys.length ? Math.round(above + inFlow(count)) : 0;
    const height = Math.round(above + box.height) - offset;

    const now = performance.now();
    const last = keys[keys.length - 1];
    if (arrival.current.key !== last) {
      arrival.current = { key: last, at: arrival.current.key ? now : -Infinity };
      const away = !!chat?.canShift();
      const past = away && !!chat?.past();
      if (windowed && arrival.current.at === now && (said || past)) {
        // The row was on screen already, being written. Cut to the window's old
        // height it goes, and the chat ends above whoever was reading it.
        const outer = boxRef.current!;
        const reach = inner.getBoundingClientRect().bottom - outer.getBoundingClientRect().top;
        outer.style.transition = "none";
        outer.style.height = `${reach}px`;
        outer.getBoundingClientRect();
        outer.style.transition = "";
        // Sliding, the window would carry a reader who is in it or below it.
        // One at the end of a long reply is below it too, and sees no slide.
        if (chat && (away ? past : reach > chat.scroller()!.clientHeight)) arrival.current.at = -Infinity;
      }
    }
    const eases = now - arrival.current.at < SLIDE_MS;
    // Nothing slides out of a window only now going up, so none of it waits.
    if (!windowed) left.current = [{ at: -Infinity, count }];
    else if (left.current[left.current.length - 1]?.count !== count) left.current.push({ at: now, count });
    while (left.current.length > 1 && left.current[1].at <= now - PARK_AFTER_MS) left.current.shift();

    let to = parked;
    sat.current.clear();
    if (windowed) {
      const gone = left.current[0].at <= now - PARK_AFTER_MS ? Math.min(left.current[0].count, count) : 0;
      while (to < gone && !holdsScroll(rowAt(to))) to++;
      for (let i = Math.max(parked, count - LIVE_ROWS); i < keys.length; i++) sat.current.set(keys[i], above + inFlow(i));
      satTop.current = offset;
    }
    const top = to > parked || (!windowed && to > 0) ? above + inFlow(to) : above;
    const edge = seam.current;
    seam.current = !windowed && parked > 0 ? { key: keys[parked], at: inFlow(parked), veiled } : null;
    // Rows filled in above a reader who is past the gap must not move the view.
    // After every read above, since it moves what they are read off.
    if (!windowed && edge && edge.veiled !== veiled) {
      const i = keys.indexOf(edge.key);
      const scroller = inner.closest(".overflow-y-auto");
      const grown = i >= parked ? inFlow(i) - edge.at : 0;
      if (scroller && box.top + edge.at < scroller.getBoundingClientRect().top) scroller.scrollTop += grown;
    }

    setView((v) =>
      v.offset === offset && v.height === height && v.last === last && v.parked.next === keys[to] && v.parked.top === top
        ? v
        : { offset, height, last, eases, parked: { next: keys[to], top } },
    );
  }, []);

  // Closing parks the rows in the same change that puts the window up: WebKit
  // restyles every row both when it is clipped and when it is parked.
  const park = () => {
    const inner = innerRef.current;
    if (!inner || !inner.getClientRects().length) return;
    let to = tail;
    while (to < hidden.length && !holdsScroll(rowOf(inner, keys.length - to))) to++;
    const top = rowOf(inner, keys.length - to).getBoundingClientRect().top - inner.getBoundingClientRect().top;
    setView((v) => ({ ...v, parked: { next: keys[to], top } }));
  };

  useLayoutEffect(() => {
    drawn.current = { windowed, parked, keys, veiled, said, top: view.parked.top };
    for (const c of chunks) {
      if (isDrawn(c)) mounted.add(c.id);
      else mounted.delete(c.id);
      if (open && !isPast(c)) kept.add(c.id);
    }
    // React writes only what it knows changed, and `measure` writes here too.
    const box = boxRef.current!;
    if (windowed && view.height !== undefined) {
      // A reply landing is let out whole before anything is measured: cut to the
      // old height even for one read, the chat is short and the scroll with it.
      const lands = said && view.last !== keys[keys.length - 1];
      box.style.transition = lands ? "none" : "";
      box.style.height = lands ? "auto" : `${view.height}px`;
    }
    measure();
    if (box.style.height === "auto") box.style.height = `${view.height}px`;
    box.style.transition = "";
    chat?.hold();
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
          The fade is the design: the oldest row shown is the next to leave.
          Hidden while empty, or it takes a gap the finished turn has not got. */}
      <div
        ref={boxRef}
        hidden={rows.length === 0}
        className={cn(
          view.eases && "transition-[height] duration-300 ease-out",
          windowed && "overflow-hidden [mask-image:linear-gradient(to_bottom,transparent,black_3rem)]",
        )}
        style={windowed ? { height: view.height } : undefined}
      >
        <div
          ref={innerRef}
          // The slide runs only while windowed: opening the fold drops the clip
          // at once, and rows still sliding back down would spill over the
          // summary above for the length of it.
          className={cn("relative flex flex-col gap-3", windowed && slides.current && view.eases && "transition-transform duration-300 ease-out")}
          style={windowed ? { top: view.parked.top, transform: `translateY(${-view.offset}px)` } : undefined}
        >
          {chunks.filter(isDrawn).map((c) => (
            <LiveChunk
              key={c.id}
              items={rows.slice(c.from, c.to)}
              past={isPast(c)}
              above={windowed ? hidden.length - c.from : 0}
              parked={windowed ? parked - c.from : 0}
              onTouch={() => kept.add(c.id)}
              renderItem={renderItem}
            />
          ))}
        </div>
      </div>
    </>
  );
}

type LiveChunkProps = {
  items: WorkItem[];
  /// Out of layout whole.
  past: boolean;
  /// How many of its rows are above the window, and how many of those parked.
  above: number;
  parked: number;
  onTouch: () => void;
  renderItem: (item: WorkItem) => ReactNode;
};

/// Rows that leave and come back together. Not drawn again while out of layout:
/// coming back brings them up to date.
const LiveChunk = memo(
  function LiveChunk({ items, past, above, parked, onTouch, renderItem }: LiveChunkProps) {
    return (
      <div className="flex flex-col gap-3" hidden={past} onClickCapture={onTouch}>
        {items.map((item, i) => (
          // A row above the window is clipped, not gone: `inert` keeps focus
          // out of it, or tabbing in would scroll this box under the transform.
          <div key={rowKey(item)} {...{ [WORK_ROW]: "" }} inert={!past && i < above} hidden={!past && i < parked}>
            {renderItem(item)}
          </div>
        ))}
      </div>
    );
  },
  (a, b) => a.past && b.past,
);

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
