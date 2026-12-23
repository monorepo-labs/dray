import { describe, expect, it } from "vitest";

import { findPromptPaths, isRelativePath } from "./filePath";
import { highlightSegments, splitMention, withLineBreaks, withPaths } from "./highlight";
import { applyMention, mentionOf, mentionPath, mentionSpan } from "./mention";

/// Written against caret positions rather than "the text looks right", because
/// the caret is the whole input to these — the same string opens the picker or
/// doesn't depending only on where the cursor is.
describe("mentionSpan", () => {
  it("opens on the @ that starts the line", () => {
    expect(mentionSpan("@src/lib", 8)).toEqual({ start: 0, end: 8, query: "src/lib" });
  });

  it("opens as soon as the @ is typed, with nothing after it", () => {
    expect(mentionSpan("@", 1)).toEqual({ start: 0, end: 1, query: "" });
  });

  it("finds a mention in the middle of a sentence", () => {
    const text = "look at @src/App.tsx please";
    expect(mentionSpan(text, 19)).toEqual({ start: 8, end: 20, query: "src/App.tsx" });
  });

  it("finds the mention the caret is in when there are several", () => {
    const text = "@a/one.ts and @b/two.ts";
    expect(mentionSpan(text, 3)?.query).toBe("a/one.ts");
    expect(mentionSpan(text, 20)?.query).toBe("b/two.ts");
  });

  /// The one case the leading-slash rule gets for free and this doesn't. An
  /// address is the common `@` in ordinary prose, so firing on it would make the
  /// picker feel like it opens at random.
  it("ignores the @ inside an email address", () => {
    expect(mentionSpan("mail me@example.com", 12)).toBeNull();
    expect(mentionSpan("me@example.com", 5)).toBeNull();
  });

  it("stays shut when the caret is outside any mention", () => {
    const text = "@src/App.tsx please";
    // Just past the mention's trailing space, i.e. in the following word.
    expect(mentionSpan(text, 16)).toBeNull();
    // Before the `@` there is nothing to be inside of.
    expect(mentionSpan(text, 0)).toBeNull();
  });

  /// The query is the whole token, not the prefix before the caret — so
  /// backspacing into a path to fix a typo filters on the corrected path rather
  /// than on its first half.
  it("reads the whole token when the caret is mid-path", () => {
    expect(mentionSpan("@src/lib/slash.ts", 5)?.query).toBe("src/lib/slash.ts");
  });
});

describe("applyMention", () => {
  it("replaces the typed mention and leaves the caret past a space", () => {
    const text = "@src/li";
    const next = applyMention(text, mentionSpan(text, 7)!, "src/lib/slash.ts");

    expect(next.text).toBe("@src/lib/slash.ts ");
    expect(next.caret).toBe(next.text.length);
  });

  /// The space after the mention already exists here, so adding another would
  /// leave a gap that grows with every pick.
  it("reuses the existing space rather than doubling it", () => {
    const text = "read @src/li and report";
    const next = applyMention(text, mentionSpan(text, 12)!, "src/lib/slash.ts");

    expect(next.text).toBe("read @src/lib/slash.ts and report");
    expect(next.caret).toBe("read @src/lib/slash.ts ".length);
  });

  it("leaves an earlier mention alone", () => {
    const text = "@a/one.ts and @b/tw";
    const next = applyMention(text, mentionSpan(text, 19)!, "b/two.ts");

    expect(next.text).toBe("@a/one.ts and @b/two.ts ");
  });
});

