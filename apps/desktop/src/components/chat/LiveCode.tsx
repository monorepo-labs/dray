import { memo, useContext, useEffect, useLayoutEffect, useMemo, useReducer, useRef, type CSSProperties } from "react";
import {
  CodeBlockContainer,
  CodeBlockCopyButton,
  CodeBlockHeader,
  StreamdownContext,
  type HighlightToken,
} from "streamdown";

import KeepSelection from "@/components/chat/KeepSelection";
import { useCodeTheme } from "@/hooks/useCodeTheme";
import { CodeTint } from "@/lib/codeTint";
import type { Long, Piece } from "@/lib/longReply";
import type { HastNode } from "@/lib/markdownPlugins";
import { cn } from "@/lib/utils";

/// How long the code must stop growing before it is coloured, as
/// [streamingCodePlugin] has it.
const SETTLE_MS = 150;

/// Lines drawn and compared as one. A frame colours one of these, and the block
/// shows no more than `SHOWS` at a time.
const GROUP = 32;
const SHOWS = 2;

/// Colours outlive the block's streaming root, for the ones that draw it next.
const tints = new WeakMap<Piece[], CodeTint>();

type Shown = {
  tint: CodeTint;
  /// How many lines are coloured, bar the groups still `waiting` their turn.
  lines: number;
  /// The colours of the last line, which `tint` holds only once it has ended.
  last: HighlightToken[] | null;
  waiting: number[];
};

type Kept = { lines: string[]; ends: number[]; text: string[] };
const keptLines = new WeakMap<Piece[], Kept>();

/// The lines cut off the front of a block, and their text.
function linesBefore(long: Long): { lines: string[]; count: number; text: string } {
  let kept = keptLines.get(long.pieces);
  if (!kept) keptLines.set(long.pieces, (kept = { lines: [], ends: [], text: [""] }));
  for (let i = kept.ends.length; i < long.count; i++) {
    const { raw } = long.pieces[i];
    const lines = raw.split("\n");
    lines.pop();
    for (const line of lines) kept.lines.push(line);
    kept.ends.push(kept.lines.length);
    kept.text.push(kept.text[i] + raw);
  }
  return { lines: kept.lines, count: kept.ends[long.count - 1], text: kept.text[long.count] };
}

const PLAIN_YET = { lines: 0, last: null, waiting: [] };

/// What `tint` has read by the time a finished block is drawn anew. The top of
/// it is all that shows, so the rest can wait.
function known(tint: CodeTint, line: (i: number) => string, count: number): Shown {
  const all = tint.lines.length >= count - 1 && tint.ready(() => {});
  const lines = all ? count : tint.lines.length;
  const waiting = Array.from({ length: Math.max(0, Math.ceil(lines / GROUP) - SHOWS) }, (_, i) => i + SHOWS);
  return { tint, lines, last: all ? tint.peek(line(count - 1)) : null, waiting };
}

