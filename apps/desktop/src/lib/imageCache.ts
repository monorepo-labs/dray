/// Pictures in chats: which draw their real pixels, within one budget, and
/// what each drew from, remembered across mounts.
///
/// A picture with its real URL in the page is decoded, on screen or not, so
/// the budget is spent on that. Each mounted picture is in one of three tiers:
///
/// - **drawn**: its real URL in the page. On screen always; beyond that the
///   nearest first, within `IMAGE_BUDGET_BYTES`.
/// - **warm**: near the view ([pictureRoot]) but not drawn. A file read
///   through `read_file` keeps its `blob:` bytes, so drawing it is a decode
///   and not a read; nothing in the page shows them.
/// - **far**: a placeholder of its size ([pictureSize]), holding nothing.
///
/// Where each mounted copy sits is its `View`, reported by the chat's scroller
/// (`usePictureView`). One plan over every picture, run after any change,
/// picks the drawn set in this order of what goes first:
///
/// 1. on screen in a chat left earlier, or a pane hidden earlier;
/// 2. near the view, farthest first;
/// 3. on screen in the chat left last, so a switch back beats drawing ahead;
/// 4. never what is on screen, even over budget.
///
/// A picture on screen when its chat is left is kept, an off-screen `Image`
/// pinned on its URL so a switch back paints in its first frame, and goes
/// `KEPT_FOR_MS` later unless the reader came back.

import { readLocalStorage, writeLocalStorage } from "@/hooks/useLocalStorage";
import { knownSize, noteSize, watchSizes } from "@/lib/pictureSize";

/// Where one mounted copy of a picture sits.
/// - `near`: within `NEAR_SCREENS` of the view, so warm, and drawn if it fits.
/// - `unreported`: mounted, not yet seen by the observer. A switch mounts,
///   unmounts and mounts again within a frame, so this counts as on screen in
///   the chat just left, or that first pass frees what was kept for the second.
/// - `hidden`: its pane is `display: none`. Frozen as it was, kept like a
///   left chat's, so showing the pane draws no placeholders.
/// - `viewing`: off screen, but its message's viewer is on it or a step away
///   (`viewedAround`).
export type View = "visible" | "near" | "far" | "hidden" | "viewing" | "unreported";

/// Decoded bytes of every drawn picture, at 4 a pixel and each picture once,
/// plus every held `blob:` of a file read through `read_file`. A kept pin
/// counts as decoded too: WebKitGTK holds only its file bytes, but what an
/// off-page `Image` holds on a Mac is unmeasured.
///
/// About six 2880×1800 screenshots drawn at once: at two to a screen, the
/// screen and about one more each way. A drawn one measured about 2.7× its
/// pixel bytes in WebKitGTK's RSS under software GL, which keeps its textures
/// in the web process; the Mac's multiple is unmeasured.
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
/// Kept across launches beside the sizes: a known size skips the probe that
/// would learn a refusal, and a path not known refused reads only once its
/// drawn `<img>` fails, which is too late to read ahead of the screen.
const REFUSED_KEY = "dray.pictureRefused";

type Entry = {
  src: string;
  /// Fingerprint of the bytes behind a `blob:` URL this cache made, which it
  /// revokes on eviction; `null` for a URL the webview loads itself.
  print: string | null;
  /// The blob's bytes.
  blob: number;
  /// On a picture kept for a switch back while nothing mounts it.
  pin: { src: string } | null;
};

type HoldRec = { view: View; distance: () => number; since: number };

const entries = new Map<string, Entry>();
const holds = new Map<string, Set<HoldRec>>();
/// Unmounted pictures kept for a switch back, by when their chat was left.
const kept = new Map<string, number>();
const drawn = new Set<string>();
const warm = new Set<string>();
/// `blob:` URLs replaced while their picture was mounted, revoked once it is not.
const retired = new Map<string, string[]>();
const reads = new Map<string, Promise<string | null>>();
const expiries = new Map<string, ReturnType<typeof setTimeout>>();
let refusedPaths: Set<string> | null = null;
const listeners = new Map<string, Set<() => void>>();
/// Bumped on every change `watchImage` reports, so a picture rendered before it
/// subscribed can tell it missed one: a remount's first plan often runs first.
const revisions = new Map<string, number>();
let budget = IMAGE_BUDGET_BYTES;
let planQueued = false;

