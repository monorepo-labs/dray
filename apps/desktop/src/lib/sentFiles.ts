import { absolutePath } from "@/lib/filePath";
import type { FileClaim } from "@/lib/highlight";
import { quotedMentionAt } from "@/lib/mention";

/// Files a sent message names whose names hold spaces, found where the text
/// alone can't say where one ends.
///
/// Two shapes. `Attached file: /a/my clip.mp4` is how attachments.rs names a
/// file no `@` mention can carry, and owns its line. A bare `@/a/my clip.mp4`
/// is what Dray sent before it quoted such a path (#2430), and only the disk
/// says which of its readings is the file.

/// attachments.rs's own wording.
const NAMED = /^Attached file: (\/.+)$/gm;

const EXTENSION = /\.[A-Za-z][A-Za-z0-9]{0,9}$/;

/// The most readings tried for one mention, so a long line costs a bounded
/// number of lookups.
const MAX_READINGS = 40;

export type Guess = {
  start: number;
  /// Longest first: the most of the line that is a real file is its name.
  readings: { text: string; path: string }[];
};

/// Every bare mention that may run on past its first space, and the absolute
/// paths it could be naming. A relative one ends at an extension, or every
/// sentence behind a mention would be asked about.
export function mentionGuesses(text: string, cwd: string | null): Guess[] {
  const guesses: Guess[] = [];

  for (const { index: start } of text.matchAll(/(?<!\S)@(?=\S)/g)) {
    if (quotedMentionAt(text, start)) continue;
    const line = text.slice(start).split("\n", 1)[0].trimEnd();
    const readings: Guess["readings"] = [];
    for (const { index: end } of line.matchAll(/(?<=\S)(?=\s|$)/g)) {
      if (readings.length === MAX_READINGS) break;
      const run = line.slice(0, end);
      if (!/\s/.test(run)) continue;
      const ends = EXTENSION.test(run) || (end === line.length && run.startsWith("@/"));
      const path = ends ? absolutePath(run.slice(1), cwd) : null;
      if (path) readings.push({ text: run, path });
    }
    if (readings.length > 0) guesses.push({ start, readings: readings.reverse() });
  }

  return guesses;
}

/// The runs of `text` that are one file each, given which guessed paths exist.
export function sentFileClaims(
  text: string,
  guesses: Guess[],
  exists: (path: string) => boolean,
): FileClaim[] {
  const found: FileClaim[] = [...text.matchAll(NAMED)].map((match) => ({
    start: match.index + match[0].length - match[1].length,
    segment: { kind: "path", text: match[1], inner: match[1] },
  }));
  for (const { start, readings } of guesses) {
    const real = readings.find((r) => exists(r.path));
    if (real) found.push({ start, segment: { kind: "mention", text: real.text } });
  }

  let at = 0;
  return found
    .sort((a, b) => a.start - b.start)
    .filter(({ start, segment }) => {
      if (start < at) return false;
      at = start + segment.text.length;
      return true;
    });
}
