// Writes `src/colours.txt`: what Shiki colours each `rune-highlights` token, in
// every theme `src/themes.rs` lists.
//
//   node scripts/colours.mjs <work folder> <folder of source files>…
//
// The two tokenizers cut code differently, so there is no table from one's
// names to the other's. This reads files of every language with both, counts
// which colours each token was given and beside what, and keeps the rules that
// told them apart. The work folder holds each step's result; a step whose file
// is there is not run again. Prints how much of a held-out quarter agrees.

import { execFileSync, spawnSync } from "node:child_process";
import { createWriteStream, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Worker, isMainThread, workerData } from "node:worker_threads";

const HERE = dirname(fileURLToPath(import.meta.url));
const DESKTOP = resolve(HERE, "../../../../desktop");
const SHARDS = 4;
const THEMES = [
  "pierre-light", "pierre-dark", "github-light", "github-dark", "vitesse-light", "vitesse-dark",
  "one-light", "one-dark-pro", "material-theme-lighter", "material-theme-palenight",
  "rose-pine-dawn", "rose-pine-moon", "catppuccin-latte", "catppuccin-mocha", "min-light", "nord",
  "night-owl-light", "night-owl", "gruvbox-light-medium", "gruvbox-dark-medium", "tokyo-night",
  "solarized-light", "solarized-dark",
];

const real = (path) => execFileSync("realpath", [path]).toString().trim();
const DIFFS = real(join(DESKTOP, "node_modules/@pierre/diffs"));
const near = createRequire(join(DIFFS, "package.json"));
const load = (from, name) => import(pathToFileURL(from.resolve(name)));

const { createHighlighter } = await load(near, "shiki");
const raw = (name) => {
  if (!name.startsWith("pierre")) return name;
  const theme = JSON.parse(readFileSync(near.resolve(`@pierre/theme/themes/${name}.json`), "utf8"));
  return { ...theme, name };
};
const shiki = (langs = []) => createHighlighter({ themes: THEMES.map(raw), langs });

/** `lang<TAB>path` lines: up to 100 files of each language Pierre names. */
async function corpus(roots) {
  const { getFiletypeFromFileName } = await import(join(DIFFS, "dist/utils/getFiletypeFromFileName.js"));
  const byLang = new Map();
  for (const root of roots) {
    const found = execFileSync(
      "find",
      [root, "-type", "f", "-size", "-24k", "-size", "+0", "-not", "-path", "*/.git/*", "-not", "-path", "*/target/*", "-not", "-name", "*.min.*", "-not", "-name", "*.map"],
      { maxBuffer: 1 << 30 },
    );
    for (const path of found.toString().split("\n")) {
      const name = path.split("/").pop();
      const lang = name.includes(".") || /^(Dockerfile|Makefile)$/.test(name) ? getFiletypeFromFileName(name) : "text";
      if (lang === "text") continue;
      if (!byLang.has(lang)) byLang.set(lang, new Map());
      const roots = byLang.get(lang);
      if (!roots.has(root)) roots.set(root, []);
      roots.get(root).push(path);
    }
  }
  let seed = 7;
  const random = () => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff;
  const shuffled = (list) => list.map((x) => [random(), x]).sort((a, b) => a[0] - b[0]).map((x) => x[1]);
  const usable = (path) => {
    const text = readFileSync(path, "utf8");
    return text.length >= 80 && !text.includes("\0") && !text.split("\n").some((line) => line.length > 600);
  };
  const lines = [];
  for (const [lang, roots] of [...byLang].sort()) {
    const files = [...roots.values()].flatMap((paths) => shuffled(paths).filter(usable).slice(0, 45));
    lines.push(...shuffled(files).slice(0, 100).map((path) => `${lang}\t${path}`));
  }
  return lines.join("\n") + "\n";
}

/**
 * One shard of the corpus through Shiki: `[start, end, colours]` runs per file,
 * `colours` an index into that shard's list of a colour per theme. Each file is
 * tokenised once for its scopes; the themes are then matched against those.
 */
