import { flatContext } from "./flat";
import { type Box, fit, HIGH, SEAM, WIDE } from "./fit";

const pictures = new Map<string, Promise<HTMLImageElement>>();

/// The picture at `src`, fetched once a run. A failed fetch is tried again.
export function load(src: string): Promise<HTMLImageElement> {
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

/// Draws the picture's two halves at the foot of a page `w` CSS px wide, the
/// right one fading in over the left where they meet.
function flatten(canvas: HTMLCanvasElement, img: HTMLImageElement, w: number, scale: number) {
  const { k, x: seam } = fit(w);
  const high = Math.round(HIGH * k * scale);
  canvas.width = Math.round(w * scale);
  canvas.height = high;
  // Picture px to a canvas px.
  const per = img.naturalWidth / (WIDE * k * scale);
  const half = (c: HTMLCanvasElement, wide: number, right: boolean) => {
    const ctx = c.getContext("2d")!;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, right ? img.naturalWidth - wide * per : 0, 0, wide * per, img.naturalHeight, right ? c.width - wide : 0, 0, wide, high);
    return ctx;
  };
  const over = document.createElement("canvas");
  over.width = Math.round((w - seam + SEAM / 2) * scale);
  over.height = high;
  const ctx = half(over, over.width, true);
  const fade = ctx.createLinearGradient(0, 0, SEAM * scale, 0);
  fade.addColorStop(0, "transparent");
  fade.addColorStop(1, "#000");
  ctx.globalCompositeOperation = "destination-in";
  ctx.fillStyle = fade;
  ctx.fillRect(0, 0, over.width, high);

  half(canvas, Math.round((seam + SEAM / 2) * scale), false).drawImage(over, canvas.width - over.width, 0);
}

/// How far past the words the picture gives way, in CSS px.
const SOFT = 30;

/// The picture at the foot of the page. Where a tall draft comes down over it,
/// it fades behind the words as the flakes do.
export class Picture {
  /// The whole of it, to fade afresh each time the words move.
  readonly flat = document.createElement("canvas");
  private drawn = "";

  readonly canvas = document.createElement("canvas");

  resize(img: HTMLImageElement, w: number, scale: number) {
    flatten(this.flat, img, w, scale);
    this.canvas.width = this.flat.width;
    this.canvas.height = this.flat.height;
    this.drawn = "";
  }

  /// `words` is in the page's own CSS px, and the page is `w` × `h`.
  draw(words: Box | null, w: number, h: number): HTMLCanvasElement {
    const { width, height } = this.canvas;
    const scale = width / w;
    const top = h - height / scale;
    const over = words && words.y + words.h + SOFT * 2 > top ? words : null;
    const said = over ? [over.x, over.y - top, over.w, over.h].map(Math.round).join() : "whole";
    if (said === this.drawn) return this.canvas;
    this.drawn = said;
    const ctx = flatContext(this.canvas);
    ctx.globalCompositeOperation = "copy";
    ctx.drawImage(this.flat, 0, 0);
    if (!over) return this.canvas;
    ctx.globalCompositeOperation = "destination-out";
    // The shadow of a box drawn out of sight: the one soft edge every WebKit draws.
    ctx.shadowColor = "rgb(0 0 0 / 0.84)";
    ctx.shadowBlur = SOFT * 2 * scale;
    ctx.shadowOffsetX = width * 2;
    const [x, y] = [(over.x - SOFT) * scale, (over.y - top - SOFT) * scale];
    ctx.fillRect(x - width * 2, y, (over.w + SOFT * 2) * scale, (over.h + SOFT * 2) * scale);
    ctx.shadowColor = "transparent";
    return this.canvas;
  }
}
