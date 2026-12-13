/// Pictures in chats: which are decoded, within one budget, and what each drew
/// from, remembered across mounts.
///
/// A picture is **admitted** while it is worth its pixels: on screen, near it,
/// or on screen in a chat just left. An admitted picture draws its real URL,
/// with an off-screen `Image` pinned on it so the webview decodes it ahead of
/// a scroll and keeps the pixels across a remount, so switching tasks and back
/// paints in the first frame. One not admitted draws a placeholder of its size
/// ([pictureSize]) and holds nothing: no pin, and no `blob:` bytes.
///
/// Where each mounted copy sits is its `View`, reported by the chat's scroller
/// (`usePictureView`). What gets admitted is one plan over every picture, run
/// after any change, which keeps decoded pixels and blob bytes under
/// `IMAGE_BUDGET_BYTES` in this order of what goes first:
///
/// 1. on screen in a chat left earlier, or a pane hidden earlier;
/// 2. near the view, farthest first;
/// 3. on screen in the chat left last, so a switch back beats a pre-decode;
/// 4. never what is on screen, even over budget.
///
/// A picture on screen when its chat is left goes `KEPT_FOR_MS` later unless
/// the reader came back. One scrolled out of view is freed as it unmounts.

import { knownSize, noteSize } from "@/lib/pictureSize";

/// Where one mounted copy of a picture sits.
/// - `unreported`: mounted, not yet seen by the observer. A switch mounts,
///   unmounts and mounts again within a frame, so this counts as on screen in
///   the chat just left, or that first pass frees what was kept for the second.
/// - `hidden`: its pane is `display: none`. Frozen as it was, kept like a
///   left chat's, so showing the pane draws no placeholders.
/// - `viewing`: off screen, but its message's viewer is open on the set.
export type View = "visible" | "near" | "far" | "hidden" | "viewing" | "unreported";

/// Decoded pins at 4 bytes a pixel, plus the `blob:` bytes of files read
/// through `read_file`. Six 2880×1800 screenshots decoded, five once their
/// blobs count: in a chat of one screenshot a turn, what is on screen and the
/// nearest one or two each way, or fewer of those and the screen of the chat
/// just left. A decoded picture measured about 1.6× its pixel bytes in
/// WebKitGTK's RSS, where a chat once held its whole window decoded.
export const IMAGE_BUDGET_BYTES = 128 * 1024 * 1024;

/// How long a picture outlives the chat it was left on screen in.
export const KEPT_FOR_MS = 2 * 60 * 1000;

/// Leaves this close together are one chat's: its rows unmount in one commit.
const SAME_LEAVE_MS = 1000;

/// What a picture never measured is taken to cost: a Retina screenshot.
const UNKNOWN_COST = 2880 * 1800 * 4;

/// Paths the asset protocol refused, so a remount goes straight to `read_file`.
/// Strings alone, so a cap on count is enough.
const REFUSED_CAP = 1000;

type Entry = {
  src: string;
  /// Fingerprint of the bytes behind a `blob:` URL this cache made, which it
  /// revokes on eviction; `null` for a URL the webview loads itself.
  print: string | null;
  /// The blob's bytes.
  blob: number;
  /// Decoded bytes once the pin has them.
  decoded: number | null;
  pin: { src: string } | null;
};

type HoldRec = { view: View; distance: () => number; since: number };

const entries = new Map<string, Entry>();
const holds = new Map<string, Set<HoldRec>>();
/// Unmounted pictures kept for a switch back, by when their chat was left.
const kept = new Map<string, number>();
const admitted = new Set<string>();
/// `blob:` URLs replaced while their picture was mounted, revoked once it is not.
const retired = new Map<string, string[]>();
const reads = new Map<string, Promise<string | null>>();
const expiries = new Map<string, ReturnType<typeof setTimeout>>();
const refused = new Set<string>();
const listeners = new Map<string, Set<() => void>>();
let total = 0;
let budget = IMAGE_BUDGET_BYTES;
let planQueued = false;

