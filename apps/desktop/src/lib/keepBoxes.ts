import { PREVIEW } from "@/lib/keepSelection";

/// The parts of a message that scroll on their own: code, and a wide table.
const BOXES = '[data-streamdown="code-block-body"], .md-table-scroll';

/// Where a reader left one: its place among its message's, and which message,
/// by its event id, or by its element while it is still being written.
type Left = { sessionId: string; message: string | Element; nth: number; top: number; left: number };

const boxes = new Map<Element, Left>();

/// Notes a box the reader scrolled.
export function noteBox(sessionId: string, box: EventTarget) {
  if (!(box instanceof HTMLElement) || !box.matches(BOXES)) return;
  const message = box.closest<HTMLElement>(`[${PREVIEW}], [data-event-id]`);
  if (!message) return;
  let { scrollTop: top, scrollLeft: left } = box;
  // Code follows its newest line while it is written, and its last such scroll
  // can come once it is finished. That end is not a place the reader chose.
  if (message.hasAttribute(PREVIEW) && box.scrollHeight - top - box.clientHeight < 8) {
    if (box.closest('[data-incomplete="true"]') || !boxes.has(box)) top = 0;
  }
  if (!top && !left) boxes.delete(box);
  else {
    const nth = [...message.querySelectorAll(BOXES)].indexOf(box);
    boxes.set(box, { sessionId, message: message.dataset.eventId ?? message, nth, top, left });
  }
}

/// Puts the boxes `message` has just drawn anew where the reader left them. By
/// default they were its own, an earlier drawing's; `landing` takes those of the
/// reply that session was writing, whose place it takes.
export function restoreBoxes(message: HTMLElement | null, landing?: string) {
  if (!message || !boxes.size) return;
  const own = message.dataset.eventId ?? message;
  for (const [was, kept] of boxes) {
    const its = landing ? kept.sessionId === landing && kept.message instanceof Element : kept.message === own;
    if (!its || was.isConnected) continue;
    boxes.delete(was);
    const box = message.querySelectorAll<HTMLElement>(BOXES)[kept.nth];
    if (!box) continue;
    box.scrollTo({ top: kept.top, left: kept.left, behavior: "instant" });
    // Its scroll event is a frame away, and it may be drawn anew before that.
    boxes.set(box, { ...kept, message: own });
  }
}

/// Drops what is noted for a session, or for one reply being written.
export function forgetBoxes(of: string | Element) {
  for (const [box, kept] of boxes) if (kept.sessionId === of || kept.message === of) boxes.delete(box);
}
