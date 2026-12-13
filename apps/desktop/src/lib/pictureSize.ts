/// The size of every chat picture ever seen, so a picture not drawn yet still
/// takes its real place.
///
/// A picture far off screen draws a placeholder ([imageCache]), and a
/// placeholder of the wrong height moves everything below it when the picture
/// comes back. So sizes are kept across launches, and a picture whose size is
/// unknown is asked for it at idle, one at a time: its bytes read, its header
/// parsed, nothing decoded or kept.

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";

export type Size = { w: number; h: number };

const STORE_KEY = "dray.pictureSizes";
/// Pictures remembered. A row is a path and two numbers, so a few thousand is
/// well under 200KB of storage.
const SIZES_CAP = 3000;
const SAVE_AFTER_MS = 1000;

let sizes: Map<string, Size> | null = null;
let saveTimer: ReturnType<typeof setTimeout> | null = null;
const listeners = new Set<(key: string) => void>();

function store(): Map<string, Size> {
  if (sizes) return sizes;
  sizes = new Map();
  const rows = readLocalStorage<unknown>(STORE_KEY, []);
  for (const row of Array.isArray(rows) ? rows : []) {
    if (!Array.isArray(row)) continue;
    const [key, w, h] = row;
    if (typeof key === "string" && valid(w) && valid(h)) sizes.set(key, { w, h });
  }
  return sizes;
}

const valid = (n: unknown): n is number => typeof n === "number" && Number.isInteger(n) && n > 0 && n < 1e6;

/// The size `key` last drew at, or `null`.
export function knownSize(key: string): Size | null {
  return store().get(key) ?? null;
}

/// Records `key`'s size, most recent last, and tells whoever watches it.
export function noteSize(key: string, w: number, h: number): void {
  if (!valid(w) || !valid(h)) return;
  const map = store();
  const old = map.get(key);
  if (old?.w === w && old.h === h) {
    map.delete(key);
    map.set(key, old);
    return;
  }
  map.delete(key);
  map.set(key, { w, h });
  while (map.size > SIZES_CAP) map.delete(map.keys().next().value!);
  if (saveTimer === null && typeof localStorage !== "undefined") {
    saveTimer = setTimeout(() => {
      saveTimer = null;
      writeLocalStorage(STORE_KEY, [...store()].map(([k, s]) => [k, s.w, s.h]));
    }, SAVE_AFTER_MS);
  }
  for (const fn of listeners) fn(key);
}

