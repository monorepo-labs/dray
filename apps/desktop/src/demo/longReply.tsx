import { memo, useState } from "react";
import ReactDOM from "react-dom/client";
import { flushSync } from "react-dom";
import { parseMarkdownIntoBlocks } from "streamdown";

import AssistantMessage from "@/components/chat/AssistantMessage";
import { Markdown } from "@/components/chat/Markdown";
import StreamingReply from "@/components/chat/StreamingReply";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { landedReply, rememberLanded } from "@/lib/landedReply";
import { EMPTY, grow, type Reply } from "@/lib/longReply";
import "../App.css";

/// One very long block streaming in, drawn whole on every update (left) and cut
/// into pieces (right, what the app does). The two must look the same at every
/// step, and only the left may slow down as it grows.

(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  transformCallback: () => 0,
  invoke: async () => 0,
};

const words = "the quick agent reads each file and writes a short note about what it found".split(" ");
const line = (i: number) => `Line ${i} ${words.slice(i % 7, (i % 7) + 7).join(" ")} with \`code_${i}\` and **bold ${i}** text`;
const many = (n: number, one: (i: number) => string) => Array.from({ length: n }, (_, i) => one(i + 1)).join("\n");

const KINDS: Record<string, (n: number) => string> = {
  Lines: (n) => many(n, line),
  List: (n) => many(n, (i) => `- ${line(i)}`),
  "Loose list": (n) => many(n, (i) => (i === (n * 3) / 4 ? `1. ${line(i)}\n` : `1. ${line(i)}`)),
  "Nested list": (n) => many(n, (i) => (i % 4 !== 1 ? `  - [${i % 3 ? " " : "x"}] ${line(i)}` : `- ${line(i)}`)),
  Table: (n) => `| # | What | Name |\n|---|---|---|\n${many(n, (i) => `| ${i} | ${line(i)} | \`x${i}\` |`)}`,
  Code: (n) => `\`\`\`ts\n${many(n, (i) => (i % 11 ? `const v${i} = f(${i}, "text"); // line ${i}` : `/* ${i}\n*/`))}\n\`\`\``,
  Mixed: (n) =>
    ["# Plan\n\nWords first.", KINDS.List(n / 4), KINDS.Table(n / 4), `Then:\n${KINDS.Code(n / 4)}`, KINDS.Lines(n / 4), "End."].join("\n\n"),
};

type Whole = { settled: string[]; tail: string };
type Drawn = { whole: Whole; reply: Reply; landed: string | null };
const NOTHING: Drawn = { whole: { settled: [], tail: "" }, reply: EMPTY, landed: null };

function growWhole({ settled, tail }: Whole, text: string): Whole {
  const blocks = text.includes("\n") ? parseMarkdownIntoBlocks(tail + text) : [];
  return blocks.length > 2
    ? { settled: [...settled, ...blocks.slice(0, -2)], tail: blocks.slice(-2).join("") }
    : { settled, tail: tail + text };
}

const Settled = memo(({ blocks }: { blocks: string[] }) =>
  blocks.map((text, i) => (
    <Markdown key={i} linkFilePaths>
      {text}
    </Markdown>
  )),
);

function WholeReply({ settled, tail }: Whole) {
  return (
    <div className="space-y-4">
      <Settled blocks={settled} />
      {tail.trim() && (
        <Markdown streaming linkFilePaths>
          {tail}
        </Markdown>
      )}
    </div>
  );
}