// A picture's cost is its size, so a size learned on load or rewritten under
// the same name moves the budget, with no hold changing to say so.
watchSizes((key) => {
  if (holds.has(key) || kept.has(key)) schedulePlan();
});

export type Cached = {
  src: string;
  /// Read through `read_file`, so the file may have been rewritten since:
  /// agents retake `/tmp/shot.png` under one name. Attachments, recordings and
  /// shots, which the webview loads itself, are written once.
  recheck: boolean;
  /// Kept for a switch back, so an `<img>` on this URL paints synchronously.
  decoded: boolean;
};

/// What `key` drew from last, or `null`.
export function cachedImage(key: string): Cached | null {
  const entry = entries.get(key);
  return entry ? { src: entry.src, recheck: entry.print !== null, decoded: entry.pin !== null } : null;
}

/// True while `src` is still a URL this cache answers for `key`: a `blob:` it
/// let go of is revoked, and a copy of it held elsewhere would draw nothing.
export function isLiveImage(key: string, src: string): boolean {
  return entries.get(key)?.src === src || (retired.get(key)?.includes(src) ?? false);
}

/// True while `key` should draw its real picture rather than a placeholder.
export function isDrawn(key: string): boolean {
  return drawn.has(key);
}

/// True while `key` should hold its bytes, drawn or not: a file read through
/// `read_file` reads ahead of being drawn.
export function wantsBytes(key: string): boolean {
  return drawn.has(key) || warm.has(key);
}

/// A number that moves whenever `key` changes tier or what it draws from, the
/// snapshot `useSyncExternalStore` compares after subscribing.
export function imageRevision(key: string): number {
  return revisions.get(key) ?? 0;
}

/// Calls `fn` whenever `key` changes tier, or what it draws from changes.
export function watchImage(key: string, fn: () => void): () => void {
  let set = listeners.get(key);
  if (!set) listeners.set(key, (set = new Set()));
  set.add(fn);
  return () => {
    set.delete(fn);
    if (set.size === 0) listeners.delete(key);
  };
}

/// Which of a viewer's `ids` stay warm while it is open on `at`: that one and
/// a step either way, wrapping as its arrows do. The rest read when stepped
/// to, so a message of sixty screenshots holds three files' bytes, not sixty.
export function viewedAround<T>(ids: T[], at: number): Set<T> {
  const n = ids.length;
  const out = new Set<T>();
  if (n === 0) return out;
  const i = Math.min(Math.max(at, 0), n - 1);
  for (const step of [-1, 0, 1]) out.add(ids[(i + step + n) % n]);
  return out;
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
      if (inView && drawn.has(key) && (entries.has(key) || reads.has(key))) {
        const at = rec.view === "hidden" ? rec.since : Date.now();
        kept.set(key, Math.max(kept.get(key) ?? 0, at));
        expire(key);
      }
      if (!holds.has(key)) {
        for (const url of retired.get(key) ?? []) URL.revokeObjectURL(url);
        retired.delete(key);
        const entry = entries.get(key);
        if (entry && !kept.has(key)) drop(key, entry, false);
        else if (entry && !entry.pin) entry.pin = pin(entry.src);
      }
      schedulePlan();
    },
  };
}

/// Records a URL the webview loaded `key` from by itself.
export function rememberImage(key: string, src: string): void {
  if (entries.get(key)?.src === src) return;
  put(key, { src, print: null, blob: 0, pin: null });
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
    put(key, { src, print, blob: blob.size, pin: null });
    return src;
  })();
  reads.set(key, done);
  void done.finally(() => reads.delete(key)).catch(() => {});
  return done;
}

/// One picture's own `read_file` read: `src` null while it runs.
export type PictureRead = { path: string; src: string | null; failed: boolean };