export type Cached = {
  src: string;
  /// Read through `read_file`, so the file may have been rewritten since:
  /// agents retake `/tmp/shot.png` under one name. Attachments, recordings and
  /// shots, which the webview loads itself, are written once.
  recheck: boolean;
  /// The pin has its pixels, so an `<img>` on this URL can paint synchronously.
  decoded: boolean;
};

/// What `key` drew from last, or `null`.
export function cachedImage(key: string): Cached | null {
  const entry = entries.get(key);
  return entry ? { src: entry.src, recheck: entry.print !== null, decoded: entry.decoded !== null } : null;
}

/// True while `src` is still a URL this cache answers for `key`: a `blob:` it
/// let go of is revoked, and a copy of it held elsewhere would draw nothing.
export function isLiveImage(key: string, src: string): boolean {
  return entries.get(key)?.src === src || (retired.get(key)?.includes(src) ?? false);
}

/// True while `key` should draw its real picture rather than a placeholder.
export function isAdmitted(key: string): boolean {
  return admitted.has(key);
}

/// Calls `fn` whenever `key` is admitted or let go, or what it draws from changes.
export function watchImage(key: string, fn: () => void): () => void {
  let set = listeners.get(key);
  if (!set) listeners.set(key, (set = new Set()));
  set.add(fn);
  return () => {
    set.delete(fn);
    if (set.size === 0) listeners.delete(key);
  };
}

export type Hold = {
  /// Where this copy sits now. `distance` answers how far off screen it is in
  /// pixels, read when the plan runs, which ranks near pictures.
  see(view: View, distance?: () => number): void;
  /// The copy unmounted. On screen as it went, the picture is kept.
  release(): void;
};

/// One mounted copy of `key`. A picture mounted twice, in two panes, takes
/// the better place of the two.
export function holdImage(key: string): Hold {
  clearTimeout(expiries.get(key));
  expiries.delete(key);
  kept.delete(key);
  let set = holds.get(key);
  if (!set) holds.set(key, (set = new Set()));
  const rec: HoldRec = { view: "unreported", distance: () => 0, since: Date.now() };
  set.add(rec);
  schedulePlan();
  let held = true;
  return {
    see(view, distance) {
      if (!held) return;
      if (view === "hidden" && rec.view !== "hidden") rec.since = Date.now();
      rec.view = view;
      if (distance) rec.distance = distance;
      schedulePlan();
    },
    release() {
      if (!held) return;
      held = false;
      const mine = holds.get(key);
      mine?.delete(rec);
      if (mine?.size === 0) holds.delete(key);
      const inView = rec.view === "visible" || rec.view === "unreported" || rec.view === "hidden";
      // A read still in flight lands into the kept entry.
      if (inView && admitted.has(key) && (entries.has(key) || reads.has(key))) {
        const at = rec.view === "hidden" ? rec.since : Date.now();
        kept.set(key, Math.max(kept.get(key) ?? 0, at));
        expire(key);
      }
      if (!holds.has(key)) {
        for (const url of retired.get(key) ?? []) URL.revokeObjectURL(url);
        retired.delete(key);
        const entry = entries.get(key);
        if (entry && !kept.has(key)) drop(key, entry, false);
      }
      schedulePlan();
    },
  };
}

/// Records a URL the webview loaded `key` from by itself.
export function rememberImage(key: string, src: string): void {
  if (entries.get(key)?.src === src) return;
  put(key, { src, print: null, blob: 0, decoded: null, pin: null });
}

