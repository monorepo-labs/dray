import { Reply, X } from "lucide-react";
import { createContext, useCallback, useContext, useLayoutEffect, useRef, type ReactNode } from "react";

import BotAvatar from "@/components/BotAvatar";
import QuestionGlyph from "@/components/chat/QuestionGlyph";
import { seededAvatar } from "@/lib/botAvatar";
import { restoreBoxes } from "@/lib/keepBoxes";
import { FIRE_OFFSET, GESTURE_GAP_MS, scrollsSideways, swipeOffset, swipeTracker } from "@/lib/swipeReply";
import { cn } from "@/lib/utils";
import type { ReplyRef } from "@/types/events";

/// How long a jumped-to message keeps its border before it fades.
const LIT_MS = 1000;

/// What a chat does with a reply: put it in its composer. `null` where nothing
/// can be sent, a settled chat.
export const ReplyContext = createContext<((reply: ReplyRef) => void) | null>(null);

/// Scrolls the chat to a message and borders it for a moment, for a sent
/// reply's quote. Provided by the chat, which knows its own scroller.
export const JumpContext = createContext<((eventId: string) => void) | null>(null);

/// The hover button beside a message's React: puts the message in the
/// composer's reply strip.
export function ReplyButton({ onClick, className }: { onClick: () => void; className?: string }) {
  return (
    <button
      type="button"
      aria-label="Reply"
      onClick={onClick}
      className={cn(
        "flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground opacity-0 transition-[opacity,color] outline-none group-hover/react:opacity-100 hover:bg-accent hover:text-foreground focus-visible:opacity-100 focus-visible:ring-3 focus-visible:ring-ring/50",
        className,
      )}
    >
      <Reply className="size-4" />
    </button>
  );
}

/// A task chat's message, which has no bubble: Reply rides out to its right
/// on hover, so the text never moves for it.
export function Replyable({ eventId, text, children }: { eventId: string; text: string; children: ReactNode }) {
  const reply = useContext(ReplyContext);
  const swipe = useSwipeReply(reply && (() => reply({ eventId, text })));
  const ring = useRef<HTMLDivElement>(null);
  // A turn's answer is drawn anew as its work folds and unfolds.
  useLayoutEffect(() => restoreBoxes(ring.current!.parentElement), []);
  return (
    <div ref={swipe.ref} className="group/react relative" data-event-id={eventId}>
      {swipe.icon}
      <div ref={ring} data-ring className="-mx-2 -my-1 rounded-lg px-2 py-1">
        {children}
      </div>
      {/* 36px out needs the pane 12px wider than the column (49.5rem). In a
          narrower one, a side panel open, it tucks into the 24px gutter: even
          hidden it is overflow, and drew a scrollbar over the composer (#2189). */}
      {reply && (
        <ReplyButton
          className="absolute top-0 -right-9 in-[[data-under~='49.5']]:-right-6"
          onClick={() => reply({ eventId, text })}
        />
      )}
    </div>
  );
}

/// Scrolls `root`'s copy of the message `eventId` into view through the chat's
/// own `scrollTo` and borders it for a moment. False where it is not drawn: above the loaded window, or inside a
/// task's folded work.
export function jumpToMessage(
  eventId: string,
  root: ParentNode | null | undefined,
  scrollTo: (node: HTMLElement) => void,
): boolean {
  const node = root?.querySelector<HTMLElement>(`[data-event-id="${CSS.escape(eventId)}"]`);
  if (!node) return false;
  scrollTo(node);
  const ring = node.matches("[data-ring]") ? node : (node.querySelector<HTMLElement>("[data-ring]") ?? node);
  ring.dataset.lit = "";
  window.setTimeout(() => delete ring.dataset.lit, LIT_MS);
  return true;
}

/// Who or what a reply points at, drawn small ahead of its text: the triangle
/// for a question, the task's face for a task, nothing for a message.
function Mark({ reply, className }: { reply: ReplyRef; className?: string }) {
  if (reply.questionId) return <QuestionGlyph className={cn("shrink-0 scale-[1.18]", className)} />;
  if (reply.taskId) {
    return (
      <BotAvatar seed={reply.taskId} avatar={seededAvatar(reply.taskId)} still className={cn("block shrink-0", className)} />
    );
  }
  return null;
}

/// The composer's strip while it replies: what to, and × to stop replying.
export function ReplyStrip({ reply, onCancel }: { reply: ReplyRef; onCancel: () => void }) {
  return (
    <div className="flex h-8 items-center gap-2 rounded-xl bg-muted/50 pr-1 pl-2 text-ui">
      <Reply className="size-3.5 shrink-0 text-muted-foreground" />
      <Mark reply={reply} className="size-5" />
      <span className={cn("min-w-0 truncate text-foreground/70", reply.need && "shrink-0 text-foreground/85")}>{reply.text}</span>
      {reply.need && <span className="min-w-0 flex-1 truncate text-muted-foreground">{reply.need}</span>}
      <button
        type="button"
        aria-label="Stop replying"
        onClick={onCancel}
        className="ml-auto flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
      >
        <X className="size-3" />
      </button>
    </div>
  );
}

