import { bodyColour, colourOf, seededAvatar, shapeOf } from "@/lib/botAvatar";
import { EYES, SHAPE_PATHS } from "@/lib/botShapes";
import type { BotAvatar } from "@/types/events";

/// A bot's face as a standalone SVG string, still and flat: what BotFace draws
/// at rest, for a surface with no React, such as the island's JavaScriptCore.
export function faceSvg(seed: string, avatar: BotAvatar | null | undefined, size: number): string {
  const face = avatar ?? seededAvatar(seed);
  const shape = shapeOf(face);
  const eye = EYES[shape];
  const top = eye.centre - eye.height / 2;
  const pill = (x: number) =>
    `<rect x="${x}" y="${top}" width="${eye.width}" height="${eye.height}" rx="${eye.width / 2}" fill="#202020"/>`;
  // White alone gets a hairline, or it melts into a light background.
  const edge = colourOf(face)?.name === "white" ? ` stroke="rgba(0,0,0,0.14)" stroke-width="2" paint-order="stroke"` : "";
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 100 100">` +
    `<path d="${SHAPE_PATHS[shape]}" fill="${bodyColour(face)}"${edge}/>` +
    pill(50 - eye.gap / 2 - eye.width) +
    pill(50 + eye.gap / 2) +
    `</svg>`
  );
}