describe("highlightSegments", () => {
  /// Every consumer paints these in sequence over or in place of the original,
  /// so a segmentation that drops or duplicates a character shows up as
  /// ghosting in the composer overlay.
  const roundTrips = (text: string) =>
    expect(
      highlightSegments(text)
        .map((s) => s.text)
        .join(""),
    ).toBe(text);

  it("leaves ordinary prose as one run", () => {
    expect(highlightSegments("just some text")).toEqual([
      { kind: "text", text: "just some text" },
    ]);
  });

  it("marks a leading command", () => {
    expect(highlightSegments("/compact the history")).toEqual([
      { kind: "command", text: "/compact" },
      { kind: "text", text: " the history" },
    ]);
  });

  /// The same `command` run, so a skill picked mid-sentence is painted exactly
  /// like one at the start (#2173).
  it("marks a known command after a space or a newline, as it marks a leading one", () => {
    const inline = new Set(["pirate"]);
    expect(highlightSegments("Greet the team /pirate and\n/pirate again", inline)).toEqual([
      { kind: "text", text: "Greet the team " },
      { kind: "command", text: "/pirate" },
      { kind: "text", text: " and\n" },
      { kind: "command", text: "/pirate" },
      { kind: "text", text: " again" },
    ]);
  });

  /// The picker offers every command after blank lines, since the send trims
  /// them, so a built-in picked there is painted too (#2214).
  it("marks any command after leading blank lines, as at the start", () => {
    expect(highlightSegments("\n \n/compact keep it short")).toEqual([
      { kind: "text", text: "\n \n" },
      { kind: "command", text: "/compact" },
      { kind: "text", text: " keep it short" },
    ]);
  });

  /// Only the list says which `/word` the agent will run, so a route, a path,
  /// an unknown name or a slash inside a word stays prose.
  it("leaves a mid-text slash plain unless it names a known command", () => {
    const inline = new Set(["pirate"]);
    for (const text of ["fix /login now", "open /usr/bin", "src/pirate", "a /pirate, b", "use /pirate"]) {
      const marked = highlightSegments(text, text === "use /pirate" ? undefined : inline);
      expect(marked.filter((s) => s.kind === "command")).toEqual([]);
      expect(marked.map((s) => s.text).join("")).toBe(text);
    }
  });

  it("marks every mention in the line", () => {
    expect(highlightSegments("diff @a/one.ts against @b/two.ts now")).toEqual([
      { kind: "text", text: "diff " },
      { kind: "mention", text: "@a/one.ts" },
      { kind: "text", text: " against " },
      { kind: "mention", text: "@b/two.ts" },
      { kind: "text", text: " now" },
    ]);
  });

  it("marks a command and a mention together", () => {
    expect(highlightSegments("/review @src/lib/slash.ts")).toEqual([
      { kind: "command", text: "/review" },
      { kind: "text", text: " " },
      { kind: "mention", text: "@src/lib/slash.ts" },
    ]);
  });

  it("marks a bare host and gives it a scheme to open under", () => {
    expect(highlightSegments("try drayhq.com/docs, or localhost:3000.")).toEqual([
      { kind: "text", text: "try " },
      { kind: "url", text: "drayhq.com/docs", href: "https://drayhq.com/docs" },
      { kind: "text", text: ", or " },
      { kind: "url", text: "localhost:3000", href: "http://localhost:3000" },
      { kind: "text", text: "." },
    ]);
    expect(highlightSegments("edit README.md, src/foo.com, me@x.com")).toEqual([
      { kind: "text", text: "edit README.md, src/foo.com, me@x.com" },
    ]);
  });

  it("marks an http(s) URL and leaves the sentence's punctuation outside it", () => {
    expect(highlightSegments("see https://example.com/a?b=1). ok")).toEqual([
      { kind: "text", text: "see " },
      { kind: "url", text: "https://example.com/a?b=1", href: "https://example.com/a?b=1" },
      { kind: "text", text: "). ok" },
    ]);
    expect(highlightSegments("(https://en.wikipedia.org/wiki/Foo_(bar))")).toEqual([
      { kind: "text", text: "(" },
      { kind: "url", text: "https://en.wikipedia.org/wiki/Foo_(bar)", href: "https://en.wikipedia.org/wiki/Foo_(bar)" },
      { kind: "text", text: ")" },
    ]);
    // The dot sits inside the paren, so one strip of each kind left it on.
    expect(highlightSegments("(see https://example.com/docs.)")).toEqual([
      { kind: "text", text: "(see " },
      { kind: "url", text: "https://example.com/docs", href: "https://example.com/docs" },
      { kind: "text", text: ".)" },
    ]);
    expect(highlightSegments("nothttps://x.y and http:// alone")).toEqual([
      { kind: "text", text: "nothttps://x.y and http:// alone" },
    ]);
  });

  it("leaves an email address plain", () => {
    expect(highlightSegments("ping me@example.com about it")).toEqual([
      { kind: "text", text: "ping me@example.com about it" },
    ]);
  });

  /// The colour should arrive with the path, not flash on the `@` the moment it
  /// is typed and then stay.
  it("leaves a bare @ plain", () => {
    expect(highlightSegments("look at @")).toEqual([{ kind: "text", text: "look at @" }]);
  });

  it("marks an issue tag", () => {
    expect(highlightSegments("start on #DRA-53 today")).toEqual([
      { kind: "text", text: "start on " },
      { kind: "issue", text: "#DRA-53" },
      { kind: "text", text: " today" },
    ]);
  });

  /// A GitHub tag holds a `#` of its own and a slash, which is everything the
  /// scanner uses to tell a tag from a mention — so this is the shape most
  /// likely to break it. The run has to stop at the number's end like a
  /// Linear one, or the sentence after a tag is painted as an address.
  it("marks a github tag, slug and all", () => {
    expect(highlightSegments("start on #monorepo-labs/dray#121 today")).toEqual([
      { kind: "text", text: "start on " },
      { kind: "issue", text: "#monorepo-labs/dray#121" },
      { kind: "text", text: " today" },
    ]);

    roundTrips("see (#a/b#1), and @src/lib/issue.ts");
  });

  /// Whatever else is true of it, a title written after a GitHub tag has to
  /// come back out with the tag — the composer's chip and the transcript both
  /// read the joined run, and a segmentation that loses a character shows up as
  /// ghosting in the overlay.
  it("round-trips a github tag carrying a title", () => {
    roundTrips("#monorepo-labs/dray#12 Some title");
  });

  /// All three can share one sentence, which is why the three colours are
  /// chosen far apart in hue — and why this case is pinned.
  it("marks a command, a mention and a tag together", () => {
    expect(highlightSegments("/review #DRA-53 @src/lib/issue.ts")).toEqual([
      { kind: "command", text: "/review" },
      { kind: "text", text: " " },
      { kind: "issue", text: "#DRA-53" },
      { kind: "text", text: " " },
      { kind: "mention", text: "@src/lib/issue.ts" },
    ]);
  });

  /// The tag stops at the number, so the punctuation after it stays part of the
  /// sentence rather than being painted as an address.
  it("stops a tag at the end of its number", () => {
    expect(highlightSegments("see #DRA-53, then stop")).toEqual([
      { kind: "text", text: "see " },
      { kind: "issue", text: "#DRA-53" },
      { kind: "text", text: ", then stop" },
    ]);
  });

  /// Bracketed is still a tag, because the backend links it — the overlay and
  /// the link have to agree about what a tag is, or a word is painted as an
  /// address that nothing resolves, or the reverse.
  it("marks a bracketed tag", () => {
    expect(highlightSegments("see (#DRA-53) first")).toEqual([
      { kind: "text", text: "see (" },
      { kind: "issue", text: "#DRA-53" },
      { kind: "text", text: ") first" },
    ]);
  });

  /// A colour and a heading are prose. Painting either would promise a link
  /// that nothing is going to make.
  it("leaves a hash that is not an identifier plain", () => {
    expect(highlightSegments("border #fff please")).toEqual([
      { kind: "text", text: "border #fff please" },
    ]);
    expect(highlightSegments("# Heading")).toEqual([{ kind: "text", text: "# Heading" }]);
    expect(highlightSegments("channel#DRA-1")).toEqual([
      { kind: "text", text: "channel#DRA-1" },
    ]);
  });

  /// Rust trims brackets off the front of a whitespace token only, so a
  /// bracket in the middle of one opens nothing there and must not here.
  it("leaves a tag behind a bracket mid-word plain", () => {
    expect(highlightSegments("call(#DRA-53) now")).toEqual([
      { kind: "text", text: "call(#DRA-53) now" },
    ]);
    expect(highlightSegments('say ("#DRA-53") now').some((s) => s.kind === "issue")).toBe(true);
  });

  it("marks the inline runs, delimiters kept on the segment", () => {
    expect(highlightSegments("make it **bold** now")).toEqual([
      { kind: "text", text: "make it " },
      { kind: "strong", text: "**bold**", inner: "bold" },
      { kind: "text", text: " now" },
    ]);
    expect(highlightSegments("run `pnpm test` first")).toEqual([
      { kind: "text", text: "run " },
      { kind: "code", text: "`pnpm test`", inner: "pnpm test" },
      { kind: "text", text: " first" },
    ]);
    expect(highlightSegments("*maybe* and ~~not~~ and __also__")).toEqual([
      { kind: "em", text: "*maybe*", inner: "maybe" },
      { kind: "text", text: " and " },
      { kind: "strike", text: "~~not~~", inner: "not" },
      { kind: "text", text: " and " },
      { kind: "strong", text: "__also__", inner: "also" },
    ]);
  });

  /// Wikipedia's own links carry a pair, and stopping at the first `)` links to
  /// a truncated URL while leaving the rest as prose — a wrong link that reads
  /// exactly like a right one.
  it("balances parens inside a link href", () => {
    expect(highlightSegments("[the page](https://en.wikipedia.org/wiki/Foo_(bar))")).toEqual([
      {
        kind: "link",
        text: "[the page](https://en.wikipedia.org/wiki/Foo_(bar))",
        inner: "the page",
        href: "https://en.wikipedia.org/wiki/Foo_(bar)",
      },
    ]);
  });

  /// An ordinary thing to type, and emphasis under a rule that let a one-
  /// character delimiter close on half of a doubled one.
  it("does not close a single delimiter on half of a doubled one", () => {
    expect(highlightSegments("Use *args, **kwargs")).toEqual([
      { kind: "text", text: "Use *args, **kwargs" },
    ]);
  });

  /// Every unpaired opener used to re-scan the whole remainder, which is
  /// quadratic — and this runs on each keystroke in the composer.
  it("stays linear on a long run of unpaired openers", () => {
    const text = "*a ".repeat(24_000);
    const started = performance.now();
    roundTrips(text);
    expect(performance.now() - started).toBeLessThan(500);
  });

  it("marks a link and keeps its href off the label", () => {
    expect(highlightSegments("see [the docs](https://example.com/a) here")).toEqual([
      { kind: "text", text: "see " },
      {
        kind: "link",
        text: "[the docs](https://example.com/a)",
        inner: "the docs",
        href: "https://example.com/a",
      },
      { kind: "text", text: " here" },
    ]);
  });

  /// Every one of these is an ordinary thing to type into a prompt, and each was
  /// emphasis under a rule one notch looser.
  it("leaves prose that only looks like markup alone", () => {
    const plain = (text: string) =>
      expect(highlightSegments(text)).toEqual([{ kind: "text", text }]);

    plain("read snake_case_name closely");
    plain("2 * 3 * 4");
    plain("a * b and c * d");
    plain("* first\n* second");
    plain("half of an *emphasis");
    plain("one *line\nnext* line");
    plain("[label](mailto:me@example.com)");
    plain("```\nfenced\n```");

    // A space between the two halves is not a link. The URL inside is still a
    // URL — that rule is older than this one and unchanged by it.
    expect(highlightSegments("[label] (https://example.com)")).toEqual([
      { kind: "text", text: "[label] (" },
      { kind: "url", text: "https://example.com", href: "https://example.com" },
      { kind: "text", text: ")" },
    ]);
  });

  /// A prompt bubble draws inline marks and nothing else, so a heading and a
  /// bullet stay the characters they were typed as.
  it("leaves block constructs literal", () => {
    expect(highlightSegments("# Heading\n- one\n- two")).toEqual([
      { kind: "text", text: "# Heading\n- one\n- two" },
    ]);
  });

  /// The reported shape: many openers before one bracket that cannot form a
  /// link. Each re-scanned to that same bracket before the memo covered it.
  it("stays linear on openers before an unusable bracket", () => {
    const text = `${"[".repeat(40_000)}]x`;
    const started = performance.now();
    roundTrips(text);
    expect(performance.now() - started).toBeLessThan(200);
  });

  it("concatenates back to the original", () => {
    roundTrips("/review @src/lib/slash.ts and @src/lib/mention.ts please");
    roundTrips("ping me@example.com");
    roundTrips("@a @b @c");
    roundTrips("");
    roundTrips("/compact");
    roundTrips("/review #DRA-53 @src/lib/issue.ts");
    roundTrips("see (#DRA-53), and #fff, and #DRA-9.");
    roundTrips("#");
    roundTrips("**bold** and *em* and `code` and ~~gone~~");
    roundTrips("see [docs](https://example.com) and #DRA-53 in @src/a.ts");
    roundTrips("2 * 3 * 4 and snake_case_name and ```fence```");
    roundTrips("*unclosed and **also");
  });
});