/// The quote at the top of a sent reply's bubble. A click jumps to the
/// original where it is drawn.
export function ReplyQuote({ reply, onJump }: { reply: ReplyRef; onJump?: () => void }) {
  return (
    <button
      type="button"
      onClick={onJump}
      disabled={!onJump}
      className="mb-1.5 -mx-1 flex w-[calc(100%+0.5rem)] min-w-0 cursor-pointer items-center gap-1.5 rounded-lg bg-[color-mix(in_oklab,currentColor_10%,transparent)] px-2 py-1 text-left text-ui opacity-85 transition-colors enabled:hover:bg-[color-mix(in_oklab,currentColor_16%,transparent)] enabled:hover:opacity-100 disabled:cursor-default"
    >
      <Mark reply={reply} className="size-4" />
      <span className="min-w-0 flex-1 truncate">{reply.text}</span>
    </button>
  );
}

type SwipeTarget = {
  begin(clientY: number): void;
  move(travel: number): void;
  fire(): void;
  settle(): void;
};

const targets = new Map<Element, SwipeTarget>();
const tracker = swipeTracker<Element>({
  move: (el, travel) => targets.get(el)?.move(travel),
  fire: (el) => targets.get(el)?.fire(),
  settle: (el) => targets.get(el)?.settle(),
});
let listening = false;
let gap = 0;

/// The swipe target a gesture starting at `e` replies to, if any.
function ownerOf(e: WheelEvent): Element | null {
  const under = e.target instanceof Element ? e.target : null;
  const el = under?.closest("[data-swipe-reply]");
  const target = el && targets.get(el);
  if (!el || !target || scrollsSideways(under, el)) return null;
  target.begin(e.clientY);
  return el;
}

// Passive, one for the whole window: every message is a target, and a
// blocking wheel listener over the chat would hold every scroll on the main
// thread mid-stream. Nothing needs preventDefault: the webview's back/forward
// gesture is off (wry's default) and the chat never scrolls sideways.
function onWheel(e: WheelEvent) {
  if (e.ctrlKey) return;
  const scale = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? window.innerHeight : 1;
  // Natural scrolling, a Mac's default, sends fingers moving right as a
  // negative deltaX; WebKit says whether it is on.
  const natural = (e as WheelEvent & { webkitDirectionInvertedFromDevice?: boolean }).webkitDirectionInvertedFromDevice;
  const dx = (natural ? -e.deltaX : e.deltaX) * scale;
  tracker.wheel(e.timeStamp, dx, e.deltaY * scale, () => ownerOf(e));
  window.clearTimeout(gap);
  gap = window.setTimeout(() => tracker.end(), GESTURE_GAP_MS);
}

const SPRING = "320ms cubic-bezier(0.34, 1.4, 0.64, 1)";

/// A two-finger swipe right on the element `ref` lands on replies to it: the
/// element slides off a reply icon held at its rest edge, and past a distance
/// `onReply` runs and it springs back. Null turns it off. `icon` goes inside
/// the element, which must be positioned.
export function useSwipeReply(onReply: (() => void) | null) {
  const reply = useRef(onReply);
  reply.current = onReply;
  const icon = useRef<HTMLSpanElement>(null);
  const node = useRef<HTMLElement | null>(null);

  const ref = useCallback((el: HTMLElement | null) => {
    if (node.current) {
      targets.delete(node.current);
      delete node.current.dataset.swipeReply;
    }
    node.current = el;
    if (!el) return;
    if (!listening) {
      window.addEventListener("wheel", onWheel, { capture: true, passive: true });
      listening = true;
    }
    el.dataset.swipeReply = "";
    const paint = (x: number, glyph: string, opacity: number, spring: boolean) => {
      el.style.transition = spring ? `transform ${SPRING}` : "";
      el.style.transform = x ? `translateX(${x}px)` : "";
      const i = icon.current;
      if (!i) return;
      i.style.transition = spring ? `transform ${SPRING}, opacity 200ms` : "";
      // Held at the rest edge while the element moves off it.
      i.style.transform = `translate(${-x}px, -50%) ${glyph}`;
      i.style.opacity = String(opacity);
    };
    targets.set(el, {
      begin(clientY) {
        // Beside the fingers, which on a long message may be far from its middle.
        const box = el.getBoundingClientRect();
        const y = Math.min(Math.max(clientY - box.top, 14), box.height - 14);
        if (icon.current) icon.current.style.top = `${y}px`;
      },
      move(travel) {
        const x = swipeOffset(travel);
        const shown = Math.min(Math.max((x - 16) / (FIRE_OFFSET - 16), 0), 1);
        paint(x, `scale(${0.6 + 0.4 * shown})`, shown, false);
      },
      fire() {
        reply.current?.();
      },
      settle() {
        paint(0, "scale(0.6)", 0, true);
      },
    });
  }, []);

  return {
    ref: onReply ? ref : undefined,
    icon: onReply ? (
      <span
        ref={icon}
        aria-hidden
        className="pointer-events-none absolute top-1/2 left-0 z-10 flex size-7 -translate-y-1/2 items-center justify-center rounded-full bg-muted text-muted-foreground opacity-0"
      >
        <Reply className="size-4" />
      </span>
    ) : null,
  };
}