/// `key` through `read`, which answers a `data:` URL or `null` where the file
/// is no picture. Answers the URL to draw: the cached one where the bytes are
/// the same, so a recheck of an unchanged file swaps nothing.
export function readImage(key: string, read: () => Promise<string | null>): Promise<string | null> {
  const running = reads.get(key);
  if (running) return running;
  const done = (async () => {
    const dataUrl = await read();
    if (!dataUrl) return null;
    const blob = await (await fetch(dataUrl)).blob();
    const print = fingerprint(new Uint8Array(await blob.arrayBuffer()));
    const old = entries.get(key);
    if (old?.print === print) return old.src;
    const src = URL.createObjectURL(blob);
    put(key, { src, print, blob: blob.size, decoded: null, pin: null });
    return src;
  })();
  reads.set(key, done);
  void done.finally(() => reads.delete(key)).catch(() => {});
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

/// Forgets `key`, for a URL that stopped loading: a file moved or deleted.
export function forgetImage(key: string): void {
  const entry = entries.get(key);
  if (entry) drop(key, entry, false);
}

/// Total bytes held, for tests.
export function cachedBytes(): number {
  return total;
}

/// Runs a pending plan now, for tests.
export function planImages(): void {
  if (planQueued) plan();
}

/// Empties the cache, for tests, with a budget a test can fill.
export function clearImageCache(cap = IMAGE_BUDGET_BYTES): void {
  budget = cap;
  for (const [key, entry] of [...entries]) drop(key, entry, false);
  for (const timer of expiries.values()) clearTimeout(timer);
  expiries.clear();
  holds.clear();
  kept.clear();
  admitted.clear();
  retired.clear();
  refused.clear();
  listeners.clear();
  total = 0;
  planQueued = false;
}

export type Candidate = { key: string; tier: number; order: number; cost: number };

/// Which pictures are admitted: by tier, highest first, then by `order`,
/// lowest first, while their cost fits in `budget`. Tier 4, on screen, always.
export function rankAdmissions(candidates: Candidate[], cap: number): Set<string> {
  const sorted = [...candidates].sort((a, b) => b.tier - a.tier || a.order - b.order);
  const out = new Set<string>();
  let used = 0;
  for (const c of sorted) {
    if (c.tier < 4 && used + c.cost > cap) continue;
    out.add(c.key);
    used += c.cost;
  }
  return out;
}

const ON_SCREEN = 4;
const LEFT_LAST = 3;
const NEAR = 2;
const LEFT_EARLIER = 1;

function candidates(): Candidate[] {
  let newest = -Infinity;
  for (const at of kept.values()) newest = Math.max(newest, at);
  for (const set of holds.values()) {
    for (const rec of set) if (rec.view === "hidden") newest = Math.max(newest, rec.since);
  }
  const out = new Map<string, Candidate>();
  const consider = (key: string, tier: number, order: number) => {
    const old = out.get(key);
    if (old && (old.tier > tier || (old.tier === tier && old.order <= order))) return;
    out.set(key, { key, tier, order, cost: old?.cost ?? cost(key) });
  };
  const left = (key: string, at: number) => consider(key, at >= newest - SAME_LEAVE_MS ? LEFT_LAST : LEFT_EARLIER, -at);
  for (const [key, set] of holds) {
    for (const rec of set) {
      if (rec.view === "visible") consider(key, ON_SCREEN, 0);
      // Keeps what a remount found admitted; admits nothing new, or opening a
      // chat would start loading its whole window before anything reported.
      else if (rec.view === "unreported" && admitted.has(key)) consider(key, LEFT_LAST, 0);
      else if (rec.view === "viewing") consider(key, NEAR, -1);
      else if (rec.view === "near") consider(key, NEAR, rec.distance());
      else if (rec.view === "hidden") left(key, rec.since);
    }
  }
  for (const [key, at] of kept) left(key, at);
  return [...out.values()];
}

function cost(key: string): number {
  const entry = entries.get(key);
  const size = knownSize(key);
  const pixels = entry?.decoded ?? (size ? size.w * size.h * 4 : UNKNOWN_COST);
  return pixels + (entry?.blob ?? 0);
}

function schedulePlan() {
  if (planQueued) return;
  planQueued = true;
  queueMicrotask(() => {
    if (planQueued) plan();
  });
}

function plan() {
  planQueued = false;
  const next = rankAdmissions(candidates(), budget);
  for (const key of [...admitted]) {
    if (next.has(key)) continue;
    admitted.delete(key);
    letGo(key);
    notify(key);
  }
  for (const key of next) {
    if (admitted.has(key)) continue;
    admitted.add(key);
    const entry = entries.get(key);
    if (entry && !entry.pin) entry.pin = pin(key, entry.src);
    notify(key);
  }
}

/// Frees what `key` held now that it is not admitted. A mounted picture keeps
/// a URL the webview loads itself, which costs nothing undrawn, but not a
/// blob, which is read again when the picture comes near, unless its viewer
/// is open and may step to it.
function letGo(key: string) {
  const entry = entries.get(key);
  if (!holds.has(key)) {
    kept.delete(key);
    clearTimeout(expiries.get(key));
    expiries.delete(key);
    if (entry) drop(key, entry, false);
    return;
  }
  if (!entry) return;
  unpin(entry);
  if (entry.print !== null && !viewing(key)) drop(key, entry, false);
}

function viewing(key: string): boolean {
  for (const rec of holds.get(key) ?? []) if (rec.view === "viewing") return true;
  return false;
}

function notify(key: string) {
  for (const fn of listeners.get(key) ?? []) fn();
}

function put(key: string, entry: Entry) {
  const old = entries.get(key);
  if (old) drop(key, old, true);
  // A read landing after its picture unmounted out of view, or went far, has
  // nothing to draw: it reads again when it comes near.
  const stale = !holds.has(key) ? !kept.has(key) : entry.print !== null && !admitted.has(key) && !viewing(key);
  if (stale) {
    if (entry.print !== null) URL.revokeObjectURL(entry.src);
    return;
  }
  entries.set(key, entry);
  total += entry.blob;
  if (admitted.has(key)) entry.pin = pin(key, entry.src);
  notify(key);
  schedulePlan();
}

/// Drops `key` once `KEPT_FOR_MS` passes with nothing mounting it again.
function expire(key: string) {
  clearTimeout(expiries.get(key));
  expiries.set(
    key,
    setTimeout(() => {
      expiries.delete(key);
      kept.delete(key);
      const entry = entries.get(key);
      if (entry && !holds.has(key)) drop(key, entry, false);
      schedulePlan();
    }, KEPT_FOR_MS),
  );
}

function unpin(entry: Entry) {
  if (!entry.pin) return;
  entry.pin.src = "";
  entry.pin = null;
  total -= entry.decoded ?? 0;
  entry.decoded = null;
}

/// `retire` keeps a replaced blob alive while its picture is mounted, since
/// the `<img>` swaps to the new one only on its next render.
function drop(key: string, entry: Entry, retire: boolean) {
  unpin(entry);
  if (entries.get(key) === entry) entries.delete(key);
  total -= entry.blob;
  if (entry.print === null) return;
  if (retire && holds.has(key)) retired.set(key, [...(retired.get(key) ?? []), entry.src]);
  else URL.revokeObjectURL(entry.src);
}

/// An off-screen image on the same URL, so the webview decodes it ahead of a
/// scroll and keeps the resource and its pixels across a remount. Its decoded
/// size joins the budget once known.
function pin(key: string, src: string): { src: string } | null {
  if (typeof Image === "undefined") return null;
  const img = new Image();
  img.src = src;
  img.decode().then(
    () => {
      const entry = entries.get(key);
      if (entry?.pin !== img) return;
      noteSize(key, img.naturalWidth, img.naturalHeight);
      entry.decoded = img.naturalWidth * img.naturalHeight * 4;
      total += entry.decoded;
      notify(key);
      schedulePlan();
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
