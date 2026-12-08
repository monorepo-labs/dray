/// Pictures in messages, remembered across mounts.
///
/// Switching tasks remounts every row of the transcript, and a picture with
/// nothing remembered starts over: a local file outside Dray's attachments asks
/// the asset protocol, is refused, then reads the whole file again through
/// `read_file` as a base64 data URL and decodes it. So each path keeps the URL
/// that drew it, with an off-screen `Image` pinned on it so the webview keeps
/// the decoded pixels, and a remount paints in its first frame.
///
/// Only pictures on screen when their chat is left are kept: those are what
/// the reader sees first on coming back. One scrolled out of view is freed as
/// it unmounts and loads again, lazily, when scrolled to. A kept one goes
/// `KEPT_FOR_MS` after its chat was left unless the reader came back.

type Entry = {
  src: string;
  /// Fingerprint of the bytes behind a `blob:` URL this cache made, which it
  /// revokes on eviction; `null` for a URL the webview loads itself.
  print: string | null;
  /// The blob's bytes, plus decoded pixels once the pin has them.
  bytes: number;
  pin: { src: string } | null;
};

/// Past this the least recently drawn pictures go, bar any still mounted: a
/// backstop for the screenfuls of many chats left in turn. About three
/// full-size Retina screenshots decoded.
export const IMAGE_CACHE_BYTES = 64 * 1024 * 1024;

/// How long a picture outlives the chat it was left on screen in.
export const KEPT_FOR_MS = 2 * 60 * 1000;

/// Paths the asset protocol refused, so a remount goes straight to `read_file`.
/// Strings alone, so a cap on count is enough.
const REFUSED_CAP = 1000;

const entries = new Map<string, Entry>();
/// Pictures mounted per path, whether or not their entry exists yet, and
/// whether one of them already unmounted in view.
const holds = new Map<string, { count: number; inView: boolean }>();
/// `blob:` URLs replaced while their path was on screen, revoked once it is not.
const retired = new Map<string, string[]>();
const reads = new Map<string, Promise<string | null>>();
const expiries = new Map<string, ReturnType<typeof setTimeout>>();
const refused = new Set<string>();
let total = 0;
let budget = IMAGE_CACHE_BYTES;

export type Cached = {
  src: string;
  /// Read through `read_file`, so the file may have been rewritten since:
  /// agents retake `/tmp/shot.png` under one name. Attachments, recordings and
  /// shots, which the webview loads itself, are written once.
  recheck: boolean;
};

/// What `path` drew from last, or `null`. Counts as a use for eviction order.
export function cachedImage(path: string): Cached | null {
  const entry = entries.get(path);
  if (!entry) return null;
  entries.delete(path);
  entries.set(path, entry);
  return { src: entry.src, recheck: entry.print !== null };
}

/// Keeps `path`'s entry while a picture of it is mounted, since evicting it
/// would revoke a `blob:` URL the viewer may still open. Returns the release,
/// told whether the picture was in view as it unmounted, `null` where nothing
/// had said yet; the entry outlives the last one unless every one was out.
///
/// `null` keeps: a switch mounts the chat's rows, unmounts them and mounts them
/// again within a frame, and that first unmount must not free the pictures
/// kept for the second.
export function holdImage(path: string): (inView: boolean | null) => void {
  clearTimeout(expiries.get(path));
  expiries.delete(path);
  const hold = holds.get(path) ?? { count: 0, inView: false };
  hold.count++;
  holds.set(path, hold);
  let held = true;
  return (inView) => {
    if (!held) return;
    held = false;
    const cur = holds.get(path);
    if (!cur) return;
    cur.inView ||= inView !== false;
    if (--cur.count > 0) return;
    holds.delete(path);
    for (const url of retired.get(path) ?? []) URL.revokeObjectURL(url);
    retired.delete(path);
    const entry = entries.get(path);
    if (entry && !cur.inView) drop(path, entry);
    else if (entry) expire(path);
    evict();
  };
}

/// Records a URL the webview loaded `path` from by itself.
export function rememberImage(path: string, src: string): void {
  if (entries.get(path)?.src === src) return;
  put(path, { src, print: null, bytes: 0, pin: pin(path, src) });
}

