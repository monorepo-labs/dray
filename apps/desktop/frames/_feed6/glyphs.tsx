// The icons beside the heart. A context, so a frame can compare others.
import { createContext, type ComponentType } from "react";
import { BookOpenIcon } from "@heroicons/react/16/solid";

type Glyph = ComponentType<{ className?: string }>;

/// The app's reply arrow, filled as the heart is: no filled set it uses has one.
export function ReplyFilled({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden className={className}>
      <path d="M6.32 2.68a.85.85 0 0 1 1.43.62v2.2c3.95.3 6.6 2.75 7 7.02.06.62-.72.93-1.1.44-1.45-1.85-3.25-2.62-5.9-2.68v2.42a.85.85 0 0 1-1.43.62L1.63 8.62a.85.85 0 0 1 0-1.24z" />
    </svg>
  );
}

export const Glyphs = createContext<{ Reply: Glyph; Read: Glyph }>({ Reply: ReplyFilled, Read: BookOpenIcon });
