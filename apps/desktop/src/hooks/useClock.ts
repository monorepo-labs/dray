import { useSyncExternalStore } from "react";

import { channel } from "@/lib/channel";

/// Well inside a minute, the finest thing a row's time says.
const TICK_MS = 10_000;

const ticked = channel<void>();
let watching = 0;
let timer: ReturnType<typeof setInterval> | undefined;

function subscribe(listener: () => void): () => void {
  const off = ticked.subscribe(listener);
  if (watching++ === 0) timer = setInterval(() => ticked.emit(), TICK_MS);
  return () => {
    off();
    if (--watching === 0) clearInterval(timer);
  };
}

/// What `read` makes of the time now, asked again on a tick every reader
/// shares. The component redraws only when the answer moved, so `read` must
/// answer a primitive.
export function useClock<T extends string | number | boolean>(read: () => T): T {
  return useSyncExternalStore(subscribe, read, read);
}