/// Calls `fn` with each key whose size changes.
export function watchSizes(fn: (key: string) => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

/// An empty picture of `size`, for an `<img>` standing in for one released.
/// The same element and classes with this as its source lay out exactly as the
/// picture does, borders and caps included, which a box sized by hand would
/// have to repeat per call site. One URL per size, so WebKit holds one copy.
export function placeholderSrc(size: Size): string {
  return `data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='${size.w}' height='${size.h}'%3E%3C/svg%3E`;
}

/// True for a URL `placeholderSrc` made.
export const isPlaceholder = (src: string) => src.startsWith("data:image/svg+xml,%3Csvg xmlns=");

/// Width and height from the start of a PNG, JPEG, GIF or WebP file, or `null`
/// where the bytes are none of those or end before the size does.
export function headerSize(b: Uint8Array): Size | null {
  const be16 = (i: number) => (b[i] << 8) | b[i + 1];
  const be32 = (i: number) => ((b[i] << 24) | (b[i + 1] << 16) | (b[i + 2] << 8) | b[i + 3]) >>> 0;
  const le16 = (i: number) => b[i] | (b[i + 1] << 8);
  const le24 = (i: number) => b[i] | (b[i + 1] << 8) | (b[i + 2] << 16);
  const ascii = (i: number, n: number) => String.fromCharCode(...b.subarray(i, i + n));
  const ok = (w: number, h: number) => (valid(w) && valid(h) ? { w, h } : null);

  if (b.length >= 24 && be32(0) === 0x89504e47 && ascii(12, 4) === "IHDR") return ok(be32(16), be32(20));
  if (b.length >= 10 && (ascii(0, 6) === "GIF87a" || ascii(0, 6) === "GIF89a")) return ok(le16(6), le16(8));
  if (b.length >= 30 && ascii(0, 4) === "RIFF" && ascii(8, 4) === "WEBP") {
    const chunk = ascii(12, 4);
    if (chunk === "VP8 ") return ok(le16(26) & 0x3fff, le16(28) & 0x3fff);
    if (chunk === "VP8L") {
      const bits = b[21] | (b[22] << 8) | (b[23] << 16) | (b[24] << 24);
      return ok((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1);
    }
    if (chunk === "VP8X") return ok(le24(24) + 1, le24(27) + 1);
    return null;
  }
  if (b.length >= 4 && b[0] === 0xff && b[1] === 0xd8) {
    let i = 2;
    while (i + 9 < b.length) {
      if (b[i] !== 0xff) return null;
      const marker = b[i + 1];
      if (marker === 0xff) {
        i++;
        continue;
      }
      // SOF0–SOF15 carry the frame size; C4, C8 and CC are other tables.
      if (marker >= 0xc0 && marker <= 0xcf && marker !== 0xc4 && marker !== 0xc8 && marker !== 0xcc) {
        return ok(be16(i + 7), be16(i + 5));
      }
      i += 2 + be16(i + 2);
    }
  }
  return null;
}

/// The size inside a `data:` URL, decoding only as much base64 as the header
/// needs: a JPEG's frame header can sit past its metadata, so a miss on the
/// first 64KB reads the whole of it.
export function dataUrlSize(dataUrl: string): Size | null {
  const comma = dataUrl.indexOf(",");
  if (comma < 0 || !dataUrl.slice(0, comma).endsWith(";base64")) return null;
  const body = dataUrl.slice(comma + 1);
  const head = headerSize(fromBase64(body.slice(0, 87_384)));
  return head ?? (body.length > 87_384 ? headerSize(fromBase64(body)) : null);
}

/// The size of the picture at `url`, read by loading it into an `Image` that
/// is never decoded or drawn, then let go. `null` where it does not load.
export function urlSize(url: string): Promise<Size | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      const { naturalWidth: w, naturalHeight: h } = img;
      img.src = "";
      resolve(valid(w) && valid(h) ? { w, h } : null);
    };
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

function fromBase64(s: string): Uint8Array {
  const raw = atob(s.slice(0, s.length - (s.length % 4)));
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}

type Job = { key: string; probe: () => Promise<Size | null>; distance: () => number };

const jobs = new Set<Job>();
/// Keys whose probe answered nothing this launch, so a broken file is asked once.
const unanswered = new Set<string>();
let running = false;
let scheduled = false;

/// Learns `key`'s size at idle through `probe`, nearest picture first. Answers
/// the cancel, for an unmount or a size learned another way.
export function learnSize(key: string, probe: () => Promise<Size | null>, distance: () => number = () => 0): () => void {
  if (knownSize(key) || unanswered.has(key)) return () => {};
  const job = { key, probe, distance };
  jobs.add(job);
  schedule();
  return () => void jobs.delete(job);
}

function schedule() {
  if (running || scheduled || jobs.size === 0) return;
  scheduled = true;
  const run = () => {
    scheduled = false;
    void next();
  };
  if (typeof requestIdleCallback === "function") requestIdleCallback(run, { timeout: 1000 });
  else setTimeout(run, 50);
}

async function next() {
  let job: Job | null = null;
  let best = Infinity;
  for (const j of jobs) {
    if (knownSize(j.key) || unanswered.has(j.key)) {
      jobs.delete(j);
      continue;
    }
    const d = j.distance();
    if (d < best || !job) [job, best] = [j, d];
  }
  if (!job) return;
  jobs.delete(job);
  running = true;
  try {
    const size = await job.probe().catch(() => null);
    if (size) noteSize(job.key, size.w, size.h);
    else unanswered.add(job.key);
  } finally {
    running = false;
    schedule();
  }
}

/// Forgets every size held and queued probe, for tests: the next read loads
/// what was stored, as a launch does.
export function clearSizes(): void {
  sizes = null;
  if (saveTimer !== null) clearTimeout(saveTimer);
  saveTimer = null;
  jobs.clear();
  unanswered.clear();
  running = false;
  scheduled = false;
}

/// Runs queued probes until none is left, for tests.
export async function drainSizeProbes(): Promise<void> {
  while (jobs.size > 0) await next();
}
