import BotFace, { type FaceState } from "@/components/BotFace";
import type { BotAvatar as Avatar } from "@/types/events";

/// A bot's face. The avatar is what says a row is a bot — the sidebar names no
/// "Bots" section — so every surface draws it the same way.
export default function BotAvatar({
  seed,
  avatar,
  className,
  still = false,
  state,
  pace,
  clock,
  rareBlink,
}: {
  /// The bot's id: what the face is seeded from where nothing was picked.
  seed: string;
  avatar: Avatar | null | undefined;
  className?: string;
  /// Never moves and never follows the pointer: for faces drawn by the dozen,
  /// such as every task line in a bot's chat.
  still?: boolean;
  /// What the bot is doing; see [`faceOf`] for reading it off a row.
  state?: FaceState;
  /// How lively `alive` is, 0 (chill) to 1 (urgent).
  pace?: number;
  /// See [`BotFace`].
  clock?: number;
  rareBlink?: boolean;
}) {
  return (
    <BotFace
      seed={seed}
      avatar={avatar}
      motion={still ? undefined : "auto"}
      state={state}
      pace={pace}
      clock={clock}
      rareBlink={rareBlink}
      className={className}
    />
  );
}

/// What a bot's face shows for its chat's state: typing while it works, alive
/// at a normal pace while a question or permission card waits on the reader,
/// alive at its chillest while a reply sits unread, else still.
export function faceOf({ busy, asking, unread }: { busy?: boolean; asking?: boolean; unread?: boolean }): {
  state: FaceState;
  pace?: number;
} {
  if (busy) return { state: "working" };
  if (asking) return { state: "alive", pace: 0.5 };
  if (unread) return { state: "alive", pace: 0 };
  return { state: "idle" };
}
