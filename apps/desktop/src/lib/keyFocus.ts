const MARK = "data-key-focus";

/// Marks every `.group` around the element with visible keyboard focus: what
/// `.group:has(:focus-visible)` matches, for App.css's `row-reached`. Every key
/// typed sets that focus anew, and with it in the selector WebKit matched the
/// whole document again each time, where a mark restyles its own row.
export function markKeyFocus() {
  let marked = new Set<Element>();
  // A focused button taken off the page fires no event, and its row would keep
  // the mark.
  const taken = new MutationObserver(read);

  function read() {
    const next = new Set<Element>();
    const el = document.activeElement;
    if (el?.matches(":focus-visible")) {
      for (let g = el.parentElement?.closest(".group"); g; g = g.parentElement?.closest(".group")) next.add(g);
    }
    if (next.size === marked.size && [...next].every((g) => marked.has(g))) return;
    for (const g of marked) if (!next.has(g)) g.removeAttribute(MARK);
    for (const g of next) g.setAttribute(MARK, "");
    marked = next;
    taken.disconnect();
    for (const g of next) taken.observe(g, { childList: true, subtree: true });
  }

  for (const type of ["focusin", "focusout", "keydown", "keyup"]) document.addEventListener(type, read, true);
  // A window left behind shows no focus.
  for (const type of ["focus", "blur"]) window.addEventListener(type, read);
}
