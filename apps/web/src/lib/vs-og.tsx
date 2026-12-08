import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ImageResponse } from "next/og";

import { COMPETITORS, type Competitor } from "@/lib/vs";

export const OG_SIZE = { width: 1200, height: 630 };

const DRAY_TILE = "#1612F8";
const DRAY_D =
  "M48.279 0C49.999 0 51.393 1.405 51.393 3.137V8.784C51.393 17.448 58.366 24.471 66.967 24.471H72.885C74.606 24.471 76 25.875 76 27.608V68.392C76 70.125 74.606 71.529 72.885 71.529H66.967C58.366 71.529 51.393 78.552 51.393 87.216V92.863C51.393 94.595 49.999 96 48.279 96H0.156C0.07 96 0 95.93 0 95.843V64.784C0 64.698 0.07 64.627 0.156 64.627H29.279C37.88 64.627 44.852 57.605 44.852 48.941V47.059C44.852 38.395 37.88 31.373 29.279 31.373H0.156C0.07 31.373 0 31.302 0 31.216V0.157C0 0.07 0.07 0 0.156 0H48.279Z";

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
    <div style={{ display: "flex", alignItems: "center", justifyContent: "center", width: size, height: size, background: bg, boxShadow: "inset 0 0 0 2px #FFFFFF1F" }}>
      {children}
    </div>
  );
}

const DrayTile = ({ size }: { size: number }) => (
  <Tile size={size} bg={DRAY_TILE}>
    <svg width={size * 0.33} height={size * 0.42} viewBox="0 0 76 96">
      <path d={DRAY_D} fill="#FFFFFF" />
    </svg>
  </Tile>
);

const OtherTile = ({ c, size }: { c: Competitor; size: number }) => (
  <Tile size={size} bg={c.brand.tile}>
    <img {...mark(c, size * 0.55)} alt="" />
  </Tile>
);

const Vs = () => <div style={{ fontSize: 32, lineHeight: 1, color: "#8A8A8A" }}>vs</div>;

function Frame({ tiles, title, line }: { tiles: React.ReactNode[]; title: string; line: string }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", justifyContent: "space-between", width: "100%", height: "100%", background: "#000", padding: 80, color: "#FFF" }}>
      <div style={{ display: "flex", alignItems: "center" }}>
        {tiles.map((t, i) => (
          <div key={i} style={{ display: "flex", marginLeft: i ? 20 : 0 }}>
            {t}
          </div>
        ))}
      </div>
      <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
        <div style={{ fontSize: 80, letterSpacing: "-0.04em", lineHeight: 1 }}>{title}</div>
        <div style={{ fontSize: 40, letterSpacing: "-0.02em", color: "#8A8A8A" }}>{line}</div>
      </div>
    </div>
  );
}

/// The share card for one "Dray vs X" page: both marks and the page's name.
export function vsImage(c: Competitor) {
  return new ImageResponse(
    <Frame
      tiles={[<DrayTile key="dray" size={112} />, <Vs key="vs" />, <OtherTile key={c.slug} c={c} size={112} />]}
      title={`Dray vs ${c.name}`}
      line="Full comparison table"
    />,
    OG_SIZE,
  );
}

/// The hub's share card: every compared product's mark after Dray's.
export function hubImage() {
  return new ImageResponse(
    <Frame
      tiles={[<DrayTile key="dray" size={96} />, <Vs key="vs" />, ...COMPETITORS.map((c) => <OtherTile key={c.slug} c={c} size={96} />)]}
      title="Dray compared"
      line={COMPETITORS.map((c) => c.name).join(", ")}
    />,
    OG_SIZE,
  );
}
