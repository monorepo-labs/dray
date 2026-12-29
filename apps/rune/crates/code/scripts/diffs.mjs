// Writes fixtures/diffs.json: what `@pierre/diffs` makes of pairs of texts, for
// src/tests/parity.rs. Run it again after a bump of that package:
//
//   node apps/rune/crates/code/scripts/diffs.mjs
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dist = join(here, "../../../../desktop/node_modules/@pierre/diffs/dist");
const load = (file) => import(pathToFileURL(join(dist, file)));
const { parseDiffFromFile } = await load("index.js");
const { DiffRowCursor } = await load("utils/DiffRowCursor.js");
const { computeLineDiffRanges } = await load("utils/computeLineDiffRanges.js");
const { growExpandedRegion } = await load("utils/virtualDiffLayout.js");

let seed = 20;
const random = (n) => {
  seed = (Math.imul(seed, 1103515245) + 12345) & 0x7fffffff;
  return (seed >> 8) % n;
};
const pick = (list) => list[random(list.length)];

const LINES = ["", "", "}", "  return x;", "let a = 1;", "let b = 2;", "  foo(bar, baz);", "\tif (x) {", "// é ü 漢字 🎉", "a.b.c", "end\r"];
const WORDS = ["foo", "bar", " ", "  ", ".", "(", ")", "_x1", "é", "漢", "🎉", ",", "\t", "-", "x"];

const text = (n) => Array.from({ length: n }, () => pick(LINES)).join("\n") + (random(3) ? "\n" : "");
const numbered = (n) => Array.from({ length: n }, (_, i) => `line ${i + 1}`);

/// `lines` with a few of them cut, added or reworded.
const edited = (lines, times) => {
  const out = [...lines];
  for (let i = 0; i < times; i++) {
    const at = random(out.length + 1);
    const kind = random(3);
    if (kind === 0) out.splice(at, 1 + random(3));
    else if (kind === 1) out.splice(at, 0, ...Array.from({ length: 1 + random(3) }, () => pick(LINES)));
    else out[at] = `${out[at] ?? ""}${pick(WORDS)}`;
  }
  return out;
};

const pairs = [
  [null, "a\nb\n"],
  [null, "a"],
  [null, ""],
  ["", "a\n"],
  ["a\n", ""],
  ["a\n", "a\n"],
  ["", ""],
  ["a\nb", "a\nb\nc\nd"],
  ["a", "a\n"],
  ["a\r\nb\r\n", "a\nb\n"],
  ["x\ny\nz", "x\nz"],
  ["const a = foo(1);\n", "const added = 0;\nconst a = foo(2);\nconst z = 0;\n"],
];
for (let i = 0; i < 60; i++) pairs.push([text(random(9)), text(random(9))]);
for (let i = 0; i < 40; i++) {
  const lines = numbered(10 + random(300));
  const end = random(4) ? "\n" : "";
  pairs.push([lines.join("\n") + end, edited(lines, 1 + random(5)).join("\n") + (random(4) ? end : "\n")]);
}

const KINDS = { "context-expanded": "same", context: "same" };

function rows(diff, diffStyle, expandedHunks) {
  const out = [];
  const cursor = new DiffRowCursor({ diff, diffStyle, expandedHunks });
  while (cursor.next()) {
    if (cursor.collapsedBefore > 0) out.push(`fold ${cursor.hunkIndex} ${cursor.collapsedBefore}`);
    const old = cursor.hasDeletion ? cursor.deletionLineNumber : "-";
    const next = cursor.hasAddition ? cursor.additionLineNumber : "-";
    out.push(`${KINDS[cursor.type] ?? "change"} ${old} ${next}`);
    if (cursor.collapsedAfter > 0) {
      const index = cursor.type === "context-expanded" ? cursor.hunkIndex : cursor.hunkIndex + 1;
      out.push(`fold ${index} ${cursor.collapsedAfter}`);
    }
  }
  return out.join("\n");
}

const file = (contents) => (contents === null ? null : { name: "a.ts", contents });
const cases = pairs.map(([old, next]) => {
  const diff = parseDiffFromFile(file(old), file(next));
  const presses = [];
  const opened = new Map();
  for (let i = 0; i < 3 && diff.hunks.length; i++) {
    const at = random(diff.hunks.length + 1);
    const way = pick(["up", "down", "both", "all"]);
    presses.push([at, way]);
    const n = way === "all" ? Infinity : 100;
    opened.set(at, growExpandedRegion(opened.get(at), way === "all" ? "both" : way, n));
  }
  return {
    old,
    new: next,
    type: diff.type,
    added: diff.hunks.reduce((n, h) => n + h.additionLines, 0),
    removed: diff.hunks.reduce((n, h) => n + h.deletionLines, 0),
    open: diff.hunks.map((h) => [h.noEOFCRDeletions, h.noEOFCRAdditions]),
    unified: rows(diff, "unified", new Map()),
    split: rows(diff, "split", new Map()),
    presses,
    opened: rows(diff, "split", opened),
  };
});

const line = () => Array.from({ length: 1 + random(8) }, () => pick(WORDS)).join("");
const words = [
  ["let a = 1;", "let b = 1;"],
  ["foo bar", "foo baz bar"],
  ["", "x"],
  ["a".repeat(1001), "b"],
];
for (let i = 0; i < 120; i++) {
  const old = line();
  const cut = random(old.length + 1);
  words.push([old, random(3) ? old.slice(0, cut).toWellFormed().replace("\ufffd", "") + line() : line()]);
}
const marks = words.map(([old, next]) => {
  const { deletion, addition } = computeLineDiffRanges(old, next, "word-alt", 1000);
  return { old, new: next, removed: deletion, added: addition };
});

writeFileSync(join(here, "../fixtures/diffs.json"), JSON.stringify({ cases, marks }, null, 1) + "\n");
console.log(`${cases.length} diffs, ${marks.length} lines`);
