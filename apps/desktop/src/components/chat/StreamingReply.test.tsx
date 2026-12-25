import { renderToStaticMarkup } from "react-dom/server";
import { parseMarkdownIntoBlocks } from "streamdown";
import { describe, expect, it, vi } from "vitest";

vi.mock("@/hooks/useCodeTheme", () => ({
  useCodeTheme: () => ({ pair: { light: "pierre-light", dark: "pierre-dark" } }),
}));

import AssistantMessage, { LAID_OUT } from "@/components/chat/AssistantMessage";
import { Markdown } from "@/components/chat/Markdown";
import StreamingReply, { EDGES, STREAMED } from "@/components/chat/StreamingReply";
import { hasText } from "@/lib/botTranscript";
import { landedReply, rememberLanded } from "@/lib/landedReply";
import { EMPTY, grow, unsettled, written } from "@/lib/longReply";
import { treeOf } from "@/lib/longTree";

/// The reply as it was drawn before it was cut: Streamdown given every
/// finished block on its own, and all of the rest.
function uncut(settled: string[], tail: string) {
  return renderToStaticMarkup(
    <div className={EDGES}>
      {settled.map((text, i) => (
        <Markdown key={i} linkFilePaths className={STREAMED}>
          {text}
        </Markdown>
      ))}
      {hasText(tail) && (
        <Markdown streaming linkFilePaths className={STREAMED}>
          {tail}
        </Markdown>
      )}
    </div>,
  );
}

