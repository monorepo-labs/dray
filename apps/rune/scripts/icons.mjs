// Writes crates/icons/src/generated.rs: every lucide and heroicon the React app
// imports, and Dray's own SVG components rendered as React draws them. And
// crates/icons/src/files/: the file glyphs, and which name gets which.
//   node scripts/icons.mjs     (after `pnpm install` at the repo root)
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const desktop = join(here, "../../desktop");
const src = join(desktop, "src");
const require = createRequire(join(desktop, "package.json"));
const { createServer } = await import(pathToFileURL(require.resolve("vite")));

const sources = readdirSync(src, { recursive: true })
  .filter((f) => /\.tsx?$/.test(f) && !/\.test\.|(^|\/)demo\//.test(f))
  .map((f) => join(src, f));

/** Names imported from `from`, minus types. */
function imported(from) {
  const names = new Set();
  const re = new RegExp(`import \\{([^}]*)\\} from "${from}"`, "g");
  for (const f of sources)
    for (const [, list] of readFileSync(f, "utf8").matchAll(re))
      for (const raw of list.split(",")) {
        const name = raw.trim().replace(/^type .*/, "").split(" as ")[0].trim();
        if (name && !/^(LucideIcon|LucideProps)$/.test(name)) names.add(name);
      }
  return [...names].sort();
}

const own = readdirSync(join(src, "components/icons")).map((f) => `components/icons/${f}`);
own.push(
  "components/DrayIcons.tsx",
  "components/GitHubIcon.tsx",
  "components/GitLabIcon.tsx",
  "components/LinearIcon.tsx",
  "components/SandboxIcon.tsx",
  "components/settings/ServerIcons.tsx",
);

const server = await createServer({ root: desktop, configFile: join(desktop, "vite.config.ts"), server: { middlewareMode: true }, appType: "custom", logLevel: "error" });
const { renderToStaticMarkup } = require("react-dom/server");
const { createElement } = require("react");

const out = new Map();
const skipped = [];

/** One `<svg>` as Rune wants it, or null for markup that is not one. */
function clean(svg) {
  const flipped = /^<svg[^>]*class="[^"]*-scale-x-100/.test(svg);
  svg = svg
    // A brand colour set by class: the one class that is part of the drawing.
    .replace(/class="[^"]*text-\[(#[0-9a-f]{6})\][^"]*" fill="currentColor"/g, 'fill="$1"')
    .replace(/ (class|style|aria-[a-z]+|data-[a-z-]+|focusable|role)="[^"]*"/g, "")
    .replace(/ xmlns="[^"]*"/, "")
    // Rune reads an icon as more than one flat shape, masks and all, by its hex colours.
    .replace(/(fill|stroke)="white"/g, '$1="#fff"')
    .replace(/(fill|stroke)="black"/g, '$1="#000"');
  if (flipped) svg = svg.replace(/^(<svg[^>]*>)([^]*)(<\/svg>)$/, '$1<g transform="translate(24 0) scale(-1 1)">$2</g>$3');
  return svg;
}

const add = (set, name, Component, props = {}) => {
  let svg;
  try {
    svg = renderToStaticMarkup(createElement(Component, props));
  } catch {
    return skipped.push(`${set}::${name}`);
  }
  // Only a component that is one SVG; a control or a picker is a part's own work.
  svg = /^(?:<span[^>]*>)?(<svg[^]*<\/svg>)(?:<\/span>)?$/.exec(svg)?.[1];
  if (!svg || svg.indexOf("<svg", 1) >= 0 || svg.includes("<text")) return skipped.push(`${set}::${name}`);
  svg = clean(svg);
  const id = name.replace(/Icon$/, "").replace(/([a-z0-9])([A-Z])/g, "$1_$2").replace(/([A-Z])([A-Z][a-z])/g, "$1_$2").toUpperCase();
  const mod = out.get(set) ?? out.set(set, new Map()).get(set);
  const put = (id, svg) => mod.set(id, `pub static ${id}: Icon = Icon::svg("${set}-${id.toLowerCase().replaceAll("_", "-")}", r##"${svg}"##);`);
  // Lines drawn in the card's colour over the shape: a layer of its own, since an icon is told one colour.
  const cut = /<(\w+)(?: [^>]*)?var\(--card\)[^>]*><\/\1>/g;
  if (cut.test(svg)) {
    const [, open, body] = /^(<svg[^>]*>)([^]*)<\/svg>$/.exec(svg);
    put(`${id}_CUT`, `${open}${body.match(cut).join("").replaceAll("var(--card)", "currentColor")}</svg>`);
    svg = svg.replace(cut, "");
  }
  put(id, svg);
};

const lucide = await import(pathToFileURL(require.resolve("lucide-react")));
for (const n of imported("lucide-react")) add("lucide", n, lucide[n]);
// `fill-current`, which an outline can't be given once drawn.
add("lucide", "FolderFilled", lucide.Folder, { fill: "currentColor" });
const hero = require("@heroicons/react/16/solid");
for (const n of imported("@heroicons/react/16/solid")) add("hero", n, hero[n]);
for (const f of own) {
  const mod = await server.ssrLoadModule(`/src/${f}`);
  for (const [n, C] of Object.entries(mod)) {
    const name = n === "default" ? f.split("/").pop().replace(/\.tsx$/, "") : n;
    if (typeof C === "function" && /^[A-Z]/.test(name)) add("dray", name, C);
  }
}

const agent = await server.ssrLoadModule("/src/components/AgentIcon.tsx");
for (const [name, harness] of Object.entries({
  Claude: "claude_code", OpenAi: "codex", Pi: "pi", Omp: "omp", Fx: "fx", Grok: "grok", OpenCode: "opencode", Antigravity: "antigravity",
})) add("logo", name, agent.default, { harness });
for (const harness of ["omp", "antigravity"]) add("logo", `${harness}Brand`, agent.default, { harness, brand: true });
add("logo", "Vercel", agent.ProviderIcon, { provider: "vercel" });

const sandbox = await server.ssrLoadModule("/src/components/SandboxIcon.tsx");
add("dray", "Brackets", sandbox.default, { provider: "e2b" });

add("dray", "Subtasks", (await server.ssrLoadModule("/src/components/SubtaskIcons.tsx")).SubtaskSpinner);
await server.close();

let rs = "// Generated by scripts/icons.mjs from the React app's own imports. Do not edit.\n\n";
let total = 0;
for (const [set, icons] of out) {
  rs += `pub mod ${set} {\n    use rune::Icon;\n\n`;
  for (const [, line] of [...icons].sort(([a], [b]) => (a < b ? -1 : 1))) rs += `    ${line}\n`;
  rs += "}\n\n";
  total += icons.size;
}
rs += "/// Every one of them, for a test or a board to walk.\npub static ALL: &[&rune::Icon] = &[\n";
for (const [set, icons] of out) for (const id of [...icons.keys()].sort()) rs += `    &${set}::${id},\n`;
writeFileSync(join(here, "../crates/icons/src/generated.rs"), rs + "];\n");
console.log(`${total} icons. Not one plain SVG, so left for a part to draw: ${skipped.join(", ") || "none"}`);

// The file glyphs, only those `lib/fileIcon.ts` can answer with. The package
// keeps its map to itself, so it is read out of the bundle.
const material = join(desktop, "node_modules/vscode-material-icons");
const bundle = readFileSync(join(material, "dist/index.js"), "utf8");
const map = new Function(`return ${/var icon_map_default = ({[^]*?\n});/.exec(bundle)[1]}`)();
const rows = [];
for (const [tag, table] of Object.entries({ n: map.fileNames, x: map.fileExtensions, d: map.folderNames }))
  for (const [key, icon] of Object.entries(table)) rows.push(`${tag}${key}\t${icon}`);
const used = [...new Set([...rows.map((r) => r.split("\t")[1]), "file", "folder", "html", "typescript", "javascript"])];
const byteOrder = (a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b));
const glyphs = used.map((name) => {
  let svg = readFileSync(join(material, "generated/icons", `${name}.svg`), "utf8")
    .replace(/<\?[^]*?\?>|<!--[^]*?-->|<!DOCTYPE[^>]*>|<title>[^]*?<\/title>|<sodipodi:[^]*?<\/sodipodi:[^>]*>|<sodipodi:[^>]*\/>/g, "")
    .replace(/ (xmlns|xmlns:(?!xlink)\w+|sodipodi:\w+|inkscape:[\w-]+|class|aria-label|role|data-name|version|encoding)="[^"]*"/g, "")
    .replace(/\s+/g, " ")
    .replace(/> </g, "><")
    .trim();
  // One is a drawing inside a frame of the same size with no `viewBox`, which has nothing to scale by.
  if (!/^<svg[^>]*viewBox/.test(svg)) svg = /<svg[^>]*viewBox[^]*?<\/svg>/.exec(svg)[0];
  // Black is what SVG fills with anyway; saying so is what has Rune draw it in colour.
  if (!/fill="#/.test(svg)) svg = svg.replace("<svg", '<svg fill="#000"');
  return `${name}\t${svg}`;
});
const files = join(here, "../crates/icons/src/files");
mkdirSync(files, { recursive: true });
writeFileSync(join(files, "names.txt"), rows.sort(byteOrder).join("\n") + "\n");
writeFileSync(join(files, "glyphs.txt"), glyphs.sort(byteOrder).join("\n") + "\n");
console.log(`${glyphs.length} file glyphs for ${rows.length} names`);

// What the package says of names that are easy to get wrong, for the port's test.
const { getIconForFilePath, getIconForDirectoryPath } = await import(pathToFileURL(join(material, "dist/index.js")));
const paths = `src/App.tsx a.ts b.js c.d.ts x.test.ts y.spec.tsx index.html deep/page.xhtml.html README.md readme.md ReadMe.MD Cargo.toml
Cargo.lock package.json PACKAGE.JSON pnpm-lock.yaml tsconfig.json tsconfig.build.json vite.config.ts vite.config.custom.ts Dockerfile
dockerfile.dev Makefile .gitignore .env .env.local .env.production.local LICENSE main.rs lib.py go.mod Main.java a.swift b.kt c.vue d.svelte
e.css f.scss g.sql h.sh i.yml j.lock k.PNG l.png m.svg n.pdf o.zip p.mp4 q.ttf r.wasm noextension trailing. .hidden a.b.c.unknown
weird.module.css x.stories.tsx CLAUDE.md AGENTS.md CHANGELOG.md constructor toString __proto__ a.constructor x.valueOf valueof back\\slash.ts
src/ ünï.TS file.TS`.split(/\s+/);
const dirs = `src dist node_modules .git .github components Components SRC tests __tests__ docs public assets lib apps/desktop/src
unknown-folder constructor hasOwnProperty .vscode target scripts images`.split(/\s+/);
const answer = (kind, path, icon) => `${kind}\t${path}\t${typeof icon === "string" ? icon : "-"}`;
const fixtures = join(here, "../crates/icons/fixtures");
mkdirSync(fixtures, { recursive: true });
writeFileSync(
  join(fixtures, "file-icons.txt"),
  [...paths.map((p) => answer("f", p, getIconForFilePath(p))), ...dirs.map((d) => answer("d", d, getIconForDirectoryPath(d)))].join("\n") + "\n",
);
