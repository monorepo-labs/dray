import remarkParse from "remark-parse";
import remarkRehype from "remark-rehype";
import { defaultRemarkPlugins } from "streamdown";
import { unified, type PluggableList } from "unified";

import { LINE, type Drawn, type Long, type Piece } from "@/lib/longReply";
import { REHYPE_PLUGINS_WITH_FILE_PATHS, type HastNode } from "@/lib/markdownPlugins";

/// Reads a streaming reply's blocks into the tree Streamdown would, each piece
/// cut off a long one ([longReply]) once.

type MdNode = { type: string; spread?: boolean | null; children?: MdNode[] };

// Streamdown's own pipeline, which it hands out no way to run on part of a block.
const reader = unified()
  .use(remarkParse)
  .use(Object.values(defaultRemarkPlugins) as PluggableList)
  .freeze();
const writer = unified()
  .use(remarkRehype, { allowDangerousHtml: true })
  .use(REHYPE_PLUGINS_WITH_FILE_PATHS as PluggableList)
  .freeze();

const read = (text: string) => reader.runSync(reader.parse(text), text) as unknown as MdNode;
const write = (tree: MdNode, text: string) => writer.runSync(tree as never, text) as unknown as HastNode;

/// A piece that did not read as part of its block, which then can't be cut.
class Misread extends Error {}

/// One block to draw. Where it was cut, the first of `children` holds only what
/// is still live, and `before` the items, rows or lines it goes on from.
export type Tree = { children: HastNode[]; before: Before | null };

export type Before = {
  nodes: HastNode[];
  /// How many of `nodes` are this block's: later copies share the array.
  count: number;
  /// The block's own element, as its first piece has it.
  box: HastNode;
  /// Kept by the renderer, against `nodes`.
  drawn: Map<unknown, unknown>;
};

type Read = { tree: MdNode; text: string; loose: boolean };
type Kept = { nodes: HastNode[]; ends: number[]; box: HastNode | null; drawn: Map<unknown, unknown> };
type Cache = { reads: Map<string, Read>; looseFrom: number; checked: number; kept: Map<string, Kept>; misread: boolean; last: Last | null };
type Last = { text: string; count: number; settled: boolean; tree: Tree };

/// By the array every copy of one cut block shares.
const caches = new WeakMap<Piece[], Cache>();

function cacheOf(long: Long): Cache {
  let cache = caches.get(long.pieces);
  if (!cache) {
    cache = { reads: new Map(), looseFrom: Infinity, checked: 0, kept: new Map(), misread: false, last: null };
    caches.set(long.pieces, cache);
  }
  return cache;
}

/// `block` as Streamdown reads it, `settled` once it is no longer streaming.
/// Null where a piece of it misreads.
export function treeOf(block: Drawn, settled: boolean): Tree | null {
  const { long, text } = block;
  if (!long) return { children: write(read(text), text).children ?? [], before: null };
  const cache = cacheOf(long);
  if (cache.misread) return null;
  const { last } = cache;
  if (last?.text === text && last.count === long.count && last.settled === settled) return last.tree;
  try {
    const tree = cutTree(long, text, settled, cache);
    cache.last = { text, count: long.count, settled, tree };
    return tree;
  } catch (e) {
    if (!(e instanceof Misread)) throw e;
    return null;
  }
}

function cutTree(long: Long, text: string, settled: boolean, cache: Cache): Tree {
  // A fence reads its own lines as they are written, with nothing to parse.
  const source = long.head + text;
  if (long.kind === "code") return { children: write(read(source), source).children ?? [], before: null };

  const live = read(source);
  const list = live.children?.[0];
  let loose = false;
  if (long.kind === "list") {
    if (list?.type !== "list") throw new Misread();
    // One blank line between two items sets every item of the list apart.
    loose = looseBefore(long, settled, cache) || isLoose(list);
    if (loose) list.spread = true;
  }
  const before = keep(long, loose, settled, cache);
  const children = write(live, source).children ?? [];
  const box = firstElement(children);
  const units = box && unitsOf(long, box);
  if (!units) throw new Misread();
  if (long.kind !== "table") {
    const first = units.shift();
    if (first?.type !== "text" || first.value !== (long.kind === "lines" ? LINE : "\n")) throw new Misread();
  }
  return { children, before };
}

