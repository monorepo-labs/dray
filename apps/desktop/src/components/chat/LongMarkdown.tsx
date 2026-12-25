import { toJsxRuntime } from "hast-util-to-jsx-runtime";
import {
  cloneElement,
  createContext,
  createElement,
  Fragment,
  memo,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  type ReactElement,
  type ReactNode,
  type Ref,
} from "react";
import { jsx, jsxs } from "react/jsx-runtime";
import { Block, type BlockProps, type Components } from "streamdown";

import LiveCode from "@/components/chat/LiveCode";
import { LineRuns } from "@/lib/lineRuns";
import { written, type Drawn, type Piece, type Shown as Blocks } from "@/lib/longReply";
import { linesOf, rowsOf, treeOf, type Before } from "@/lib/longTree";
import type { HastNode } from "@/lib/markdownPlugins";

/// What [BlocksOf] draws, passed around Streamdown rather than through it: it
/// re-reads whatever text it is handed.
export type Shown = Blocks & {
  /// Counted from the reply's first block, so one keeps its elements when an
  /// earlier one leaves for a root of its own.
  first: number;
  streaming: boolean;
};

export const ShownContext = createContext<Shown | null>(null);

/// Stands in for Streamdown's block, inside its root and its contexts.
export function BlocksOf({ components }: BlockProps) {
  const shown = useContext(ShownContext);
  if (!shown || !components) return null;
  const { blocks, first, streaming, joined } = shown;
  // One fence left open marks every block it shares with.
  const open = streaming && !!(joined ? blocks : blocks.slice(-1)).reduce(fenceOver, "");
  return blocks.map((block, i) => (
    <BlockOf
      key={first + i}
      long={block.long}
      text={block.text}
      streaming={streaming}
      incomplete={open && (joined || i === blocks.length - 1)}
      components={components}
    />
  ));
}

type BlockOfProps = Drawn & { streaming: boolean; incomplete: boolean; components: Components };

const BlockOf = memo(function BlockOf({ long, text, streaming, incomplete, components }: BlockOfProps) {
  const tree = useMemo(() => treeOf({ long, text }, !streaming), [long, text, streaming]);
  let n = 0;
  const drawn = tree?.children.map((node) => {
    if (node.type === "text") return node.value;
    // Only the first of them goes on from what was cut.
    const from = n ? null : { before: tree.before, long };
    return withKey(childOf(node, from?.before ?? null, from?.long ?? null, components, incomplete), n++);
  });
  return (
    <SlotContext value={drawn ?? null}>
      <Block
        content="."
        index={0}
        isIncomplete={incomplete}
        shouldNormalizeHtmlIndentation={false}
        shouldParseIncompleteMarkdown={false}
        components={SLOT}
      />
    </SlotContext>
  );
});

/// Streamdown says a fence is still open through a context only its own block
/// sets, so ours are drawn in place of the one paragraph of that.
const SlotContext = createContext<ReactNode>(null);
const SLOT: Components = { p: () => useContext(SlotContext) };

/// The fence still open after `block`, `""` for none, by Streamdown's own
/// reading of it.
function fenceOver(open: string, { long, text }: Drawn): string {
  if (!long) return fenceAfter(open, text);
  if (open) return fenceAfter(open, written({ long, raw: text }));
  let after = fences.get(long.pieces);
  if (!after) fences.set(long.pieces, (after = [fenceAfter("", long.head)]));
  for (let i = after.length; i <= long.count; i++) after.push(fenceAfter(after[i - 1], long.pieces[i - 1].raw));
  return fenceAfter(after[long.count], text);
}

/// The same after each piece of a block.
const fences = new WeakMap<Piece[], string[]>();

