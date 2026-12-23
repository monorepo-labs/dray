import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import { whileSeen } from "./clock";
import { flatContext } from "./flat";
import { Picture } from "./picture";
import { CORNER, iceTile, makeIce, Rime } from "./rime";
import { type Box, fit, Snowfall } from "./snowfall";
import { useStillness } from "./useStillness";
import dark from "./winter-dark.webp";
import light from "./winter-light.webp";

/// Snow this slow and soft looks the same at 20 frames a second as at 60, for
/// a third of the drawing. The frost keeps closer to the cursor.
const FPS = 20;
const FPS_PLAY = 40;

/// Pictures this run has loaded, which a page can open on at once.
const pictures = new Map<string, HTMLImageElement>();

async function load(src: string): Promise<HTMLImageElement> {
  const img = new Image();
  img.src = src;
  await img.decode();
  pictures.set(src, img);
  return img;
}

/// The pines, the snowmen and the snow along the foot of the new task page,
/// snow falling in front of and behind them, and the frost in the corner.
///
/// Laid inside the page's own card behind everything on it, and inert. `byHand`
/// is the reader having just turned it on, when it comes up as it went.
export default function HolidayScene({ on, byHand }: { on: boolean; byHand: boolean }) {
  const night = useTheme().resolvedMode === "dark";
  const still = useStillness();
  const root = useRef<HTMLDivElement>(null);
  const scene = useRef<Scene | null>(null);
  const [up, setUp] = useState(!byHand && pictures.has(night ? dark : light));

  // Read as a scene starts; the effects below move them after.
  const now = useRef({ night, on, grown: !byHand });
  now.current.night = night;
  now.current.on = on;
  useEffect(() => {
    const s = new Scene(root.current!, { ...now.current, still, onUp: () => setUp(true) });
    scene.current = s;
    return () => {
      s.stop();
      scene.current = null;
    };
  }, [still]);
  useEffect(() => scene.current?.theme(night), [night]);
  useEffect(() => scene.current?.turn(on), [on]);

  return (
    <div ref={root} aria-hidden data-holiday-scene="" className="pointer-events-none absolute inset-0 -z-10">
      <div
        className="absolute inset-0"
        style={{ opacity: on && up ? 1 : 0, transition: still ? undefined : "opacity 900ms ease" }}
      >
        {still ? (
          <canvas data-sheet="" className="absolute inset-0 size-full" />
        ) : (
          <>
            <canvas data-far="" className="absolute inset-0 size-full" />
            <canvas data-picture="" className="absolute bottom-0 left-0 w-full" />
            <canvas data-near="" className="absolute bottom-0 left-0 w-full" />
          </>
        )}
      </div>
      {!still && <div data-glass="" className="absolute bottom-0 left-0 overflow-hidden" />}
    </div>
  );
}

type Options = { night: boolean; on: boolean; grown: boolean; still: boolean; onUp: () => void };

/// Everything that moves, outside React: a frame here renders nothing there.
class Scene {
  private fall: Snowfall;
  private rime: Rime | null = null;
  private glass: HTMLElement | null;
  /// The far snow, the picture and the near snow, back to front.
  private layers: HTMLCanvasElement[];
  /// Where a scene that holds still is put together, one canvas instead of
  /// four: every letter typed repaints what lies behind it.
  private sheet: HTMLCanvasElement | null;
  private picture: Picture;
  /// The page's card, which the root fills.
  private page: HTMLElement;
  private form: Element | null = null;
  private box = { left: 0, top: 0, w: 0, h: 0 };
  private pointer: { x: number; y: number } | null = null;
  /// Something on the page may have moved since it was last measured.
  private moved = true;
  private live = true;
  private ends: (() => void)[] = [];
  private watch: ResizeObserver;

  constructor(
    private root: HTMLElement,
    private o: Options,
  ) {
    this.page = root.parentElement!;
    this.glass = root.querySelector<HTMLElement>("[data-glass]");
    this.sheet = root.querySelector<HTMLCanvasElement>("[data-sheet]");
    this.layers = ["far", "picture", "near"].map((name) => root.querySelector<HTMLCanvasElement>(`[data-${name}]`) ?? document.createElement("canvas"));
    const [far, picture, near] = this.layers;
    this.picture = new Picture(picture);
    this.fall = new Snowfall(far, near);
    this.fall.night = o.night;

    this.watch = new ResizeObserver(() => {
      this.moved = true;
      // Drawn in the same frame, or a resize shows the emptied canvas.
      if (this.root.clientWidth !== this.box.w || this.root.clientHeight !== this.box.h || o.still) this.paint(0);
    });
    this.watch.observe(root);
    const scrolled = () => {
      this.moved = true;
      if (o.still) this.paint(0);
    };
    this.page.addEventListener("scroll", scrolled, { capture: true, passive: true });
    this.ends.push(() => this.page.removeEventListener("scroll", scrolled, { capture: true }));

    if (!o.still) {
      const point = (e: PointerEvent) => (this.pointer = { x: e.clientX, y: e.clientY });
      const rate = () => (this.rime?.awake() ? FPS_PLAY : FPS);
      const gone = () => (this.pointer = null);
      window.addEventListener("pointermove", point, { passive: true });
      document.documentElement.addEventListener("pointerleave", gone);
      this.ends.push(
        () => window.removeEventListener("pointermove", point),
        () => document.documentElement.removeEventListener("pointerleave", gone),
        whileSeen(root, rate, (dt, back) => {
          if (back) this.rime?.redraw();
          this.paint(dt);
        }),
      );
    }

    const tile = iceTile();
    if (tile) this.freeze(tile, o.grown || o.still);
    else void makeIce().then((made) => this.live && this.freeze(made, o.still));
  }

