import { useCallback, useEffect, useRef, useState } from "react";

import type { Assistants, Reach } from "@/lib/assistants";
import { invoke, LOCAL } from "@/lib/transport";

/// The assistants connected to the account this app is signed in to. Null
/// until the site answers, signed out, and while it runs no MCP service. Read
/// again when the window comes back, since connecting one happens in the
/// assistant and the browser.
export function useAssistants(account: string | null) {
  const [found, setFound] = useState<Assistants | null>(null);
  const [error, setError] = useState<{ id: string; said: string } | null>(null);
  // What the site last said, to go back to when a change fails: a tick that
  // never landed must not look like access.
  const saved = useRef<Assistants | null>(null);
  // Writes go out one at a time, or two quick ticks could land in either
  // order, and a read while one is out would undo it on screen.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const waiting = useRef(0);
  // Counts changes made, since a read sent before one can land after it saved.
  const changes = useRef(0);
  const current = useRef(account);
  current.current = account;

  const load = useCallback(async () => {
    if (!account || waiting.current) return;
    const before = changes.current;
    try {
      const now = await invoke<Assistants>("mcp_assistants", {}, LOCAL);
      if (waiting.current || changes.current !== before || current.current !== account) return;
      saved.current = now;
      setFound(now);
    } catch (e) {
      // Any other failure keeps what is on screen.
      if (current.current === account && ["not_found", "signed_out"].includes(String(e))) setFound(null);
    }
  }, [account]);

  useEffect(() => {
    saved.current = null;
    setFound(null);
    setError(null);
    void load();
    const back = () => void load();
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, [load]);

  const change = (id: string, next: (all: Assistants) => Assistants, cmd: string, args: Record<string, unknown>) => {
    setError(null);
    setFound((all) => all && next(all));
    waiting.current += 1;
    changes.current += 1;
    queue.current = queue.current
      .then(() => invoke(cmd, args, LOCAL))
      .then(() => {
        saved.current = saved.current && next(saved.current);
      })
      .catch((e) => {
        setFound(saved.current);
        setError({ id, said: String(e) === "not_found" ? "It is no longer connected" : String(e) });
      })
      .finally(() => {
        waiting.current -= 1;
        void load();
      });
  };

  return {
    found,
    error,
    setServers: (id: string, servers: Reach) =>
      change(
        id,
        (all) => ({ ...all, assistants: all.assistants.map((a) => (a.id === id ? { ...a, servers } : a)) }),
        "mcp_set_servers",
        { id, servers },
      ),
    signOut: (id: string) =>
      change(id, (all) => ({ ...all, assistants: all.assistants.filter((a) => a.id !== id) }), "mcp_sign_out", { id }),
  };
}
