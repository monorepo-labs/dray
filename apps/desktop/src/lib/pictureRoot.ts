/// Where each picture sits in its chat's scroller: on screen, near it, far, or
/// hidden with its pane. Reported to the image cache ([imageCache]), which
/// decides what is decoded.
///
/// One `IntersectionObserver` pair per scroller rather than the viewport's,
/// since a root margin only reaches past the root's own clip, and the chat's
/// scroller is what clips its pictures.

import { createContext } from "react";

import type { View } from "@/lib/imageCache";

/// A chat's scroller as its pictures see it. The chat owns every write to its
/// `scrollTop`, so a picture changing height above the view asks it to move
/// rather than moving the scroller itself.
export type PictureRoot = {
  scroller: () => HTMLElement | null;
  /// False while the chat follows its bottom, glides, or is hidden: the pin
  /// and the glide place the view themselves.
  canShift: () => boolean;
  shift: (delta: number) => void;
  /// Puts a reader who has scrolled up back where the chat's last update found
  /// them. For a part of it that draws again in answer to that update.
  hold: () => void;
  /// Whether that found them in a running turn's work or below it.
  past: () => boolean;
};

/// The chat a picture is drawn in; `null` outside one, where every picture
/// counts as on screen, as before any of this.
export const PictureRootContext = createContext<PictureRoot | null>(null);

/// How far "near" reaches, in the scroller's own heights above and below the
/// view: a fast fling covers about a screen in the 50–100ms a Retina
/// screenshot takes to load and decode here.
export const NEAR_SCREENS = 2;

/// The near observer's root margin for a scroller `height` tall, in pixels:
/// the spec resolves a percentage margin against the root's width, so a
/// percentage would reach less than two screens in a narrow pane in an engine
/// that follows it. WebKitGTK and Chromium both use the height today.
export function nearMargin(height: number): string {
  return `${Math.round(height * NEAR_SCREENS)}px 0px`;
}

type Report = (view: View, distance: () => number) => void;
type Pic = { report: Report; seen: boolean; near: boolean; height: number | null };
type Root = {
  scroller: HTMLElement;
  seen: IntersectionObserver;
  near: IntersectionObserver;
  /// The scroller height `near`'s margin was made for.
  nearFor: number;
  sizes: ResizeObserver;
  hidden: boolean;
  pics: Map<Element, Pic>;
};

const roots = new WeakMap<HTMLElement, Root>();

/// Pixels between a box and the view, 0 where they overlap.
export function gap(box: { top: number; bottom: number }, view: { top: number; bottom: number }): number {
  if (box.bottom < view.top) return view.top - box.bottom;
  if (box.top > view.bottom) return box.top - view.bottom;
  return 0;
}

/// One picture's height before and after a resize pass, and where it starts.
/// `before` is null for one never measured, which moves nothing.
export type Resized = { top: number; before: number | null; after: number };

/// How far to move the scroll for pictures that changed height, so what the
/// reader is looking at stays put. Pictures side by side in one row, a gallery,
/// move what follows by the row's growth once: its tallest picture's. So a
/// shorter one growing inside a taller row moves nothing. Only rows starting
/// above the view's top count. Unchanged pictures of a changed row come with
/// `before` equal to `after`.
export function rowShift(pics: Resized[], viewTop: number): number {
  const rows: Resized[][] = [];
  for (const pic of pics) {
    const row = rows.find((r) => Math.abs(r[0].top - pic.top) <= 1);
    if (row) row.push(pic);
    else rows.push([pic]);
  }
  let delta = 0;
  for (const row of rows) {
    if (row[0].top >= viewTop) continue;
    const after = Math.max(...row.map((p) => p.after));
    const before = Math.max(...row.map((p) => p.before ?? p.after));
    delta += after - before;
  }
  return delta;
}

/// The height a picture's new element starts its record from: the last one
/// measured for the element it drew before (a bare `span` while its size is
/// unknown, then its `img`), so the height the swap gained above the view
/// still moves the view. Never another picture's.
export function carriedHeight(last: { key: string; height: number | null } | null, key: string): number | null {
  return last && last.key === key ? last.height : null;
}