/// What a picture keeps of its read once `readImage` answered `url`, with
/// `shown` the cached picture already drawn; `undefined` keeps what it has. A
/// read the cache dropped, because the picture went far before it landed,
/// leaves nothing, so the picture reads again when it comes near rather than
/// waiting on a read that is gone.
export function readLanded(path: string, url: string | null, shown: string | null): PictureRead | null | undefined {
  if (url && !isLiveImage(path, url)) return shown ? undefined : null;
  if (url && url !== shown) return { path, src: url, failed: false };
  if (!url && !shown) return { path, src: null, failed: true };
  return undefined;
}

/// True while a picture should start reading `path` through `read_file`: it
/// wants its bytes, no read of its own runs or landed, nothing is cached, and
/// the asset protocol refused it. Watched as a whole, since the refusal is
/// often learned later, by the size probe, while the picture already wants its
/// bytes.
export function needsRead(path: string, reading: PictureRead | null): boolean {
  return wantsBytes(path) && !reading && !entries.has(path) && refusals().has(path);
}

/// True once the asset protocol has refused `path`, in this launch or an earlier one.
export function wasRefused(path: string): boolean {
  return refusals().has(path);
}

/// Notes the asset protocol refused `path`, so its next mount, this launch or
/// a later one, skips straight to `read_file`.
export function markRefused(path: string): void {
  const refused = refusals();
  refused.delete(path);
  refused.add(path);
  if (refused.size > REFUSED_CAP) refused.delete(refused.values().next().value!);
  writeLocalStorage(REFUSED_KEY, [...refused]);
}

function refusals(): Set<string> {
  if (refusedPaths) return refusedPaths;
  const stored = readLocalStorage<unknown>(REFUSED_KEY, []);
  refusedPaths = new Set(Array.isArray(stored) ? stored.filter((p): p is string => typeof p === "string") : []);
  return refusedPaths;
}

/// Forgets `key`, for a URL that stopped loading: a file moved or deleted.
export function forgetImage(key: string): void {
  const entry = entries.get(key);
  if (entry) drop(key, entry, false);
}

/// What the budget counts now: drawn pictures' pixels, kept pins' and every
/// held blob, for tests and the demo's meter.
export function cachedBytes(): number {
  let total = 0;
  for (const key of drawn) total += pixels(key);
  for (const [key, entry] of entries) {
    total += entry.blob;
    if (entry.pin && !drawn.has(key)) total += pixels(key);
  }
  return total;
}

/// Runs a pending plan now, for tests.
export function planImages(): void {
  if (planQueued) plan();
}

/// Empties the cache, for tests, with a budget a test can fill. Refusals are
/// read from storage again, as a launch does.
export function clearImageCache(cap = IMAGE_BUDGET_BYTES): void {
  budget = cap;
  for (const [key, entry] of [...entries]) drop(key, entry, false);
  for (const timer of expiries.values()) clearTimeout(timer);
  expiries.clear();
  holds.clear();
  kept.clear();
  drawn.clear();
  warm.clear();
  retired.clear();
  refusedPaths = null;
  listeners.clear();
  revisions.clear();
  planQueued = false;
}

export type Candidate = { key: string; tier: number; order: number; cost: number };

