import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ImageResponse } from "next/og";

import { FIELD, NETWORK, NODES } from "@/components/home/HeroBackdrop";
import { Wordmark } from "@/components/Wordmark";
import { COMPETITORS, type Competitor } from "@/lib/vs";

export const OG_SIZE = { width: 1200, height: 630 };

const DRAY_TILE = "#1612F8";
const DRAY_D =
  "M48.279 0C49.999 0 51.393 1.405 51.393 3.137V8.784C51.393 17.448 58.366 24.471 66.967 24.471H72.885C74.606 24.471 76 25.875 76 27.608V68.392C76 70.125 74.606 71.529 72.885 71.529H66.967C58.366 71.529 51.393 78.552 51.393 87.216V92.863C51.393 94.595 49.999 96 48.279 96H0.156C0.07 96 0 95.93 0 95.843V64.784C0 64.698 0.07 64.627 0.156 64.627H29.279C37.88 64.627 44.852 57.605 44.852 48.941V47.059C44.852 38.395 37.88 31.373 29.279 31.373H0.156C0.07 31.373 0 31.302 0 31.216V0.157C0 0.07 0.07 0 0.156 0H48.279Z";

// Inter Light, printable ASCII only (SIL OFL, from Google Fonts): the renderer
// reads TTF and not the woff2 the page loads.
const fonts = () => [
  { name: "Inter", data: readFileSync(join(process.cwd(), "src/lib/og/Inter-Light.ttf")), weight: 300 as const, style: "normal" as const },
];

// Every 6px a 2px dark bar, as over the homepage's blues; on black it shows as nothing.
const STRIPES = Array.from({ length: 240 }, (_, i) => `M${i * 6} 0h2v900h-2z`).join("");

/// Paper's "★ OG / 06" background, the site's own share image: the hero's
/// 1440×900 pixel field seen through a 1200×630 frame 120px in and 60px down.
function Field() {
  return (
    <svg width={1200} height={630} viewBox="120 60 1200 630" style={{ position: "absolute", left: 0, top: 0 }}>
      {FIELD.map(([d, dark]) => (
        <path key={d} d={d} fill={dark} />
      ))}
      <g opacity={0.5}>
        <path d={NETWORK} fill="none" stroke="#4A46FFCC" />
        {NODES.map(([d, dark]) => (
          <path key={d} d={d} fill={dark} />
        ))}
      </g>
      <path d="M60 180h60v60h-60zM180 180h60v60h-60zM120 360h60v60h-60zM180 360h60v60h-60zM60 420h60v60h-60z" fill="#2D29FF" />
      <path d={STRIPES} fill="#0000001F" />
    </svg>
  );
}

/// A product's mark as an image the renderer can draw. The page draws these
/// as a luminance mask, which the renderer lacks, so the same mapping is done
/// on the file: its white takes the mark colour and its black the tile's.
function mark(c: Competitor, box: number) {
  const svg = readFileSync(join(process.cwd(), "public/vs/logos", `${c.slug}.svg`), "utf8")
    .replace(/#fff(fff)?\b|"white"/gi, (m) => (m.startsWith('"') ? `"${c.brand.mark}"` : c.brand.mark))
    .replace(/"black"/g, `"${c.brand.tile}"`);
  // Sized to the file's own viewBox: the renderer stretches or crops an image boxed otherwise.
  const [, , w, h] = (svg.match(/viewBox="([^"]+)"/)?.[1] ?? "0 0 1 1").split(/[\s,]+/).map(Number);
  const scale = box / Math.max(w, h);
  return { src: `data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}`, width: w * scale, height: h * scale };
}

function Tile({ size, bg, children }: { size: number; bg: string; children: React.ReactNode }) {
  return (
    <div style={{ display: "flex", alignItems: "center", justifyContent: "center", width: size, height: size, background: bg, boxShadow: "inset 0 0 0 1px #FFFFFF1F" }}>
      {children}
    </div>
  );
}

function tiles(others: Competitor[], size: number) {
  return [
    <Tile key="dray" size={size} bg={DRAY_TILE}>
      <svg width={size * 0.3} height={size * 0.38} viewBox="0 0 76 96">
        <path d={DRAY_D} fill="#FFFFFF" />
      </svg>
    </Tile>,
    ...others.map((c) => (
      <Tile key={c.slug} size={size} bg={c.brand.tile}>
        <img {...mark(c, size * 0.5)} alt="" />
      </Tile>
    )),
  ];
}

/// The share card: field, wordmark and headline where the site's own card has
/// them, the products' tiles in a row where its agent tiles sit.
function card({ row, lead, rest, width }: { row: React.ReactNode[]; lead: string; rest: string; width: number }) {
  return new ImageResponse(
    <div style={{ display: "flex", position: "relative", width: "100%", height: "100%", background: "#000", color: "#FFF", fontFamily: "Inter" }}>
      <Field />
      <div style={{ display: "flex", position: "absolute", left: 120, top: 56, height: 24, alignItems: "center" }}>
        <Wordmark width={87} height={18} />
      </div>
      <div style={{ display: "flex", flexDirection: "column", position: "absolute", left: 120, top: 100, width, fontSize: 56, lineHeight: "60px", letterSpacing: "-0.03em" }}>
        <div>{lead}</div>
        <div style={{ color: "#FFFFFF99" }}>{rest}</div>
      </div>
      <div style={{ display: "flex", position: "absolute", right: 120, top: 112 }}>
        {row.map((t, i) => (
          <div key={i} style={{ display: "flex" }}>
            {t}
          </div>
        ))}
      </div>
    </div>,
    { ...OG_SIZE, fonts: fonts() },
  );
}

/// The share card for one "Dray vs X" page: both marks and the page's name.
export function vsImage(c: Competitor) {
  return card({ row: tiles([c], 88), lead: `Dray vs ${c.name}`, rest: "Full comparison table", width: 640 });
}

/// The hub's share card: Dray's mark and every compared product's.
export function hubImage() {
  return card({ row: tiles(COMPETITORS, 64), lead: "Dray compared", rest: "with five apps for coding agents", width: 520 });
}
