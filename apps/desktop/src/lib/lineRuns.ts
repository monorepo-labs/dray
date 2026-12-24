/// Nodes between two breaks, at the least.
const RUN = 48;
const SPARE = 8;

/// Keeps a paragraph thousands of lines long from being laid out whole on every
/// update. WebKit lays one run of lines out again for any change but at its very
/// end, so the run is ended wherever a node already starts a line of its own: an
/// empty block there moves nothing, and the lines above it are left alone.
///
/// Added beside React's own nodes rather than by it, since where lines start is
/// known only once they are laid out, and moving a node would drop a selection.
export class LineRuns {
  private breaks: HTMLElement[] = [];
  private last: ChildNode | null = null;
  private passed = 0;
  private since = 0;
  private look = "";

  constructor(private readonly box: HTMLElement) {}

  /// Calls `moved` when the paragraph's lines may break elsewhere: it changed
  /// width, or a font came in.
  watch(moved: () => void): () => void {
    const resized = new ResizeObserver(moved);
    resized.observe(this.box);
    const loaded = () => {
      this.look = "";
      moved();
    };
    document.fonts.addEventListener("loadingdone", loaded);
    return () => {
      resized.disconnect();
      document.fonts.removeEventListener("loadingdone", loaded);
    };
  }

  /// Takes every break out again, for a paragraph no longer cut.
  clear() {
    for (const el of this.breaks) el.remove();
    this.breaks = [];
    this.last = null;
    this.passed = this.since = 0;
  }

  /// Goes over the paragraph's first `count` nodes, none of which change again,
  /// from where it stopped. From the top where the lines have moved since.
  update(count: number) {
    const { box } = this;
    const { left, width } = box.getBoundingClientRect();
    const look = `${width} ${getComputedStyle(box).font}`;
    if (look !== this.look || count < this.passed) {
      this.clear();
      this.look = look;
    }

    // Lines still move once a font is in, which calls this again.
    if (document.fonts.status === "loading") return;

    const starts: ChildNode[] = [];
    // Short of the end, since a component may draw no node of its own.
    for (; this.passed < count - SPARE; this.passed++, this.since++) {
      const before: ChildNode | null = this.last;
      const node: ChildNode | null = before ? before.nextSibling : box.firstChild;
      if (!node) break;
      this.last = node;
      if (this.since < RUN || !(before instanceof Text) || !/\s$/.test(before.data)) continue;
      const at = startOf(node);
      if (at === null || Math.abs(at - left) > 0.5) continue;
      starts.push(node);
      this.since = 0;
    }
    // Every place is read before any break goes in, or each read lays out anew.
    for (const start of starts) {
      const el = document.createElement("span");
      // Unselectable, so a copy across it has the space it had.
      el.style.cssText = "display: block; -webkit-user-select: none; user-select: none";
      box.insertBefore(el, start);
      this.breaks.push(el);
    }
  }
}

/// Where a node's first letter is drawn, or null where it has none of its own.
function startOf(node: ChildNode): number | null {
  if (node instanceof Element) return node.getClientRects()[0]?.left ?? null;
  if (!(node instanceof Text) || !/^\S/.test(node.data)) return null;
  const range = document.createRange();
  range.setStart(node, 0);
  range.setEnd(node, 1);
  return range.getClientRects()[0]?.left ?? null;
}
