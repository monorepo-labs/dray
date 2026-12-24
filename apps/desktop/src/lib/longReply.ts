import remend from "remend";
import { parseMarkdownIntoBlocks } from "streamdown";

/// A streaming reply, cut so that a delta costs the same however much came
/// before it (#2652).
///
/// Streamdown finishes a block only once two more follow it, and re-reads every
/// unfinished one whole on each frame. A list, table, code block or run of
/// lines thousands long is one block, so it cost seconds a frame. Here the open
/// block is cut too, only where nothing written later can reach back past the
/// cut, and what sits before one is read once. **A cut that might be wrong is
/// never made**: the text it would have split is drawn whole, as before.
export type Reply = {
  /// Blocks no later text can change, each drawn in a root of its own.
  settled: Seg[];
  /// Finished blocks still drawn beside the open one, as Streamdown keeps the
  /// block before the last.
  closed: Seg[];
  /// The cut-off start of the block `live` goes on with.
  long: Long | null;
  live: string;
  /// Whether the unsettled text holds `[^x]`. Streamdown then keeps all of it
  /// in one root, so nothing settles.
  foot: boolean;
};

/// A block, or several short ones: `long`'s pieces, then `raw`.
export type Seg = {
  long: Long | null;
  raw: string;
  /// `raw` as the streaming reply draws it, with Streamdown's repairs.
  drawn: string;
  /// What repairing the text after this one still has to see of it.
  context: string;
};

export type Kind = "list" | "table" | "code" | "lines";

export type Piece = { raw: string; drawn: string };

export type Long = {
  kind: Kind;
  /// What a piece needs in front of it to read as part of the block: a table's
  /// header and rule, a fence's opening line, a line for a paragraph to go on from.
  head: string;
  /// Only ever appended to and shared by every later copy, which reads its
  /// first `count`.
  pieces: Piece[];
  count: number;
  context: string;
  /// A list's lines so far, as one that says what a `-` under them would be.
  above: string;
  /// A list's next item, a table's next row, a fence's end.
  mark: RegExp;
  /// A line that goes on with the block and nothing else, to end a piece on.
  stub: string;
};

export const EMPTY: Reply = { settled: [], closed: [], long: null, live: "", foot: false };

/// A paragraph's `head`: its pieces are lines in the middle of one, where `2. x`
/// is text and not a list.
export const LINE = "x\n";

/// Units (items, rows, lines) before a block is cut at all, in a piece, and
/// left uncut at the end, where a line can still change the one before it.
const START = 24;
const PIECE = 8;
const KEEP = 3;
const CODE_PIECE = 32;
/// The most text read in one step. A chat opened mid-reply gets it all at once.
const SLICE = 2000;

