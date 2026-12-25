import { Component, type ReactNode, type RefObject } from "react";

import { carryOffset } from "@/lib/keepSelection";

/// Marks the reply still streaming, for a selection inside it.
export const PREVIEW = "data-reply-preview";

/// One end of the selection: where it is, and the text that leads up to it from
/// the start of `from`, or of its message where that is nearer.
type End = {
  node: Node;
  offset: number;
  message: Element | null;
  id: string | null;
  from: Text | null;
  lead: string;
  /// The largest element around it to start after `from`, an item or a row say,
  /// and the text in there up to it. A list set apart keeps its items and draws
  /// all of their text again.
  box: Element | null;
  inBox: string;
};
type Ends = { anchor: End; focus: End };

type Props = {
  /// What holds the transcript.
  root: RefObject<HTMLElement | null>;
  /// The newest reply in the log, which a preview becomes as it lands.
  landed?: string | null;
  children: ReactNode;
};

/// Keeps the reader's selection through a render that draws its message again:
/// a streaming reply's text grows by replacing it, and a landed one is a row of
/// its own, each of which drops a selection made in the old text.
///
/// A class, since `getSnapshotBeforeUpdate` is the one place React lets a
/// component read the page before it changes.
export default class KeepSelection extends Component<Props, object, Ends | null> {
  getSnapshotBeforeUpdate(): Ends | null {
    const root = this.props.root.current;
    const selection = window.getSelection();
    if (!root || !selection || selection.isCollapsed || !selection.anchorNode || !selection.focusNode) return null;
    const anchor = endOf(root, selection.anchorNode, selection.anchorOffset);
    const focus = endOf(root, selection.focusNode, selection.focusOffset);
    return anchor.message || focus.message ? { anchor, focus } : null;
  }

  componentDidUpdate(_props: Props, _state: object, ends: Ends | null) {
    const root = this.props.root.current;
    const selection = window.getSelection();
    if (!ends || !root || !selection) return;
    const { anchor, focus } = ends;
    if (
      selection.anchorNode === anchor.node &&
      selection.anchorOffset === anchor.offset &&
      selection.focusNode === focus.node &&
      selection.focusOffset === focus.offset
    ) {
      return;
    }
    const from = this.place(root, anchor);
    const to = this.place(root, focus);
    if (!from || !to) return;
    // A code block just drawn counts as off screen until the next frame. WebKit
    // never paints a selection put in one before that, and draws the block blank
    // once the selection goes.
    for (const { node } of [from, to]) {
      const block = node.parentElement?.closest<HTMLElement>('[data-streamdown="code-block"]');
      if (block) block.style.contentVisibility = "visible";
    }
    selection.setBaseAndExtent(from.node, from.offset, to.node, to.offset);
  }

  render() {
    return this.props.children;
  }

  place(root: HTMLElement, end: End): Place | null {
    const { node, offset, message, from, lead, box, inBox } = end;
    if (!message) return node.isConnected ? end : null;
    const near =
      (from?.isConnected ? placeIn(message, from, lead) : null) ??
      (from && box?.isConnected ? placeIn(box, null, inBox) : null);
    if (near) return near;
    // What was taken off the page still holds its text, so more of it can be
    // read this once: a reply may say the same thing twice. Not where the update
    // wrote into it first.
    const size = node instanceof Text ? node.length : node.childNodes.length;
    const held = offset <= size ? textTo(message.contains(node) ? message : node.getRootNode(), node, offset) : "";
    const longest = held.endsWith(lead) ? held : lead;
    const id = end.id ?? this.props.landed;
    const landed = id ? root.querySelector(`[data-event-id="${CSS.escape(id)}"]`) : null;
    return (message.isConnected ? placeIn(message, null, longest) : null) ?? (landed && placeIn(landed, null, longest));
  }
}

type Place = { node: Node; offset: number };

/// How many text nodes back an end's `lead` reaches. This is read on every
/// update while something is selected, so it can't be all of a long reply; and
/// it is well past the end of one that an update may draw again.
const LEAD = 200;

function endOf(root: HTMLElement, node: Node, offset: number): End {
  const element = node instanceof Element ? node : node.parentElement;
  const message = element && root.contains(element) ? element.closest(`[${PREVIEW}], [data-event-id]`) : null;
  if (!message) return { node, offset, message: null, id: null, from: null, lead: "", box: null, inBox: "" };
  const walker = document.createTreeWalker(message, NodeFilter.SHOW_TEXT);
  walker.currentNode = node;
  let from: Text | null = null;
  for (let i = 0; i < LEAD; i++) {
    from = walker.previousNode() as Text | null;
    if (!from) break;
  }
  let box: Element | null = null;
  for (let el = element; from && el && el !== message && !el.contains(from); el = el.parentElement) box = el;
  return {
    node,
    offset,
    message,
    id: message.getAttribute("data-event-id"),
    from,
    lead: textTo(from ?? message, node, offset),
    box,
    inBox: box ? textTo(box, node, offset) : "",
  };
}

function textTo(from: Node, node: Node, offset: number): string {
  const range = document.createRange();
  range.setStart(from, 0);
  range.setEnd(node, offset);
  return range.toString();
}

/// The place in `message` that `lead` leads up to, looked for from `from` on.
function placeIn(message: Element, from: Text | null, lead: string): Place | null {
  const rest = document.createRange();
  rest.selectNodeContents(message);
  if (from) rest.setStart(from, 0);
  let left = carryOffset(lead, rest.toString());
  if (left === null) return null;
  const walker = document.createTreeWalker(message, NodeFilter.SHOW_TEXT);
  if (from) walker.currentNode = from;
  for (let node = from ?? walker.nextNode(); node; node = walker.nextNode()) {
    const length = node.nodeValue?.length ?? 0;
    if (left <= length) return { node, offset: left };
    left -= length;
  }
  return null;
}
