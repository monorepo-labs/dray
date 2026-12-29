#!/usr/bin/env node
// Checks that PARTS.md gives every front-end file exactly one home, and
// refreshes its line counts. `--check` writes nothing.
import { readdirSync, readFileSync, writeFileSync, existsSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const here = join(dirname(fileURLToPath(import.meta.url)), "..");
const src = join(here, "../desktop/src");
const doc = join(here, "PARTS.md");

const files = readdirSync(src, { recursive: true, withFileTypes: true })
  .filter((f) => f.isFile() && /\.(tsx?|css)$/.test(f.name) && !/\.test\.tsx?$/.test(f.name))
  .map((f) => relative(src, join(f.parentPath, f.name)))
  .filter((f) => !/^(demo|types)\//.test(f));
const lines = (f) => readFileSync(join(src, f), "utf8").split("\n").length - 1;

const problems = [];
const home = new Map();
const claim = (id, pattern) => {
  const glob = pattern.endsWith("/*") ? pattern.slice(0, -1) : null;
  // A file named outright belongs to whoever names it, not to a folder's `*`.
  const found = glob ? files.filter((f) => f.startsWith(glob) && !named.has(f)) : files.filter((f) => f === pattern);
  if (!found.length) problems.push(`${id}: ${pattern} is not in apps/desktop/src`);
  for (const f of found) {
    if (home.has(f)) problems.push(`${f} is in ${home.get(f)} and ${id}`);
    home.set(f, id);
  }
  return found;
};

let text = readFileSync(doc, "utf8");
const ticks = (s) => [...s.matchAll(/`([^`]+)`/g)].map((m) => m[1]);
const named = new Set([...text.matchAll(/^Files: (.*)$/gm)].flatMap((m) => ticks(m[1])).filter((f) => !f.endsWith("/*")));

const waves = [];
text = text
  .split(/(?=^#{2,3} )/m)
  .map((section) => {
    const wave = section.match(/^## (Wave \d)/);
    if (wave) waves.push({ name: wave[1], jobs: 0, lines: 0 });
    const id = section.match(/^### (.+)/)?.[1];
    if (!id) {
      if (section.startsWith("## Not needed")) for (const m of section.matchAll(/^\| `([^`]+)`/gm)) claim("Not needed", m[1]);
      return section;
    }
    const crate = section.match(/^`([^`]+)`/m)?.[1];
    if (!crate || !existsSync(join(here, crate, "Cargo.toml"))) problems.push(`${id}: no crate at ${crate}`);
    const notes = section.match(/\(port\/([^)]+)\)/)?.[1];
    if (!notes || !existsSync(join(here, "port", notes))) problems.push(`${id}: no notes at port/${notes}`);
    const total = ticks(section.match(/^Files: (.*)$/m)?.[1] ?? "")
      .flatMap((p) => claim(id, p))
      .reduce((sum, f) => sum + lines(f), 0);
    const at = waves.at(-1);
    at.jobs += 1;
    at.lines += total;
    return section.replace(/· [\d,]+ lines$/m, `· ${total.toLocaleString("en-US")} lines`);
  })
  .join("");

const ids = new Set([...text.matchAll(/^### (.+)$/gm)].map((m) => m[1]));
for (const [, id, needs] of text.matchAll(/^### (.+)\n\n.*? · needs (.*?) · /gm))
  for (const need of ticks(needs)) if (!ids.has(need)) problems.push(`${id} needs ${need}, which is no job`);
for (const f of files) if (!home.has(f)) problems.push(`${f} (${lines(f)} lines) has no home`);

const all = files.reduce((sum, f) => sum + lines(f), 0);
const table = [
  "| | Jobs | React lines |",
  "|---|---|---|",
  ...waves.map((w) => `| ${w.name} | ${w.jobs} | ${w.lines.toLocaleString("en-US")} |`),
  `| All | ${waves.reduce((s, w) => s + w.jobs, 0)} | ${all.toLocaleString("en-US")} in ${files.length} files |`,
].join("\n");
text = text.replace(/<!-- totals -->[\s\S]*<!-- \/totals -->/, `<!-- totals -->\n\n${table}\n\n<!-- /totals -->`);

if (!process.argv.includes("--check")) writeFileSync(doc, text);
console.log(problems.length ? problems.join("\n") : `${files.length} files, ${all} lines, each with one home`);
process.exit(problems.length ? 1 : 0);