/// A code block in a streaming reply: Streamdown's own, drawn a group of lines
/// at a time. Its copy re-drew every line on every frame, and coloured them all
/// again whenever the text paused.
export default function LiveCode({
  node,
  long,
  incomplete,
}: {
  node: HastNode;
  long: Long | null;
  incomplete: boolean;
}) {
  const { isAnimating, codeBlockMaxHeight } = useContext(StreamdownContext);
  const { pair } = useCodeTheme();
  const names = node.properties?.className;
  const className = Array.isArray(names) ? names.join(" ") : undefined;
  const language = /language-([^\s]+)/.exec(className ?? "")?.[1] ?? "";
  const lang = language ? language.trim().toLowerCase() : "text";

  const live = node.children?.[0]?.value ?? "";
  const before = long ? linesBefore(long) : null;
  const rest = useMemo(() => live.replace(/\n+$/, "").split("\n"), [live]);
  const start = before?.count ?? 0;
  const count = start + rest.length;
  const line = (i: number) => (i < start ? before!.lines[i] : rest[i - start]);

  const made = useRef<CodeTint | null>(null);
  let tint = (long && tints.get(long.pieces)) ?? made.current;
  if (tint?.lang !== lang || tint.pair.light !== pair.light || tint.pair.dark !== pair.dark) {
    tint = new CodeTint(lang, pair);
  }
  made.current = tint;
  if (long) tints.set(long.pieces, tint);

  const body = useRef<HTMLDivElement>(null);
  const [, draw] = useReducer((n: number) => n + 1, 0);
  const shown = useRef<Shown>(null);
  if (shown.current?.tint !== tint) shown.current = isAnimating ? { ...PLAIN_YET, tint } : known(tint, line, count);
  const latest = useRef({ line, count });
  const revealing = useRef(0);

  // Growing takes the last line's colours back: it may not be that line any more.
  const lastLine = rest[rest.length - 1];
  const drawnLast = useRef<{ count: number; line: string }>(null);
  if (drawnLast.current && (drawnLast.current.count !== count || drawnLast.current.line !== lastLine)) {
    shown.current.lines = Math.min(shown.current.lines, drawnLast.current.count - 1, tint.lines.length);
    shown.current.last = null;
  }

  useLayoutEffect(() => {
    latest.current = { line, count };
    drawnLast.current = { count, line: lastLine };
  });

  // The groups nearest to what the reader sees take their colours first.
  const show = (many: number) => {
    const now = shown.current!;
    const el = body.current;
    const middle = el ? ((el.scrollTop + el.clientHeight / 2) / (el.scrollHeight || 1)) * (latest.current.count / GROUP) : 0;
    now.waiting.sort((a, b) => Math.abs(a + 0.5 - middle) - Math.abs(b + 0.5 - middle));
    now.waiting = now.waiting.slice(many);
    draw();
  };
  // One group a painted frame, each asked for once the last is drawn: 3,000
  // lines at once held the page for two seconds.
  useEffect(() => {
    if (revealing.current || !shown.current?.waiting.length) return;
    revealing.current = requestAnimationFrame(() => {
      revealing.current = 0;
      show(1);
    });
  });
  useEffect(() => () => cancelAnimationFrame(revealing.current), []);

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let settled = false;
    const reveal = () => {
      const now = shown.current!;
      const { line, count } = latest.current;
      const from = now.lines;
      now.last = tint.peek(line(count - 1));
      now.lines = count;
      const groups = new Set(now.waiting);
      for (let g = Math.floor(from / GROUP); g * GROUP < count; g++) groups.add(g);
      now.waiting = [...groups];
      show(SHOWS);
    };
    const step = () => {
      const { line, count } = latest.current;
      if (tint.read(line, count - 1)) timer = setTimeout(step);
      else if (settled && tint.lines.length >= count - 1) reveal();
    };
    const begin = () => {
      if (tint.ready(() => timer !== undefined && begin())) step();
    };
    // Finished lines are read as they come, so little is left when it settles.
    timer = setTimeout(begin);
    const settle = setTimeout(
      () => {
        settled = true;
        clearTimeout(timer);
        begin();
      },
      isAnimating ? SETTLE_MS : 0,
    );
    return () => {
      clearTimeout(timer);
      clearTimeout(settle);
      timer = undefined;
    };
  }, [tint, count, lastLine, isAnimating]);

  useFollow(body, isAnimating, count, lastLine);

  const { lines: coloured, last, waiting } = shown.current;
  const code = (before?.text ?? "") + live;
  return (
    <CodeBlockContainer dir="ltr" isIncomplete={incomplete} language={language}>
      <CodeBlockHeader language={language} />
      <div className="pointer-events-none absolute top-2 right-2 z-10 flex items-center">
        <div
          className="pointer-events-auto flex shrink-0 items-center gap-2 rounded-md border border-sidebar bg-sidebar/80 px-1.5 py-1 supports-[backdrop-filter]:bg-sidebar/70 supports-[backdrop-filter]:backdrop-blur"
          data-streamdown="code-block-actions"
        >
          <CodeBlockCopyButton code={code} />
        </div>
      </div>
      <div
        ref={body}
        className={cn(
          className,
          "overflow-y-auto",
          "overflow-x-auto rounded-md border border-border bg-background p-4 text-sm",
        )}
        data-language={language}
        data-streamdown="code-block-body"
        style={{ maxHeight: `${codeBlockMaxHeight}px` }}
      >
        <pre
          className={cn(
            className,
            "bg-[var(--sdm-bg,inherit)]",
            "dark:bg-[var(--shiki-dark-bg,var(--sdm-bg,inherit))]",
          )}
          style={PRE_STYLE}
        >
          {/* A block, which its lines are: inside an inline one, a browser laid
              every line out again for each one added. It looks the same. */}
          <code className="block">
            {/* Its colours come in updates of its own, which replace the text. */}
            <KeepSelection root={body}>
              {Array.from({ length: Math.ceil(count / GROUP) }, (_, g) => {
                const from = g * GROUP;
                const to = Math.min(count, from + GROUP);
                const tinted = waiting.includes(g) ? 0 : Math.min(coloured, to);
                return (
                  <Lines
                    key={g}
                    // A group of finished lines is the same on every frame.
                    text={to <= start ? before!.lines : line}
                    from={from}
                    to={to}
                    tint={tint}
                    tinted={Math.max(tinted, from)}
                    last={last && to === count && tinted === count ? last : null}
                  />
                );
              })}
            </KeepSelection>
          </code>
        </pre>
      </div>
    </CodeBlockContainer>
  );
}

