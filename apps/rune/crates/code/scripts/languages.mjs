// Writes `src/languages.txt`: the language `rune-highlights` reads a fence tag
// or a file name as, for every one Shiki and `@pierre/diffs` know. Prints the
// ones it has no grammar for, which are drawn plain.
//
//   node scripts/languages.mjs

import { execFileSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const DIFFS = execFileSync("realpath", [resolve(HERE, "../../../../desktop/node_modules/@pierre/diffs")]).toString().trim();
const { EXTENSION_TO_FILE_FORMAT } = await import(join(DIFFS, "dist/utils/getFiletypeFromFileName.js"));
const { bundledLanguagesInfo } = await import(pathToFileURL(createRequire(join(DIFFS, "package.json")).resolve("shiki")));

const ours = new Map(
  execFileSync("cargo", ["run", "-q", "-p", "ui-code", "--example", "tokens", "--", "--languages"], { cwd: HERE })
    .toString()
    .trim()
    .split("\n")
    .map((line) => line.split("\t")),
);
const byTag = new Map();
const missing = [];
for (const { id, aliases = [] } of bundledLanguagesInfo) {
  const known = [id, ...aliases].find((name) => ours.has(name));
  if (!known) missing.push(id);
  else for (const name of [id, ...aliases]) byTag.set(name, ours.get(known));
}
const lines = [...byTag].sort().map(([tag, lang]) => `tag\t${tag}\t${lang}`);
for (const [name, format] of Object.entries(EXTENSION_TO_FILE_FORMAT).sort()) {
  if (byTag.has(format)) lines.push(`file\t${name}\t${byTag.get(format)}`);
}
writeFileSync(join(HERE, "../src/languages.txt"), lines.join("\n") + "\n");
console.log(`no grammar for: ${missing.join(", ")}`);
