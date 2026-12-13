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
};

/// The chat a picture is drawn in; `null` outside one, where every picture
/// counts as on screen, as before any of this.
export const PictureRootContext = createContext<PictureRoot | null>(null);

/// How far "near" reaches, in the scroller's own heights above and below the
/// view: a fast fling covers about a screen in the 50–100ms a Retina
/// screenshot takes to load and decode here.
export const NEAR_SCREENS = 2;

type Report = (view: View, distance: () => number) => void;
type Pic = { report: Report; seen: boolean; near: boolean; height: number | null };
type Root = {
  scroller: HTMLElement;
  seen: IntersectionObserver;
  near: IntersectionObserver;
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

/// How far to move the scroll when a picture's height goes from `before` to
/// `after`: by the change where the picture starts above the view's top, so
/// what the reader is looking at stays put, and not at all otherwise.
export function shiftFor(before: number, after: number, top: number, viewTop: number): number {
  return top < viewTop ? after - before : 0;
}

/// Reports where `el` sits in `api`'s scroller as it changes. Starts once the
/// commit that mounted it is done, since a child's ref lands before its
/// chat's scroller ref does.
export function observePicture(api: PictureRoot, el: Element, report: Report): () => void {
  let stop: (() => void) | null = null;
  let cancelled = false;
  queueMicrotask(() => {
    const scroller = api.scroller();
    if (cancelled || !scroller || !el.isConnected) return;
    const root = rootFor(api, scroller);
    root.pics.set(el, { report, seen: false, near: false, height: null });
    root.seen.observe(el);
    root.near.observe(el);
    root.sizes.observe(el);
    stop = () => {
      root.pics.delete(el);
      root.seen.unobserve(el);
      root.near.unobserve(el);
      root.sizes.unobserve(el);
      if (root.pics.size > 0) return;
      root.seen.disconnect();
      root.near.disconnect();
      root.sizes.disconnect();
      roots.delete(scroller);
    };
  });
  return () => {
    cancelled = true;
    stop?.();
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
    near: watch("near", `${NEAR_SCREENS * 100}% 0px`),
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
      let delta = 0;
      for (const item of changed) {
        const pic = root.pics.get(item.target);
        if (!pic) continue;
        const box = item.target.getBoundingClientRect();
        const before = pic.height;
        pic.height = box.height;
        if (before !== null) delta += shiftFor(before, box.height, box.top, view.top);
      }
      if (delta !== 0 && api.canShift()) api.shift(delta);
    }),
    hidden: scroller.clientHeight === 0,
    pics: new Map(),
  };
  root.sizes.observe(scroller);
  roots.set(scroller, root);
  return root;
}
