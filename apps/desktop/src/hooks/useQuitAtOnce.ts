import { useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";

import { chordFor } from "@/hooks/useShortcuts";
import { chordFromKey, offered, sameChord } from "@/lib/shortcuts";
import { invoke, listen } from "@/lib/transport";

/// While `active`, a quit — the window's close button, ⌘Q — quits at once,
/// the way the quit dialog's Quit does, leaving the server running.
///
/// For the screens drawn instead of the app or over it, onboarding and the
/// sign-in gate: the dialog lives in the app, so there it was either not
/// mounted or hidden behind them, and only a second close got out. Agents
/// run in the background server, so quitting at once stops none of them.
///
/// Linux's Ctrl+Q is heard here too, on `window` in capture: these screens
/// keep every key from the app, whose own listener is `QuitDialog`'s.
export function useQuitAtOnce(active: boolean) {
  useEffect(() => {
    if (!active) return;
    const unlisten = listen("quit_requested", () => void invoke("confirm_quit", { stopSessions: false }));
    const onKeyDown = (e: KeyboardEvent) => {
      const quit = chordFor("quit");
      const pressed = e.metaKey ? null : chordFromKey(e);
      if (!quit || !pressed || !sameChord(quit, pressed)) return;
      e.preventDefault();
      void getCurrentWindow().close();
    };
    if (offered("quit")) window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      void unlisten.then((f) => f());
    };
  }, [active]);
}