/// Which pictures are drawn: by tier, highest first, then by `order`, lowest
/// first, while their cost fits in `budget`. Tier 4, on screen, always.
export function rankDrawn(candidates: Candidate[], cap: number): Set<string> {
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

/// Warm pictures' blobs are held whether drawn or not, so they come off the
/// budget first and near pictures are ranked on their pixels alone.
function candidates(warmNow: Set<string>): Candidate[] {
  let newest = -Infinity;
  for (const at of kept.values()) newest = Math.max(newest, at);
  for (const set of holds.values()) {
    for (const rec of set) if (rec.view === "hidden") newest = Math.max(newest, rec.since);
  }
  const out = new Map<string, Candidate>();
  const consider = (key: string, tier: number, order: number) => {
    const old = out.get(key);
    if (old && (old.tier > tier || (old.tier === tier && old.order <= order))) return;
    const blob = warmNow.has(key) ? 0 : (entries.get(key)?.blob ?? 0);
    out.set(key, { key, tier, order, cost: pixels(key) + blob });
  };
  const left = (key: string, at: number) => consider(key, at >= newest - SAME_LEAVE_MS ? LEFT_LAST : LEFT_EARLIER, -at);
  for (const [key, set] of holds) {
    for (const rec of set) {
      if (rec.view === "visible") consider(key, ON_SCREEN, 0);
      // Keeps what a remount found drawn; draws nothing new, or opening a
      // chat would start drawing its whole window before anything reported.
      else if (rec.view === "unreported" && drawn.has(key)) consider(key, LEFT_LAST, 0);
      else if (rec.view === "viewing") consider(key, NEAR, -1);
      else if (rec.view === "near") consider(key, NEAR, rec.distance());
      else if (rec.view === "hidden") left(key, rec.since);
    }
  }
  for (const [key, at] of kept) left(key, at);
  return [...out.values()];
}

function pixels(key: string): number {
  const size = knownSize(key);
  return size ? size.w * size.h * 4 : UNKNOWN_COST;
}

function warmKeys(): Set<string> {
  const out = new Set<string>();
  for (const [key, set] of holds) {
    for (const rec of set) if (rec.view === "near" || rec.view === "viewing") out.add(key);
  }
  return out;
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
  const warmNow = warmKeys();
  let reserved = 0;
  for (const key of warmNow) reserved += entries.get(key)?.blob ?? 0;
  const next = rankDrawn(candidates(warmNow), budget - reserved);
  const changed = new Set<string>();
  for (const key of [...drawn]) {
    if (next.has(key)) continue;
    drawn.delete(key);
    changed.add(key);
  }
  for (const key of next) {
    if (drawn.has(key)) continue;
    drawn.add(key);
    changed.add(key);
  }
  for (const key of [...warm]) {
    if (warmNow.has(key)) continue;
    warm.delete(key);
    changed.add(key);
  }
  for (const key of warmNow) {
    if (warm.has(key)) continue;
    warm.add(key);
    changed.add(key);
  }
  for (const key of changed) if (!wantsBytes(key)) letGo(key);
  // A picture mounted again and drawn by the page needs its pin no longer.
  for (const [key, set] of holds) {
    const entry = entries.get(key);
    if (entry?.pin && [...set].some((rec) => rec.view !== "unreported")) unpin(entry);
  }
  for (const key of changed) notify(key);
}

/// Frees what `key` held now that it is neither drawn nor warm. A mounted
/// picture keeps a URL the webview loads itself, which costs nothing undrawn,
/// but not a blob, which is read again when the picture comes near.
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
  if (entry.print !== null) drop(key, entry, false);
}

function notify(key: string) {
  revisions.set(key, imageRevision(key) + 1);
  for (const fn of listeners.get(key) ?? []) fn();
}

function put(key: string, entry: Entry) {
  const old = entries.get(key);
  if (old) drop(key, old, true);
  // A read landing after its picture unmounted out of view, or went far, has
  // nothing to draw: it reads again when it comes near.
  const stale = !holds.has(key) ? !kept.has(key) : entry.print !== null && !wantsBytes(key);
  if (stale) {
    if (entry.print !== null) URL.revokeObjectURL(entry.src);
    return;
  }
  entries.set(key, entry);
  if (!holds.has(key)) entry.pin = pin(entry.src);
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
}

/// `retire` keeps a replaced blob alive while its picture is mounted, since
/// the `<img>` swaps to the new one only on its next render.
function drop(key: string, entry: Entry, retire: boolean) {
  unpin(entry);
  if (entries.get(key) === entry) entries.delete(key);
  if (entry.print === null) return;
  if (retire && holds.has(key)) retired.set(key, [...(retired.get(key) ?? []), entry.src]);
  else URL.revokeObjectURL(entry.src);
}

/// An off-screen image on a kept picture's URL, so the webview keeps the
/// resource, and its pixels where it will, until the chat is come back to.
function pin(src: string): { src: string } | null {
  if (typeof Image === "undefined") return null;
  const img = new Image();
  img.src = src;
  img.decode().then(
    () => {
      if (img.src) noteSizeOf(img);
    },
    () => {},
  );
  return img;
}

function noteSizeOf(img: HTMLImageElement) {
  for (const [key, entry] of entries) if (entry.pin === img) noteSize(key, img.naturalWidth, img.naturalHeight);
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
