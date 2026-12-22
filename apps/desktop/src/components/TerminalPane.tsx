import { useEffect, useLayoutEffect, useRef } from "react";

import { attach, liveFor, releaseKeys, rest, themeFor, useTerminalTabs, wake, type Live } from "@/lib/terminal";
import type { ServerId } from "@/lib/transport";

/// Puts the terminal's emulator in `box`, waking it where it slept, and
/// draws the server's screen into a fresh one.
function show(live: Live, box: HTMLDivElement, outside: boolean) {
  live.outside = outside;
  const engine = wake(live, themeFor(box));
  if (engine.el.parentElement !== box) box.replaceChildren(engine.el);
  // Sized before the attach, so a new shell starts at the box's size.
  engine.fit();
  if (!live.attached) void attach(live);
  return engine;
}

/// One terminal, drawn into this box. The emulator outlives the pane: it is
/// moved in on mount and out on unmount, so switching tabs or sessions keeps
/// its screen, scrollback and selection, until it has been off screen a while.
export function TerminalPane({
  server,
  row,
  shell = row,
  home,
  n,
  active,
  outside = false,
}: {
  server: ServerId;
  /// The row whose tab this is, which takes the keys typed as it opens.
  row: string;
  /// The session the shell belongs to, where that is not the row: a task's
  /// own terminal in its bot's row.
  shell?: string;
  home: boolean;
  /// Which of the row's terminals of its kind on that machine.
  n: number;
  active: boolean;
  /// Links open in the system browser, for a pane no session's browser sits beside.
  outside?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    // Looked up each time: a terminal that slept comes back as a new one.
    const live = () => liveFor(server, shell, home, n);
    // The box wears the grid's colour, so its padding and the part-cell left
    // over at the edges draw no seam against it.
    const paint = () => {
      const theme = themeFor(el);
      live().engine?.setTheme(theme);
      el.style.background = theme.background ?? "";
    };
    paint();
    const observer = new ResizeObserver(() => live().engine?.fit());
    observer.observe(el);
    // The app's palette and mode move under it.
    const retheme = new MutationObserver(paint);
    retheme.observe(document.documentElement, { attributes: true });
    return () => {
      observer.disconnect();
      retheme.disconnect();
      const gone = live();
      gone.engine?.el.remove();
      rest(gone);
    };
  }, [server, shell, home, n]);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const live = liveFor(server, shell, home, n);
    if (!active) return rest(live);
    const engine = show(live, el, outside);
    engine.focus();
    releaseKeys(row, live);
    // Again once the view is drawn, should anything take it during the switch:
    // keys then went nowhere until the reader clicked in.
    const frame = requestAnimationFrame(() => live.engine?.focus());
    return () => {
      cancelAnimationFrame(frame);
      rest(live);
    };
  }, [active, server, row, shell, home, n, outside]);

  return <div ref={box} className="min-h-0 flex-1 overflow-hidden rounded-b-[8px] px-3 py-2 text-foreground" />;
}

/// The row's lit terminal. Only it is mounted: the others' emulators wait
/// outside the page, still taking output, and sleep after a while.
export default function TerminalView({ row, active, onEmpty }: { row: string; active: boolean; onEmpty: () => void }) {
  const { tabs, lit } = useTerminalTabs(row);
  const tab = tabs.find((t) => t.key === lit) ?? null;
  // Closed from elsewhere — another client, the session settled — while on screen.
  useEffect(() => {
    if (active && !tab) onEmpty();
  }, [active, tab, onEmpty]);
  if (!tab) return null;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <TerminalPane
        key={`${tab.server}|${tab.key}`}
        server={tab.server}
        row={row}
        shell={tab.session}
        home={tab.home}
        n={tab.n}
        active={active}
      />
    </div>
  );
}
