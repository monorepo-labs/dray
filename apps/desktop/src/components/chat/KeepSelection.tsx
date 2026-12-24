import { Component, type ReactNode, type RefObject } from "react";

import { carryOffset } from "@/lib/keepSelection";

/// Marks the reply still streaming, for a selection inside it.
export const PREVIEW = "data-reply-preview";

/// One end of the selection: where it is, and where in its message's text.
type End = { node: Node; offset: number; message: Element | null; id: string | null; text: string; at: number };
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
    if (from && to) selection.setBaseAndExtent(from.node, from.offset, to.node, to.offset);
  }

  render() {
    return this.props.children;
  }

  place(root: HTMLElement, end: End): { node: Node; offset: number } | null {
    if (!end.message) return end.node.isConnected ? end : null;
    const id = end.id ?? this.props.landed;
    const drawn = [
      end.message.isConnected ? end.message : null,
      id ? root.querySelector(`[data-event-id="${CSS.escape(id)}"]`) : null,
    ];
    for (const message of drawn) {
      const at = message && carryOffset(end.text, end.at, message.textContent ?? "");
      if (message && at !== null) return textAt(message, at);
    }
    return null;
  }
}

function endOf(root: HTMLElement, node: Node, offset: number): End {
  const element = node instanceof Element ? node : node.parentElement;
  const message = element && root.contains(element) ? element.closest(`[${PREVIEW}], [data-event-id]`) : null;
  if (!message) return { node, offset, message: null, id: null, text: "", at: 0 };
  const before = document.createRange();
  before.setStart(message, 0);
  before.setEnd(node, offset);
  const at = before.toString().length;
  return { node, offset, message, id: message.getAttribute("data-event-id"), text: message.textContent ?? "", at };
}

/// The text node of `message` holding its offset `at`, and the offset in it.
function textAt(message: Element, at: number): { node: Node; offset: number } | null {
  const walker = document.createTreeWalker(message, NodeFilter.SHOW_TEXT);
  let left = at;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const length = node.nodeValue?.length ?? 0;
    if (left <= length) return { node, offset: left };
    left -= length;
  }
  return null;
}
