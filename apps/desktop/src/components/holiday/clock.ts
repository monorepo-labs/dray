/// Calls `tick` with the seconds since the last one, about `rate()` times a
/// second, only while `el` is on screen and the window is showing. Nothing is
/// scheduled otherwise: a timer that woke only to skip would still wake. `back`
/// is the first since it was out of sight.
export function whileSeen(el: Element, rate: () => number, tick: (dt: number, back: boolean) => void): () => void {
  let seen = false;
  let timer = 0;
  let raf = 0;
  let last = 0;

  const draw = (now: number) => {
    raf = 0;
    const fps = rate();
    const dt = last ? Math.min(Math.max(0.1, 2 / fps), (now - last) / 1000) : 1 / fps;
    const back = !last;
    last = now;
    tick(dt, back);
    wait();
  };
  // Asked for a little early, so the frame lands on the display's own beat.
  const wait = () => {
    timer = window.setTimeout(() => (raf = requestAnimationFrame(draw)), 1000 / rate() - 8);
  };
  const stop = () => {
    clearTimeout(timer);
    cancelAnimationFrame(raf);
    timer = raf = last = 0;
  };
  const check = () => {
    const live = seen && !document.hidden;
    if (!live) stop();
    else if (!timer && !raf) raf = requestAnimationFrame(draw);
  };

  const watch = new IntersectionObserver((entries) => {
    seen = entries[entries.length - 1].isIntersecting;
    check();
  });
  watch.observe(el);
  document.addEventListener("visibilitychange", check);
  return () => {
    stop();
    watch.disconnect();
    document.removeEventListener("visibilitychange", check);
  };
}