function fenceAfter(open: string, text: string): string {
  for (const line of text.split("\n")) {
    const fence = /^[ \t]{0,3}(`{3,}|~{3,})/.exec(line)?.[1];
    if (!fence) continue;
    if (!open) open = fence;
    else if (fence[0] === open[0] && fence.length >= open.length) open = "";
  }
  return open;
}

/// One of a block's own elements. What can grow for thousands of lines is drawn
/// in groups, so a frame compares the groups and not every line.
function childOf(
  node: HastNode,
  before: Before | null,
  long: Drawn["long"],
  components: Components,
  incomplete: boolean,
): ReactNode {
  const { tagName, children = [] } = node;
  if (tagName === "ul" || tagName === "ol") {
    if (!before) return boxed(node, groups(null, children, components), components);
    return boxed(joined(before.box, node), groups(before, children, components), components);
  }
  if (tagName === "table") {
    // One cut off is markdown's, with one body. A table written as HTML may
    // have several, each with its own rows.
    const cutRows = before && rowsOf(node);
    return boxed(
      node,
      solid(node).map((part, i) =>
        part.tagName === "tbody"
          ? withKey(boxed(part, groups(before, cutRows ?? solid(part), components), components), i)
          : withKey(elementOf(part, components), i),
      ),
      components,
    );
  }
  if (tagName && /^(?:p|h[1-6])$/.test(tagName) && (before || !children.some((c) => c.tagName === "img"))) {
    const lines = before ? children : linesOf(children);
    return (
      <Lines count={before?.count ?? 0} box={element({ ...node, children: [] }, components)}>
        {groups(before, lines, components)}
      </Lines>
    );
  }
  // One written as HTML may hold more than code, which Streamdown draws its own way.
  if (tagName === "pre" && children.length === 1 && isPlainCode(children[0])) {
    return <LiveCode node={children[0]} long={long?.kind === "code" ? long : null} incomplete={incomplete} />;
  }
  return elementOf(node, components);
}

/// What React may be given inside a table: all but the space between its tags.
const solid = ({ children = [] }: HastNode) => children.filter((c) => c.type !== "text" || /[^ \t\n\f\r]/.test(c.value ?? ""));

const isPlainCode = ({ tagName, children = [] }: HastNode) =>
  tagName === "code" && children.every((c) => c.type === "text");

/// A paragraph, of which the first `count` nodes are cut off and done with.
function Lines({ box, count, children }: { box: ReactElement; count: number; children: ReactNode[] }) {
  const ref = useRef<HTMLElement>(null);
  const runs = useRef<LineRuns>(null);
  const latest = useRef(count);
  const cut = count > 0;
  useLayoutEffect(() => {
    latest.current = count;
    if (!cut) runs.current?.clear();
    else if (ref.current) (runs.current ??= new LineRuns(ref.current)).update(count);
  }, [cut, count]);
  useEffect(() => (cut ? runs.current?.watch(() => runs.current?.update(latest.current)) : undefined), [cut]);
  return cloneElement(box as ReactElement<{ ref?: Ref<HTMLElement> }>, { ref }, children);
}

/// The list `first` opened, holding tasks if either of the two does.
function joined(first: HastNode, live: HastNode): HastNode {
  const more = live.properties?.className;
  if (!Array.isArray(more)) return first;
  const own = Array.isArray(first.properties?.className) ? first.properties.className : [];
  return { ...first, properties: { ...first.properties, className: [...new Set([...own, ...more])] } };
}

const boxed = (node: HastNode, children: ReactNode[], components: Components) =>
  cloneElement(element({ ...node, children: [] }, components), undefined, children);

const withKey = (node: ReactNode, key: number) => <Fragment key={key}>{node}</Fragment>;

const GROUP = 32;

/// `before`'s nodes and then `live`, `GROUP` to a fragment. A node's place in
/// them is the same live or cut off, which is what keeps its element.
function groups(before: Before | null, live: HastNode[], components: Components): ReactNode[] {
  const count = before?.count ?? 0;
  const total = count + live.length;
  const kept = before ? keptGroups(before, components) : [];
  const out: ReactNode[] = [];
  for (let at = 0, g = 0; at < total; at += GROUP, g++) {
    const whole = at + GROUP <= count;
    if (whole && kept[g]) {
      out.push(kept[g]);
      continue;
    }
    const nodes: ReactNode[] = [];
    for (let i = at; i < Math.min(at + GROUP, total); i++) {
      nodes.push(elementOf(i < count ? before!.nodes[i] : live[i - count], components));
    }
    const group = createElement(Fragment, { key: g }, ...nodes);
    if (whole) kept[g] = group;
    out.push(group);
  }
  return out;
}

function keptGroups({ drawn }: Before, components: Components): ReactElement[] {
  let kept = drawn.get(components) as ReactElement[] | undefined;
  if (!kept) drawn.set(components, (kept = []));
  return kept;
}

const elements = new WeakMap<Components, WeakMap<HastNode, ReactNode>>();

/// `node` drawn, the same element each time it is asked for.
function elementOf(node: HastNode, components: Components): ReactNode {
  if (node.type === "text") return node.value;
  let mine = elements.get(components);
  if (!mine) elements.set(components, (mine = new WeakMap()));
  let made = mine.get(node);
  if (made === undefined) mine.set(node, (made = element(node, components)));
  return made;
}

/// Streamdown's own call, options included.
const element = (node: HastNode, components: Components) =>
  toJsxRuntime(node as never, {
    Fragment,
    components: components as never,
    ignoreInvalidStyle: true,
    jsx,
    jsxs,
    passKeys: true,
    passNode: true,
  }) as ReactElement;
