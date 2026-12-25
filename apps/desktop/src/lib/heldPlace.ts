import { PREVIEW } from "@/lib/keepSelection";

/// Marks one row of a running turn's work.
export const WORK_ROW = "data-work-row";

/// Something the reader could see, and how far below the view's top it sat.
/// `id` is its message's, which a drawing of its own takes as the reply lands
/// and again as its turn folds; null is the reply still being written.
type Seen = { el: Element; id?: string | null; top: number };
export type HeldPlace = {
  seen: Seen[];
  /// Whether the view starts in a running turn's work or below it, where that
  /// work moving would carry them.
  past: boolean;
};

const drawn = (el: Element | null): el is Element => !!el?.getClientRects().length && !el.closest("[inert]");

/// Where a message's words start. One message drawn two ways can have a
/// different box around the same words.
function wordsTop(message: Element): number {
  const walker = document.createTreeWalker(message, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  while (walker.nextNode()) {
    const text = walker.currentNode as Text;
    const first = text.data.search(/\S/);
    if (first < 0) continue;
    range.setStart(text, first);
    range.setEnd(text, first + 1);
    const line = range.getClientRects()[0];
    if (line?.height) return line.top;
  }
  return message.getBoundingClientRect().top;
}

const topOf = (el: Element, id: string | null | undefined) =>
  id === undefined ? el.getBoundingClientRect().top : wordsTop(el);

/// What the reader has on screen in `rows`, from the top of the view down to the
/// first thing that is sure to outlast the turn: work folds away, and the reply
/// being written is drawn anew as it lands. Null with no turn at work. Above
/// one, where it starts is all there is to hold: a chat cut short for a moment
/// scrolls them too. This runs on every update, so nothing more is read there.
export function takePlace(scroller: Element, rows: Element[]): HeldPlace | null {
  let from = rows.length;
  let work: Element | null = null;
  while (!work && from > 0) work = rows[--from].querySelector(`[${WORK_ROW}]`);
  if (!work) return null;
  const view = scroller.getBoundingClientRect().top;
  const start = rows[from].getBoundingClientRect().top - view;
  if (start > 0) return { seen: [{ el: rows[from], top: start }], past: false };
  const seen: Seen[] = [];
  let past = false;
  for (const row of rows.slice(from)) {
    if (row.getBoundingClientRect().bottom <= view) continue;
    const inside = row.querySelectorAll(`[${WORK_ROW}], [data-event-id], [${PREVIEW}]`);
    for (const el of row.matches("[data-event-id]") ? [row, ...inside] : inside) {
      const writing = el.hasAttribute(PREVIEW);
      // The preview has no box of its own.
      const box = writing ? el.firstElementChild : el;
      if (!drawn(box) || box.getBoundingClientRect().bottom <= view) continue;
      const id = writing ? null : (el.getAttribute("data-event-id") ?? undefined);
      const works = writing || !!el.closest(`[${WORK_ROW}]`);
      if (!seen.length) past = works || !!(work.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING);
      seen.push({ el: box, id, top: topOf(box, id) - view });
      if (!works) return { seen, past };
    }
  }
  return { seen, past };
}

/// How far the scroller has to move to put the first of them still drawn back
/// where it sat. `landed` is the message a reply being written became, if any.
export function placeShift(scroller: Element, { seen }: HeldPlace, landed: string | null): number {
  const view = scroller.getBoundingClientRect();
  for (const [i, { el, id, top }] of seen.entries()) {
    const message = id === null ? landed : id;
    const now = drawn(el) ? el : message ? scroller.querySelector(`[data-event-id="${CSS.escape(message)}"]`) : null;
    if (!drawn(now)) continue;
    // All that was on screen went behind the fold, and this is what follows it.
    const to = i > 0 && top >= view.height ? view.height / 3 : top;
    return topOf(now, id) - view.top - to;
  }
  return 0;
}
