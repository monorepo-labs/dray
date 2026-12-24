/// Which of `count` controls Tab goes to from the one at `at`, round from the
/// last to the first; -1 is focus on none of them.
export function nextStop(at: number, count: number, back: boolean): number {
  if (at < 0) return back ? count - 1 : 0;
  return (at + (back ? -1 : 1) + count) % count;
}

type Key = Pick<KeyboardEvent, "key" | "code" | "shiftKey" | "target" | "preventDefault" | "stopPropagation">;

/// A key pressed while the sign-in gate covers the app, which hears none of
/// them. The gate's own controls keep what the browser does with one, and Tab
/// walks those alone, in from wherever focus was: left to the browser it walks
/// the app underneath.
export function gateKey(e: Key, gate: Element | null) {
  const inside = gate?.contains(e.target as Node | null) ?? false;
  // WebKitGTK names Shift+Tab's key otherwise, its code still Tab.
  const tab = e.key === "Tab" || e.code === "Tab";
  e.stopPropagation();
  if (inside && !tab) return;
  e.preventDefault();
  if (!gate || !tab) return;
  const stops = [...gate.querySelectorAll<HTMLElement>("button:not([disabled])")];
  // WebKit draws no ring for a script's focus once a click opened the gate.
  stops[nextStop(stops.indexOf(e.target as HTMLElement), stops.length, e.shiftKey)]?.focus({ focusVisible: true });
}