describe("splitMention", () => {
  it("splits a nested path at the last slash", () => {
    expect(splitMention("@src/components/ChatInput.tsx")).toEqual({
      dir: "@src/components/",
      name: "ChatInput.tsx",
    });
  });

  it("gives a root file an @ and nothing else", () => {
    expect(splitMention("@CLAUDE.md")).toEqual({ dir: "@", name: "CLAUDE.md" });
  });

  it("splits a half-typed path", () => {
    expect(splitMention("@src/li")).toEqual({ dir: "@src/", name: "li" });
    expect(splitMention("@src/")).toEqual({ dir: "@src/", name: "" });
  });

  /// The composer paints these two spans over a textarea still laying out the
  /// whole string, so losing or duplicating a character here slides the caret
  /// out of register with the glyphs. That makes this the load-bearing half of
  /// the split, not the pretty one.
  it("rejoins to the segment exactly", () => {
    for (const mention of [
      "@src/components/ChatInput.tsx",
      "@CLAUDE.md",
      "@src/",
      "@a/b/c/d/e.rs",
      "@",
    ]) {
      const { dir, name } = splitMention(mention);
      expect(dir + name).toBe(mention);
    }
  });
});


describe("withLineBreaks", () => {
  /// An agent relaying through `dray send` writes its message inside a shell
  /// string, where the escape is left uninterpreted, so the two characters
  /// arrive verbatim and the whole report drew as one paragraph.
  it("turns a literal backslash-n into a break", () => {
    expect(withLineBreaks("one\\ntwo")).toBe("one\ntwo");
    expect(withLineBreaks("a.\\n\\nThe next bit")).toBe("a.\n\nThe next bit");
  });

  it("leaves a real newline alone", () => {
    expect(withLineBreaks("one\ntwo")).toBe("one\ntwo");
  });
});