/// `path` through `read`, which answers a `data:` URL or `null` where the file
/// is no picture. Answers the URL to draw: the cached one where the bytes are
/// the same, so a recheck of an unchanged file swaps nothing.
export function readImage(path: string, read: () => Promise<string | null>): Promise<string | null> {
  const running = reads.get(path);
  if (running) return running;
  const done = (async () => {
    const dataUrl = await read();
    if (!dataUrl) return null;
    const blob = await (await fetch(dataUrl)).blob();
    const print = fingerprint(new Uint8Array(await blob.arrayBuffer()));
    const old = entries.get(path);
    if (old?.print === print) return old.src;
    const src = URL.createObjectURL(blob);
    put(path, { src, print, bytes: blob.size, pin: pin(path, src) });
    return src;
  })();
  reads.set(path, done);
  void done.finally(() => reads.delete(path)).catch(() => {});
  return done;
}

/// True once the asset protocol has refused `path`.
export function wasRefused(path: string): boolean {
  return refused.has(path);
}

/// Notes the asset protocol refused `path`, so its next mount skips straight to `read_file`.
export function markRefused(path: string): void {
  refused.delete(path);
  refused.add(path);
  if (refused.size > REFUSED_CAP) refused.delete(refused.values().next().value!);
}

/// Forgets `path`, for a URL that stopped loading: a file moved or deleted.
export function forgetImage(path: string): void {
  const entry = entries.get(path);
  if (entry) drop(path, entry);
}

/// Total bytes held, for tests.
export function cachedBytes(): number {
  return total;
}

/// Empties the cache, for tests, with a budget a test can fill.
export function clearImageCache(cap = IMAGE_CACHE_BYTES): void {
  budget = cap;
  for (const [path, entry] of [...entries]) drop(path, entry);
  for (const timer of expiries.values()) clearTimeout(timer);
  expiries.clear();
  holds.clear();
  retired.clear();
  refused.clear();
}

function put(path: string, entry: Entry) {
  const old = entries.get(path);
  if (old) drop(path, old);
  entries.set(path, entry);
  total += entry.bytes;
  // A read that lands after its picture unmounted is kept no longer than one
  // that landed before.
  if (!holds.has(path)) expire(path);
  evict();
}

/// Drops `path` once `KEPT_FOR_MS` passes with nothing mounting it again.
function expire(path: string) {
  clearTimeout(expiries.get(path));
  expiries.set(
    path,
    setTimeout(() => {
      expiries.delete(path);
      const entry = entries.get(path);
      if (entry && !holds.has(path)) drop(path, entry);
    }, KEPT_FOR_MS),
  );
}

function evict() {
  for (const [path, entry] of entries) {
    if (total <= budget) return;
    if (!holds.has(path)) drop(path, entry);
  }
}

function drop(path: string, entry: Entry) {
  entries.delete(path);
  clearTimeout(expiries.get(path));
  expiries.delete(path);
  total -= entry.bytes;
  if (entry.pin) entry.pin.src = "";
  if (entry.print === null) return;
  // A picture still mounted may hold the URL, and its viewer would open on nothing.
  if (holds.has(path)) retired.set(path, [...(retired.get(path) ?? []), entry.src]);
  else URL.revokeObjectURL(entry.src);
}

/// An off-screen image on the same URL, so the webview keeps the resource and
/// its decoded pixels rather than fetching and decoding again on remount.
/// Its decoded size joins the entry's bytes once known.
function pin(path: string, src: string): { src: string } | null {
  if (typeof Image === "undefined") return null;
  const img = new Image();
  img.src = src;
  img.decode().then(
    () => {
      const entry = entries.get(path);
      if (entry?.pin !== img) return;
      const decoded = img.naturalWidth * img.naturalHeight * 4;
      entry.bytes += decoded;
      total += decoded;
      evict();
    },
    () => {},
  );
  return img;
}

/// FNV-1a over the bytes and their length: telling a rewritten file from the
/// same one, not resisting anyone.
function fingerprint(bytes: Uint8Array): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < bytes.length; i++) {
    hash ^= bytes[i];
    hash = Math.imul(hash, 0x01000193);
  }
  return `${bytes.length}:${(hash >>> 0).toString(16)}`;
}
