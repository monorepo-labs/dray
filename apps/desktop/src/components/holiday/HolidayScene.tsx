import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import { type Clock, whileSeen } from "./clock";
import { flatContext } from "./flat";
import { Picture } from "./picture";
import { CORNER, makeIce, Rime } from "./rime";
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
/// snow falling in front of and behind them for a while as it opens, and the
/// frost in the corner.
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
        <canvas data-sheet="" className="absolute inset-0 size-full" />
        <canvas data-ice="" className="absolute bottom-0 left-0" style={{ width: CORNER.x, height: CORNER.y }} />
        <canvas data-snow="" className="absolute inset-0 size-full" hidden />
      </div>
      <div data-glass="" className="absolute inset-0 overflow-hidden" hidden />
    </div>
  );
}

type Point = { x: number; y: number };
type Options = { night: boolean; on: boolean; grown: boolean; still: boolean; onUp: () => void };

/// Everything that moves, outside React: a frame here renders nothing there.
///
/// What holds still lies on two flat canvases, `sheet` and the corner's `ice`.
/// `snow` and `glass` are shown over them only while they move, so a page at
/// rest has no layer of the browser's to composite and no frame to draw.
class Scene {
  private sheet: HTMLCanvasElement;
  private ice: HTMLCanvasElement;
  private glass: HTMLElement;
  private fall: Snowfall;
  private picture = new Picture();
  private rime: Rime | null = null;
  private clock: Clock | null = null;
  /// The page's card, which the root fills.
  private page: HTMLElement;
  private form: Element | null = null;
  /// The composer's open list of files or commands, which hangs below the form.
  private list: Element | null = null;
  private box = { left: 0, top: 0, w: 0, h: 0 };
  private pointer: Point | null = null;
  /// Seconds of snowfall not drawn yet.
  private owed = 0;
  /// Something on the page may have moved since it was last measured.
  private moved = true;
  /// The two flat canvases no longer show what they should.
  private stale = true;
  private live = true;
  private ends: (() => void)[] = [];
  private watch = new ResizeObserver(() => this.touched());
  private opens = new MutationObserver(() => {
    const list = this.form?.querySelector("[data-composer-list]") ?? null;
    if (list === this.list) return;
    if (this.list) this.watch.unobserve(this.list);
    this.list = list;
    if (list) this.watch.observe(list);
    else this.touched();
  });

  constructor(
    private root: HTMLElement,
    private o: Options,
  ) {
    const find = <T extends HTMLElement>(name: string) => root.querySelector<T>(`[data-${name}]`)!;
    this.page = root.parentElement!;
    this.sheet = find("sheet");
    this.ice = find("ice");
    this.glass = find("glass");
    this.fall = new Snowfall(find("snow"));
    this.fall.night = o.night;

    this.watch.observe(root);
    const listen = (name: string, heard: (e: Event) => void, capture = false) => {
      this.page.addEventListener(name, heard, { capture, passive: true });
      this.ends.push(() => this.page.removeEventListener(name, heard, { capture }));
    };
    listen("scroll", () => this.touched(), true);
    if (!o.still) {
      // On the page itself, so the cursor anywhere else wakes nothing.
      listen("pointermove", (e) => {
        const { clientX, clientY } = e as PointerEvent;
        this.pointer = { x: clientX - this.box.left, y: clientY - this.box.top };
        if (this.aim()) this.clock?.wake();
      });
      listen("pointerleave", () => (this.pointer = null));
      this.clock = whileSeen(
        root,
        () => (this.rime?.busy() ? FPS_PLAY : FPS),
        (dt, back) => this.paint(dt, back),
      );
    }

    const tile = makeIce(0);
    if (tile) this.freeze(tile, o.grown || o.still);
    else {
      const made = whileSeen(root, () => 60, () => {
        const ice = makeIce(4);
        if (ice) this.freeze(ice, o.still);
        return !ice;
      });
      this.ends.push(made.stop);
    }
  }

  private freeze(tile: Uint8Array, grown: boolean) {
    // A canvas made here rather than rendered: a stopped one's context is spent.
    const canvas = document.createElement("canvas");
    canvas.className = "absolute inset-0 max-w-none";
    this.glass.append(canvas);
    this.rime = new Rime(canvas, tile, this.o.night, grown ? 1 : 0);
    this.rime.thaw(!this.o.on && !this.o.still);
    this.ends.push(() => {
      this.rime?.dispose();
      canvas.remove();
    });
    this.box.w = 0;
    this.touched();
    this.clock?.wake();
  }

  theme(night: boolean) {
    if (night === this.o.night) return;
    this.o.night = this.fall.night = night;
    this.rime?.theme(night);
    this.frame();
    this.touched();
  }

  /// Takes the picture for the mode on screen, fetching it the first time.
  private frame() {
    const src = this.o.night ? dark : light;
    const img = pictures.get(src);
    if (!img)
      return void load(src).then(
        () => {
          if (!this.live) return;
          this.frame();
          this.touched();
        },
        () => {},
      );
    if (!this.box.w) return;
    this.picture.resize(img, this.box.w, window.devicePixelRatio || 1);
    this.fall.behind(this.picture.flat);
    this.o.onUp();
  }

