import { describe, expect, it } from "vitest";

import { absolutePath, findFilePaths, findMediaMentions, isFilePath, normalizePath } from "@/lib/filePath";
import { mediaKind } from "@/lib/mediaPath";

const paths = (text: string) => findFilePaths(text).map((m) => m.path);

describe("findFilePaths", () => {
  it("finds a path in a sentence", () => {
    expect(paths("I changed /Users/yogesh/app/Footer.js for you")).toEqual([
      "/Users/yogesh/app/Footer.js",
    ]);
  });

  it("finds one at the very start", () => {
    expect(paths("/etc/hosts is the file")).toEqual(["/etc/hosts"]);
  });

  /// The failure that would make this feature worse than nothing: every URL in
  /// a transcript turning into a link that opens a file no one has.
  it("leaves a URL alone", () => {
    expect(paths("see https://example.com/a/b for more")).toEqual([]);
  });

  it("leaves a slash inside a word alone", () => {
    expect(paths("read and/or write, plus src/lib/a.ts")).toEqual([]);
  });

  /// One segment is a slash command or a bare root, not a file worth offering.
  it("needs two segments", () => {
    expect(paths("run /compact now")).toEqual([]);
    expect(paths("under /tmp somewhere")).toEqual([]);
  });

  it("keeps bracketing punctuation out of the path", () => {
    expect(paths("(/Users/me/a.ts) and /Users/me/b.ts.")).toEqual([
      "/Users/me/a.ts",
      "/Users/me/b.ts",
    ]);
  });

  it("reports where each run sits, so a text node can be split on it", () => {
    const text = "at /a/b.ts now";
    expect(findFilePaths(text)).toEqual([{ start: 3, end: 10, path: "/a/b.ts" }]);
    expect(text.slice(3, 10)).toBe("/a/b.ts");
  });

  it("finds several", () => {
    expect(paths("/a/one.ts and /b/two.ts")).toEqual(["/a/one.ts", "/b/two.ts"]);
  });

  it("keeps a trailing slash, since a directory opens too", () => {
    expect(paths("in /Users/me/ there")).toEqual(["/Users/me/"]);
  });

  /// The scan stops at whitespace, so a path holding a space is cut in half —
  /// and the half is a real path that can exist and open the wrong directory.
  /// Dropped rather than guessed at.
  it("drops a path a space cut in half", () => {
    expect(paths("open /Users/me/My Project/file.ts now")).toEqual([]);
  });

  /// A path can hold several spaces, so the read has to cross more than one
  /// word to find the slash that gives the break away.
  it("drops one several spaces cut up", () => {
    expect(paths("open /Users/me/My Project Sub/file.ts now")).toEqual([]);
  });

  /// And what stops that read from eating ordinary prose. A match that already
  /// names a file stops at one word, so the relative path four words later does
  /// not cost it its link.
  it("keeps a path that names a file, past the first word", () => {
    expect(paths("Updated /a/b/x.ts and src/foo.ts")).toEqual(["/a/b/x.ts"]);
  });

  /// A dot in the last segment is a guess — `project.v2` is a directory — so it
  /// only ever stops the read early and never accepts a match on its own. The
  /// word straight after a break still decides.
  it("drops a dotted directory a space cut in half", () => {
    expect(paths("in /Users/me/project.v2 source/file.ts here")).toEqual([]);
  });

  /// The other stop: a word opening with a slash is a path of its own.
  it("is not fooled by a second path later in the line", () => {
    expect(paths("open /a/b now and see /c/d")).toEqual(["/a/b", "/c/d"]);
  });

  /// The cost of the rule, stated rather than discovered. A slash in a
  /// following word is not conclusive, and losing a link is the side to be
  /// wrong on.
  it("also drops one followed by a word holding a slash", () => {
    expect(paths("see /a/b and/or c")).toEqual([]);
    expect(paths("see /a/b and c")).toEqual(["/a/b"]);
  });

  /// A path does not span lines, so the next line is a new sentence.
  it("is not fooled across a newline", () => {
    expect(paths("open /a/b.ts\nthen /c/d.ts")).toEqual(["/a/b.ts", "/c/d.ts"]);
    expect(paths("open /a/b.ts\r\nthen /c/d.ts")).toEqual(["/a/b.ts", "/c/d.ts"]);
  });

  /// The match stops on any whitespace, so the read forward has to resume on
  /// the same set. A non-breaking space is ordinary input — `&nbsp;` in agent
  /// HTML — and checking the ASCII space alone left these halved.
  it("drops one cut by a tab or a non-breaking space", () => {
    expect(paths("open /Users/me/My Project/x.ts now")).toEqual([]);
    expect(paths("open /Users/me/My\tProject/x.ts now")).toEqual([]);
    expect(paths("open /Users/me/My Project/x.ts now")).toEqual([]);
  });

  /// `file_path:line_number` is what this app's own harness prompt asks for, so
  /// it is the commonest shape a path takes in a transcript. The locator is no
  /// part of the file, so `path` comes back without it.
  it("drops a line locator, keeping the path", () => {
    expect(paths("fix /a/b.ts:12 now")).toEqual(["/a/b.ts"]);
    expect(paths("fix /a/b.ts:12:5 now")).toEqual(["/a/b.ts"]);
    expect(paths("fix /a/b.ts#L12 now")).toEqual(["/a/b.ts"]);
    expect(paths("fix (/a/b.ts:12).")).toEqual(["/a/b.ts"]);
  });

  /// The match reaches past the locator and reports its line, so a link can
  /// cover the whole reference and still open the file. The column is read
  /// past and not reported: no opener here takes one.
  it("keeps the locator in the match and reads its line", () => {
    const text = "fix (/a/b.ts:12:5).";
    const [match] = findFilePaths(text);
    expect(text.slice(match.start, match.end)).toBe("/a/b.ts:12:5");
    expect(match).toMatchObject({ path: "/a/b.ts", line: 12 });
    expect(findFilePaths("fix /a/b.ts#L7")[0].line).toBe(7);
    expect(findFilePaths("fix /a/b.ts now")[0].line).toBeUndefined();
  });

  /// A range is what an agent cites a block with. Left unread, the range stayed
  /// in the path and the link named a file that does not exist.
  it("reads a line range as its first line", () => {
    expect(findFilePaths("see /a/b.ts:12-20 there")[0]).toMatchObject({ path: "/a/b.ts", line: 12 });
    expect(findFilePaths("see /a/b.ts#L12-L20 there")[0]).toMatchObject({ path: "/a/b.ts", line: 12 });
  });

  /// The locator strip runs before the path is judged, so what is left of a
  /// one-segment path is still refused.
  it("does not let a locator strip conjure a path", () => {
    expect(paths("see /a:12 there")).toEqual([]);
  });

  /// A digit-only path is not a locator.
  it("keeps a path made of numbers", () => {
    expect(paths("see /12/34 there")).toEqual(["/12/34"]);
  });
});

