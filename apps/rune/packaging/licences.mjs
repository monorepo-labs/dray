#!/usr/bin/env node
// The notices that travel with a package: Dray's own licence, the works it
// names itself (THIRD-PARTY-LICENSES.md and the crates' own), and the licence
// files of every crate compiled into the app, the CLI and Dray Island.
//
//   licences.mjs <target triple> > LICENCES.txt
//
// FFmpeg's too on a Mac, the one system whose app has it.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const triple = process.argv[2];
if (!triple) throw new Error("usage: licences.mjs <target triple>");
const rune = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(rune, "../..");

const binaries = [
  [join(rune, "Cargo.toml"), "dray-rune"],
  [join(repo, "apps/cli/Cargo.toml"), "dray"],
  // A Mac's is a SwiftUI app of its own.
  ...(triple.includes("apple") ? [] : [[join(repo, "apps/island-linux/Cargo.toml"), "dray-island"]]),
];

/** Every crate from elsewhere that ends up in `root`, never one only its build ran. */
function linked([manifest, root]) {
  const args = ["metadata", "--format-version", "1", "--locked", "--filter-platform", triple, "--manifest-path", manifest];
  const { packages, resolve } = JSON.parse(execFileSync("cargo", args, { maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"] }));
  const byId = new Map(packages.map((p) => [p.id, p]));
  const nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const todo = [packages.find((p) => p.name === root && !p.source).id];
  while (todo.length) {
    const id = todo.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    const macro = byId.get(id).targets.some((t) => t.kind.includes("proc-macro"));
    if (macro) continue;
    for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some((k) => k.kind === null)) todo.push(dep.pkg);
  }
  return [...seen].map((id) => byId.get(id)).filter((p) => p.source);
}

const NOTICE = /(^|[-_.])(un)?(licen[cs]es?|copying|copyright|notices?|ofl)([-_.]|$)/i;
const NOT_TEXT = /\.(rs|toml|json|html|py|sh|js|mjs|ts|c|h|cc|hpp|zig|png|yml|yaml)$/i;
const SKIPPED = new Set(["node_modules", "target", "tests", "test", "examples", "benches", ".git"]);

/** Licence files in `dir`, and `deep` for those beside what it vendors: a font, a C library. */
function within(dir, deep) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((f) => {
    if (f.isDirectory()) return deep && !SKIPPED.has(f.name) ? within(join(dir, f.name), deep) : [];
    return f.isFile() && NOTICE.test(f.name) && !NOT_TEXT.test(f.name) ? [join(dir, f.name)] : [];
  });
}

/** A crate's own licence files, and its repo's where it sits in one. */
function notices(p) {
  let dir = dirname(p.manifest_path);
  const found = within(dir, true);
  if (p.source.startsWith("git+"))
    for (let up = 0; up < 4 && !existsSync(join(dir, ".git")) && !existsSync(join(dir, ".cargo-ok")); up += 1) {
      dir = dirname(dir);
      found.push(...within(dir, false));
    }
  // Zed's repo carries the GPL its editor is under, which none of its crates here are.
  const gpl = /GPL/.test(p.license ?? "") || !p.source.startsWith("git+");
  return found.filter((f) => gpl || !/GPL/i.test(basename(f))).map((f) => readFileSync(f, "utf8"));
}

const crates = new Map(binaries.flatMap(linked).map((p) => [`${p.name} ${p.version}`, p]));
const groups = new Map();
const bare = [];
for (const [name, p] of [...crates].sort(([a], [b]) => (a < b ? -1 : 1))) {
  const texts = notices(p);
  if (!texts.length) bare.push(`${name}: ${p.license ?? "no licence named"}${p.authors.length ? `, ${p.authors.join(", ")}` : ""}${p.repository ? `, ${p.repository}` : ""}`);
  for (const text of texts) {
    const key = text.replace(/\s+/g, " ").trim();
    if (!groups.has(key)) groups.set(key, { text: text.trim(), names: [] });
    groups.get(key).names.push(name);
  }
}

const rule = "=".repeat(80);
const out = (title, text) => console.log(`${rule}\n${title}\n${rule}\n\n${text.trim()}\n`);
out("Dray", readFileSync(join(repo, "LICENSE"), "utf8"));
const ours = ["THIRD-PARTY-LICENSES.md", "apps/rune/packaging/NOTICES.md"].map((f) => join(repo, f));
const media = join(rune, "crates/decoder/libs");
const works = within(join(rune, "crates"), true).filter((f) => triple.includes("apple") || !f.startsWith(media));
for (const f of [...ours, ...works]) out("Works Dray includes", readFileSync(f, "utf8"));
for (const { names, text } of groups.values()) out([...new Set(names)].join(", "), text);
if (bare.length) out("Crates that carry no licence file, under the licence each names", bare.join("\n"));
const named = [...crates.values()].map((p) => p.license ?? "none named");
console.error([...new Set(named)].filter((l) => !/\b(MIT|Apache-2\.0|BSD|ISC|Zlib|0BSD|BSL|Unlicense|CC0|Unicode)/.test(l)).join("\n"));
console.error(`${crates.size} crates, ${groups.size} texts, ${bare.length} with no file`);