/// A piece's text, with the lines around it that make it read as mid-block.
function readPiece(long: Long, piece: Piece, settled: boolean, cache: Cache): Read {
  const own = settled ? piece.raw : piece.drawn;
  let found = cache.reads.get(own);
  if (found) return found;
  const text = long.head + own + (long.kind === "table" ? "" : long.stub);
  const tree = read(text);
  const only = tree.children?.length === 1 ? tree.children[0] : null;
  if (only?.type !== (long.kind === "lines" ? "paragraph" : long.kind)) {
    cache.misread = true;
    throw new Misread();
  }
  found = { tree, text, loose: isLoose(only) };
  cache.reads.set(own, found);
  return found;
}

function looseBefore(long: Long, settled: boolean, cache: Cache): boolean {
  for (; cache.checked < long.count; cache.checked++) {
    if (readPiece(long, long.pieces[cache.checked], settled, cache).loose) {
      cache.looseFrom = Math.min(cache.looseFrom, cache.checked);
    }
  }
  return cache.looseFrom < long.count;
}

/// remark-rehype's own test for a list whose items are set apart.
function isLoose(list: MdNode): boolean {
  if (list.type !== "list") return false;
  return !!list.spread || !!list.children?.some((i) => i.spread ?? (i.children?.length ?? 0) > 1);
}

/// The nodes of every piece of `long`, reading only the ones not read yet.
function keep(long: Long, loose: boolean, settled: boolean, cache: Cache): Before {
  // Drawn settled, only text a repair touched differs, and few pieces have any.
  const same = !settled || long.pieces.every((p, i) => i >= long.count || p.raw === p.drawn);
  const key = `${loose}:${same}`;
  let kept = cache.kept.get(key);
  if (!kept) cache.kept.set(key, (kept = { nodes: [], ends: [], box: null, drawn: new Map() }));

  for (let i = kept.ends.length; i < long.count; i++) {
    const { tree, text } = readPiece(long, long.pieces[i], settled, cache);
    const list = tree.children![0];
    const spread = list.spread;
    if (loose) list.spread = true;
    const box = firstElement(write(tree, text).children);
    list.spread = spread;
    const units = box && unitsOf(long, box);
    if (!box || !units) throw new Misread();
    if (long.kind === "list") {
      units.splice(-2);
      if (i > 0) units.shift();
    } else if (long.kind === "lines") {
      units.shift();
      units.pop();
    }
    for (const unit of units) kept.nodes.push(unit);
    kept.ends.push(kept.nodes.length);
    if (!kept.box) kept.box = { ...box, children: [] };
    else if (long.kind === "list") mergeClass(kept.box, box);
  }
  return { nodes: kept.nodes, count: kept.ends[long.count - 1], box: kept.box!, drawn: kept.drawn };
}

/// A list says it holds tasks once any item is one.
function mergeClass(into: HastNode, from: HastNode) {
  const more = from.properties?.className;
  if (!Array.isArray(more)) return;
  const own = Array.isArray(into.properties?.className) ? into.properties.className : [];
  into.properties = { ...into.properties, className: [...new Set([...own, ...more])] };
}

/// A table comes after the line breaks between its rows, which HTML moves out.
const firstElement = (nodes?: HastNode[]) => nodes?.find((n) => n.type === "element");

/// The nodes a block grows by: its items, rows, or a paragraph's lines. The
/// array is the tree's own.
function unitsOf(long: Long, box: HastNode): HastNode[] | null {
  if (long.kind === "list") return box.tagName === "ul" || box.tagName === "ol" ? (box.children ?? null) : null;
  if (long.kind === "table") return box.tagName === "table" ? rowsOf(box) : null;
  if (!/^(?:p|h[12])$/.test(box.tagName ?? "")) return null;
  return (box.children = linesOf(box.children ?? []));
}

/// A table's rows, its body made where it has none yet.
export function rowsOf(table: HastNode): HastNode[] {
  let body = table.children?.find((c) => c.tagName === "tbody");
  if (!body) {
    body = { type: "element", tagName: "tbody", properties: {}, children: [] };
    table.children = [...(table.children ?? []), body];
  }
  return (body.children = (body.children ?? []).filter((c) => c.type === "element"));
}

/// A paragraph's nodes with its text split at each line's end, so a line keeps
/// its own text node whatever is written after it.
export function linesOf(nodes: HastNode[]): HastNode[] {
  return nodes.flatMap((node) =>
    node.type === "text" && node.value?.includes("\n")
      ? node.value.split(/(?<=\n)/).map((value) => ({ type: "text", value }))
      : [node],
  );
}