describe("withPaths", () => {
  const pathsIn = (text: string) =>
    withPaths(highlightSegments(text))
      .filter((s) => s.kind === "path")
      .map((s) => s.text);

  it("finds a relative path and an absolute one", () => {
    expect(pathsIn("open apps/desktop/src/lib/highlight.ts now")).toEqual([
      "apps/desktop/src/lib/highlight.ts",
    ]);
    expect(pathsIn("see /Users/me/app/Footer.js please")).toEqual(["/Users/me/app/Footer.js"]);
  });

  /// Every one of these holds a slash between two words and names no file.
  it("leaves prose that only looks like a path alone", () => {
    expect(pathsIn("read and/or write")).toEqual([]);
    expect(pathsIn("TCP/IP and 24/7 and 9/9/2026")).toEqual([]);
    expect(pathsIn("rated 3.5/5.0 overall")).toEqual([]);
  });

  /// A path already inside another run keeps whatever that run made of it.
  it("does not reach into a mention or a URL", () => {
    expect(pathsIn("@src/lib/issue.ts")).toEqual([]);
    expect(pathsIn("see https://example.com/a/b.ts")).toEqual([]);
  });

  /// The run keeps the locator and drops the bracket, so the whole reference
  /// is one link; the file in `inner` carries neither.
  it("keeps a trailing locator on the run and off the file", () => {
    const [segment] = withPaths(highlightSegments("(src/lib/highlight.ts:126)")).filter(
      (s) => s.kind === "path",
    );
    expect(segment).toEqual({
      kind: "path",
      text: "src/lib/highlight.ts:126",
      inner: "src/lib/highlight.ts",
      line: 126,
    });
  });

  /// Every locator shape, since one missing spelling costs the path its link
  /// entirely rather than just its number — the suffix stays on the run, the
  /// last segment stops ending in a filename, and nothing is picked out.
  it("reads every locator spelling", () => {
    const linksIn = (text: string) =>
      withPaths(highlightSegments(text))
        .filter((s) => s.kind === "path")
        .map((s) => [s.text, s.inner, s.line]);

    expect(linksIn("apps/desktop/src/lib/highlight.ts:L2")).toEqual([
      ["apps/desktop/src/lib/highlight.ts:L2", "apps/desktop/src/lib/highlight.ts", 2],
    ]);
    expect(linksIn("see src/a.ts:12 and src/b.ts:12:5 and src/c.ts#L9 now")).toEqual([
      ["src/a.ts:12", "src/a.ts", 12],
      ["src/b.ts:12:5", "src/b.ts", 12],
      ["src/c.ts#L9", "src/c.ts", 9],
    ]);
    // Mid-sentence, since a leading `/` is a slash command and reads as one.
    expect(linksIn("open /Users/me/app/Footer.js:L188 there")).toEqual([
      ["/Users/me/app/Footer.js:L188", "/Users/me/app/Footer.js", 188],
    ]);
    expect(linksIn("open src/a.ts now")).toEqual([["src/a.ts", "src/a.ts", undefined]]);
  });

  /// `:L` and a word is not a line number, so the run keeps it and stays prose.
  it("leaves a colon that is not a locator alone", () => {
    expect(pathsIn("src/a.ts:Login")).toEqual([]);
  });

  /// The same invariant the segmenter holds, since the bubble paints these in
  /// sequence over the message.
  it("concatenates back to the original", () => {
    const round = (text: string) =>
      expect(
        withPaths(highlightSegments(text))
          .map((s) => s.text)
          .join(""),
      ).toBe(text);

    round("open apps/desktop/src/lib/highlight.ts and /Users/me/a.ts now");
    round("see (apps/desktop/src/lib/highlight.ts:L2) and /Users/me/a.ts:12:5.");
    round("read and/or write, rated 3.5/5.0");
    round("/review @src/a.ts #DRA-53 src/b.ts");
  });
});


