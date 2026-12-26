/// The phone apps' resting voice orb: the `prism` shader both draw (VoiceOrb.metal,
/// VoiceOrb.kt), cut to its idle state, held on one moment and run a pixel at a
/// time, as Android does where it has no shaders. Mirror renders without WebGL.
const T0 = 0.7;
const clamp = (x: number, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, x));
const smooth = (a: number, b: number, x: number) => {
  const k = clamp((x - a) / (b - a));
  return k * k * (3 - 2 * k);
};
const bump = (x: number, c: number, w: number) => clamp(1 - ((x - c) / w) ** 2);
const spectral = (x: number) =>
  [bump(x, 0.15, 0.32) + 0.35 * bump(x, 0.95, 0.12), bump(x, 0.42, 0.22), bump(x, 0.78, 0.25)].map((c) => c * 0.85 + 0.12);

function pixel(u: number, v: number, aa: number) {
  const r = Math.hypot(u, v);
  const R = 0.95;
  const alpha = 1 - smooth(R - aa * 2, R, r);
  if (alpha <= 0) return [0, 0, 0, 0];
  const [dx, dy] = r > 1e-4 ? [u / r, v / r] : [1, 0];
  const d = v - 0.06 - 0.06 * Math.sin(u * 2.4 - T0 * 2.1) - 0.015 * Math.sin(u * 4.1 - T0 * 3 + 1);
  const rim = smooth(0.7, R, r);
  const edge = spectral(clamp((r - 0.8) / 0.14));
  const s = d / 0.17;
  const along = Math.exp(-(((u + 0.08) / 0.42) ** 2));
  const hue = spectral(clamp(0.45 + s * 0.42));
  const warm = Math.exp(-((u + 0.06) ** 2 + (d + 0.15) ** 2) / 0.08);
  const width = Math.max(0.022, aa * 0.9);
  const f = d - 0.05 - 0.04 * Math.sin(u * 3.2 + 0.8 - T0 * 2.1);
  const filament = Math.exp(-(f * f) / (width * width)) * smooth(-0.6, -0.25, u) * (1 - smooth(0.35, 0.75, u)) * 1.4;
  const violet = Math.exp(-(((d - 0.2) / 0.12) ** 2)) * along * 0.35;
  const lift = 0.03 + rim * 0.06 * (0.5 + clamp((dx * 0.6 + dy * 0.7) / Math.hypot(0.6, 0.7)));
  const rgb = [0, 1, 2].map((i) => {
    const light = hue[i] * Math.exp(-s * s * 1.3) * along * 1.3 + [1, 0.7, 0.3][i] * warm + [1, 0.98, 0.95][i] * filament + [0.35, 0.4, 1][i] * violet;
    return clamp(lift + edge[i] * rim * clamp(-dx * 1.2) * 0.45 + light * 0.6);
  });
  return [...rgb, alpha];
}

const drawn = new Map<number, string>();
function draw(size: number) {
  const n = size * 2;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = n;
  const ctx = canvas.getContext("2d")!;
  const image = ctx.createImageData(n, n);
  for (let y = 0; y < n; y++)
    for (let x = 0; x < n; x++)
      image.data.set(pixel(((x + 0.5) / n) * 2 - 1, ((y + 0.5) / n) * 2 - 1, 2 / size).map((c) => c * 255), (y * n + x) * 4);
  ctx.putImageData(image, 0, 0);
  return canvas.toDataURL();
}

export default function VoiceOrb({ size }: { size: number }) {
  if (!drawn.has(size)) drawn.set(size, draw(size));
  return <img src={drawn.get(size)} alt="Voice" className="shrink-0 rounded-full shadow-[0_10px_15px_rgba(0,0,0,.6)]" style={{ width: size, height: size }} />;
}
