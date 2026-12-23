import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import dark from "./atlas-dark.webp";
import light from "./atlas-light.webp";
import atlas from "./atlas.json";
import { whileSeen } from "./clock";
import HolidayScene from "./HolidayScene";
import { CORNER, makeIce, Rime } from "./rime";
import { type Rect, Stage } from "./stage";
import { useStillness } from "./useStillness";
import { type Atlas, World } from "./world";

/// Drawn no oftener than this, on a display that asks for more.
const FRAME = 1000 / 60;
/// The frost needs no more than this to keep up with a hand.
const FROST = 1 / 40;
/// A page left this soon after a send went because of it.
const SENT = 2000;

const pictures = new Map<string, Promise<HTMLImageElement>>();
function load(src: string) {
  let got = pictures.get(src);
  if (!got) {
    const img = new Image();
    img.src = src;
    got = img.decode().then(() => img);
    pictures.set(src, got);
    got.catch(() => pictures.delete(src));
  }
  return got;
}

type Props = { on: boolean; byHand: boolean };

/// The Christmas scene at the foot of the new task page, alive: it plays as the
/// page opens, rests, and answers the cursor from then on. Nothing wants a
/// click. A machine with no GPU, or a reader who asked for less motion, gets
/// `HolidayScene`'s still picture instead.
export default function HolidayAlive(props: Props) {
  const still = useStillness();
  const [failed, setFailed] = useState(false);
  if (still || failed) return <HolidayScene {...props} />;
  return <Living {...props} onFail={() => setFailed(true)} />;
}

function Living({ on, byHand, onFail }: Props & { onFail: () => void }) {
  const night = useTheme().resolvedMode === "dark";
  const root = useRef<HTMLDivElement>(null);
  const show = useRef<Show | null>(null);
  const [up, setUp] = useState(false);

  const now = useRef({ night, on, byHand, onFail });
  now.current = { night, on, byHand, onFail };
  // Before the page's own nodes go: the last gust needs the card still there.
  useLayoutEffect(() => {
    const made = Show.start(root.current!, { ...now.current, onUp: () => setUp(true) });
    if (!made) return now.current.onFail();
    show.current = made;
    return () => {
      show.current = null;
      made.stop();
    };
  }, []);
  useEffect(() => show.current?.theme(night), [night]);
  useEffect(() => show.current?.turn(on), [on]);

  return (
    <div
      ref={root}
      aria-hidden
      data-holiday-scene=""
      className="pointer-events-none absolute inset-0 -z-10 transition-opacity duration-[900ms] ease-out"
      style={{ opacity: on && up ? 1 : 0 }}
    />
  );
}

type Options = { night: boolean; on: boolean; byHand: boolean; onUp: () => void };

/// Everything that moves, outside React. It asks for a frame only while there
/// is something to draw: at rest there is no timer and no loop.
class Show {
  private canvas: HTMLCanvasElement;
  private glass = document.createElement("div");
  private stage: Stage;
  private world = new World(atlas as unknown as Atlas, true);
  private rime: Rime | null = null;
  private frost = 0;
  private raf = 0;
  private last = 0;
  private live = true;
  private shown = false;
  private moved = true;
  private sent = 0;
  private box = { left: 0, top: 0, w: 0, h: 0 };
  private pointer: { x: number; y: number } | null = null;
  private form: Element | null = null;
  private page: HTMLElement;
  private ends: (() => void)[] = [];
  private watch: ResizeObserver;

  static start(root: HTMLElement, o: Options): Show | null {
    const canvas = document.createElement("canvas");
    const stage = Stage.on(canvas);
    return stage && new Show(root, o, canvas, stage);
  }

  private constructor(
    private root: HTMLElement,
    private o: Options,
    canvas: HTMLCanvasElement,
    stage: Stage,
  ) {
    this.canvas = canvas;
    this.stage = stage;
    this.page = root.parentElement!;
    canvas.className = "absolute inset-0 size-full max-w-none";
    this.glass.className = "absolute bottom-0 left-0 overflow-hidden";
    root.append(canvas, this.glass);

    this.watch = new ResizeObserver(() => {
      this.moved = true;
      this.wake();
    });
    this.watch.observe(root);
    const listen = (on: EventTarget, name: string, run: (e: Event) => void, how: AddEventListenerOptions = {}) => {
      on.addEventListener(name, run, how);
      this.ends.push(() => on.removeEventListener(name, run, how));
    };
    listen(this.page, "scroll", () => ((this.moved = true), this.wake()), { capture: true, passive: true });
    listen(this.page, "submit", () => (this.sent = performance.now()), { capture: true });
    // Heard on the page and never taken: the cursor anywhere else wakes
    // nothing, and the composer keeps every click.
    listen(this.page, "pointermove", (e) => this.point(e as PointerEvent), { passive: true });
    listen(this.page, "pointerleave", () => this.point(null));
    listen(document, "visibilitychange", () => {
      this.last = 0;
      this.rime?.redraw();
      this.wake();
    });

    void this.picture();
    const tile = makeIce(0);
    if (tile) this.freeze(tile);
    else {
      const made = whileSeen(root, () => 60, () => {
        const ice = makeIce(4);
        if (ice) this.freeze(ice);
        return !ice;
      });
      this.ends.push(made.stop);
    }
  }

  private async picture() {
    const { night } = this.o;
    const img = await load(night ? dark : light).catch(() => null);
    if (!img || !this.live || night !== this.o.night) return;
    this.stage.load(img, night);
    this.world.night = night;
    this.shown = true;
    this.wake();
    this.o.onUp();
  }

