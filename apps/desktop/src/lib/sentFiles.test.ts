import { describe, expect, it } from "vitest";

import { highlightSegments, withPaths } from "@/lib/highlight";
import { mentionGuesses, sentFileClaims } from "@/lib/sentFiles";

const CLIP = "/up/0192/CleanShot 2026-12-23 at 13.54.58.mp4";

/// The files drawn, as `[kind, text]`, with `disk` the only files there are.
function files(text: string, disk: string[] = [], cwd: string | null = "/repo") {
  const claims = sentFileClaims(text, mentionGuesses(text, cwd), (path) => disk.includes(path));
  const segments = withPaths(highlightSegments(text, undefined, claims));
  expect(segments.map((s) => s.text).join("")).toBe(text);
  return segments.filter((s) => s.kind === "mention" || s.kind === "path").map((s) => [s.kind, s.text]);
}

describe("a file sent before mentions were quoted", () => {
  it("reads to the end of its name where the file exists", () => {
    expect(files(`watch this\n@${CLIP}`, [CLIP])).toEqual([["mention", `@${CLIP}`]]);
    expect(files(`@${CLIP} @/up/b c.txt`, [CLIP, "/up/b c.txt"])).toEqual([
      ["mention", `@${CLIP}`],
      ["mention", "@/up/b c.txt"],
    ]);
  });

  it("takes any name a disk holds", () => {
    for (const name of ["Shot 1.54.58\u202fPM.mp4", "a [b] (1).txt", 'a "b".txt', "at @home.txt", "файл имя", "two  spaces"]) {
      expect(files(`@/up/${name}`, [`/up/${name}`])).toEqual([["mention", `@/up/${name}`]]);
    }
  });

  it("stays as it was where the file is gone", () => {
    expect(files(`@${CLIP}`)).toEqual([["mention", "@/up/0192/CleanShot"]]);
  });

  it("keeps the words after a picked file as words", () => {
    expect(files("fix @docs/my file.md please", ["/repo/docs/my file.md"])).toEqual([["mention", "@docs/my file.md"]]);
  });

  it("asks nothing about an ordinary sentence", () => {
    expect(mentionGuesses("fix @src/a.ts please\n@/up/b.txt @/up/c.txt", "/repo").flatMap((g) => g.readings.map((r) => r.path))).toEqual([
      "/up/b.txt @/up/c.txt",
    ]);
    expect(mentionGuesses(`see @"${CLIP}" now.md and me@x.com hi.md`, "/repo")).toEqual([]);
  });
});

describe("a file named in prose", () => {
  it("is the whole line", () => {
    const hashed = "/up/take #2 *final* [x].mp4";
    expect(files(`look\n@/up/a.txt\nAttached file: ${hashed}\nAttached file: ${CLIP}`)).toEqual([
      ["mention", "@/up/a.txt"],
      ["path", hashed],
      ["path", CLIP],
    ]);
  });
});
