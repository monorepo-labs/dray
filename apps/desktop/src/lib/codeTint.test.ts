import { getHighlighterIfLoaded, preloadHighlighter } from "@pierre/diffs";
import { beforeAll, describe, expect, it } from "vitest";

import { HIGHLIGHT_ENGINE } from "@/hooks/useHighlighter";
import { CodeTint } from "@/lib/codeTint";

const pair = { light: "github-light", dark: "github-dark" } as const;

const SOURCES: Record<string, string[]> = {
  // A comment and a template string each run across more than one read.
  ts: Array.from({ length: 60 }, (_, i) =>
    [`const v${i} = \`a`, "", `  \${v${i}} b`, "`;", "/* one", ` * two ${i}`, " */", 'call("x"); // y'],
  ).flat(),
  html: Array.from({ length: 50 }, (_, i) => ["<script>", `  let a = ${i};`, "</script>", "<p class='x'>b</p>"]).flat(),
  ansi: Array.from({ length: 90 }, (_, i) => ["plain", "\u001b[31mred", "\u001b[1mbold", "x \u001b[0m y \u001b[44mz"][i % 4 && (i >> 2) % 4]),
  text: ["a", "", "b"],
};

describe("CodeTint", () => {
  beforeAll(() =>
    preloadHighlighter({
      themes: [pair.light, pair.dark],
      langs: ["ts", "html", "ansi", "text"],
      preferredHighlighter: HIGHLIGHT_ENGINE,
    }),
  );

  it.each(Object.entries(SOURCES))("colours %s a run at a time as it does whole", (lang, lines) => {
    const whole = getHighlighterIfLoaded({ theme: pair, lang })!.codeToTokens(lines.join("\n"), {
      lang,
      themes: pair,
    });
    const tint = new CodeTint(lang, pair as never);
    while (tint.read((i) => lines[i], lines.length - 1));
    const drawn = [...tint.lines, tint.peek(lines[lines.length - 1])];
    const plain = (tokens: readonly unknown[]) =>
      (tokens as { content: string; htmlStyle?: unknown; color?: string }[][]).map((line) =>
        line.map(({ content, htmlStyle, color }) => ({ content, htmlStyle, color })),
      );
    expect(plain(drawn)).toEqual(plain(whole.tokens));
  });
});