/// What neither way of drawing shows: a fence's `code` being a block, its own
/// words for a renderer, and line breaks between two blocks.
const seen = (html: string) =>
  html
    .replace(/<code class="block">/g, "<code>")
    .replace(/ metastring="[^"]*"/g, "")
    .replace(/\n+(?=<div class="group\/table)/g, "")
    .replace(/(<\/(?:ul|ol|p|h[1-6]|blockquote|pre|div)>)\n+(?=<(?:ul|ol|p|h[1-6]|blockquote|pre|div)|<\/div>)/g, "$1");

const many = (n: number, line: (i: number) => string) => Array.from({ length: n }, (_, i) => line(i)).join("\n");

const REPLIES: Record<string, string> = {
  "lines with no blank one": many(70, (i) => `Line ${i} with \`code_${i}\`, **bold ${i}** and src/app.ts:${i}`),
  "a list": many(70, (i) => `- item ${i} with *em* and [a link](https://x.y/${i})`),
  "a list set apart late": many(70, (i) => (i === 60 ? `- item ${i}\n` : `- item ${i}`)),
  "a numbered list": many(60, (i) => `${i + 3}. step ${i}`) + "\n-",
  "a list of lists": many(90, (i) => (i % 3 ? `  - sub ${i}` : `- item ${i}`)),
  "tasks after plain items": many(60, (i) => (i > 45 ? `- [x] done ${i}` : `- plain ${i}`)),
  "a list with fences": many(40, (i) => (i % 9 ? `- item ${i}` : `- run\n  \`\`\`sh\n  ls ${i}\n  \`\`\``)),
  "marks left open in a list": many(60, (i) => ["- costs $5", "- a ` tick", "- **bold", "- [a](b", "- a < b", "- x_y_z"][i % 6]),
  "a table": "| a | b |\n|---|:-:|\n" + many(70, (i) => `| ${i} | \`x${i}\` **b** $5 |`) + "\n\nafter",
  "code, then more of the reply": "Here:\n```ts\n" + many(90, (i) => (i % 7 ? `const v${i} = /[^a-z]/;` : "")) + "\n```\nand **aft",
  "a tag over several items": many(60, (i) => (i === 30 ? "- <b>open" : i === 40 ? "- shut</b>" : `- item ${i}`)),
  "a heading made late": many(50, (i) => `Row ${i} of it`) + "\n---\n\nnext",
  "a link defined late": many(50, (i) => `- see [note] ${i}`) + "\n\n[note]: https://x.y\n\nend",
  "a footnote": "A[^1] claim\n\n" + many(50, (i) => `- item ${i}`) + "\n\n[^1]: the note",
  "blocks of every kind":
    "# Plan\n\nWords.\n\n" + many(40, (i) => `* i ${i}`) + "\n\ntext **b\n\n" + many(40, (i) => `row ${i} a_b_c`) + "\n\n> end",
};

const LANDS_WHOLE = ["a link defined late", "a footnote"];

// Drawing a reply whole at dozens of places is slow on a busy machine.
describe("a long reply", { timeout: 30_000 }, () => {
  it.each(Object.entries(REPLIES))("draws %s as it did whole, wherever it stops", (name, text) => {
    let reply = EMPTY;
    let [settled, tail]: [string[], string] = [[], ""];
    let cuts = 0;
    // A step that lands on every kind of place in a line.
    for (let at = 0, step = 0; at < text.length; at += 7, step++) {
      const delta = text.slice(at, at + 7);
      reply = grow(reply, delta);
      tail += delta;
      const blocks = delta.includes("\n") ? parseMarkdownIntoBlocks(tail) : [];
      if (blocks.length > 2) {
        settled = [...settled, ...blocks.slice(0, -2)];
        tail = blocks.slice(-2).join("");
      }
      expect(reply.settled.map(written)).toEqual(settled);
      expect(unsettled(reply)).toBe(tail);
      if (reply.long) cuts++;
      // Where a piece misreads, the whole is drawn instead: the same, and slow.
      if (reply.long) expect(treeOf({ long: reply.long, text: reply.live }, false)).not.toBeNull();
      if ((reply.long && step % 17 === 0) || at + 7 >= text.length) {
        expect(seen(renderToStaticMarkup(<StreamingReply reply={reply} />))).toBe(seen(uncut(settled, tail)));
      }
    }
    expect(cuts).toBeGreaterThan(0);

    rememberLanded(reply);
    expect(!!landedReply(text)?.blocks).toBe(!LANDS_WHOLE.includes(name));
    const landed = seen(renderToStaticMarkup(<AssistantMessage text={text} />));
    const whole = (
      <Markdown linkFilePaths className={LAID_OUT}>
        {text}
      </Markdown>
    );
    expect(landed).toBe(seen(renderToStaticMarkup(whole)));
  });

  it.each([
    ["lines", many(3000, (i) => `Line ${i} with \`code_${i}\` and **bold**`)],
    ["a list", many(3000, (i) => `- item ${i} costs $5 and **bold**`)],
    ["a table", "| a | b |\n|---|---|\n" + many(3000, (i) => `| ${i} | \`x${i}\` |`)],
    ["code", "```ts\n" + many(3000, (i) => `const v${i} = ${i};`)],
  ])("keeps only the end of %s to read again", (_, text) => {
    let reply = EMPTY;
    for (let at = 0; at < text.length; at += 200) {
      reply = grow(reply, text.slice(at, at + 200));
      expect(reply.live.length + (reply.long?.context.length ?? 0)).toBeLessThan(3000);
    }
    expect(unsettled(reply)).toBe(text);
  });

  it.each([
    "<table><tr><th>h</th></tr><tbody><tr><td>a</td></tr></tbody>\n<tbody><tr><td>b</td></tr></tbody></table>",
    "<table><caption>cap</caption><tbody></tbody><tbody><tr><td>x</td></tr></tbody></table>",
    "<pre><code>a</code> more</pre>",
    "<pre><code><b>x</b> y</code></pre>",
    "<ul>\n<li>a</li>\ntext\n<li>b</li>\n</ul>",
  ])("draws HTML in a reply as it did: %s", (html) => {
    const list = many(40, (i) => `- item ${i}`);
    for (const text of [html, `${list}\n${html}`]) {
      expect(seen(renderToStaticMarkup(<StreamingReply reply={grow(EMPTY, text)} />))).toBe(seen(uncut([], text)));
    }
  });

  it("lands as one message only where it streamed as one", () => {
    const text = many(60, (i) => `- item ${i}`);
    rememberLanded(grow(EMPTY, text));
    expect(landedReply(text)?.blocks).toBeTruthy();
    expect(landedReply(`${text}!`)).toBeNull();
  });

  it("lays out the code of a reply that streamed here at once, and of no other", () => {
    const text = "Here:\n\n```ts\nconst a = 1;\n```\n";
    const drawn = () => renderToStaticMarkup(<AssistantMessage text={text} />).includes("content-visibility:visible");
    expect(drawn()).toBe(false);
    rememberLanded(grow(EMPTY, text));
    expect(landedReply(text)).toEqual({ text, blocks: null });
    expect(drawn()).toBe(true);
  });
});
