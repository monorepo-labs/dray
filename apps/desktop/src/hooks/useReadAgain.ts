import { useCallback, useEffect, useRef, useState } from "react";

import { onServerConnected } from "@/lib/servers";
import type { ServerId } from "@/lib/transport";

/// `again` moves once `server` is back after a read that called `missed`: in
/// that read's deps, it runs once more. Nothing else would, the read having
/// failed and nothing it follows having moved.
export function useReadAgain(server: ServerId): { again: number; missed: () => void } {
  const [again, setAgain] = useState(0);
  const waiting = useRef(false);

  useEffect(
    () =>
      onServerConnected((id) => {
        if (id !== server || !waiting.current) return;
        waiting.current = false;
        setAgain((n) => n + 1);
      }),
    [server],
  );

  return { again, missed: useCallback(() => void (waiting.current = true), []) };
}