async function paint({ work, shard }) {
  const core = createRequire(real(join(dirname(near.resolve("shiki")), "..", "package.json")));
  const textmate = createRequire(core.resolve("@shikijs/core"));
  const { Theme } = await load(textmate, "@shikijs/vscode-textmate");
  const highlighter = await shiki();
  const themes = THEMES.map((name) => {
    const theme = highlighter.getTheme(name);
    const made = Theme.createFromRawTheme(theme);
    return { made, map: made.getColorMap(), fg: theme.fg.toLowerCase() };
  });
  const seen = new Map();
  const list = [];
  const ids = new Map();
  const coloursOf = (scopes) => {
    const key = scopes.join(" ");
    if (seen.has(key)) return seen.get(key);
    const colours = themes.map(({ made, map, fg }) => {
      let color = 0;
      let font = 0;
      let stack = null;
      for (const scopeName of scopes) {
        stack = { parent: stack, scopeName };
        const match = made.match(stack);
        if (match?.foregroundId) color = match.foregroundId;
        if (match && match.fontStyle !== -1) font = match.fontStyle;
      }
      const ink = (color ? map[color] : fg).toLowerCase();
      return (ink === fg ? "" : ink) + (font > 0 ? `/${font}` : "");
    });
    const text = colours.join(" ");
    if (!ids.has(text)) ids.set(text, list.push(text) - 1);
    seen.set(key, ids.get(text));
    return ids.get(text);
  };
  const out = createWriteStream(join(work, `shiki-${shard}.jsonl`));
  const missing = new Set();
  const rows = readFileSync(join(work, "corpus.tsv"), "utf8").trim().split("\n");
  for (let i = shard; i < rows.length; i += SHARDS) {
    const [lang, path] = rows[i].split("\t");
    if (missing.has(lang)) continue;
    try {
      await highlighter.loadLanguage(lang);
    } catch {
      missing.add(lang);
      continue;
    }
    const lines = highlighter.codeToTokensBase(readFileSync(path, "utf8"), {
      lang,
      theme: "github-dark",
      includeExplanation: "scopeName",
      tokenizeMaxLineLength: 1000,
      tokenizeTimeLimit: 1000,
    });
    const runs = [];
    for (const token of lines.flat()) {
      let at = token.offset;
      for (const part of token.explanation ?? [{ content: token.content, scopes: [] }]) {
        const id = coloursOf(part.scopes.map((scope) => scope.scopeName));
        runs.push(at, (at += part.content.length), id);
      }
    }
    out.write(JSON.stringify({ path, lang, runs }) + "\n");
  }
  await new Promise((done) => out.end(done));
  writeFileSync(join(work, `sigs-${shard}.json`), JSON.stringify(list));
}

const WORD = /[\p{L}\p{N}_$]+|[^\p{L}\p{N}_$\s]/gu;
const isWord = (word) => /[\p{L}\p{N}_$]/u.test(word[0]);
const PROSE = /^(string|comment|text|title|emphasis|link|markup)/;
const KEYWORD = /^keyword/;

/** The words and marks of a file, each `[start, end, token, text]`. */
function pieces(text, runs) {
  const out = [];
  const cut = (from, to, token) => {
    for (const m of text.slice(from, to).matchAll(WORD)) {
      out.push([from + m.index, from + m.index + m[0].length, token, m[0]]);
    }
  };
  let at = 0;
  for (const [from, to, token] of runs) {
    if (from > at) cut(at, from, "");
    cut(from, to, token);
    at = to;
  }
  if (at < text.length) cut(at, text.length, "");
  return out;
}

// Keep this and `Rules::pick` in `src/highlight.rs` the same, order included: a
// tie goes to the earlier shape.
function shapes(list, i) {
  const [, , token, text] = list[i];
  const flat = PROSE.test(token);
  const beside = (j) => {
    const p = list[j];
    if (!p) return "^";
    // Inside prose only what is not that prose says anything, bar the braces of
    // an interpolation.
    if (flat && p[2] === token && !/^[{}]$/.test(p[3])) return ".";
    if (!isWord(p[3]) || KEYWORD.test(p[2])) return p[3];
    return p[2] || "w";
  };
  const [before, after] = [beside(i - 1), beside(i + 1)];
  const out = [["*"]];
  const said = !(flat && isWord(text));
  if (said) out.push(["=", text]);
  out.push([">", after], ["<", before], ["~", before, after]);
  out.push(["}", after, beside(i + 2)], ["{", before, beside(i - 2)]);
  if (said) out.push(["+", text, after], ["-", text, before]);
  return out;
}

