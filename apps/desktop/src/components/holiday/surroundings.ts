import type { Box } from "./fit";
import type { Keep } from "./rime";

/// What stands on the page the scene lies behind: the composer, with the list
/// it has open below it, and the snowflake. `moved` is called when any of it, or
/// the page itself, may have changed.
export class Surroundings {
  /// The page on the window, or no wider than 0 until it has been seen.
  page = { left: 0, top: 0, w: 0, h: 0 };
  words: Box | null = null;
  private button: Box | null = null;
  private card: HTMLElement;
  private form: Element | null = null;
  private list: Element | null = null;
  private watch: ResizeObserver;
  private opens: MutationObserver;
  private scrolled: () => void;

  constructor(
    private root: HTMLElement,
    moved: () => void,
  ) {
    this.card = root.parentElement!;
    this.scrolled = moved;
    this.watch = new ResizeObserver(moved);
    this.opens = new MutationObserver(() => {
      const list = this.form?.querySelector("[data-composer-list]") ?? null;
      if (list === this.list) return;
      if (this.list) this.watch.unobserve(this.list);
      this.list = list;
      if (list) this.watch.observe(list);
      else moved();
    });
    this.watch.observe(root);
    this.card.addEventListener("scroll", moved, { capture: true, passive: true });
  }

  /// Looks again. False while the page is hidden, when the last look holds.
  measure(): boolean {
    const [w, h] = [this.root.clientWidth, this.root.clientHeight];
    if (w < 60 || h < 60) return false;
    const { left, top } = this.root.getBoundingClientRect();
    this.page = { left, top, w, h };

    if (!this.form?.isConnected) {
      if (this.form) this.watch.unobserve(this.form);
      this.opens.disconnect();
      this.form = this.card.querySelector("[data-wordmark]")?.closest("form") ?? null;
      if (this.form) {
        this.watch.observe(this.form);
        this.opens.observe(this.form, { childList: true, subtree: true });
      }
    }
    const within = (el: Element): Box => {
      const b = el.getBoundingClientRect();
      return { x: b.left - left, y: b.top - top, w: b.width, h: b.height };
    };
    const words = this.form && within(this.form);
    if (words && this.list?.isConnected) words.h = Math.max(words.h, this.list.getBoundingClientRect().bottom - top - words.y);
    const button = this.card.querySelector("[data-holiday-toggle]");
    this.words = words;
    this.button = button && within(button);
    return true;
  }

  /// What the frost keeps clear of.
  get keep(): Keep[] {
    const { words, button } = this;
    return [...(words ? [{ ...words, near: 105 }] : []), ...(button ? [{ ...button, near: 34 }] : [])];
  }

  stop() {
    this.watch.disconnect();
    this.opens.disconnect();
    this.card.removeEventListener("scroll", this.scrolled, { capture: true });
  }
}
