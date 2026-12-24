import { useCallback, useEffect, useRef, useState } from "react";

import { invoke } from "@/lib/transport";

export type VoiceModel = { state: "missing" | "downloading" | "ready" | "failed"; done: number; total: number };

/// The island's voice model: read on arrival, followed while it downloads, and
/// fetched by `want`. `onFailed` hears a download that failed, so the switch
/// goes off and turning it on again is the retry.
export function useIslandVoice(onFailed: () => void) {
  const [model, setModel] = useState<VoiceModel | null>(null);
  const failed = useRef(onFailed);
  failed.current = onFailed;
  // A read out while the reader asks again still carries the last failure, and
  // would switch the retry off: one from before the ask is dropped, and one
  // after it waits for the download to have started.
  const ask = useRef(0);
  const started = useRef<Promise<void>>(Promise.resolve());

  const downloading = model?.state === "downloading";
  useEffect(() => {
    let live = true;
    const read = async () => {
      await started.current;
      const mine = ask.current;
      const now = await invoke<VoiceModel>("island_voice_model").catch(() => null);
      if (!live || !now || mine !== ask.current) return;
      setModel(now);
      if (now.state === "failed") failed.current();
    };
    void read();
    if (!downloading) return () => void (live = false);
    const timer = setInterval(() => void read(), 1000);
    return () => {
      live = false;
      clearInterval(timer);
    };
  }, [downloading]);

  /// Fetches the model unless it is here or on its way. Asked fresh: it may
  /// have gone since this page read it.
  const want = useCallback(async () => {
    ask.current++;
    const now = await invoke<VoiceModel>("island_voice_model");
    if (now.state === "ready") return setModel(now);
    started.current = invoke("download_island_voice_model").then(
      () => {},
      (err) => console.warn("[island]", err),
    );
    setModel((m) => ({ state: "downloading", done: 0, total: m?.total ?? 0 }));
  }, []);

  const remove = useCallback(() => {
    setModel((m) => m && { ...m, state: "missing", done: 0 });
    invoke("delete_island_voice_model").catch((err) => console.warn("[island]", err));
  }, []);

  return { model, downloading, want, remove };
}
