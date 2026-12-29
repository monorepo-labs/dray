// Writes `src/kinds.txt`: what each kind of token of Rune's own highlighter is
// coloured in every theme of `src/colours.txt`, by the TextMate scope the kind
// stands for. A cell is `-` where that is the theme's own text.
//
//   node scripts/kinds.mjs

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const SCOPES = {
  Keyword: "keyword.control",
  String: "string.quoted",
  Number: "constant.numeric",
  Comment: "comment",
  Type: "entity.name.type",
  Function: "entity.name.function",
  Property: "variable.other.property",
  Punctuation: "punctuation",
  Inserted: "markup.inserted.diff",
  Deleted: "markup.deleted.diff",
  Parameter: "variable.parameter",
  Heading: "markup.heading",
  Link: "markup.underline.link.markdown",
  Operator: "keyword.operator",
  Regex: "string.regexp",
  Attribute: "entity.other.attribute-name",
  Variable: "variable.other.readwrite",
};

const real = (path) => execFileSync("realpath", [path]).toString().trim();
const DIFFS = real(resolve(HERE, "../../../../desktop/node_modules/@pierre/diffs"));
const near = createRequire(join(DIFFS, "package.json"));
const core = createRequire(real(join(dirname(near.resolve("shiki")), "..", "package.json")));
const textmate = createRequire(core.resolve("@shikijs/core"));
const load = (from, name) => import(pathToFileURL(from.resolve(name)));
const { createHighlighter } = await load(near, "shiki");
const { Theme } = await load(textmate, "@shikijs/vscode-textmate");

const names = [...readFileSync(join(HERE, "../src/colours.txt"), "utf8").matchAll(/^theme (\S+)/gm)].map((m) => m[1]);
const raw = (name) => {
  if (!name.startsWith("pierre")) return name;
  return { ...JSON.parse(readFileSync(near.resolve(`@pierre/theme/themes/${name}.json`), "utf8")), name };
};
const shiki = await createHighlighter({ themes: names.map(raw), langs: [] });
const themes = names.map((name) => {
  const theme = shiki.getTheme(name);
  const made = Theme.createFromRawTheme(theme);
  return { made, map: made.getColorMap(), fg: theme.fg.toLowerCase() };
});
const lines = Object.entries(SCOPES).map(([kind, scopeName]) => {
  const cells = themes.map(({ made, map, fg }) => {
    const id = made.match({ parent: null, scopeName })?.foregroundId;
    const ink = id ? map[id].toLowerCase() : fg;
    return ink === fg ? "-" : ink;
  });
  return [kind, ...cells].join(" ");
});
writeFileSync(join(HERE, "../src/kinds.txt"), lines.join("\n") + "\n");
