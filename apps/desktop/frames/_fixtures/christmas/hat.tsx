import { useEffect, useId, useState } from "react";
import { createPortal } from "react-dom";

import { EYES, SHAPE_PATHS } from "@/lib/botShapes";
import type { ShapeName } from "@/lib/botAvatar";
import { cn } from "@/lib/utils";

/// Where a hat sits on a face, in the face's own 100-unit box: the middle of
/// the brim, how wide it is, and its lean.
export type Fit = { x: number; y: number; width: number; tilt: number };

/// A picture has no head we can find, so the hat hangs on the tile's corner,
/// the way one hangs on a chair.
export const PICTURE_FIT: Fit = { x: 24, y: 13, width: 52, tilt: -24 };

let probe: SVGSVGElement | null = null;

/// Down the head to where it is wide enough to hold a brim, or as far as the
/// eyes allow. One rule for all ten shapes.
export function fitOf(shape: ShapeName): Fit {
  if (!probe) {
    probe = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    probe.setAttribute("viewBox", "0 0 100 100");
    probe.style.cssText = "position:absolute;width:100px;height:100px;visibility:hidden;pointer-events:none";
    document.body.append(probe);
  }
  const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
  path.setAttribute("d", SHAPE_PATHS[shape]);
  probe.append(path);
  const chord = (y: number) => {
    let l = 100;
    let r = 0;
    for (let x = 0; x <= 100; x++) {
      const p = probe!.createSVGPoint();
      p.x = x;
      p.y = y;
      if (path.isPointInFill(p)) {
        l = Math.min(l, x);
        r = Math.max(r, x);
      }
    }
    return { l, r, w: r - l };
  };
  const floor = EYES[shape].centre - EYES[shape].height / 2 - 11;
  let y = 4;
  while (y < floor && chord(y).w < 58) y++;
  const at = chord(y);
  path.remove();
  return { x: 50, y, width: Math.min(72, Math.max(44, at.w + 8)), tilt: -7 };
}

/// The hat itself, 100 units across its brim, the brim's middle at 0,0.
export function SantaHat({ fit }: { fit: Fit }) {
  const id = `sh${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  return (
    <g transform={`translate(${fit.x} ${fit.y}) rotate(${fit.tilt}) scale(${fit.width / 100})`}>
      <defs>
        <linearGradient id={`${id}r`} x1="0.2" y1="0" x2="0.75" y2="1">
          <stop offset="0" stopColor="#f4595a" />
          <stop offset="0.5" stopColor="#dd3338" />
          <stop offset="1" stopColor="#a81d27" />
        </linearGradient>
        <radialGradient id={`${id}w`} cx="0.38" cy="0.28" r="0.85">
          <stop offset="0" stopColor="#ffffff" />
          <stop offset="0.6" stopColor="#f1f4fb" />
          <stop offset="1" stopColor="#c3cce0" />
        </radialGradient>
        <linearGradient id={`${id}b`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#ffffff" />
          <stop offset="0.55" stopColor="#f1f4fb" />
          <stop offset="1" stopColor="#c0cadf" />
        </linearGradient>
      </defs>
      {/* Up, over, and down past the brim on the far side. */}
      <path
        d="M-41 0C-42 -32 -22 -68 10 -70C38 -71 56 -50 61 -22C54 -31 47 -36 38 -37C42 -26 43 -12 42 0Z"
        fill={`url(#${id}r)`}
      />
      {/* The fold where it tips over. */}
      <path d="M38 -37C30 -47 19 -52 8 -51C20 -47 30 -36 34 -22C38 -26 39 -31 38 -37Z" fill="#8f1620" opacity="0.38" />
      {/* An edge of its own, or white fur is lost on the light theme's white sidebar. */}
      <circle cx="62" cy="-15" r="14" fill={`url(#${id}w)`} stroke="#5b6b92" strokeOpacity="0.4" strokeWidth="2.5" paintOrder="stroke" />
      <rect x="-51" y="-11" width="102" height="24" rx="12" fill={`url(#${id}b)`} stroke="#5b6b92" strokeOpacity="0.32" strokeWidth="2.5" paintOrder="stroke" />
    </g>
  );
}

/// The hat on the first bot in the real sidebar. It is drawn beside the face,
/// not in it, since an unread badge cuts the face's box with a mask that would
/// take the hat's top off; it rides the face's breath by copying its transform.
///
/// `picture` stands one in for the drawn face: the app has no bot pictures yet.
export function RowHat({ picture, leaving = false }: { picture?: string; leaving?: boolean }) {
  const [spot, setSpot] = useState<{ host: HTMLElement; shape: ShapeName } | null>(null);
  const [ride, setRide] = useState<SVGGElement | null>(null);

  useEffect(() => {
    const find = () => {
      const face = document.querySelector<SVGSVGElement>("aside [data-rail-keep] button .bot-face");
      const host = face?.parentElement?.parentElement;
      if (!host) return setSpot(null);
      const d = face.querySelector(".bf-breathe > path")?.getAttribute("d");
      const shape = (Object.keys(SHAPE_PATHS) as ShapeName[]).find((s) => SHAPE_PATHS[s] === d) ?? "round";
      setSpot((was) => (was?.host === host && was.shape === shape ? was : { host, shape }));
    };
    find();
    const id = setInterval(find, 400);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    if (!spot || !ride) return;
    let raf = 0;
    const step = () => {
      const body = spot.host.querySelector(".bf-breathe");
      if (body) ride.style.transform = getComputedStyle(body).transform;
      raf = requestAnimationFrame(step);
    };
    raf = requestAnimationFrame(step);
    return () => cancelAnimationFrame(raf);
  }, [spot, ride]);

  if (!spot) return null;
  return createPortal(
    <>
      {picture && <style>{"aside [data-rail-keep] > button:first-child .bot-face { visibility: hidden }"}</style>}
      {picture && <BotPicture src={picture} className="absolute inset-0" />}
      <span className="absolute inset-0" style={{ opacity: leaving ? 0 : 1, transition: "opacity 700ms ease" }}>
        <HatOver fit={picture ? PICTURE_FIT : fitOf(spot.shape)} rideRef={picture ? undefined : setRide} />
      </span>
    </>,
    spot.host,
  );
}

/// A bot's own picture, on the rounded tile a face's box would hold.
export function BotPicture({ src, className }: { src: string; className?: string }) {
  return (
    <span className={cn("block size-full p-[4%]", className)}>
      <img src={src} alt="" className="size-full rounded-[20%] object-cover" />
    </span>
  );
}

export function HatOver({ fit, rideRef, className }: { fit: Fit; rideRef?: (el: SVGGElement | null) => void; className?: string }) {
  return (
    <svg aria-hidden viewBox="0 0 100 100" overflow="visible" className={cn("pointer-events-none absolute inset-0 size-full", className)}>
      <g ref={rideRef} style={{ transformBox: "view-box", transformOrigin: "50% 50%" }}>
        <SantaHat fit={fit} />
      </g>
    </svg>
  );
}