const HR = /^ {0,3}([-*_])[ \t]*(?:\1[ \t]*){2,}$/;
const RULE = /^\|[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;
/// Anything a line can open, or turn the paragraph above it into.
const OPENS = /^(?: {4}| {0,3}(?:\t|#{1,6}(?:\s|$)|[-+*](?:\s|$)|\d{1,9}[.)](?:\s|$)|`{3}|~{3}|[<>|]|[-=]+\s*$))/;
const FOOT = /\[\^[\w-]{1,200}\]/;
/// A link or footnote definition, which changes text anywhere around it.
const DEFINITION = /^[ \t>*+\-\d.)]*\[[^\]\n]+\]:/m;
const FENCED = /^(`{3,}|~{3,})[^\n]*\n[\s\S]*?(?:^\1[`~]*[ \t]*$|$(?![\s\S]))/gm;
const CODE_SPAN = /(?<!`)(`+)(?!`)[^\n]*?[^`\n]\1(?!`)/g;

/// Whether a definition is in `text`, or may be.
const defines = (text: string) => text.includes("]:") && DEFINITION.test(text.replace(FENCED, ""));

/// `[^a-z]` makes Streamdown answer the text whole. Same length, so offsets hold.
const blocksOf = (text: string) => parseMarkdownIntoBlocks(text.replaceAll("[^", "[."));

/// `reply` with `text` on its end.
export function grow(reply: Reply, text: string): Reply {
  let next = reply;
  if (!next.foot && text.includes("]") && FOOT.test(next.live.slice(-205) + text)) next = { ...next, foot: true };
  for (let at = 0; at < text.length; ) {
    let end = at + SLICE;
    if (end < text.length) end = text.indexOf("\n", end) + 1 || text.length;
    const slice = text.slice(at, end);
    next = { ...next, live: next.live + slice };
    // A block ends, and a piece is whole, only at a line break.
    if (slice.includes("\n")) next = cut(next);
    at = end;
  }
  return next;
}

function cut(reply: Reply): Reply {
  const { closed, long, live } = reply;
  if (/[\r\0]/.test(live) || defines(live)) return whole(reply);

  const head = long?.head ?? "";
  const blocks = blocksOf(head + live);
  if (blocks.reduce((n, b) => n + b.length, 0) !== head.length + live.length) return reply;
  if (blocks[0].length <= head.length) return reply;

  // The blocks as written, the first without the head it was read with.
  let at = 0;
  const texts = blocks.map((b, i) => live.slice(at, (at += b.length - (i ? 0 : head.length))));

  let next = reply;
  const done = reply.foot ? 0 : Math.max(0, closed.length + texts.length - 2);
  if (done) {
    const fromClosed = closed.slice(0, done);
    const fromLive = texts
      .slice(0, done - fromClosed.length)
      .map((raw, i): Seg => ({ long: i ? null : long, raw, drawn: raw, context: "" }));
    texts.splice(0, fromLive.length);
    next = {
      ...reply,
      settled: [...reply.settled, ...fromClosed, ...fromLive],
      closed: closed.slice(done),
      long: fromLive.length ? null : long,
      live: texts.join(""),
    };
  }

  const last = texts[texts.length - 1];
  if (texts.length === 1) return shorten(next, next.long, last);

  // A new block to cut closes the ones in front of it.
  const opened = open(last);
  if (!opened) return next;
  if (reply.foot && !texts.every((t, i) => !i || parted(texts[i - 1], t))) return next;
  const shut: Seg[] = [];
  let context = next.closed.map((s) => s.context).join("");
  for (const [i, raw] of texts.slice(0, -1).entries()) {
    const seg = close(i ? null : next.long, raw, context);
    if (!seg) return next;
    shut.push(seg);
    context += seg.context;
  }
  const cutOff = shorten({ ...next, closed: [...next.closed, ...shut], long: null, live: last }, null, last);
  return cutOff.long ? cutOff : next;
}

/// Whether `a` ends before `b` by any parser's reading. The one that cuts and the
/// one that draws disagree about lists, which shows where the two share a root.
function parted(a: string, b: string): boolean {
  if (/^(?:`{3}|~{3})/.test(a) || /^(?:`{3}|~{3}|#{1,6}\s)/.test(b)) return true;
  const list = /^\s*(?:[-+*]|\d+[.)])(?:\s|$)/;
  return /\n[ \t]*\n$/.test(a) && !(list.test(a) && list.test(b));
}

/// Everything unsettled back in one string, for text a cut can't be made in.
function whole(reply: Reply): Reply {
  const text = unsettled(reply);
  // Streamdown's own rule, for a block that has no definition in it any more.
  const blocks = parseMarkdownIntoBlocks(text);
  const done = blocks.slice(0, -2);
  const length = done.reduce((n, b) => n + b.length, 0);
  const safe = done.length && blocks.reduce((n, b) => n + b.length, 0) === text.length;
  return {
    ...reply,
    settled: safe
      ? [...reply.settled, ...done.map((raw): Seg => ({ long: null, raw, drawn: raw, context: "" }))]
      : reply.settled,
    closed: [],
    long: null,
    live: safe ? text.slice(length) : text,
  };
}

/// The text of the blocks still drawn together.
export function unsettled({ closed, long, live }: Reply): string {
  return closed.map(written).join("") + written({ long, raw: live });
}

/// A seg's own text.
export function written({ long, raw }: Pick<Seg, "long" | "raw">): string {
  if (!long) return raw;
  const head = long.kind === "lines" ? "" : long.head;
  return head + long.pieces.slice(0, long.count).map((p) => p.raw).join("") + raw;
}

/// Moves whole pieces off the front of `text`, the open block's live text.
function shorten(reply: Reply, from: Long | null, text: string): Reply {
  let long = from ?? open(text);
  if (!long) return reply;
  const base = reply.closed.map((s) => s.context).join("");
  const start = from || long.kind === "lines" ? 0 : long.head.length;
  const units = unitStarts(long, text, start);
  const size = long.kind === "code" ? CODE_PIECE : PIECE;
  if (units.length <= (from ? size : START) + KEEP) return reply;

  let at = start;
  let next = size;
  while (next < units.length - KEEP) {
    const raw = text.slice(at, units[next]);
    // Not cut here: a longer piece may still close what this one leaves open.
    const piece = pieceOf(long, raw, base + long.context + long.above);
    next += piece ? size : 1;
    if (!piece) continue;
    long = add(long, piece, base);
    at += raw.length;
  }
  return at === start ? reply : { ...reply, long, live: text.slice(at) };
}

function add(long: Long, piece: Piece, base: string): Long {
  // Another copy already went on from here, so this one can't share its array.
  const pieces = long.pieces.length === long.count ? long.pieces : long.pieces.slice(0, long.count);
  pieces.push(piece);
  let { context } = long;
  // The first emphasis in a paragraph decides which kind is paired first.
  if (long.kind === "lines") {
    const first = context === LINE && piece.drawn.split("\n").find((l) => /[*_]/.test(l));
    if (first) context = `${first}\n${LINE}`;
  } else if (long.kind !== "code") context = carried(base, context, piece.drawn);
  // A first `$$` counts even in here, where nothing else does.
  else if (piece.raw.includes("$$") && !context.includes("$$")) context += "$$\n";
  const above = long.kind === "list" ? aboveNext(piece.drawn, long.above) : "";
  return { ...long, pieces, count: long.count + 1, context, above };
}

/// Streamdown tells a new item from the start of a rule by the lines above it,
/// going back past numbered items to what they are part of.
function aboveNext(text: string, before: string): string {
  for (const line of text.split("\n").slice(0, -1).reverse()) {
    const item = /^ {0,3}(?:[-+*]|(\d{1,9})[.)])(?: +|\t)/.exec(line);
    if (item?.[1] && item[1] !== "1") continue;
    return item || !line.trim() || /^ {0,3}>/.test(line) ? "1. x\n" : "x\n";
  }
  return before;
}

/// Reads `text` as the start of a block that can be cut.
function open(text: string): Long | null {
  const at = text.indexOf("\n");
  if (at < 0) return null;
  const line = text.slice(0, at);
  const made = (kind: Kind, head: string, mark: RegExp, stub: string, context = ""): Long => ({
    kind,
    head,
    pieces: [],
    count: 0,
    context,
    above: "",
    mark,
    stub,
  });

  const fence = /^(`{3,}|~{3,})[^`~]*$/.exec(line);
  if (fence) {
    const head = `${line}\n`;
    return made("code", head, new RegExp(`^ {0,3}${fence[1]}${fence[1][0]}*[ \\t]*$`), "x", head);
  }

  const item = /^( {0,3})([-*+]|\d{1,9}[.)])[ \t]+\S/.exec(line);
  if (item && !HR.test(line)) {
    const [, indent, bullet] = item;
    const same = bullet.length > 1 ? `\\d{1,9}\\${bullet.slice(-1)}` : `\\${bullet}`;
    return made("list", "", new RegExp(`^${indent}${same}[ \\t]+\\S`), `${indent}${bullet} x`);
  }

  if (line.startsWith("|")) {
    const rule = text.slice(at + 1, text.indexOf("\n", at + 1) + 1 || undefined);
    if (!rule.endsWith("\n") || !RULE.test(rule.slice(0, -1)) || columns(line) !== columns(rule)) return null;
    return made("table", text.slice(0, at + 1 + rule.length), /^\|/, "| x |");
  }

  return startsLine(line) ? made("lines", LINE, /(?:)/, "x", LINE) : null;
}

/// How many cells a table's line holds.
function columns(line: string): number {
  const cells = line.split(/(?<!\\)\|/);
  if (!cells[0].trim()) cells.shift();
  if (!cells.at(-1)?.trim()) cells.pop();
  return cells.length;
}

/// Where each item, row or line begins, up to the first line that is none.
function unitStarts(long: Long, text: string, from: number): number[] {
  const starts: number[] = [];
  for (let at = from; at < text.length; ) {
    const end = text.indexOf("\n", at);
    const line = text.slice(at, end < 0 ? text.length : end);
    // An item further out than the first makes the ones like it children.
    if (long.kind === "list" && line.trim() && line.search(/\S/) < long.stub.search(/\S/)) break;
    if (long.kind === "code") {
      if (long.mark.test(line)) break;
      // Trailing blank lines are not drawn, so a piece never ends before one.
      if (line.trim()) starts.push(at);
    } else if (long.kind === "list") {
      if (long.mark.test(line) && !HR.test(line)) starts.push(at);
    } else {
      if (long.kind === "table" ? !long.mark.test(line) : !startsLine(line)) break;
      starts.push(at);
    }
    if (end < 0) break;
    at = end + 1;
  }
  return starts;
}

/// A line that opens no block of its own, so mid-paragraph it is only text.
const startsLine = (line: string) => !!line.trim() && !OPENS.test(line) && !HR.test(line);

/// `raw` as a piece of `long`, or null where its text may lean on what follows.
function pieceOf(long: Long, raw: string, context: string): Piece | null {
  if (long.kind === "code") return { raw, drawn: raw };
  if (!keepsHtml(raw)) return null;
  if (((raw.match(/\$\$/g)?.length ?? 0) & 1) !== 0) return null;
  if (long.kind === "lines" && !inert(raw)) return null;
  const drawn = repaired(raw, context, long.stub);
  return drawn === null ? null : { raw, drawn };
}

/// Closes a block with another begun after it.
function close(long: Long | null, raw: string, context: string): Seg | null {
  if (!keepsHtml(raw)) return null;
  const own = long?.context ?? "";
  const drawn = repaired(raw, context + own + (long?.above ?? ""), raw.endsWith("\n\n") ? "x" : "\n\nx");
  if (drawn === null) return null;
  // A fence's text is nothing to later text, but a first `$$` counts anywhere.
  if (long?.kind === "code") {
    return { long, raw, drawn, context: written({ long, raw }).includes("$$") ? "`$$`\n" : "x\n" };
  }
  const all = carried(context, own, drawn);
  if (all && leftOpen(all) === null) return { long, raw, drawn, context: all };
  // Its last line still says whether a `-` under it is an item or a rule.
  const last = /[^\n]*\n$/.exec(raw)?.[0] ?? "";
  return { long, raw, drawn, context: (leftOpen(all) ?? "") + (leftOpen(last) === "" ? last : "x\n") };
}

/// `raw` with Streamdown's repairs, once more text follows it. Null where a
/// repair reaches past its end.
function repaired(raw: string, context: string, stub: string): string | null {
  const text = remend(context + raw + stub);
  if (!text.startsWith(context) || !text.endsWith(stub)) return null;
  const drawn = text.slice(context.length, text.length - stub.length);
  return drawn.endsWith(raw.slice(-1)) ? drawn : null;
}

/// What `text` leaves open for the repair of later text: `""` for nothing, a
/// lone `$`, or null for a code span, fence, math or tag only it can tell of.
function leftOpen(text: string): string | null {
  const bare = text.includes("`") ? text.replace(CODE_SPAN, "") : text;
  if (/`|~~~|\$\$/.test(bare) || /<[a-zA-Z/][^>]*$/.test(bare) || /\\[([$]/.test(bare)) return null;
  return ((bare.match(/\$/g)?.length ?? 0) & 1) !== 0 ? "$\n" : "";
}

/// `context` with `text` written after it, as far as later repairs can tell.
/// With something left open, by it or in the `base` before it, any later mark
/// may be what closes that.
function carried(base: string, context: string, text: string): string {
  const open = leftOpen(base) === null ? null : leftOpen(context + text);
  return open ?? (/[`$\\<>~]|\n[ \t]*\n/.test(text) ? context + text : context);
}