/// Reports where `el` sits in `api`'s scroller as it changes, its height
/// record starting at `from`. Starts once the commit that mounted it is done,
/// since a child's ref lands before its chat's scroller ref does. The stop it
/// answers gives back the last height measured, for the next element.
export function observePicture(
  api: PictureRoot,
  el: Element,
  report: Report,
  from: number | null = null,
): () => number | null {
  let stop: (() => number | null) | null = null;
  let cancelled = false;
  queueMicrotask(() => {
    const scroller = api.scroller();
    if (cancelled || !scroller || !el.isConnected) return;
    const root = rootFor(api, scroller);
    const pic: Pic = { report, seen: false, near: false, height: from };
    root.pics.set(el, pic);
    root.seen.observe(el);
    root.near.observe(el);
    root.sizes.observe(el);
    stop = () => {
      root.pics.delete(el);
      root.seen.unobserve(el);
      root.near.unobserve(el);
      root.sizes.unobserve(el);
      if (root.pics.size === 0) {
        root.seen.disconnect();
        root.near.disconnect();
        root.sizes.disconnect();
        roots.delete(scroller);
      }
      return pic.height;
    };
  });
  return () => {
    cancelled = true;
    return stop ? stop() : from;
  };
}

/// Records every picture's height as it stands, after the chat moved the view
/// to put a row back where it was: that restore already absorbed any height a
/// picture gained, and the resize pass after it must not move the view again.
export function resyncPictures(scroller: HTMLElement | null): void {
  const root = scroller && roots.get(scroller);
  if (!root || root.hidden) return;
  for (const [el, pic] of root.pics) pic.height = el.getBoundingClientRect().height;
}

function rootFor(api: PictureRoot, scroller: HTMLElement): Root {
  const old = roots.get(scroller);
  if (old) return old;
  const distance = (el: Element) => () => gap(el.getBoundingClientRect(), scroller.getBoundingClientRect());
  const tell = (el: Element, pic: Pic) => pic.report(pic.seen ? "visible" : pic.near ? "near" : "far", distance(el));
  const watch = (field: "seen" | "near", margin: string) =>
    new IntersectionObserver(
      (seen) => {
        // Hidden, everything reads as off screen: the resize pass froze the
        // pictures instead, and puts them back from their boxes on show.
        if (root.hidden || scroller.clientHeight === 0) return;
        for (const entry of seen) {
          const pic = root.pics.get(entry.target);
          if (!pic) continue;
          pic[field] = entry.isIntersecting;
          tell(entry.target, pic);
        }
      },
      { root: scroller, rootMargin: margin },
    );
  const root: Root = {
    scroller,
    seen: watch("seen", "0px"),
    near: watch("near", nearMargin(scroller.clientHeight)),
    nearFor: scroller.clientHeight,
    sizes: new ResizeObserver((changed) => {
      if (scroller.clientHeight === 0) {
        if (root.hidden) return;
        root.hidden = true;
        for (const pic of root.pics.values()) {
          pic.height = null;
          if (pic.seen || pic.near) pic.report("hidden", () => 0);
        }
        return;
      }
      // A new height means a new reach. The new observer's first report gives
      // each picture its near-ness under it, so one near under both never
      // passes through far and keeps its tier.
      if (scroller.clientHeight !== root.nearFor) {
        const old = root.near;
        root.near = watch("near", nearMargin(scroller.clientHeight));
        root.nearFor = scroller.clientHeight;
        for (const el of root.pics.keys()) root.near.observe(el);
        old.disconnect();
      }
      const view = scroller.getBoundingClientRect();
      if (root.hidden) {
        root.hidden = false;
        const reach = view.height * NEAR_SCREENS;
        for (const [el, pic] of root.pics) {
          const box = el.getBoundingClientRect();
          pic.height = box.height;
          pic.seen = gap(box, view) === 0;
          pic.near = gap(box, view) <= reach;
          tell(el, pic);
        }
        return;
      }
      const resized: Resized[] = [];
      for (const item of changed) {
        const pic = root.pics.get(item.target);
        if (!pic) continue;
        // Out of layout, a running turn's folded row: coming back, it moves
        // nothing either, since the fold holds the reader's place.
        if (!item.target.getClientRects().length) {
          pic.height = null;
          continue;
        }
        const box = item.target.getBoundingClientRect();
        // Clipped above that turn's window, which holds the rows on screen.
        const clipped = item.target.closest("[inert]") !== null;
        resized.push({ top: box.top, before: clipped ? null : pic.height, after: box.height });
        pic.height = box.height;
      }
      if (resized.length === 0) return;
      // The rest of each changed row, which shares its height.
      for (const [el, pic] of root.pics) {
        if (changed.some((item) => item.target === el) || pic.height === null) continue;
        const top = el.getBoundingClientRect().top;
        if (resized.some((r) => Math.abs(r.top - top) <= 1)) resized.push({ top, before: pic.height, after: pic.height });
      }
      const delta = rowShift(resized, view.top);
      if (delta !== 0 && api.canShift()) api.shift(delta);
    }),
    hidden: scroller.clientHeight === 0,
    pics: new Map(),
  };
  root.sizes.observe(scroller);
  roots.set(scroller, root);
  return root;
}
