// Writes fixtures/shiki.json: what Shiki paints the texts of fixtures/scenes.json,
// for the test in src/highlight.rs. Run it again after a bump of Shiki, once
// `colours.mjs` has:
//
//   node apps/rune/crates/code/scripts/shiki.mjs
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const diffs = execFileSync("realpath", [join(here, "../../../../desktop/node_modules/@pierre/diffs")]).toString().trim();
const near = createRequire(join(diffs, "package.json"));
const { createHighlighter } = await import(pathToFileURL(near.resolve("shiki")));

const pierre = JSON.parse(readFileSync(near.resolve("@pierre/theme/themes/pierre-dark.json"), "utf8"));
const themes = ["pierre-dark", "github-light", "night-owl"];
const scenes = JSON.parse(readFileSync(join(here, "../fixtures/scenes.json"), "utf8"));
const samples = [
  ["typescript", scenes.edit.new],
  ["shellscript", scenes["new-file"].new],
  ["rust", scenes.read.text],
];
const shiki = await createHighlighter({
  themes: [{ ...pierre, name: "pierre-dark" }, ...themes.slice(1)],
  langs: samples.map(([lang]) => lang),
});

const out = samples.flatMap(([lang, code]) =>
  themes.map((theme) => {
    const lines = shiki.codeToTokensBase(code, { lang, theme });
    const tokens = lines.flat().filter((token) => token.content.trim());
    return { lang, theme, code, tokens: tokens.map((t) => [t.content, t.color.toLowerCase(), t.fontStyle > 0 ? t.fontStyle : 0]) };
  }),
);
writeFileSync(join(here, "../fixtures/shiki.json"), `${JSON.stringify(out, null, 1).replace(/\n\s{3,}/g, " ")}\n`);