const VOID = new Set(["br", "img", "wbr"]);
const INLINE = new Set(
  "a b i em strong code kbd sub sup s u small del ins mark span q samp var tt big strike abbr cite".split(" "),
);
const HTML = new Set(
  (
    "address article aside audio base blockquote body button canvas caption center col colgroup data datalist dd details " +
    "dfn dialog dir div dl dt embed fieldset figcaption figure font footer form frame frameset h1 h2 h3 h4 h5 h6 head " +
    "header hr html iframe image input label legend li link listing main map marquee math menu menuitem meta meter nav " +
    "nobr noembed noframes noscript object ol optgroup option output p param picture plaintext pre progress rb rp rt rtc " +
    "ruby script search section select slot source style summary svg table tbody td template textarea tfoot th thead time " +
    "title tr track ul video xmp"
  ).split(" "),
);

/// Whether every tag in `text` ends where it began. One left open wraps what
/// comes after it. A name HTML doesn't know (`Vec<String>`) wraps nothing drawn.
export function keepsHtml(text: string): boolean {
  if (!text.includes("<")) return true;
  const open = new Map<string, number>();
  for (const [, sign, name] of text.replace(CODE_SPAN, "").matchAll(/<([/!?]?)([A-Za-z][\w:-]*)?/g)) {
    if (sign === "!" || sign === "?") return false;
    const tag = name?.toLowerCase();
    if (!tag || VOID.has(tag)) continue;
    if (HTML.has(tag)) return false;
    if (!INLINE.has(tag)) continue;
    const depth = (open.get(tag) ?? 0) + (sign ? -1 : 1);
    if (depth < 0) return false;
    open.set(tag, depth);
  }
  return [...open.values()].every((n) => n === 0);
}