/// What `el` draws. Colours come once code has stood still for a moment, so
/// they are compared only then.
function seen(el: Element, coloured: boolean) {
  const copy = el.cloneNode(true) as Element;
  for (const code of copy.querySelectorAll("pre > code")) code.removeAttribute("class");
  // What ends a long paragraph's runs of lines ([lineRuns]). Where everything
  // sits is compared on its own.
  for (const el of copy.querySelectorAll(':is(p, h1, h2) > span[style^="display: block"]:empty')) el.remove();
  if (!coloured) {
    for (const pre of copy.querySelectorAll("pre")) {
      pre.removeAttribute("style");
      for (const line of pre.querySelectorAll("code > span")) line.textContent = `${line.textContent}`;
    }
  }
  return (
    copy.innerHTML
      // Words for a renderer, and a mark for a caret Dray doesn't draw.
      .replace(/ (?:metastring|data-sd-caret-hidden)="[^"]*"/g, "")
      .replace(/\n+(?=<div class="group\/table)/g, "")
      .replace(/(<\/(?:ul|ol|p|h[1-6]|pre|div)>)\n+(?=<(?:ul|ol|p|h[1-6]|pre|div)|<\/div>)/g, "$1")
      // Drawn whole, a line can keep a break where a space has since come.
      .replace(/\s+/g, " ")
  );
}

/// Where every inline element sits in `el`, each line of it.
function places(el: Element): number[][] {
  const { left, top } = el.getBoundingClientRect();
  const marks = [...el.querySelectorAll("strong, :not(pre) > code, li, td, [data-streamdown=strong]")];
  return marks.map((m) => [...m.getClientRects()].flatMap((r) => [r.left - left, r.top - top, r.width, r.height]));
}

function differing(a: string, b: string) {
  let at = 0;
  while (a[at] === b[at]) at++;
  return `"${a.slice(at - 60, at + 60)}" and "${b.slice(at - 60, at + 60)}"`;
}

/// A width that changed is caught up with before a frame is painted, not before.
const painted = () => new Promise((done) => requestAnimationFrame(() => setTimeout(done)));

const next = (ms: number) => new Promise((done) => setTimeout(done, ms));

function Page() {
  const [drawn, setDrawn] = useState(NOTHING);
  const [lines, setLines] = useState(240);
  const [alone, setAlone] = useState(false);
  const [said, setSaid] = useState<string[]>([]);

  /// Streams one reply into both, comparing what they draw as it goes.
  const run = async (kind: string) => {
    const text = KINDS[kind](lines);
    let now = NOTHING;
    const took = { whole: 0, cut: 0 };
    const each: number[] = [];
    const laid: number[] = [];
    const off: string[] = [];
    const marked: Record<string, Element[]> = { whole: [], cut: [] };
    const moved: Record<string, number> = { whole: 0, cut: 0 };
    const same = (when: string, coloured = true) => {
      if (alone) return;
      const [a, b] = ["whole", "cut"].map((id) => document.getElementById(id)!);
      const [one, two] = [a, b].map((el) => seen(el, coloured));
      if (one !== two) off.push(`${when}: ${differing(one, two)}`);
      else if (a.offsetHeight !== b.offsetHeight) off.push(`${when}: ${a.offsetHeight}px and ${b.offsetHeight}px high`);
      else {
        const [then, now] = [places(a), places(b)];
        const i = then.findIndex((place, i) => place.some((v, k) => !(Math.abs(v - now[i]?.[k]) < 0.2)));
        if (i >= 0) off.push(`${when}: element ${i} at ${then[i]}, and at ${now[i]}`);
      }
    };
    flushSync(() => setDrawn(now));
    const step = alone ? 1000 : Math.ceil(text.length / 60);
    for (let at = 0; at < text.length; at += step) {
      const delta = text.slice(at, at + step);
      const timed = (key: "whole" | "cut", change: () => void) => {
        const from = performance.now();
        change();
        flushSync(() => setDrawn(now));
        const drew = performance.now();
        void document.getElementById(key)!.offsetHeight;
        const ms = performance.now() - from;
        if (key === "cut") laid.push(Math.round(performance.now() - drew));
        took[key] = Math.max(took[key], ms);
        if (key === "cut") each.push(Math.round(ms));
      };
      if (!alone) timed("whole", () => (now = { ...now, whole: growWhole(now.whole, delta) }));
      timed("cut", () => (now = { ...now, reply: grow(now.reply, delta) }));
      if (!alone) await painted();
      same(`at ${at}`, false);
      // An element drawn stays the one it was, or a selection in it is lost.
      for (const id of ["whole", "cut"]) {
        moved[id] += marked[id].filter((el) => !el.isConnected).length;
        const drawn = document.querySelectorAll(`#${id} :is(li, tr, strong, code > span)`);
        marked[id] = [...drawn].slice(0, -40).filter((_, i) => i % 9 === 0);
      }
      await next(0);
    }
    await next(1500);
    same("coloured");
    rememberLanded(now.reply);
    now = { ...now, landed: text };
    flushSync(() => setDrawn(now));
    await next(1500);
    same("landed");
    setSaid((s) => [
      ...s,
      `${kind}: ${alone ? "not compared" : off.length ? off.slice(0, 2).join(", ") : "the same at every step"}; elements replaced ${moved.whole} and ${moved.cut}; ` +
        `slowest update ${took.whole.toFixed(0)}ms whole, ${took.cut.toFixed(0)}ms cut (last ten ${each.slice(-10).join(" ")}, of it layout ${laid.slice(-10).join(" ")})${landedReply(text)?.blocks ? "" : "; landed uncut"}`,
    ]);
  };

  const runAll = async () => {
    setSaid([]);
    for (const kind of Object.keys(KINDS)) await run(kind);
    setSaid((s) => [...s, "Done."]);
  };

  return (
    <TooltipProvider>
      <div className="flex min-h-screen flex-col gap-4 bg-background p-6 text-foreground">
        <DemoThemeBar />
        <div className="flex flex-wrap items-center gap-2 text-ui">
          <Button onClick={runAll}>Run every check</Button>
          {Object.keys(KINDS).map((kind) => (
            <Button key={kind} variant="outline" onClick={() => void run(kind)}>
              {kind}
            </Button>
          ))}
          <label className="flex items-center gap-2">
            Lines
            <input
              type="number"
              value={lines}
              onChange={(e) => setLines(+e.target.value)}
              className="w-20 rounded-md border border-border bg-background px-2 py-1"
            />
          </label>
          <label className="flex items-center gap-2">
            <input type="checkbox" checked={alone} onChange={(e) => setAlone(e.target.checked)} />
            Only as in the app, for thousands of lines
          </label>
        </div>
        <pre id="said" className="text-ui whitespace-pre-wrap">
          {said.join("\n")}
        </pre>
        <div className="grid grid-cols-2 gap-6">
          <div className="min-w-0">
            <h2 className="mb-2 text-muted-foreground">Drawn whole</h2>
            <div id="whole">
              {alone ? null : drawn.landed ? <Markdown linkFilePaths>{drawn.landed}</Markdown> : <WholeReply {...drawn.whole} />}
            </div>
          </div>
          <div className="min-w-0">
            <h2 className="mb-2 text-muted-foreground">Cut, as in the app</h2>
            <div id="cut">
              {drawn.landed ? <AssistantMessage text={drawn.landed} /> : <StreamingReply reply={drawn.reply} />}
            </div>
          </div>
        </div>
      </div>
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(<Page />);