describe("isFilePath", () => {
  it("rejects a relative path", () => {
    expect(isFilePath("src/lib/a.ts")).toBe(false);
  });

  it("rejects what is left of a URL", () => {
    expect(isFilePath("//example.com/a")).toBe(false);
  });
});

describe("absolutePath", () => {
  it("passes an absolute path through", () => {
    expect(absolutePath("/Users/me/a.ts", "/repo")).toBe("/Users/me/a.ts");
  });

  it("anchors a relative one on the cwd", () => {
    expect(absolutePath("src/a.ts", "/repo")).toBe("/repo/src/a.ts");
    expect(absolutePath("./src/a.ts", "/repo/")).toBe("/repo/src/a.ts");
  });

  /// A mention with nothing to anchor it stays inert. Resolving it against
  /// wherever the app happens to be running would open the wrong file, which is
  /// worse than opening none.
  it("answers null with no cwd", () => {
    expect(absolutePath("src/a.ts", null)).toBeNull();
    expect(absolutePath("", "/repo")).toBeNull();
  });
});

describe("normalizePath", () => {
  it("folds dot segments and a trailing slash", () => {
    expect(normalizePath("/repo/docs/../README.md")).toBe("/repo/README.md");
    expect(normalizePath("/repo/docs/./guide.md")).toBe("/repo/docs/guide.md");
    expect(normalizePath("/repo/docs/")).toBe("/repo/docs");
  });

  it("never climbs past the root", () => {
    expect(normalizePath("/a/../../b")).toBe("/b");
    expect(normalizePath("/..")).toBe("/");
  });
});

describe("findMediaMentions", () => {
  const mentions = (text: string) => findMediaMentions(text).map((m) => m.path);

  it("reads a mention of a picture or video in any folder", () => {
    expect(mentions("see @shot.png, @/tmp/a/demo.MP4 and (@out/c.jpeg).")).toEqual([
      "shot.png",
      "/tmp/a/demo.MP4",
      "out/c.jpeg",
    ]);
  });

  it("leaves handles, emails, packages, hosts and other files alone", () => {
    expect(
      mentions("@yogesh me@x.png @types/node @github.com/a.png @~/a.png @a.ts @.png @//h/a.png"),
    ).toEqual([]);
  });
});

describe("mediaKind", () => {
  it("tells pictures and videos from other files by extension", () => {
    const files = ["/a/b.PNG", "x.jpeg", "y.webp", "/a/b.mp4", "c.mov", "d.webm", "e.ts", "/a/.png", "f.mp4.bak"];
    expect(files.map(mediaKind)).toEqual(["image", "image", "image", "video", "video", "video", null, null, null]);
  });
});