/// Whether every mark in these lines of a paragraph is spent inside them, so
/// none is left to pair with one written later.
function inert(text: string): boolean {
  if (text.includes("![")) return false;
  const left = text
    .replace(CODE_SPAN, "c")
    .replace(/\[[^\[\]\n]*\]\([^\s()<>]*\)/g, "c")
    .replace(/\[[^\[\]\n]*\](?![[(:])/g, "c")
    .replace(/(?<![*\\\w])\*\*(?=[\p{L}\p{N}])[^*_`~<>\\\n]*[\p{L}\p{N}]\*\*(?![*\w])/gu, "c")
    .replace(/(?<![*\\\w])\*(?=[\p{L}\p{N}])[^*_`~<>\\\n]*[\p{L}\p{N}]\*(?![*\w])/gu, "c")
    .replace(/(?<=[\p{L}\p{N}])_+(?=[\p{L}\p{N}])/gu, "c")
    .replace(/(?<=\s)\*(?=\s)/g, "c")
    .replace(/<(?=[\s\d=-])/g, "c");
  return !/[*_~`[\]<\\$]/.test(left);
}

/// One of the blocks drawn in the reply's last root.
export type Drawn = { long: Long | null; text: string };

/// `joined` where Streamdown would hold them all in one block, as it does under
/// a footnote.
export type Shown = { blocks: Drawn[]; joined: boolean };

/// The reply's unsettled blocks as they are drawn now, with Streamdown's
/// repairs made to whatever is still being written.
export function drawnBlocks(reply: Reply): Shown {
  const { closed, long, live } = reply;
  if (long || closed.length) {
    const context = closed.map((s) => s.context).join("") + (long ? long.context + long.above : "");
    const text = remend(context + live);
    // A repair can finish a `[^x]` too.
    const joined = reply.foot || FOOT.test(text.slice(-250));
    const blocks = !defines(live) && text.startsWith(context) && liveBlocks(long, text.slice(context.length), joined);
    // All in one block, a tag left open runs on through the rest.
    if (blocks && !(joined && blocks.some((b) => !keepsHtml(b.text)))) {
      return { blocks: [...closed.map((s) => drawnSeg(s)), ...blocks], joined };
    }
  }
  return plainBlocks(reply);
}

/// The same blocks with nothing cut, as Streamdown reads them.
export const plainBlocks = (reply: Reply): Shown => ({
  blocks: parseMarkdownIntoBlocks(remend(unsettled(reply))).map((text) => ({ long: null, text })),
  joined: false,
});

const segs = new WeakMap<Seg, Drawn>();
function drawnSeg(seg: Seg): Drawn {
  let drawn = segs.get(seg);
  if (!drawn) segs.set(seg, (drawn = { long: seg.long, text: seg.drawn }));
  return drawn;
}

function liveBlocks(long: Long | null, text: string, joined: boolean): Drawn[] | null {
  const head = long?.head ?? "";
  const source = head + text;
  const blocks = blocksOf(source);
  if (blocks.length && blocks[0].length <= head.length) return null;
  if (blocks.reduce((n, b) => n + b.length, 0) !== source.length) return null;
  let at = 0;
  const drawn: Drawn[] = [];
  for (const [i, block] of blocks.entries()) {
    const text = source.slice(at + (i ? 0 : head.length), (at += block.length));
    if (joined && i && !parted(blocks[i - 1], block)) drawn[drawn.length - 1].text += text;
    else drawn.push({ long: i ? null : long, text });
  }
  return drawn;
}

/// A whole reply in the blocks it was cut into, for the message that lands in
/// its place: read again from nothing, a long one held the page for seconds.
/// Null where no block was long, or the message would not read the same.
export function landedBlocks(reply: Reply): Drawn[] | null {
  const out: Drawn[] = [];
  let before = "";
  for (const { long, raw } of [...reply.settled, ...reply.closed, { long: reply.long, raw: reply.live }]) {
    const start = long ? written({ long: { ...long, count: 1 }, raw: "" }) : raw;
    if (long && out.length && !parted(before, start)) return null;
    if (long || !out.length) out.push({ long, text: raw });
    else out[out.length - 1] = { ...out[out.length - 1], text: out[out.length - 1].text + raw };
    before = long ? start + raw : raw;
  }
  if (!out.some((b) => b.long)) return null;
  return out.every((b) => keepsHtml(b.text) && !defines(b.text)) ? out : null;
}
