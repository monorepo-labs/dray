import { SHAPES, seededAvatar } from "@/lib/botAvatar";
import { SHAPE_PATHS } from "@/lib/botShapes";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar } from "@/types/events";

/// Every shape a face can take, in picker order: Blobatar's nine, then the
/// clover it never had.
export const FACE_SHAPES = [...SHAPES.map((s) => s.name), "clover"] as const;

const isShape = (name: string): name is keyof typeof SHAPE_PATHS => name in SHAPE_PATHS;

/// The body's fill for a hue: soft, so the dark eyes read on every colour.
export function bodyColour(hue: number): string {
  return `oklch(0.72 0.12 ${hue})`;
}

/// The eyes' ink: near black, tinted toward the body so they sit in it.
export function eyeColour(hue: number): string {
  return `oklch(0.27 0.03 ${hue})`;
}

/// A bot's face drawn from our own shapes: an upright body and two upright
/// pill eyes, placed the same on every shape. A bot with no pick takes one
/// seeded from `seed`.
export default function BotFace({
  seed,
  avatar,
  className,
}: {
  seed: string;
  avatar: Avatar | null | undefined;
  className?: string;
}) {
  const face = avatar ?? seededAvatar(seed);
  const name = isShape(face.shape) ? face.shape : "round";
  const eye = eyeColour(face.hue);
  return (
    <svg viewBox="0 0 100 100" aria-hidden className={cn("shrink-0", className)}>
      <path d={SHAPE_PATHS[name]} fill={bodyColour(face.hue)} />
      <rect x="38.5" y="36" width="8" height="19" rx="4" fill={eye} />
      <rect x="53.5" y="36" width="8" height="19" rx="4" fill={eye} />
    </svg>
  );
}
