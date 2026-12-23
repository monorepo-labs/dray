import { channel } from "@/lib/channel";
import { IS_LINUX } from "@/lib/platform";
import { listen } from "@/lib/transport";

/// Whether other windows cover this one whole. A Mac's webview reads as hidden
/// then, and Linux's has to be told (`report_covered`).
let covered = false;
const coverMoved = channel<void>();
if (IS_LINUX)
  void listen<boolean>("window_covered", (e) => {
    covered = e.payload;
    coverMoved.emit();
  }).catch(() => {});

export type Clock = {
  /// Has it tick again, where `tick` had put it to sleep.
  wake: () => void;
  running: () => boolean;
  stop: () => void;
};

/// Calls `tick` with the seconds since the last one, about `rate()` times a
/// second, only while `el` is on screen and the window is showing, and only
/// until `tick` answers false. Nothing is scheduled otherwise: a timer that woke
/// only to skip would still wake. `back` is the first tick after such a gap.
export function whileSeen(el: Element, rate: () => number, tick: (dt: number, back: boolean) => boolean): Clock {
  let seen = false;
  let timer = 0;
  let raf = 0;
  let last = 0;

  const running = () => timer !== 0 || raf !== 0;
  const draw = (now: number) => {
    const fps = rate();
    // A 120 Hz display is drawn every other frame.
    if (last && now - last < 1000 / fps - 4) return void (raf = requestAnimationFrame(draw));
    raf = 0;
    const dt = last ? Math.min(Math.max(0.25, 2 / fps), (now - last) / 1000) : 1 / fps;
    const back = !last;
    last = now;
    if (tick(dt, back)) wait();
    else last = 0;
  };
  // Asked for a little early, so the frame lands on the display's own beat. With
  // every beat wanted, a timer could only miss one.
  const wait = () => {
    if (rate() >= 60) return void (raf = requestAnimationFrame(draw));
    timer = window.setTimeout(() => {
      timer = 0;
      raf = requestAnimationFrame(draw);
    }, 1000 / rate() - 8);
  };
  const rest = () => {
    clearTimeout(timer);
    cancelAnimationFrame(raf);
    timer = raf = last = 0;
  };
  const wake = () => {
    if (seen && !document.hidden && !covered && !running()) raf = requestAnimationFrame(draw);
  };
  const check = () => (seen && !document.hidden && !covered ? wake() : rest());

  const watch = new IntersectionObserver((entries) => {
    seen = entries[entries.length - 1].isIntersecting;
    check();
  });
  watch.observe(el);
  document.addEventListener("visibilitychange", check);
  const unlisten = coverMoved.subscribe(check);
  return {
    wake,
    running,
    stop: () => {
      seen = false;
      rest();
      watch.disconnect();
      unlisten();
      document.removeEventListener("visibilitychange", check);
    },
  };
}

/// Calls `work` once a frame, on `whileSeen`'s terms, until it answers true, and
/// never again: a clock left standing would tick on the page's next return.
export function untilDone(el: Element, work: () => boolean): () => void {
  const clock = whileSeen(el, () => 60, () => {
    const done = work();
    if (done) clock.stop();
    return !done;
  });
  return clock.stop;
}
