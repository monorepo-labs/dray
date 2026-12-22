/// Swipe right on a message to reply, read off DOM `wheel` events.
///
/// Unlike the sidebar's swipe (`swipe.ts`), this takes no step a misread could
/// repeat: it fires once, past a distance, and ignores the rest of the
/// gesture. So guessing a gesture's edges from timing, the route #445 took out
/// of the sidebar, only ever costs a swipe that does nothing — never one that
/// fires twice. It also gives the slide every frame, which AppKit's swipe
/// events, sent through the app rather than the page, would lag.

/// A wheel this long after the last one starts a new gesture. Fingers and the
/// momentum after them both send at display rate, so a gesture has no gap
/// this long until it is over.
export const GESTURE_GAP_MS = 150;

/// Movement, in scroll pixels, read before a gesture's axis is decided.
export const AXIS_PX = 8;

/// Rightward travel, in scroll pixels, that fires the reply. A deliberate
/// swipe on a Mac trackpad sends 100–300, a nudge under 30.
export const FIRE_TRAVEL = 70;

/// How far the message slides at the moment it fires, in CSS pixels.
export const FIRE_OFFSET = 44;

/// What a swipe target is told. `travel` is never negative.
export type SwipeSink<T> = {
  move(owner: T, travel: number): void;
  fire(owner: T): void;
  /// Back to rest: the gesture ended, fired or turned away.
  settle(owner: T): void;
};

type Gesture<T> = {
  owner: T | null;
  last: number;
  axis: "undecided" | "x" | "y";
  /// Absolute movement on each axis, for the axis lock and the drift guard.
  ax: number;
  ay: number;
  travel: number;
  moved: boolean;
  /// Fired or refused: the rest of the gesture is ignored.
  done: boolean;
};

/// The gesture state machine, free of the DOM. `dx` is positive for fingers
/// moving right; `owner` is what the gesture would reply to, read once at its
/// start, or null for none.
export function swipeTracker<T>(sink: SwipeSink<T>) {
  let g: Gesture<T> | null = null;

  const settle = (s: Gesture<T>) => {
    if (s.owner !== null && s.moved) sink.settle(s.owner);
    s.moved = false;
  };

  return {
    wheel(t: number, dx: number, dy: number, owner: () => T | null) {
      if (g && t - g.last > GESTURE_GAP_MS) this.end();
      if (!g) {
        const o = owner();
        g = { owner: o, last: t, axis: "undecided", ax: 0, ay: 0, travel: 0, moved: false, done: o === null };
      }
      g.last = t;
      if (g.done || g.owner === null) return;
      g.ax += Math.abs(dx);
      g.ay += Math.abs(dy);
      g.travel = Math.max(0, g.travel + dx);
      if (g.axis === "undecided") {
        if (g.ax + g.ay < AXIS_PX) return;
        // Twice as far across as down, so a scroll drifting sideways never
        // reads as a swipe.
        g.axis = g.ax >= 2 * g.ay ? "x" : "y";
        if (g.axis === "y") {
          g.done = true;
          return;
        }
      } else if (g.ay > Math.max(2 * AXIS_PX, g.ax / 2)) {
        // Turned into a scroll partway.
        g.done = true;
        settle(g);
        return;
      }
      // A swipe left never leaves rest.
      if (!g.moved && g.travel === 0) return;
      g.moved = true;
      sink.move(g.owner, g.travel);
      if (g.travel >= FIRE_TRAVEL) {
        g.done = true;
        sink.fire(g.owner);
        settle(g);
      }
    },
    /// The gesture is over: its gap passed with no wheel.
    end() {
      if (g) settle(g);
      g = null;
    },
  };
}

/// How far a message sits from rest at `travel`: linear to the fire point.
export function swipeOffset(travel: number): number {
  return (Math.min(travel, FIRE_TRAVEL) / FIRE_TRAVEL) * FIRE_OFFSET;
}

/// Whether a swipe starting over `el` belongs to something that scrolls
/// sideways — a diff with long lines, a wide table — rather than to the swipe.
export function scrollsSideways(el: Element | null, stop: Element) {
  for (; el && el !== stop; el = el.parentElement) {
    if (el.scrollWidth <= el.clientWidth) continue;
    const { overflowX } = getComputedStyle(el);
    if (overflowX === "auto" || overflowX === "scroll") return true;
  }
  return false;
}
