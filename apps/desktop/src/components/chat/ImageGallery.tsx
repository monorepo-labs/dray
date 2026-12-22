import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useReducer,
  useState,
  type ReactNode,
  type RefCallback,
  type SyntheticEvent,
} from "react";

import ImageLightbox, { type LightboxImage } from "@/components/chat/ImageLightbox";
import { viewedAround } from "@/lib/imageCache";
import { cn } from "@/lib/utils";

/// How big a picture in a message's text is drawn. Capped on both axes and
/// cropped on neither, so a phone screenshot lands narrow and a desktop one
/// wide and short; the whole picture is one click away. 288px rather than 320
/// because four phone screenshots then fit one row of a bot's bubble.
export const GALLERY_IMAGE_CLASS =
  "block max-h-72 max-w-[min(100%,36rem)] rounded-lg border border-border object-contain";

type Entry = { el: { current: HTMLElement | null }; item: LightboxImage };

type Media = {
  register: (id: string, entry: Entry | null) => void;
  open: (id: string, focusTo: HTMLElement | null) => void;
  count: () => number;
};

const MediaContext = createContext<Media | null>(null);
const RowContext = createContext(false);
/// The items the open viewer is on or a step away from, by id; `null` closed.
const ViewingContext = createContext<Set<string> | null>(null);

/// What a picture or recording inside a `MessageMedia` gets back: where it sits
/// in the message, and how to open the message's viewer on it.
export type MessageMediaSlot = {
  /// On the element drawn in the message. Its place in the page is the item's
  /// place in the viewer.
  ref: RefCallback<HTMLElement>;
  /// `focusTo` is where focus lands once the viewer closes.
  open: (focusTo: HTMLElement | null) => void;
  /// How many items the message holds right now.
  count: () => number;
  /// The viewer is on this item or a step away, so its bytes stay held
  /// however far off screen it sits.
  viewing: boolean;
};

/// Puts this item in the viewer of the message around it, under its resolved
/// `src`, or `pending` while it has none yet; `null` outside one, where the
/// item opens its own way.
///
/// Reported rather than read off the markdown, because a local file only knows
/// its `src` once it has loaded or fallen back to `read_file`'s data URL.
export function useMessageMedia(item: LightboxImage | null): MessageMediaSlot | null {
  const media = useContext(MediaContext);
  const id = useId();
  const el = useRef<HTMLElement | null>(null);
  const register = media?.register;
  const has = !!item;
  const src = item?.src ?? "";
  const name = item?.name ?? "image";
  const video = item?.video ?? false;
  const pending = item?.pending ?? false;
  useEffect(() => {
    if (!register) return;
    register(id, has ? { el, item: { src, name, video, pending } } : null);
    return () => register(id, null);
  }, [register, id, has, src, name, video, pending]);
  const ref = useCallback((node: HTMLElement | null) => {
    el.current = node;
  }, []);
  const viewing = useContext(ViewingContext)?.has(id) ?? false;
  return useMemo(
    () => (media ? { ref, open: (focusTo) => media.open(id, focusTo), count: media.count, viewing } : null),
    [media, ref, id, viewing],
  );
}

/// True inside a row of pictures, where an item draws as a gallery tile.
export function useInImageRow(): boolean {
  return useContext(RowContext);
}