describe("findPromptPaths under-matches", () => {
  const found = (text: string) => findPromptPaths(text).map((m) => m.path);

  // The scan splits at an opener, so these used to link the half after it.
  it("links nothing for a path holding a bracketed segment", () => {
    expect(found("see apps/web/src/app/[slug]/page.tsx now")).toEqual([]);
    expect(found("see apps/web/src/app/(marketing)/page.tsx now")).toEqual([]);
  });

  it("links nothing for a path anchored outside the cwd", () => {
    expect(found("read ~/.dray/parse_failures.jsonl after")).toEqual([]);
    expect(found("read $HOME/x/a.ts after")).toEqual([]);
  });

  it("links nothing for a flag's value", () => {
    expect(found("run --filter=apps/web/x.ts")).toEqual([]);
  });

  it("still links a bracketed path whole", () => {
    expect(found("open (src/a.ts) and [src/b.ts]")).toEqual(["src/a.ts", "src/b.ts"]);
  });
});

describe("findPromptPaths overlap", () => {
  const round = (text: string) =>
    expect(
      withPaths(highlightSegments(text))
        .map((s) => s.text)
        .join(""),
    ).toBe(text);

  /// An absolute path holding an opener starts a relative candidate *inside*
  /// itself, so the same characters were found twice and the run stopped
  /// concatenating back to what the reader wrote.
  it("never returns overlapping ranges", () => {
    for (const text of [
      "open /tmp/(src/a.ts) now",
      "open (/tmp/src/a.ts) now",
      "see /tmp/[src/a.ts] and src/b.ts",
      'open /tmp/"src/a.ts" now',
    ]) {
      const found = findPromptPaths(text);
      for (let i = 1; i < found.length; i += 1) {
        expect(found[i].start).toBeGreaterThanOrEqual(found[i - 1].end);
      }
      round(text);
    }
  });

  /// The reported shape, spelled out: it produced `/tmp/(src/a.tssrc/a.ts`.
  it("keeps the absolute reading of a path holding an opener", () => {
    expect(findPromptPaths("open /tmp/(src/a.ts) now").map((m) => m.path)).toEqual([
      "/tmp/(src/a.ts",
    ]);
  });

  it("reads a bracketed relative path without its bracket", () => {
    expect(findPromptPaths("open(src/a.ts) now").map((m) => m.path)).toEqual(["src/a.ts"]);
  });

  /// A URL with the scheme left off is not a directory in this checkout.
  it("refuses a hostname-shaped first segment", () => {
    expect(isRelativePath("github.com/org/repo/a.ts")).toBe(false);
    expect(isRelativePath("example.co.uk/a/b.ts")).toBe(false);
    // A leading dot is not a hostname, so this stays the path it is.
    expect(isRelativePath(".github/workflows/ci.yml")).toBe(true);
    expect(isRelativePath("apps/desktop/src/lib/highlight.ts")).toBe(true);
  });

  it("stays linear on openers sharing a closed non-http link", () => {
    const text = `${"[".repeat(40_000)}](mailto:x)`;
    const started = performance.now();
    round(text);
    expect(performance.now() - started).toBeLessThan(200);
  });

  it("stays linear on a token full of internal openers", () => {
    const text = `${"(a".repeat(20_000)}/x`;
    const started = performance.now();
    round(text);
    expect(performance.now() - started).toBeLessThan(200);
  });
});


