import {
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
  type RefCallback,
  type SyntheticEvent,
} from "react";

import { holdImage, imageRevision, isDrawn, wantsBytes, watchImage, type Hold, type View } from "@/lib/imageCache";
import { knownSize, learnSize, noteSize, placeholderSrc, watchSizes, type Size } from "@/lib/pictureSize";
import { carriedHeight, observePicture, PictureRootContext } from "@/lib/pictureRoot";

export type PictureView = {
  /// On the element drawn: the picture, or what stands in for it.
  ref: RefCallback<Element>;
  /// Draw the real picture. False draws `placeholder`, which holds no pixels.
  drawn: boolean;
  /// Hold the picture's bytes, drawn or not: a file read through `read_file`
  /// reads now, so drawing it later is a decode and not a read.
  wantsBytes: boolean;
  /// An empty picture of this one's size, or `undefined` while it is unknown.
  placeholder: string | undefined;
  /// On the real picture's `load`, which teaches its size.
  onLoad: (e: SyntheticEvent<HTMLImageElement>) => void;
  /// Moves whenever the picture's tier, cached source or size does.
  revision: string;
};

/// One chat picture's place in the image cache: mounted under `key` (its path,
/// qualified for its server), reporting where it sits in the chat's scroller,
/// and told whether to draw itself, hold only its bytes, or draw its
/// placeholder ([imageCache]).
///
/// `key` null opts out, drawing as before. `viewing` holds the picture near
/// while a viewer is on it or a step away. `probe` learns its size at
/// idle while it is unknown, so its placeholder takes its real place before
/// the reader scrolls to it.
export function usePictureView(
  key: string | null,
  { viewing = false, probe }: { viewing?: boolean; probe?: () => Promise<Size | null> } = {},
): PictureView {
  const root = useContext(PictureRootContext);
  // An external store, not a bump on notify: the hold is taken in a layout
  // effect and its first plan can land before a passive subscription exists,
  // leaving a picture drawn in the cache and a placeholder on screen.
  const subscribe = useCallback(
    (fn: () => void) => {
      if (!key) return () => {};
      const unwatch = watchImage(key, fn);
      const unsize = watchSizes((changed) => changed === key && fn());
      return () => {
        unwatch();
        unsize();
      };
    },
    [key],
  );
  const revision = useSyncExternalStore(subscribe, () => {
    if (!key) return "";
    const known = knownSize(key);
    return `${imageRevision(key)}:${known ? `${known.w}x${known.h}` : ""}`;
  });

  const hold = useRef<Hold | null>(null);
  const place = useRef<{ view: View; distance: () => number }>({
    view: root ? "unreported" : "visible",
    distance: () => 0,
  });
  const viewingRef = useRef(viewing);
  viewingRef.current = viewing;
  const tell = useCallback(() => {
    const { view, distance } = place.current;
    if (view === "unreported") return;
    hold.current?.see(viewingRef.current && view !== "visible" ? "viewing" : view, distance);
  }, []);

  // A layout effect, so the hold exists before the observer's first report.
  useLayoutEffect(() => {
    if (!key) return;
    const h = holdImage(key);
    hold.current = h;
    tell();
    return () => {
      h.release();
      hold.current = null;
    };
  }, [key, tell]);
  useEffect(tell, [viewing, tell]);

  const unobserve = useRef<(() => number | null) | null>(null);
  const last = useRef<{ key: string; height: number | null } | null>(null);
  const ref = useCallback(
    (el: Element | null) => {
      const stop = unobserve.current;
      unobserve.current = null;
      if (stop && last.current) last.current = { key: last.current.key, height: stop() };
      if (!el || !root || !key) return;
      const from = carriedHeight(last.current, key);
      last.current = { key, height: from };
      unobserve.current = observePicture(
        root,
        el,
        (view, distance) => {
          place.current = { view, distance };
          tell();
        },
        from,
      );
    },
    [root, key, tell],
  );

  const size = key ? knownSize(key) : null;
  const probeRef = useRef(probe);
  probeRef.current = probe;
  const wantsSize = !!key && !!probe && !size;
  useEffect(() => {
    if (!key || !wantsSize) return;
    return learnSize(
      key,
      () => probeRef.current?.() ?? Promise.resolve(null),
      () => (place.current.view === "visible" ? 0 : place.current.distance()),
    );
  }, [key, wantsSize]);

  const onLoad = useCallback(
    (e: SyntheticEvent<HTMLImageElement>) => {
      if (key) noteSize(key, e.currentTarget.naturalWidth, e.currentTarget.naturalHeight);
    },
    [key],
  );

  return {
    ref,
    drawn: key ? isDrawn(key) : true,
    wantsBytes: key ? wantsBytes(key) : true,
    placeholder: size ? placeholderSrc(size) : undefined,
    onLoad,
    revision,
  };
}
