import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import dark from "./atlas-dark.webp";
import light from "./atlas-light.webp";
import atlas from "./atlas.json";
import { type Clock, untilDone, whileSeen } from "./clock";
import HolidayStill from "./HolidayStill";
import { load } from "./picture";
import { CORNER, makeIce, Rime } from "./rime";
import { Stage } from "./stage";
import { Surroundings } from "./surroundings";
import { useStillness } from "./useStillness";
import { type Atlas, World } from "./world";

/// The longest the world is run at once, in seconds: past it, its springs shake.
const STRIDE = 0.05;
/// Where the cursor melts the frost, in CSS px from the corner.
const WARM = { x: 150, y: 110 };

/// The Christmas scene at the foot of the new task page: it plays as the page
/// opens, rests, and answers the cursor from then on. Nothing wants a click.
export default function HolidayAlive({ on }: { on: boolean }) {
  const still = useStillness();
  const [failed, setFailed] = useState(false);
  if (still === null) return null;
  return still || failed ? <HolidayStill on={on} /> : <Living on={on} onFail={() => setFailed(true)} />;
}

function Living({ on, onFail }: { on: boolean; onFail: () => void }) {
  const night = useTheme().resolvedMode === "dark";
  const root = useRef<HTMLDivElement>(null);
  const show = useRef<Show | null>(null);
  const [up, setUp] = useState(false);

  const now = useRef({ night, on, onFail });
  now.current = { night, on, onFail };
  useEffect(() => {
    const canvas = document.createElement("canvas");
    const stage = Stage.on(canvas);
    if (!stage) return now.current.onFail();
    const { night, on } = now.current;
    const made = new Show(root.current!, stage, { night, on, onUp: () => setUp(true), onLost: () => now.current.onFail() });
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
      className="pointer-events-none absolute inset-0 -z-10 overflow-hidden transition-opacity duration-[900ms] ease-out"
      style={{ opacity: on && up ? 1 : 0 }}
    />
  );
}

type Options = { night: boolean; on: boolean; onUp: () => void; onLost: () => void };

/// Everything that moves, outside React. Its clock ticks only while there is
/// something to draw and somebody to see it: otherwise there is no timer and no
/// frame, and only the cursor over the page, or the page changing, wakes it.
class Show {
  private world = new World(atlas as unknown as Atlas);
  private around: Surroundings;
  private clock: Clock;
  private unmake: (() => void) | null = null;
  private rime: Rime | null = null;
  private live = true;
  private shown = false;
  private moved = true;
  private size = "";
  private pointer: { x: number; y: number } | null = null;
  private page: HTMLElement;

  constructor(
    private root: HTMLElement,
    private stage: Stage,
    private o: Options,
  ) {
    this.page = root.parentElement!;
    stage.canvas.className = "absolute inset-0 size-full max-w-none";
    root.append(stage.canvas);
    stage.canvas.addEventListener("webglcontextlost", this.lost);

    this.clock = whileSeen(root, () => 60, (dt, back) => this.tick(dt, back));
    this.around = new Surroundings(root, () => {
      this.moved = true;
      this.clock.wake();
    });
    // Heard on the page and never taken: the cursor anywhere else wakes
    // nothing, and the composer keeps every click.
    this.page.addEventListener("pointermove", this.point, { passive: true });
    this.page.addEventListener("pointerleave", this.left);

    void this.picture();
    const tile = makeIce(0);
    if (tile) this.freeze(tile);
    else
      this.unmake = untilDone(root, () => {
        const ice = makeIce(4);
        if (ice) this.freeze(ice);
        return ice !== null;
      });
  }

  private lost = () => this.o.onLost();

  private async picture() {
    const { night } = this.o;
    const img = await load(night ? dark : light).catch(() => null);
    if (!img || !this.live || night !== this.o.night) return;
    this.stage.load(img, night);
    this.world.night = night;
    this.shown = true;
    this.clock.wake();
    this.o.onUp();
  }

  private freeze(tile: Uint8Array) {
    const canvas = document.createElement("canvas");
    canvas.className = "absolute bottom-0 left-0 max-w-none";
    this.root.append(canvas);
    this.rime = new Rime(canvas, tile, this.o.night, 0);
    this.rime.thaw(!this.o.on);
    this.moved = true;
    this.clock.wake();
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
    this.clock.wake();
  }

  private point = (e: PointerEvent) => {
    const { left, top, h } = this.around.page;
    this.pointer = { x: e.clientX - left, y: h - (e.clientY - top) };
    this.clock.wake();
  };
  private left = () => {
    this.pointer = null;
    this.clock.wake();
  };

  /// Draws what moved in `dt` seconds, and says whether anything still does.
  private tick(dt: number, back: boolean): boolean {
    if (this.moved) this.measure();
    if (!this.around.page.w) return false;
    let busy = false;
    if (this.shown) {
      this.world.point(this.pointer);
      const strides = Math.ceil(dt / STRIDE);
      for (let i = 0; i < strides; i++) this.world.step(dt / strides);
      this.world.draw(this.stage);
      busy = this.world.awake;
    }
    return this.chill(dt, back) || busy;
  }

  private chill(dt: number, back: boolean): boolean {
    const { rime, pointer: at } = this;
    if (!rime) return false;
    if (back) rime.redraw();
    rime.point(at && at.x < WARM.x && at.y < WARM.y ? { x: at.x, y: CORNER.y - at.y } : null);
    rime.step(dt);
    return rime.busy();
  }

  private measure() {
    const { around } = this;
    if (!around.measure()) return;
    this.moved = false;
    const { page: { w, h }, words } = around;
    const scale = window.devicePixelRatio || 1;
    if (this.size !== `${w}x${h}@${scale}`) {
      this.size = `${w}x${h}@${scale}`;
      this.stage.resize(w, h, scale);
      this.world.resize(w, h);
    }
    this.world.words = words && { ...words, y: h - words.y - words.h };
    this.rime?.keepClear(around.keep, h);
  }

  stop() {
    this.live = false;
    this.clock.stop();
    this.unmake?.();
    this.around.stop();
    this.page.removeEventListener("pointermove", this.point);
    this.page.removeEventListener("pointerleave", this.left);
    this.stage.canvas.removeEventListener("webglcontextlost", this.lost);
    this.stage.dispose();
    this.rime?.dispose();
    this.root.replaceChildren();
  }
}
