import { useCallback, useEffect, useState, type ReactNode, type SyntheticEvent } from "react";

import { GalleryPicture, useInImageRow, useMessageMedia } from "@/components/chat/ImageGallery";
import ImageLightbox from "@/components/chat/ImageLightbox";
import { usePictureView } from "@/hooks/usePictureView";
import { basename } from "@/lib/format";
import {
  cachedImage,
  forgetImage,
  wantsBytes,
  isLiveImage,
  markRefused,
  needsRead,
  readImage,
  readLanded,
  type PictureRead,
  rememberImage,
  wasRefused,
} from "@/lib/imageCache";
import { dataUrlSize, urlSize, type Size } from "@/lib/pictureSize";
import { fileSrc, invoke } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { FileBody } from "@/types/events";

/// `path`'s size without decoding it: through the URL the webview loads, or,
/// where that is refused, `read_file`'s bytes, of which only the header is read.
async function probe(path: string): Promise<Size | null> {
  if (!wasRefused(path)) {
    const size = await urlSize(fileSrc(path));
    if (size) return size;
    markRefused(path);
  }
  const body = await invoke<FileBody>("read_file", { path });
  return body.kind === "image" ? dataUrlSize(body.dataUrl) : null;
}

/// An image file the agent named in its reply — a screenshot path or a markdown
/// image — drawn where it is named and opened full size on click. Phrasing
/// content, since it sits inside the paragraph that names it.
///
/// `path` is qualified for the session's server. It loads through `fileSrc`
/// first, which serves attachments and recordings alone, then through
/// `read_file`'s `data:` URL, the Files view's own route to any other file.
/// Only while near the view ([imageCache]): off screen it draws a placeholder
/// of its size, and a remount — switching tasks and back — of one left on
/// screen paints in its first frame.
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
  const [read, setRead] = useState<PictureRead | null>(null);
  // A blob the cache let go of is revoked, so a read it no longer answers
  // for is no read at all.
  const reading = read?.path === path && (read.src === null || isLiveImage(path, read.src)) ? read : null;
  const hit = reading ? null : cachedImage(path);
  // Refused before: straight to `read_file`, not a round trip to a 403 first.
  const skipDirect = !hit && !reading && wasRefused(path);

  // What the picture is, drawn or not: the viewer opens on it. One still to
  // read is in the viewer too, pending, and reads once stepped to or beside.
  const real = reading ? reading.src : hit ? hit.src : skipDirect ? null : fileSrc(path);
  const slot = useMessageMedia(
    real ? { src: real, name: basename(path) } : { src: "", name: basename(path), pending: true },
  );
  const pic = usePictureView(path, { viewing: open || !!slot?.viewing, probe: () => probe(path) });
  const src = pic.drawn ? real : null;
  const inRow = useInImageRow();

  /// Reads `path` through `read_file`. `shown` is the cached picture already on
  /// screen, which stays unless the file's bytes changed.
  const startRead = useCallback(
    (shown: string | null) => {
      const settle = (next: PictureRead | null | undefined) =>
        next !== undefined && setRead((cur) => (!cur || cur.path === path ? next : cur));
      if (!shown) settle({ path, src: null, failed: false });
      readImage(path, () =>
        invoke<FileBody>("read_file", { path }).then((body) => (body.kind === "image" ? body.dataUrl : null)),
      ).then(
        (url) => settle(readLanded(path, url, shown)),
        () => !shown && settle({ path, src: null, failed: true }),
      );
    },
    [path],
  );

  // Reads when it comes near, ahead of being drawn. One drawn from cache that
  // came through `read_file` reads again behind it, once per coming near,
  // since agents rewrite `/tmp/shot.png` under one name.
  const recheck = hit?.recheck ? hit.src : null;
  useEffect(() => {
    if (pic.wantsBytes && wantsBytes(path) && recheck) startRead(recheck);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [startRead, pic.wantsBytes]);
  // Reads once it wants its bytes and has none, judged again on every change
  // to the picture: a change between this render and the effect would
  // otherwise leave the deps as they were and the read never started.
  const mustRead = needsRead(path, reading);
  useEffect(() => {
    if (mustRead && needsRead(path, reading)) startRead(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [startRead, mustRead, pic.revision]);

  // A picture of no size learned yet draws a bare stand-in until it is near,
  // and that stand-in is still its place in the message's viewer: one never
  // placed there is never stepped to, and never loads from it.
  const picRef = pic.ref;
  const slotRef = slot?.ref;
  const standInRef = useCallback(
    (el: HTMLElement | null) => {
      picRef(el);
      slotRef?.(el);
    },
    [picRef, slotRef],
  );

  if (reading?.failed) return <>{fallback}</>;

  const shown = src ?? pic.placeholder;
  // Nothing to draw yet, but something to watch: the observer is what says
  // the picture came near.
  if (!shown) return <span ref={standInRef} />;
  const placeholder = !src;
  const decoded = !!hit?.decoded && src === hit.src;

  const onLoad = (e: SyntheticEvent<HTMLImageElement>) => {
    pic.onLoad(e);
    if (src && !reading && !hit) rememberImage(path, src);
  };
  const onError = () => {
    if (reading) return setRead({ path, src: null, failed: true });
    // A cached URL that stopped loading: the file moved, so ask for it afresh.
    if (hit) forgetImage(path);
    else markRefused(path);
    startRead(null);
  };
  const handlers = placeholder ? {} : { onLoad, onError };

  if (slot && inRow) {
    return (
      <GalleryPicture
        src={shown}
        alt={alt}
        slot={slot}
        decoded={decoded}
        placeholder={placeholder}
        imgRef={pic.ref}
        {...handlers}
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
          ref={pic.ref}
          src={shown}
          alt={alt}
          loading="eager"
          decoding={decoded ? "sync" : "async"}
          {...handlers}
          className={cn("block max-h-72 max-w-full", placeholder && "bg-muted")}
        />
      </button>
      {/* Outside the button, since a click in the portal bubbles to it. */}
      {!slot && real && (
        <ImageLightbox
          images={[{ src: real, name: basename(path) }]}
          index={open ? 0 : null}
          onIndex={() => {}}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}
