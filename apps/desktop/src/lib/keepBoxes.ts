import { PREVIEW } from "@/lib/keepSelection";

/// The parts of a message that scroll on their own: code, and a wide table.
const BOXES = '[data-streamdown="code-block-body"], .md-table-scroll';

/// Where a reader left one: its place among its message's, and which message,
/// null for the reply still being written.
type Left = { sessionId: string; message: string | null; nth: number; top: number; left: number };

const boxes = new Map<Element, Left>();

/// Notes a box the reader scrolled.
export function noteBox(sessionId: string, box: EventTarget) {
  if (!(box instanceof HTMLElement) || !box.matches(BOXES)) return;
  const message = box.closest<HTMLElement>(`[${PREVIEW}], [data-event-id]`);
  if (!message) return;
  const { scrollTop, scrollLeft: left } = box;
  // Code still being written follows its newest line at its end, so only a
  // move away from there is the reader's.
  const follows = message.hasAttribute(PREVIEW) && box.scrollHeight - scrollTop - box.clientHeight < 8;
  const top = follows ? 0 : scrollTop;
  if (!top && !left) boxes.delete(box);
  else {
    const nth = [...message.querySelectorAll(BOXES)].indexOf(box);
    boxes.set(box, { sessionId, message: message.dataset.eventId ?? null, nth, top, left });
  }
}

/// Puts back the boxes a message drew anew: a finished block does, then the
/// reply as it lands, then the turn's answer as it folds. `landed` is the
/// message a reply being written becomes, left out where `root` is that reply.
export function restoreBoxes(sessionId: string, root: Element | null, landed?: string | null) {
  if (!boxes.size || !root) return;
  for (const [was, kept] of boxes) {
    if (was.isConnected || kept.sessionId !== sessionId) continue;
    if (kept.message && landed === undefined) continue;
    boxes.delete(was);
    const id = kept.message ?? landed;
    const message =
      (kept.message ? null : root.closest(`[${PREVIEW}]`) ?? root.querySelector(`[${PREVIEW}]`)) ??
      (id ? root.querySelector<HTMLElement>(`[data-event-id="${CSS.escape(id)}"]`) : null);
    const box = message?.querySelectorAll<HTMLElement>(BOXES)[kept.nth];
    if (!box) continue;
    box.scrollTo({ top: kept.top, left: kept.left, behavior: "instant" });
    boxes.set(box, { ...kept, message: message!.getAttribute("data-event-id") });
  }
}

/// Drops a session's notes as its chat leaves the screen.
export function forgetBoxes(sessionId: string) {
  for (const [box, kept] of boxes) if (kept.sessionId === sessionId) boxes.delete(box);
}