const LEAST = 8;
const WORTH = 3;
const MARGIN = 4;
const inTest = (path) => {
  let hash = 0;
  for (const c of path) hash = (hash * 31 + c.charCodeAt(0)) | 0;
  return (hash >>> 0) % 4 === 0;
};

/** The rules that tell `files` apart, by `lang|token|shape words`. */
function fit(files) {
  const counts = new Map();
  const count = (key, colours, path) => {
    let c = counts.get(key);
    if (!c) counts.set(key, (c = { all: 0, by: new Map(), files: new Set() }));
    c.all++;
    c.by.set(colours, (c.by.get(colours) ?? 0) + 1);
    if (c.files.size < 3) c.files.add(path);
  };
  for (const f of files) {
    f.keys = f.list.map((p, i) => shapes(f.list, i).map((s) => `${p[2]}|${s.join("\t")}`));
    f.keys.forEach((keys, i) => {
      for (const key of keys) count(`${f.lang}|${key}`, f.truth[i], f.path);
      count(`*|${keys[0]}`, f.truth[i], f.path);
    });
  }
  const rules = new Map();
  for (const [key, c] of counts) {
    const plain = key.endsWith("|*");
    if (!plain && (c.all < LEAST || c.files.size < 3)) continue;
    const [colours, n] = [...c.by].reduce((a, b) => (b[1] > a[1] ? b : a));
    rules.set(key, { colours, score: Math.round((1000 * n) / (c.all + 1.5)), shape: key.split("|", 3)[2][0] });
  }
  // A rule earns its place by the pieces it gets right that the next best would
  // not. One shape at a time, the longest first: two rules saying the same thing
  // are each no loss while the other stands.
  const found = files.map((f) => f.keys.map((keys) => candidates(rules, f.lang, keys)));
  for (const shape of ["+", "-", "}", "{", "~", "<", ">", "="]) {
    const worth = new Map();
    files.forEach((f, n) => {
      found[n].forEach((list, i) => {
        const best = choose(list);
        if (best?.shape !== shape) return;
        const right = (rule) => (rule?.colours === f.truth[i] ? 1 : 0);
        worth.set(best, (worth.get(best) ?? 0) + right(best) - right(choose(list, best)));
      });
    });
    for (const [key, rule] of rules) {
      if (rule.shape !== shape || (worth.get(rule) ?? 0) >= WORTH) continue;
      rule.dead = true;
      rules.delete(key);
    }
  }
  return rules;
}

/** The rules for one piece, plainest first; any language's only where its own has none. */
function candidates(rules, lang, keys) {
  const own = keys.map((key) => rules.get(`${lang}|${key}`)).filter(Boolean);
  const any = rules.get(`*|${keys[0]}`);
  return own.length || !any ? own : [any];
}

function choose(list, but) {
  let best = null;
  for (const rule of list) {
    if (!rule.dead && rule !== but && (!best || rule.score > best.score + MARGIN)) best = rule;
  }
  return best;
}

/** Prints the share of characters painted as Shiki paints them. */
function measure(rules, files, lists) {
  const langs = new Map();
  for (const f of files) {
    const r = langs.get(f.lang) ?? langs.set(f.lang, { all: 0, same: 0 }).get(f.lang);
    f.list.forEach((p, i) => {
      if (f.truth[i] < 0) return;
      const keys = shapes(f.list, i).map((s) => `${p[2]}|${s.join("\t")}`);
      const rule = choose(candidates(rules, f.lang, keys));
      const [ours, theirs] = [lists[rule?.colours ?? 0], lists[f.truth[i]]];
      r.all += p[1] - p[0];
      r.same += (p[1] - p[0]) * (theirs.filter((c, t) => c === ours[t]).length / THEMES.length);
    });
  }
  const share = (r) => ((100 * r.same) / r.all).toFixed(1);
  const rows = [...langs].sort((a, b) => b[1].all - a[1].all);
  console.log(rows.map(([lang, r]) => `${lang} ${share(r)}`).join(", "));
  const total = { all: 0, same: 0 };
  for (const [, r] of rows) (total.all += r.all), (total.same += r.same);
  console.log(`all ${share(total)}%, ${rules.size} rules`);
}

