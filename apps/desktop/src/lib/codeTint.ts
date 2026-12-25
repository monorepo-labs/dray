import { getHighlighterIfLoaded, preloadHighlighter, type TokensResult } from "@pierre/diffs";
import type { HighlightToken } from "streamdown";

import { HIGHLIGHT_ENGINE } from "@/hooks/useHighlighter";
import type { CodeThemePair } from "@/lib/codeTheme";

/// Shiki's place in a grammar, which `@pierre/diffs` passes on but leaves out
/// of its types.
type Resumable = { grammarState?: unknown };

/// Lines read in one go. Measured at ~0.1ms each.
const RUN = 40;

/// The colours of one growing code block, read a line once: a grammar's state
/// only runs forward, so each run goes on from where the last one stopped.
export class CodeTint {
  readonly lines: HighlightToken[][] = [];
  private state: unknown;
  /// Terminal output has no grammar state, only the colours switched on so far.
  private escapes = "";
  private failed = false;

  constructor(
    readonly lang: string,
    readonly pair: CodeThemePair,
  ) {}

  /// Whether the grammar and both themes are here; asks for them where not.
  ready(then: () => void): boolean {
    if (this.failed) return false;
    if (getHighlighterIfLoaded({ theme: this.pair, lang: this.lang })) return true;
    preloadHighlighter({
      themes: [this.pair.light, this.pair.dark],
      langs: [this.lang],
      preferredHighlighter: HIGHLIGHT_ENGINE,
    })
      .then(then)
      // An invented language stays the plain text it is drawn as.
      .catch(() => void (this.failed = true));
    return false;
  }

  /// Reads up to `RUN` more of the first `count` lines, all of them finished.
  /// Answers whether any are left.
  read(line: (i: number) => string, count: number): boolean {
    const from = this.lines.length;
    const to = Math.min(count, from + RUN);
    if (to <= from) return false;
    const code = Array.from({ length: to - from }, (_, i) => line(from + i)).join("\n");
    const result = this.tokens(code);
    if (!result) return false;
    this.state = result.grammarState;
    if (this.lang === "ansi") {
      const on = (this.escapes + code).split(/\u001b\[0*m/).pop() ?? "";
      // The last of each says as much as all of them.
      this.escapes = [...new Set((on.match(/\u001b\[[\d;]+m/g) ?? []).reverse())].reverse().join("");
    }
    for (const tokens of result.tokens) this.lines.push(tokens);
    return to < count;
  }

  /// The colours of the line after the ones read, which may still grow.
  peek(line: string): HighlightToken[] {
    return this.tokens(line)?.tokens[0] ?? [];
  }

  private tokens(code: string) {
    const highlighter = getHighlighterIfLoaded({ theme: this.pair, lang: this.lang });
    if (!highlighter) return null;
    const options = {
      lang: this.lang,
      themes: { light: this.pair.light, dark: this.pair.dark },
      grammarState: this.state,
    };
    return highlighter.codeToTokens(this.escapes + code, options) as TokensResult & Resumable;
  }
}