describe("linkAt line bounds", () => {
  const roundTrip = (text: string) =>
    expect(
      highlightSegments(text)
        .map((s) => s.text)
        .join(""),
    ).toBe(text);

  /// Caching the *run* newline test suppressed the openers between the failed
  /// one and the label, whose runs are shorter and may hold no break at all.
  it("does not let an opener on one line eat a link on the next", () => {
    const text = "[bad\nnewline [good](https://example.com)";
    const link = highlightSegments(text).find((s) => s.kind === "link");

    expect(link?.text).toBe("[good](https://example.com)");
    expect(link?.href).toBe("https://example.com");
    roundTrip(text);
  });

  /// A link does not span a line, so a label on the next one is no label.
  it("refuses a label that only appears on a later line", () => {
    const text = "[open\nlabel](https://example.com)";
    expect(highlightSegments(text).some((s) => s.kind === "link" && s.text.includes("\n"))).toBe(
      false,
    );
    roundTrip(text);
  });

  /// 400k characters, because the first version of this test used 100k and
  /// passed at 25ms while the scan was still quadratic — `indexOf` read the
  /// whole remaining text before the line bound was applied. The same input
  /// cost 395ms then.
  it("stays linear across many lines of unclosed openers", () => {
    const text = "[bad\n".repeat(80_000);
    const started = performance.now();
    roundTrip(text);
    expect(performance.now() - started).toBeLessThan(250);
  });
});