/** The table as text: themes, then the colour lists, then rules by language and token. */
function write(rules, lists, highlighter) {
  const out = [];
  for (const name of THEMES) {
    const { fg, bg, colors = {} } = highlighter.getTheme(name);
    const hue = (git, ansi) => colors[`gitDecoration.${git}ResourceForeground`] ?? colors[`terminal.ansi${ansi}`] ?? "-";
    out.push(["theme", name, bg, fg, hue("added", "Green"), hue("deleted", "Red"), hue("modified", "Blue")].join(" "));
  }
  const inks = new Map([["", "-"]]);
  for (const c of lists.flat()) if (!inks.has(c)) inks.set(c, (inks.size - 1).toString(36));
  out.push(`inks ${[...inks.keys()].slice(1).join(" ")}`);
  const used = new Map();
  for (const { colours } of rules.values()) if (!used.has(colours)) used.set(colours, used.size);
  for (const colours of used.keys()) out.push(`c ${lists[colours].map((c) => inks.get(c)).join(" ")}`);
  let last = [];
  for (const key of [...rules.keys()].sort()) {
    const rule = rules.get(key);
    const [lang, token] = key.split("|", 2);
    const shape = key.slice(lang.length + token.length + 2);
    if (lang !== last[0]) out.push(`lang ${lang}`);
    if (lang !== last[0] || token !== last[1]) out.push(`token ${token}`);
    last = [lang, token];
    out.push(`${shape}\t${used.get(rule.colours).toString(36)} ${rule.score}`);
  }
  return out.join("\n") + "\n";
}

async function main() {
  const [workArg, ...roots] = process.argv.slice(2);
  if (!workArg) throw new Error("usage: colours.mjs <work folder> <folder of source files>…");
  const work = resolve(workArg);
  mkdirSync(work, { recursive: true });
  const at = (name) => join(work, name);
  if (!existsSync(at("corpus.tsv"))) writeFileSync(at("corpus.tsv"), await corpus(roots));
  if (!existsSync(at("sigs-0.json"))) {
    const shard = (n) =>
      new Promise((done, failed) => {
        const worker = new Worker(new URL(import.meta.url), { workerData: { work, shard: n } });
        worker.on("exit", done).on("error", failed);
      });
    await Promise.all(Array.from({ length: SHARDS }, (_, n) => shard(n)));
  }
  if (!existsSync(at("rune.jsonl"))) {
    const run = spawnSync("cargo", ["run", "-q", "--release", "-p", "ui-code", "--example", "tokens"], {
      cwd: HERE,
      input: readFileSync(at("corpus.tsv")),
      maxBuffer: 1 << 30,
    });
    if (run.status !== 0) throw new Error(run.stderr.toString());
    writeFileSync(at("rune.jsonl"), run.stdout);
  }

  const read = (name) => readFileSync(at(name), "utf8");
  const ids = new Map([["", 0]]);
  const lists = [THEMES.map(() => "")];
  const files = new Map();
  for (let n = 0; n < SHARDS; n++) {
    const local = JSON.parse(read(`sigs-${n}.json`)).map((colours) => {
      const key = colours.trim() && colours;
      if (!ids.has(key)) ids.set(key, lists.push(colours.split(" ")) - 1);
      return ids.get(key);
    });
    for (const line of read(`shiki-${n}.jsonl`).trim().split("\n")) {
      const { path, runs } = JSON.parse(line);
      files.set(path, { runs, local });
    }
  }
  const all = [];
  for (const line of read("rune.jsonl").trim().split("\n")) {
    const { path, lang, runs } = JSON.parse(line);
    const painted = files.get(path);
    if (!painted) continue;
    const text = readFileSync(path, "utf8");
    const colours = new Int32Array(text.length).fill(-1);
    for (let i = 0; i < painted.runs.length; i += 3) {
      colours.fill(painted.local[painted.runs[i + 2]], painted.runs[i], painted.runs[i + 1]);
    }
    const list = pieces(text, runs);
    all.push({ path, lang, list, truth: list.map((p) => colours[p[0]]) });
  }

  measure(fit(all.filter((f) => !inTest(f.path))), all.filter((f) => inTest(f.path)), lists);
  const rules = fit(all);
  writeFileSync(join(HERE, "../src/colours.txt"), write(rules, lists, await shiki()));
  console.log(`${rules.size} rules written`);
}

if (isMainThread) await main();
else await paint(workerData);
