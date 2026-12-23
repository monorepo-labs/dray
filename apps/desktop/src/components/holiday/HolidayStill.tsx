import { useEffect, useRef, useState } from "react";

import { useTheme } from "@/hooks/useTheme";
import { whileSeen } from "./clock";
import { fit } from "./fit";
import { flatContext } from "./flat";
import { load, Picture } from "./picture";
import { CORNER, makeIce, Rime } from "./rime";
import { drawFlakes, drawLamps, flakes } from "./stillSnow";
import { Surroundings } from "./surroundings";
import dark from "./winter-dark.webp";
import light from "./winter-light.webp";

/// The scene for a machine with no GPU, or a reader who asked for less motion:
/// one still, painted into the page like any other content and drawn again only
/// where the page or its composer changes size.
export default function HolidayStill({ on }: { on: boolean }) {
  const night = useTheme().resolvedMode === "dark";
  const root = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLCanvasElement>(null);
  const ice = useRef<HTMLCanvasElement>(null);
  const [up, setUp] = useState(false);

  useEffect(() => {
    const el = root.current!;
    const around = new Surroundings(el, () => draw());
    const picture = new Picture();
    const frost = document.createElement("canvas");
    let img: HTMLImageElement | null = null;
    let rime: Rime | null = null;
    let size = "";
    let live = true;

    const draw = () => {
      if (!around.measure()) return;
      const { page: { w, h }, words } = around;
      const scale = window.devicePixelRatio || 1;
      if (img) {
        const to = sheet.current!;
        if (size !== `${w}x${h}@${scale}`) {
          size = `${w}x${h}@${scale}`;
          picture.resize(img, w, scale);
          [to.width, to.height] = [Math.round(w * scale), Math.round(h * scale)];
        }
        const ctx = flatContext(to);
        const page = { w, h, k: fit(w).k, night, words };
        const snow = flakes(w, h);
        const put = () => ctx.setTransform(scale, 0, 0, scale, 0, 0);
        put();
        ctx.clearRect(0, 0, w, h);
        drawFlakes(ctx, snow, false, page);
        ctx.resetTransform();
        ctx.drawImage(picture.draw(words, w, h), 0, to.height - picture.canvas.height);
        put();
        drawFlakes(ctx, snow, true, page);
        drawLamps(ctx, page);
        setUp(true);
      }
      if (rime) {
        const to = ice.current!;
        rime.keepClear(around.keep, h);
        rime.draw(null);
        [to.width, to.height] = [frost.width, frost.height];
        flatContext(to).drawImage(frost, 0, 0);
      }
    };

    void load(night ? dark : light).then(
      (got) => {
        if (!live) return;
        img = got;
        draw();
      },
      () => {},
    );
    const making = whileSeen(el, () => 60, () => {
      const tile = makeIce(4);
      if (!tile) return true;
      rime = new Rime(frost, tile, night, 1);
      draw();
      return false;
    });
    return () => {
      live = false;
      making.stop();
      around.stop();
      rime?.dispose();
    };
  }, [night]);

  return (
    <div
      ref={root}
      aria-hidden
      data-holiday-scene=""
      className="pointer-events-none absolute inset-0 -z-10 overflow-hidden"
      style={{ opacity: on && up ? 1 : 0 }}
    >
      <canvas ref={sheet} className="absolute inset-0 size-full" />
      <canvas ref={ice} className="absolute bottom-0 left-0 max-w-none" style={{ width: CORNER.x, height: CORNER.y }} />
    </div>
  );
}