type LinesProps = {
  text: string[] | ((i: number) => string);
  from: number;
  to: number;
  tint: CodeTint;
  /// Every line before this one has its colours.
  tinted: number;
  last: HighlightToken[] | null;
};

const Lines = memo(function Lines({ text, from, to, tint, tinted, last }: LinesProps) {
  return Array.from({ length: to - from }, (_, n) => {
    const i = from + n;
    const content = typeof text === "function" ? text(i) : text[i];
    const tokens = i >= tinted ? null : i < tint.lines.length ? tint.lines[i] : last;
    return (
      <span key={i} className="block">
        {!content
          ? "\n"
          : (tokens ?? [{ ...PLAIN, content }]).map((token, t) => {
              const { style, filled } = tokenStyle(token);
              return (
                <span key={t} className={filled ? FILLED_TOKEN : TOKEN} style={style} {...token.htmlAttrs}>
                  {token.content}
                </span>
              );
            })}
      </span>
    );
  });
});

const TOKEN = "text-[var(--sdm-c,inherit)] dark:text-[var(--shiki-dark,var(--sdm-c,inherit))]";
const FILLED_TOKEN = `${TOKEN} bg-[var(--sdm-tbg)] dark:bg-[var(--shiki-dark-bg,var(--sdm-tbg))]`;
// A theme pair's own fill comes as two rules in one value, which a browser
// refuses, so Streamdown's block always kept these.
const PRE_STYLE = { "--sdm-bg": "transparent", "--sdm-fg": "inherit" } as CSSProperties;
const PLAIN = { color: "inherit", bgColor: "transparent" };

function tokenStyle({ color, bgColor, htmlStyle }: HighlightToken): { style: CSSProperties; filled: boolean } {
  const style: Record<string, string> = {};
  if (color) style["--sdm-c"] = color;
  if (bgColor) style["--sdm-tbg"] = bgColor;
  for (const [name, value] of Object.entries(htmlStyle ?? {})) {
    style[name === "color" ? "--sdm-c" : name === "background-color" ? "--sdm-tbg" : name] = value;
  }
  return { style, filled: "--sdm-tbg" in style };
}

/// Keeps the block's own scroller at its end while it grows, until the reader
/// scrolls up in it. Streamdown's rule.
function useFollow(body: React.RefObject<HTMLDivElement | null>, growing: boolean, count: number, last: string) {
  const atEnd = useRef(true);
  const frame = useRef(0);
  useEffect(() => {
    const el = body.current;
    if (!el) return;
    const note = () => {
      atEnd.current = el.scrollHeight - el.scrollTop - el.clientHeight < 8;
    };
    el.addEventListener("scroll", note, { passive: true });
    return () => {
      el.removeEventListener("scroll", note);
      cancelAnimationFrame(frame.current);
      frame.current = 0;
    };
  }, [body]);
  useEffect(() => {
    if (!growing || !atEnd.current || frame.current) return;
    frame.current = requestAnimationFrame(() => {
      frame.current = 0;
      if (atEnd.current) body.current?.scrollTo({ top: body.current.scrollHeight, behavior: "instant" });
    });
  }, [body, growing, count, last]);
}
