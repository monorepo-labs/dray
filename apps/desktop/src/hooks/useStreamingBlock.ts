import { useCallback, useLayoutEffect, useReducer, useRef } from "react";
import { flushSync } from "react-dom";

import { hasText } from "@/lib/botTranscript";
import { channel } from "@/lib/channel";
import { rememberLanded } from "@/lib/landedReply";
import { EMPTY, grow, type Reply } from "@/lib/longReply";

export type StreamingBlock = {
    index: number,
    type: "text" | "thinking" | "tool_use" | null
    /// Accumulated deltas. Prose for a text or thinking block; for a `tool_use`
    /// one it is the raw `input_json_delta` stream, which is a prefix of a JSON
    /// object rather than anything renderable — see [streamingCall](../lib/streaming.ts).
    text: string,
    /// Both set only on a `tool_use` block, from the `block_start` that opens it.
    /// The name is what the preview row renders before any argument has arrived;
    /// `callId` is the tool_use id, which the committed `tool_call_started`
    /// repeats as its `callId` and is matched on to retire this preview.
    name: string | null,
    callId: string | null,
    /// A text block's `text`, cut so that drawing it costs the same however long
    /// it is ([longReply](../lib/longReply.ts)).
    reply: Reply,
    /// Whether `text` holds more than whitespace, kept up as each delta lands.
    /// Testing `text` itself flattens the string JSC builds by appending, so a
    /// whole-text test per delta copied the reply so far 20 times a second.
    filled: boolean,
}

/// sessionId → the one in-flight block (the CLI streams start→deltas→stop
/// serially).
///
/// A module store rather than state in `useSessions`, and that is the whole of
/// #305: held there, every delta re-rendered `App` and everything under it —
/// sidebar, crew, composer, every mounted transcript — at the rate the model
/// types. Here only the preview row reads the text, and `Chat` reads nothing
/// but which kind of block is open, which changes a few times a turn.
///
/// Two copies: `live` takes every delta, `shown` is what readers see. Growth is
/// published once per animation frame, since a delta nobody could have seen
/// painted is a render spent for nothing; opening and retiring a block are
/// published at once, because those change what the transcript draws around it.
let live: Record<string, StreamingBlock> = {};
let shown = live;
let frame = 0;
const changed = channel<void>();
/// Sessions with a preview row mounted, by how many. Growth nobody draws asks
/// for no frame: on WebKit every frame is a whole rendering update whatever it
/// paints, and a reply streaming in a thread nobody had open cost one a delta.
const drawn = new Map<string, number>();

function publish() {
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
  shown = live;
  changed.emit();
}

/// A block opened. Replaces whatever the session had, as `block_start` does.
export function startStreamingBlock(
  sessionId: string,
  block: Omit<StreamingBlock, "filled" | "reply">,
) {
  live = { ...live, [sessionId]: { ...block, filled: hasText(block.text), reply: replyOf(block.type, block.text) } };
  publish();
}

/// Appends a delta to the session's open block, if it is the one the delta is
/// for. Painted on the next frame.
export function appendStreamingText(sessionId: string, index: number, text: string) {
  const cur = live[sessionId];
  if (!cur || cur.index !== index) return;
  // Deltas append; the type stays what block_start declared. Stamping "text"
  // here is what used to make streamed thinking render as assistant prose
  // until it committed.
  const type = cur.type ?? "text";
  const reply = type === "text" ? grow(cur.reply, text) : cur.reply;
  live = {
    ...live,
    [sessionId]: { ...cur, type, text: cur.text + text, reply, filled: cur.filled || hasText(text) },
  };
  // Undrawn, growth changes nothing on screen once the block holds text: its
  // kind is the only thing read, and that is settled by then.
  if (!drawn.has(sessionId) && cur.filled) {
    if (!frame) shown = live;
    return;
  }
  // Drawn in this frame and not the next one. Once a frame at most, so nothing queues.
  if (!frame) frame = requestAnimationFrame(() => flushSync(publish));
}

/// A block opened mid-reply holds all of it at once.
const replyOf = (type: StreamingBlock["type"], text: string) => (type === "text" ? grow(EMPTY, text) : EMPTY);

/// The session's open block, read at call time rather than subscribed to.
export function peekStreamingBlock(sessionId: string): StreamingBlock | null {
  return live[sessionId] ?? null;
}

/// Drops the session's preview.
export function retireStreamingBlock(sessionId: string) {
  if (!live[sessionId]) return;
  if (drawn.has(sessionId)) rememberLanded(live[sessionId].reply);
  const { [sessionId]: _, ...rest } = live;
  live = rest;
  publish();
}

/// `read` off this store, drawn again when it changes. Not `useSyncExternalStore`,
/// whose render cannot wait: a turn opens and retires a block for every row, so
/// each event drew the whole window on its own, and events landing faster than
/// that queued up behind it for minutes. An ordinary update shares its render
/// with the session commit made beside it, so a row and the preview it replaces
/// still swap in one frame, and with every other event waiting.
function useShown<T>(read: () => T, subscribe: (listener: () => void) => () => void): T {
  const [, draw] = useReducer((n: number) => n + 1, 0);
  const value = read();
  const latest = useRef({ read, value });
  useLayoutEffect(() => {
    latest.current = { read, value };
  });
  useLayoutEffect(() => {
    const check = () => {
      const now = latest.current.read();
      if (Object.is(now, latest.current.value)) return;
      latest.current.value = now;
      draw();
    };
    check();
    return subscribe(check);
  }, [subscribe]);
  return value;
}

/// The session's preview block, re-rendering at most once a frame while it
/// grows. For the row that draws it and nothing else.
export function useStreamingBlock(sessionId: string | null): StreamingBlock | null {
  const subscribe = useCallback(
    (listener: () => void) => {
      const off = changed.subscribe(listener);
      if (!sessionId) return off;
      drawn.set(sessionId, (drawn.get(sessionId) ?? 0) + 1);
      return () => {
        off();
        const n = drawn.get(sessionId)! - 1;
        if (n) drawn.set(sessionId, n);
        else drawn.delete(sessionId);
      };
    },
    [sessionId],
  );
  return useShown(() => (sessionId ? (shown[sessionId] ?? null) : null), subscribe);
}

/// Which kind of preview the session is drawing, or null when none is — the
/// question the transcript around the preview asks. A string, so a delta that
/// only grows the text leaves it equal and re-renders nothing.
///
/// A text or thinking block counts only once it holds something, as the drawn
/// preview does: an empty one draws nothing and leaves the working indicator up.
export function useStreamingKind(
  sessionId: string | null,
): "text" | "thinking" | "tool" | null {
  return useShown(() => {
    const block = sessionId ? shown[sessionId] : undefined;
    if (!block) return null;
    if (block.type === "tool_use") return block.name ? "tool" : null;
    if (!block.filled) return null;
    return block.type === "thinking" ? "thinking" : "text";
  }, changed.subscribe);
}