describe("scheme-less hosts", () => {
  /// The two an agent writes most while a dev server is up. Neither carries a
  /// dotted TLD, so the hostname rule alone missed both and they were drawn as
  /// files in this checkout.
  it("refuses a host with a port and an IPv4 address", () => {
    expect(isRelativePath("localhost:3000/api/schema.json")).toBe(false);
    expect(isRelativePath("127.0.0.1/api/schema.json")).toBe(false);
    expect(isRelativePath("192.168.1.10:8080/a/b.json")).toBe(false);
    // The one host with no dot, no port and no digits, so it matches none of
    // the shapes above and has to be named.
    expect(isRelativePath("localhost/api/schema.json")).toBe(false);
    expect(isRelativePath("LocalHost/api/schema.json")).toBe(false);
  });

  it("still reads an ordinary relative path", () => {
    expect(isRelativePath("apps/desktop/src/lib/highlight.ts")).toBe(true);
    expect(isRelativePath(".github/workflows/ci.yml")).toBe(true);
    expect(isRelativePath("src/lib/filePath.ts")).toBe(true);
  });
});

describe("a path that needs quoting", () => {
  const names = ["my file.ts", "Shot 1.54.58\u202fPM.png", 'he said "x" now.md', 'q".md', "at @home [x] (1).txt", "файл", "end)"];

  it("round-trips through a mention, chipped whole", () => {
    for (const name of names) {
      const path = `docs/${name}`;
      const text = `see ${mentionOf(path)} now`;
      expect(highlightSegments(text)).toEqual([
        { kind: "text", text: "see " },
        { kind: "mention", text: mentionOf(path) },
        { kind: "text", text: " now" },
      ]);
      expect(mentionPath(mentionOf(path))).toBe(path);
      expect(splitMention(mentionOf(path))).toEqual({ dir: "@docs/", name });
    }
  });

  it("leaves an ordinary path bare", () => {
    expect(mentionOf("src/app/[id]/a@b.ts")).toBe("@src/app/[id]/a@b.ts");
  });

  it("searches on the words typed inside an open quote", () => {
    expect(mentionSpan('see @"my fi', 11)).toEqual({ start: 4, end: 11, query: "my fi" });
  });

  it("edits a placed one whole, and lets go of it after", () => {
    const text = '@"my file.ts" and more';
    expect(mentionSpan(text, 6)).toEqual({ start: 0, end: 13, query: "my file.ts" });
    expect(mentionSpan(text, 17)).toBeNull();
    expect(applyMention(text, mentionSpan(text, 6)!, "b.ts").text).toBe("@b.ts and more");
  });

  it("is plain text until its quote closes", () => {
    const text = 'see @"docs/my notes.txt';
    expect(highlightSegments(text)).toEqual([{ kind: "text", text }]);
  });

  it("leaves a quote that opens no mention alone", () => {
    expect(mentionSpan('me@"x y', 7)).toBeNull();
    expect(highlightSegments('say "@" twice').every((s) => s.kind === "text")).toBe(true);
  });
});