  turn(on: boolean) {
    this.o.on = on;
    if (this.o.still) return;
    this.rime?.thaw(!on);
    this.clock?.wake();
  }

  /// Drawn at once where no frame is coming, and where the page's size changed,
  /// or a resize shows the emptied canvas.
  private touched() {
    this.moved = this.stale = true;
    const resized = this.root.clientWidth !== this.box.w || this.root.clientHeight !== this.box.h;
    if (resized || !this.clock?.running()) this.paint(0, false);
  }

  /// The cursor, where there is ice for it to play with: none behind the words.
  private aim(): Point | null {
    const [at, b, { w, h }] = [this.pointer, this.fall.words, this.box];
    if (!at || at.x < 0 || at.y < 0 || at.x > w || at.y > h) return null;
    return b && at.x > b.x && at.x < b.x + b.w && at.y > b.y && at.y < b.y + b.h ? null : at;
  }

  /// Draws what moved in `dt` seconds, and says whether anything still does.
  private paint(dt: number, back: boolean): boolean {
    if (this.moved) this.measure();
    if (!this.box.w || !this.root.clientWidth) return false;

    const { snow, falling } = this.snow(dt, back);
    const played = this.play(dt, back);
    if (this.stale || snow) this.compose(!falling);
    if (this.stale || played.ended) this.setIce(played.busy);
    this.stale = false;
    return falling || played.busy;
  }

  /// Lets it snow. `snow` is whether it has just come to rest.
  private snow(dt: number, back: boolean) {
    const { fall } = this;
    const was = !this.o.still && !fall.settled();
    if (was) {
      this.owed += dt;
      // The frost asks for more frames than snow needs.
      if (back || !dt || this.owed > 0.9 / FPS) {
        fall.step(this.owed);
        this.owed = 0;
        fall.draw();
      }
    }
    const falling = was && !fall.settled();
    if (falling === fall.canvas.hidden) fall.canvas.hidden = !falling;
    return { snow: was && !falling, falling };
  }

  private play(dt: number, back: boolean) {
    const { rime, glass } = this;
    if (!rime || this.o.still) return { busy: false, ended: false };
    rime.point(this.aim());
    const was = !glass.hidden;
    if (rime.busy() && dt) {
      if (back || !was) rime.redraw();
      glass.hidden = false;
      this.ice.hidden = true;
      rime.step(dt);
    }
    const busy = rime.busy();
    if (!busy) glass.hidden = true;
    return { busy, ended: was && !busy };
  }

  /// Lays the picture down flat, and the snow and lamps on it once they rest.
  private compose(rest: boolean) {
    const { sheet, picture, fall } = this;
    const { w, h } = this.box;
    const scale = window.devicePixelRatio || 1;
    const [width, height] = [Math.round(w * scale), Math.round(h * scale)];
    if (sheet.width !== width || sheet.height !== height) [sheet.width, sheet.height] = [width, height];
    const ctx = flatContext(sheet);
    ctx.clearRect(0, 0, width, height);
    picture.draw(fall.words, w, h);
    if (picture.canvas.width && picture.flat.width) ctx.drawImage(picture.canvas, 0, height - picture.canvas.height);
    if (!rest) return;
    fall.draw();
    ctx.drawImage(fall.canvas, 0, 0, width, height);
  }

  /// Lays the corner's ice down flat, for while nothing plays with it.
  private setIce(busy: boolean) {
    const { rime, ice } = this;
    if (!rime || busy) return;
    ice.hidden = !this.o.on && !this.o.still;
    const from = rime.canvas;
    const k = from.width / this.box.w;
    ice.width = CORNER.x * k;
    ice.height = CORNER.y * k;
    rime.drawCorner();
    flatContext(ice).drawImage(from, 0, ice.height - from.height);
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
      this.fall.resize(w, h, fit(w).k);
      // Its grain is finer than a 1× screen, so it is drawn at 2× there too.
      this.rime?.resize(w, h, Math.max(2, window.devicePixelRatio || 1));
      this.frame();
    }

    if (!this.form?.isConnected) {
      if (this.form) this.watch.unobserve(this.form);
      this.form = this.page.querySelector("[data-wordmark]")?.closest("form") ?? null;
      this.opens.disconnect();
      if (this.form) {
        this.watch.observe(this.form);
        this.opens.observe(this.form, { childList: true, subtree: true });
      }
    }
    const within = (el: Element): Box => {
      const b = el.getBoundingClientRect();
      return { x: b.left - at.left, y: b.top - at.top, w: b.width, h: b.height };
    };
    const button = this.page.querySelector("[data-holiday-toggle]");
    const words = this.form && within(this.form);
    if (words && this.list?.isConnected) words.h = Math.max(words.h, this.list.getBoundingClientRect().bottom - at.top - words.y);
    this.fall.words = words;
    this.rime?.keepClear([...(words ? [{ ...words, near: 105 }] : []), ...(button ? [{ ...within(button), near: 34 }] : [])]);
  }

  stop() {
    this.live = false;
    this.clock?.stop();
    this.watch.disconnect();
    this.opens.disconnect();
    this.glass.hidden = true;
    for (const end of this.ends) end();
  }
}