  private freeze(tile: Uint8Array) {
    const canvas = document.createElement("canvas");
    canvas.className = "absolute bottom-0 left-0 max-w-none";
    this.glass.append(canvas);
    this.rime = new Rime(canvas, tile, this.o.night, 0);
    this.moved = true;
    this.box.w = 0;
    this.wake();
  }

  theme(night: boolean) {
    if (night === this.o.night) return;
    this.o.night = night;
    this.rime?.theme(night);
    void this.picture();
  }
  turn(on: boolean) {
    if (on === this.o.on) return;
    this.o.on = on;
    this.rime?.thaw(!on);
    this.wake();
  }

  private point(e: PointerEvent | null) {
    const { left, top, w, h } = this.box;
    const at = e && { x: e.clientX - left, y: h - (e.clientY - top) };
    const on = at && at.x >= 0 && at.y >= 0 && at.x <= w && at.y <= h ? at : null;
    if (!on && !this.pointer) return;
    this.pointer = on;
    this.wake();
  }

  private wake() {
    if (this.raf || !this.live || document.hidden) return;
    this.root.dataset.awake = "";
    this.raf = requestAnimationFrame(this.frame);
  }

  private frame = (now: number) => {
    this.raf = 0;
    if (!this.live) return;
    // A 120 Hz display is drawn every other frame.
    if (this.last && now - this.last < FRAME - 4) return void (this.raf = requestAnimationFrame(this.frame));
    const dt = this.last ? Math.min(0.05, (now - this.last) / 1000) : 1 / 60;
    this.last = now;
    if (this.moved) this.measure();
    if (this.shown && this.box.w) {
      this.world.point(this.pointer);
      this.world.step(dt);
      this.world.draw(this.stage);
    }
    const cold = this.chill(dt);
    if (this.world.awake || cold || !this.shown) return void (this.raf = requestAnimationFrame(this.frame));
    this.last = 0;
    delete this.root.dataset.awake;
  };

  /// The frost in the corner, which the cursor melts there and nowhere else.
  private chill(dt: number): boolean {
    const { rime, pointer: at } = this;
    if (!rime || !this.box.w) return false;
    this.frost += dt;
    if (this.frost < FROST) return true;
    rime.point(at && at.x < 150 && at.y < 110 ? { x: at.x, y: this.box.h - at.y } : null);
    rime.step(this.frost);
    this.frost = 0;
    const all = rime.busy();
    const [w, h] = all ? ["100%", "100%"] : [`${CORNER.x}px`, `${CORNER.y}px`];
    if (this.glass.style.width !== w) Object.assign(this.glass.style, { width: w, height: h });
    return all;
  }

  private measure() {
    const [w, h] = [this.root.clientWidth, this.root.clientHeight];
    if (w < 60 || h < 60) return;
    this.moved = false;
    const at = this.root.getBoundingClientRect();
    const was = this.box;
    this.box = { left: at.left, top: at.top, w, h };
    if (w !== was.w || h !== was.h) {
      const scale = window.devicePixelRatio || 1;
      this.stage.resize(w, h, scale);
      this.world.resize(w, h);
      this.rime?.resize(w, h, Math.max(2, scale));
    }
    if (!this.form?.isConnected) {
      if (this.form) this.watch.unobserve(this.form);
      this.form = this.page.querySelector("[data-wordmark]")?.closest("form") ?? null;
      if (this.form) this.watch.observe(this.form);
    }
    const within = (el: Element): Rect => {
      const b = el.getBoundingClientRect();
      return { x: b.left - at.left, y: b.top - at.top, w: b.width, h: b.height };
    };
    const words = this.form && within(this.form);
    const button = this.page.querySelector("[data-holiday-toggle]");
    this.world.words = words && { ...words, y: h - words.y - words.h };
    this.rime?.keepClear([...(words ? [{ ...words, near: 105 }] : []), ...(button ? [{ ...within(button), near: 34 }] : [])]);
  }

  stop() {
    this.live = false;
    cancelAnimationFrame(this.raf);
    this.watch.disconnect();
    for (const end of this.ends) end();
    this.rime?.dispose();
    if (this.shown && this.o.on && this.sent && performance.now() - this.sent < SENT) this.blowAway();
    else this.stage.dispose();
  }

  /// The task is off: a gust takes the scene with it, in under a second, behind
  /// whatever the card shows next. Then nothing of it is left.
  private blowAway() {
    const { page, canvas, world, stage } = this;
    const { isolation, position } = page.style;
    Object.assign(page.style, { isolation: "isolate", position: "relative" });
    canvas.className = "pointer-events-none absolute inset-0 size-full max-w-none";
    canvas.style.zIndex = "-10";
    page.append(canvas);
    world.point(null);
    world.leave();
    let last = 0;
    const done = () => {
      canvas.remove();
      Object.assign(page.style, { isolation, position });
      stage.dispose();
    };
    const frame = (now: number) => {
      const dt = last ? Math.min(0.05, (now - last) / 1000) : 1 / 60;
      last = now;
      world.step(dt);
      if (world.left <= 0 || !page.isConnected) return done();
      world.draw(stage);
      canvas.style.opacity = String(world.left);
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
    // Out of sight no frame comes, and it must not wait there.
    setTimeout(() => canvas.isConnected && done(), 1600);
  }
}
