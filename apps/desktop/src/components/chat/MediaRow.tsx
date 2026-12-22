import { fileSrc } from "@/lib/transport";
import { useState } from "react";

import ImageLightbox, { Thumb, type LightboxImage } from "@/components/chat/ImageLightbox";
import ImageRow from "@/components/chat/ImageRow";
import VideoPlayer from "@/components/chat/VideoPlayer";
import { useSessionPath } from "@/hooks/useChatSession";
import { basename } from "@/lib/format";
import type { Media } from "@/lib/transcript";

/// Tiles drawn before the rest fold into a count — the user bubble's number.
const MAX_SHOWN = 3;

/// What a collapsed stretch of work took: pictures and recordings, lifted out
/// from behind its summary line.
///
/// One thing draws the way its own row would — a screenshot wide, a recording
/// playing in place. Two or more become square tiles opening the viewer, since
/// a stretch can hold a dozen screenshots and a dozen at reading size is a
/// scroll standing in for one line.
export default function MediaRow({ media }: { media: Media[] }) {
  const onServer = useSessionPath();
  const [openIndex, setOpenIndex] = useState<number | null>(null);

  if (media.length === 1) {
    const [only] = media;
    return "image" in only ? (
      <ImageRow images={[only.image]} />
    ) : (
      <VideoPlayer src={fileSrc(onServer(only.video))} />
    );
  }

  const placed = media.flatMap((m): { item: LightboxImage; key: string | null }[] => {
    if ("video" in m) return [{ item: { src: fileSrc(onServer(m.video)), name: basename(m.video), video: true }, key: null }];
    const src = m.image.path ? fileSrc(onServer(m.image.path)) : m.image.url;
    if (!src) return [];
    const key = m.image.path ? onServer(m.image.path) : null;
    return [{ item: { src, name: m.image.path ? basename(m.image.path) : "image" }, key }];
  });
  const items = placed.map((p) => p.item);
  if (items.length === 0) return null;

  const hidden = items.length - MAX_SHOWN;

  return (
    <div className="flex max-w-full flex-wrap gap-1.5">
      {items.slice(0, MAX_SHOWN).map((item, i) => (
        <button
          key={i}
          type="button"
          onClick={() => setOpenIndex(i)}
          aria-label={item.video ? `Play ${item.name}` : `Open ${item.name}`}
          className="size-20 cursor-zoom-in overflow-hidden rounded-md border border-border transition-opacity hover:opacity-90"
        >
          <Thumb item={item} pictureKey={placed[i].key} className="size-full" />
        </button>
      ))}

      {hidden > 0 && (
        <button
          type="button"
          onClick={() => setOpenIndex(MAX_SHOWN)}
          aria-label={`Show ${hidden} more`}
          className="size-20 rounded-md bg-card text-chat text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        >
          +{hidden}
        </button>
      )}

      <ImageLightbox
        images={items}
        index={openIndex}
        onIndex={setOpenIndex}
        onClose={() => setOpenIndex(null)}
      />
    </div>
  );
}