  private freeze(tile: Uint8Array, grown: boolean) {
    // A canvas made here rather than rendered: a stopped one's context is spent.
    const canvas = document.createElement("canvas");
    canvas.className = "absolute bottom-0 left-0 max-w-none";
    this.glass?.append(canvas);
    this.rime = new Rime(canvas, tile, this.o.night, grown ? 1 : 0);
    this.rime.thaw(!this.o.on && !this.o.still);
    this.ends.push(() => {
      this.rime?.dispose();
      canvas.remove();
    });
    this.box.w = 0;
    this.moved = true;
    if (this.o.still) this.paint(0);
  }

  theme(night: boolean) {
    if (night === this.o.night) return;
    this.o.night = this.fall.night = night;
    this.rime?.theme(night);
    this.frame();
    if (this.o.still) this.paint(0);
  }

  /// Draws the picture for the mode on screen, fetching it the first time.
  private frame() {
    const src = this.o.night ? dark : light;
    const img = pictures.get(src);
    if (!img)
      return void load(src).then(
        () => {
          if (!this.live) return;
          this.frame();
          if (this.o.still) this.paint(0);
        },
        () => {},
      );
    if (!this.box.w) return;
    this.picture.resize(img, this.box.w, window.devicePixelRatio || 1);
    this.picture.draw(this.fall.words, this.box.w, this.box.h);
    this.o.onUp();
  }

  turn(on: boolean) {
    this.o.on = on;
    if (!this.o.still) this.rime?.thaw(!on);
  }

  private paint(dt: number) {
    if (this.moved) this.measure();
    if (!this.box.w) return;
    if (dt) this.fall.step(dt);
    this.fall.draw();
    if (this.sheet) return this.compose(this.sheet);
    const { left, top, w, h } = this.box;
    const at = this.pointer && { x: this.pointer.x - left, y: this.pointer.y - top };
    this.rime?.point(at && at.x >= 0 && at.y >= 0 && at.x <= w && at.y <= h ? at : null);
    this.rime?.step(dt);
    this.clip();
  }

  private compose(sheet: HTMLCanvasElement) {
    const { width, height } = this.layers[0];
    sheet.width = width;
    sheet.height = height;
    const ctx = flatContext(sheet);
    for (const c of this.layers) if (c.width && c.height) ctx.drawImage(c, 0, height - c.height);
    if (!this.rime) return;
    this.rime.drawCorner();
    const ice = this.rime.canvas;
    // Only the corner holds ice at rest.
    const [w, h] = [CORNER.x, CORNER.y];
    const [k, by] = [ice.width / this.box.w, width / this.box.w];
    ctx.drawImage(ice, 0, ice.height - h * k, w * k, h * k, 0, height - h * by, w * by, h * by);
  }

  /// At rest only the corner holds ice, so only the corner is composited.
  private clip() {
    const all = !!this.rime?.awake();
    const [w, h] = all ? ["100%", "100%"] : [`${CORNER.x}px`, `${CORNER.y}px`];
    if (!this.glass || this.glass.style.width === w) return;
    this.glass.style.width = w;
    this.glass.style.height = h;
  }

  private measure() {
    const [w, h] = [this.root.clientWidth, this.root.clientHeight];
    // Hidden with the shell while Settings is up; the last size still holds.
    if (w < 60 || h < 60) return;
    this.moved = false;
    const at = this.root.getBoundingClientRect();
    const { w: wide, h: high } = this.box;
    this.box = { left: at.left, top: at.top, w, h };
    if (w !== wide || h !== high) {
      const scale = window.devicePixelRatio || 1;
      this.fall.resize(w, h, fit(w).k, scale);
      // Its grain is finer than a 1× screen, so it is drawn at 2× there too.
      this.rime?.resize(w, h, Math.max(2, scale));
      this.frame();
    }

    if (!this.form?.isConnected) {
      if (this.form) this.watch.unobserve(this.form);
      this.form = this.page.querySelector("[data-wordmark]")?.closest("form") ?? null;
      if (this.form) this.watch.observe(this.form);
    }
    const within = (el: Element): Box => {
      const b = el.getBoundingClientRect();
      return { x: b.left - at.left, y: b.top - at.top, w: b.width, h: b.height };
    };
    const button = this.page.querySelector("[data-holiday-toggle]");
    const words = this.form && within(this.form);
    this.fall.words = words;
    this.picture.draw(words, w, h);
    this.rime?.keepClear([...(words ? [{ ...words, near: 105 }] : []), ...(button ? [{ ...within(button), near: 34 }] : [])]);
  }

  stop() {
    this.live = false;
    this.watch.disconnect();
    for (const end of this.ends) end();
  }
}
