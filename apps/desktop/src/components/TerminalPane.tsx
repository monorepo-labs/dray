import { useEffect, useLayoutEffect, useRef } from "react";

import { attach, liveFor, releaseKeys, themeFor, useTerminalTabs } from "@/lib/terminal";
import type { ServerId } from "@/lib/transport";

/// One terminal, drawn into this box. The emulator outlives the pane: it is
/// moved in on mount and out on unmount, so switching tabs or sessions keeps
/// its screen, scrollback and selection.
function TerminalPane({
  server,
  row,
  home,
  active,
}: {
  server: ServerId;
  /// The session whose terminal this is.
  row: string;
  home: boolean;
  active: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const live = liveFor(server, row, home, themeFor(el));
    // The box wears the grid's colour, so its padding and the part-cell left
    // over at the edges draw no seam against it.
    const paint = () => {
      const theme = themeFor(el);
      live.engine.setTheme(theme);
      el.style.background = theme.background ?? "";
    };
    paint();
    el.appendChild(live.engine.el);
    // Sized before the attach, so a new shell starts at the box's size.
    live.engine.fit();
    if (!live.attached) void attach(live);
    const observer = new ResizeObserver(() => live.engine.fit());
    observer.observe(el);
    // The app's palette and mode move under it.
    const retheme = new MutationObserver(paint);
    retheme.observe(document.documentElement, { attributes: true });
    return () => {
      observer.disconnect();
      retheme.disconnect();
      live.engine.el.remove();
    };
  }, [server, row, home]);

  useEffect(() => {
    if (!box.current) return;
    const live = liveFor(server, row, home, themeFor(box.current));
    live.engine.setVisible(active);
    if (!active) return;
    live.engine.fit();
    live.engine.focus();
    releaseKeys(row, live);
    // Again once the view is drawn, should anything take it during the switch:
    // keys then went nowhere until the reader clicked in.
    const frame = requestAnimationFrame(() => live.engine.focus());
    return () => {
      cancelAnimationFrame(frame);
      live.engine.setVisible(false);
    };
  }, [active, server, row, home]);

  return <div ref={box} className="min-h-0 flex-1 overflow-hidden rounded-b-[8px] px-3 py-2 text-foreground" />;
}

/// The row's lit terminal. Only it is mounted: the others' emulators wait
/// outside the page, still taking output.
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
      <TerminalPane key={`${tab.server}|${tab.key}`} server={tab.server} row={row} home={tab.home} active={active} />
    </div>
  );
}