/// One agent message's pictures and recordings, opening one viewer that steps
/// through them all.
///
/// The message, not the row: an agent puts a screenshot under each paragraph
/// that describes it, and a viewer holding only the one clicked is a close and
/// reopen per picture. Ordered by where each sits in the page, since items
/// register as they load and a file read through `read_file` lands late.
export function MessageMedia({ children }: { children: ReactNode }) {
  const entries = useRef(new Map<string, Entry>());
  // Which item the viewer is on, by id: a picture far off screen loads only
  // once the viewer opens, and its registering lands while it is open, so the
  // list is read again on each one and an index into it would drift.
  const [openId, setOpenId] = useState<string | null>(null);
  const [, bump] = useReducer((n: number) => n + 1, 0);
  const openRef = useRef(openId);
  openRef.current = openId;
  // The list as last shown, kept through the close, so the fade-out draws the
  // picture it was showing.
  const last = useRef<{ ids: string[]; items: LightboxImage[] }>({ ids: [], items: [] });
  const focusTo = useRef<HTMLElement | null>(null);

  const placed = useCallback(
    () =>
      [...entries.current.entries()]
        .filter(([, entry]) => entry.el.current?.isConnected)
        .sort(([, a], [, b]) =>
          a.el.current!.compareDocumentPosition(b.el.current!) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1,
        ),
    [],
  );

  const media = useMemo<Media>(
    () => ({
      register: (id, entry) => {
        if (entry) entries.current.set(id, entry);
        else entries.current.delete(id);
        if (openRef.current) bump();
      },
      open: (id, to) => {
        if (!placed().some(([key]) => key === id)) return;
        focusTo.current = to;
        setOpenId(id);
      },
      count: () => placed().length,
    }),
    [placed],
  );

  if (openId) {
    const list = placed();
    last.current = { ids: list.map(([id]) => id), items: list.map(([, entry]) => entry.item) };
  }
  const at = openId ? last.current.ids.indexOf(openId) : -1;
  const ids = last.current.ids;
  const aroundKey = openId ? `${Math.max(at, 0)}:${ids.join(",")}` : null;
  // Rebuilt only when the place moves, or every item would re-render per register.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const around = useMemo(() => (openId ? viewedAround(ids, at) : null), [aroundKey]);

  return (
    <MediaContext.Provider value={media}>
      <ViewingContext.Provider value={around}>{children}</ViewingContext.Provider>
      {/* The viewer's own player must not join the message it is showing. */}
      <MediaContext.Provider value={null}>
        <ImageLightbox
          images={last.current.items}
          index={openId === null ? null : Math.max(at, 0)}
          onIndex={(index) => setOpenId(last.current.ids[index] ?? null)}
          onClose={() => setOpenId(null)}
          // WebKit never focuses a clicked button, so Radix's own return lands
          // on the body and the next Tab starts from the top of the window.
          onCloseAutoFocus={(e) => {
            const to = focusTo.current;
            if (!to?.isConnected) return;
            e.preventDefault();
            to.focus({ preventScroll: true });
          }}
        />
      </MediaContext.Provider>
    </MediaContext.Provider>
  );
}

/// A run of pictures from a message's markdown, side by side and wrapping.
///
/// Stacked, four phone screenshots are four screens of scroll; in a row they
/// read as the set they usually are.
export default function ImageGallery({ children }: { children: ReactNode }) {
  return (
    <div className="my-3 flex max-w-full flex-wrap items-start gap-1.5">
      <RowContext.Provider value>{children}</RowContext.Provider>
    </div>
  );
}

/// One picture in a gallery row, opening the message's viewer on click.
export function GalleryPicture({
  src,
  alt = "",
  slot,
  decoded = false,
  lazy = false,
  placeholder = false,
  imgRef,
  onLoad,
  onError,
}: {
  src: string | undefined;
  alt?: string;
  slot: MessageMediaSlot;
  /// Its pixels are already decoded, so it paints in the frame it mounts in.
  decoded?: boolean;
  /// Left to the webview to load as it nears: a picture the image cache does
  /// not manage, from someone else's server.
  lazy?: boolean;
  /// `src` stands in for a picture released off screen ([imageCache]).
  placeholder?: boolean;
  imgRef?: RefCallback<HTMLImageElement>;
  onLoad?: (e: SyntheticEvent<HTMLImageElement>) => void;
  onError?: () => void;
}) {
  return (
    <button
      ref={slot.ref}
      type="button"
      onClick={(e) => slot.open(e.currentTarget)}
      className="min-w-0 max-w-full cursor-zoom-in"
    >
      <img
        ref={imgRef}
        src={src}
        alt={alt}
        loading={lazy ? "lazy" : "eager"}
        decoding={decoded ? "sync" : "async"}
        onLoad={onLoad}
        onError={onError}
        className={cn(GALLERY_IMAGE_CLASS, "transition-opacity hover:opacity-90", placeholder && "bg-muted")}
      />
    </button>
  );
}
