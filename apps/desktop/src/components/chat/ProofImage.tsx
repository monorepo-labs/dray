import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

import { GalleryPicture, pictureLoading, useInImageRow, useMessageMedia } from "@/components/chat/ImageGallery";
import ImageLightbox from "@/components/chat/ImageLightbox";
import { basename } from "@/lib/format";
import {
  cachedImage,
  forgetImage,
  holdImage,
  markRefused,
  readImage,
  rememberImage,
  wasRefused,
} from "@/lib/imageCache";
import { fileSrc, invoke } from "@/lib/transport";
import type { FileBody } from "@/types/events";

/// One observer for every picture, reporting which are on screen. Clipping by
/// the transcript's scroll box counts, so a picture scrolled out reads as out.
let observer: IntersectionObserver | null = null;
const onView = new WeakMap<Element, (inView: boolean) => void>();

function observe(el: Element, report: (inView: boolean) => void): () => void {
  observer ??= new IntersectionObserver((seen) => {
    for (const entry of seen) onView.get(entry.target)?.(entry.isIntersecting);
  });
  onView.set(el, report);
  observer.observe(el);
  return () => {
    observer?.unobserve(el);
    onView.delete(el);
  };
}

/// What `read_file` answered for one path: `null` while it reads.
type Read = { path: string; src: string | null; failed: boolean };

/// An image file the agent named in its reply — a screenshot path or a markdown
/// image — drawn where it is named and opened full size on click. Phrasing
/// content, since it sits inside the paragraph that names it.
///
/// `path` is qualified for the session's server. It loads through `fileSrc`
/// first, which serves attachments and recordings alone, then through
/// `read_file`'s `data:` URL, the Files view's own route to any other file.
/// Whichever drew it is remembered ([imageCache]), so a remount — switching
/// tasks and back — paints it in its first frame.
///
/// Inside a `MessageMedia` it opens the message's viewer, and inside an
/// `ImageGallery` it is one tile of the row.
export default function ProofImage({
  path,
  alt = "",
  fallback = null,
}: {
  path: string;
  alt?: string;
  /// Drawn where neither route finds a picture.
  fallback?: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const [read, setRead] = useState<Read | null>(null);
  const reading = read?.path === path ? read : null;
  // Looked up once per path, so the recheck below compares against what drew.
  const cached = useMemo(() => cachedImage(path), [path]);
  const hit = reading ? null : cached;
  // Refused before: straight to `read_file`, not a round trip to a 403 first.
  const skipDirect = !hit && !reading && wasRefused(path);

  const src = reading ? reading.src : hit ? hit.src : skipDirect ? null : fileSrc(path);
  const slot = useMessageMedia(src ? { src, name: basename(path) } : null);
  const inRow = useInImageRow();

  // On screen as it unmounts: the cache keeps it only then ([imageCache]).
  const inView = useRef<boolean | null>(null);
  const unobserve = useRef<(() => void) | null>(null);
  const viewRef = useCallback((el: HTMLImageElement | null) => {
    unobserve.current?.();
    unobserve.current = el ? observe(el, (seen) => (inView.current = seen)) : null;
  }, []);
  useEffect(() => {
    const release = holdImage(path);
    return () => release(inView.current);
  }, [path]);

  /// Reads `path` through `read_file`. `shown` is the cached picture already on
  /// screen, which stays unless the file's bytes changed.
  const startRead = useCallback(
    (shown: string | null) => {
      const settle = (next: Read) => setRead((cur) => (!cur || cur.path === path ? next : cur));
      if (!shown) settle({ path, src: null, failed: false });
      readImage(path, () =>
        invoke<FileBody>("read_file", { path }).then((body) => (body.kind === "image" ? body.dataUrl : null)),
      ).then(
        (url) => {
          if (url && url !== shown) settle({ path, src: url, failed: false });
          else if (!url && !shown) settle({ path, src: null, failed: true });
        },
        () => !shown && settle({ path, src: null, failed: true }),
      );
    },
    [path],
  );

  // A picture drawn from cache that came through `read_file` reads again behind
  // it, since agents rewrite `/tmp/shot.png` under one name.
  const recheck = hit?.recheck ? hit.src : null;
  useEffect(() => {
    if (recheck) startRead(recheck);
    else if (skipDirect) startRead(null);
    // Once per path: both turn false the moment a read lands.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [startRead]);

  if (reading?.failed) return <>{fallback}</>;
  if (!src) return null;

  const onLoad = () => {
    if (!reading && !hit) rememberImage(path, src);
  };
  const onError = () => {
    if (reading) return setRead({ path, src: null, failed: true });
    // A cached URL that stopped loading: the file moved, so ask for it afresh.
    if (hit) forgetImage(path);
    else markRefused(path);
    startRead(null);
  };

  if (slot && inRow) {
    return (
      <GalleryPicture
        src={src}
        alt={alt}
        slot={slot}
        cached={!!hit}
        imgRef={viewRef}
        onLoad={onLoad}
        onError={onError}
      />
    );
  }

  return (
    <>
      {/* A button so focus has somewhere to come back to when the viewer closes. */}
      <button
        ref={slot?.ref}
        type="button"
        onClick={(e) => (slot ? slot.open(e.currentTarget) : setOpen(true))}
        className="mt-1.5 block w-fit max-w-full cursor-zoom-in overflow-hidden rounded-xl border border-border"
      >
        <img
          ref={viewRef}
          src={src}
          alt={alt}
          {...pictureLoading(!!hit)}
          onLoad={onLoad}
          onError={onError}
          className="block max-h-72 max-w-full"
        />
      </button>
      {/* Outside the button, since a click in the portal bubbles to it. */}
      {!slot && (
        <ImageLightbox
          images={[{ src, name: basename(path) }]}
          index={open ? 0 : null}
          onIndex={() => {}}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}
