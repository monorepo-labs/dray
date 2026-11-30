import { useCallback, useEffect, useRef, useState } from "react";

import { serverOfBot } from "@/lib/bots";
import { invoke, listen } from "@/lib/transport";
import type { Bot, Library } from "@/types/events";

/// A bot's Library (#1741), read from its server on `library_changed`, at the
/// end of each of its turns (which is when docs land), and once a minute.
/// Pin, add and remove answer whether they went through, and one that fails
/// leaves its reason in `error` until the next succeeds.
export function useLibrary(bot: Bot | null | undefined, busy: boolean) {
  const [library, setLibrary] = useState<Library | null>(null);
  const [error, setError] = useState<string | null>(null);
  const id = bot?.id;
  const server = bot ? serverOfBot(bot) : null;
  // A read still out for the bot before must not land in this one's list.
  const current = useRef("");
  const key = `${server}:${id}`;
  current.current = key;

  const read = useCallback(async () => {
    if (!id || !server) return;
    const lib = await invoke<Library>("list_library", { botId: id }, server).catch(() => null);
    if (lib && current.current === `${server}:${id}`) setLibrary(lib);
  }, [id, server]);

  useEffect(() => {
    setLibrary(null);
    setError(null);
    if (!server) return;
    void read();
    const changed = listen("library_changed", (e) => e.server === server && void read());
    const every = window.setInterval(() => void read(), 60_000);
    return () => {
      void changed.then((off) => off());
      window.clearInterval(every);
    };
  }, [read, server]);

  useEffect(() => {
    if (!busy) void read();
  }, [busy, read]);

  const act = useCallback(
    async (cmd: string, args: Record<string, unknown>, failed: string) => {
      if (!server || !id) return false;
      let ok = true;
      try {
        await invoke(cmd, { botId: id, ...args }, server);
        if (current.current === key) setError(null);
      } catch (e) {
        ok = false;
        if (current.current === key) setError(`${failed}: ${e instanceof Error ? e.message : String(e)}`);
      }
      await read();
      return ok;
    },
    [id, key, read, server],
  );

  return {
    library,
    error,
    setPinned: (itemKey: string, pinned: boolean) =>
      act("set_library_pinned", { key: itemKey, pinned }, pinned ? "Couldn't pin it" : "Couldn't unpin it"),
    addLink: (url: string, title: string) =>
      act("add_library_link", { url, title: title.trim() || null }, "Couldn't add it"),
    removeLink: (linkId: string) => act("remove_library_link", { id: linkId }, "Couldn't remove it"),
  };
}
