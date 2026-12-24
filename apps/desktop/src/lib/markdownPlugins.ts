import { defaultRehypePlugins, type StreamdownProps } from "streamdown";

import { findAgentPaths, isFilePath, isRelativePath, splitLocator } from "@/lib/filePath";
import { findBareUrls } from "@/lib/highlight";

// `rehype-harden` drops the href of any link it cannot resolve, which is right,
// and then writes " [blocked]" into the prose beside it, which is not: two
// ordinary shapes hit it. Greptile's severity badges are `<a href="#">` around
// an image — harden's hash-only branch compares `new URL("#", base).hash`
// against `"#"` and that is `""`, so a bare fragment falls through to a parse
// that throws — and a bare relative path in agent output (`src/foo.tsx`) starts
// with none of `/`, `./`, `../`, so it is never parsed either. `text-only`
// keeps the link's own content and adds nothing; real http(s) links are
// untouched, and losing the href is the safe direction.
//
// Harden's own function comes back out of Streamdown's default list rather than
// from a direct dependency, which is what pins it to whatever version
// Streamdown itself runs. Passing `rehypePlugins` replaces that list whole, so
// raw and sanitize have to be named here too.
const [hardenPlugin, hardenDefaults] = defaultRehypePlugins.harden as [
  unknown,
  Record<string, unknown>,
];

const HARDEN = [
  hardenPlugin,
  { ...hardenDefaults, linkBlockPolicy: "text-only", imageBlockPolicy: "text-only" },
];

/// The block `rehypeTableCells` puts inside every table cell, and the hook
/// `Markdown` hangs the cell's width cap on. The name is spelled again in
/// `Markdown`'s class list — Tailwind only reads literal class strings, so the
/// two cannot share the constant.
export const TABLE_CELL_CLASS = "dray-table-cell";

/// Wraps each table cell's content in one block, so a width cap has an element
/// it actually works on. A wide table is meant to scroll in its wrapper, not
/// squeeze — but with no cap at all, one long-prose cell runs its whole
/// paragraph out on a single line. The cap cannot sit on the cell: min/max
/// width on a `td` is undefined in auto table layout and WebKit ignores it,
/// where a block child is ordinary block layout, whose `max-width` clamps the
/// column the cell measures out to.
function rehypeTableCells() {
  return (tree: HastNode) => wrapCells(tree);
}

export function wrapCells(node: HastNode) {
  if (node.tagName === "th" || node.tagName === "td") {
    node.children = [
      {
        type: "element",
        tagName: "div",
        properties: { className: [TABLE_CELL_CLASS] },
        children: node.children ?? [],
      },
    ];
    return;
  }
  for (const child of node.children ?? []) {
    if (child.type === "element") wrapCells(child);
  }
}

/// Turns every bare host in prose into a link, by the rule a user message's
/// bubble uses ([findBareUrls]), since GFM autolinks only a scheme or `www.`.
/// Before the path pass, which then leaves the anchor alone, and before
/// harden, which vets its href like any other.
function rehypeBareUrls() {
  return (tree: HastNode) => linkBareUrls(tree);
}

const NOT_LINKABLE = new Set(["pre", "code", "a", "script", "style"]);

export function linkBareUrls(node: HastNode) {
  if (!node.children) return;
  node.children = node.children.flatMap((child): HastNode[] => {
    if (child.type === "element") {
      if (!NOT_LINKABLE.has(child.tagName ?? "")) linkBareUrls(child);
      return [child];
    }
    const value = child.type === "text" ? child.value : undefined;
    const matches = value ? findBareUrls(value) : [];
    if (!value || matches.length === 0) return [child];

    const parts: HastNode[] = [];
    let at = 0;
    for (const { start, end, href } of matches) {
      if (start > at) parts.push({ type: "text", value: value.slice(at, start) });
      parts.push({
        type: "element",
        tagName: "a",
        properties: { href },
        children: [{ type: "text", value: value.slice(start, end) }],
      });
      at = end;
    }
    if (at < value.length) parts.push({ type: "text", value: value.slice(at) });
    return parts;
  });
}

/// Streamdown's own rehype pipeline, with harden told to block a link by
/// unwrapping it rather than by annotating the text around it, and every table
/// cell given the block its width cap rides on. Cell wrapping sits after
/// sanitize, which would otherwise strip the block it adds; harden stays last.
export const REHYPE_PLUGINS = [
  defaultRehypePlugins.raw,
  defaultRehypePlugins.sanitize,
  rehypeTableCells,
  rehypeBareUrls,
  HARDEN,
] as StreamdownProps["rehypePlugins"];

/// The marker `rehypeFilePaths` leaves on a run it picked out, and what tells
/// `Markdown`'s `span` override which spans are its own.
///
/// The path itself rides `title`, not the text, because the two are not always
/// the same thing: a path found in prose is its own label, and a markdown link
/// spelled `[Footer.js](/Users/me/Footer.js)` has a label of its own that has to
/// survive. `title` is what the reader wants on hover either way, so it is
/// carrying a fact rather than being smuggled.
export const FILE_PATH_CLASS = "dray-file-path";

/// Set beside [FILE_PATH_CLASS] on a run that was a markdown link before it was
/// a file link, so it can be drawn as the link its author wrote rather than as
/// a path found in a sentence. Two classes rather than one, because "is ours"
/// and "was written as a link" are two facts and only the first decides whether
/// this opens anything.
export const FILE_LINK_CLASS = "dray-file-path-link";

/// Set beside [FILE_PATH_CLASS] on inline code that is a path and nothing
/// else: it opens, and its text is drawn as written rather than as `@name`.
export const FILE_CODE_CLASS = "dray-file-path-code";

/// Enough of hast to walk it. Typed here rather than pulled from `@types/hast`,
/// which is not a dependency and would be one for four fields.
export type HastNode = {
  type: string;
  tagName?: string;
  value?: string;
  properties?: Record<string, unknown>;
  children?: HastNode[];
};

/// Not prose, so not searched. `pre` covers a fenced block and its `code` with
/// it, since nothing descends into a skipped element — a path inside one is
/// already being drawn by the highlighter, and splitting its text would break
/// the tokens. Inline `code` is a command or a literal the reader copies, so its
/// text stays as written: a path there drawn as `@name` copied as `@name`
/// (#1487). One holding a path and nothing else still opens, through
/// [codePath]. `a` is here too, and checked *after* `anchorToFile`: a link whose
/// href names a file becomes one of ours, and any other link is left whole. A
/// path sitting in a real link's own label therefore stays plain, which it must
/// — that text already belongs to a link, and nesting a second one inside it
/// would fire both on one click.
const NOT_PROSE = new Set(["pre", "code", "a", "script", "style"]);

/// Inline code whose whole text is one path, with that text marked to open.
/// A command holding a path is left alone: the path is not what it says.
function codePath(node: HastNode): HastNode | null {
  if (node.tagName !== "code" || node.children?.length !== 1) return null;
  const value = node.children[0].type === "text" ? node.children[0].value : undefined;
  const matches = value ? findAgentPaths(value) : [];
  if (!value || matches.length !== 1) return null;
  const { start, end, path, line } = matches[0];
  if (start !== 0 || end !== value.length) return null;
  const span = marked(path, node.children, false, line);
  (span.properties!.className as string[]).push(FILE_CODE_CLASS);
  return { ...node, children: [span] };
}

function marked(path: string, children: HastNode[], wasLink = false, line?: number): HastNode {
  return {
    type: "element",
    tagName: "span",
    properties: {
      className: wasLink ? [FILE_PATH_CLASS, FILE_LINK_CLASS] : [FILE_PATH_CLASS],
      title: path,
      // Only where a locator was on, so a span with none carries no attribute.
      ...(line ? { dataLine: String(line) } : {}),
    },
    children,
  };
}

/// The link a markdown anchor is, where its href names a file rather than a
/// page.
///
/// `[Footer.js](/Users/me/app/Footer.js)` is the shape, and it is the one an
/// agent writes most readily. Left alone it stays an anchor, so clicking it
/// raised the external-link confirmation for something that is not a URL and
/// then had nowhere to go. Converting it here means Streamdown never sees a
/// link at all. The anchor's own children carry through, so the label the agent
/// wrote is what stays on screen.
function anchorToFile(node: HastNode): HastNode | null {
  if (node.tagName !== "a") return null;

  const href = node.properties?.href;
  if (typeof href !== "string") return null;

  // `[x](/Users/me/My%20Project/x.ts)` is the one way to write a path holding a
  // space as a markdown link — a bare one there ends the href — so the encoded
  // form is the shape to expect, and it names no file left as it is. Decoding
  // cannot smuggle anything past the two rules below, which still run on the
  // result.
  //
  // The locator comes off first, or `[x](/a/b.ts:12)` links to a file literally
  // named `b.ts:12` and `[x](src/a.ts:12)` is refused outright, the relative
  // rule wanting a filename at the end where `a.ts:12` is not one. Split by
  // hand rather than by the prose scan, which trims sentence punctuation an
  // href is not surrounded by and refuses the run holding a space above.
  const { path, line } = splitLocator(decodePath(href));
  if (!isFilePath(path) && !isRelativePath(path)) return null;

  return marked(path, node.children ?? [], true, line);
}

/// `href` with its escapes resolved, or unchanged where they do not resolve.
/// A malformed escape throws, and a link nobody can decode is still a link.
function decodePath(href: string): string {
  try {
    return decodeURIComponent(href);
  } catch {
    return href;
  }
}

/// Marks every path in the prose so `Markdown` can draw it as a link.
///
/// Runs after sanitize, which would otherwise strip what this adds, and
/// **before** harden, which rewrites or unwraps an href before this could read
/// one. It is a hand-written walk rather than `unist-util-visit` because the
/// walk is twenty lines and the visitor is a dependency, and because splitting
/// one node into several is the case a visitor makes awkward anyway.
function rehypeFilePaths() {
  return (tree: HastNode) => walk(tree);
}

/// Converts the links an author wrote to files, and leaves the prose alone.
///
/// For a document read as a document: a path mentioned in its sentences is the
/// author's text, not a reference to redraw as a mention.
function rehypeFileAnchors() {
  return (tree: HastNode) => markAnchors(tree);
}

export function markAnchors(node: HastNode) {
  const children = node.children;
  if (!children) return;
  for (let i = 0; i < children.length; i += 1) {
    const child = children[i];
    if (child.type !== "element") continue;
    const link = docAnchorToFile(child);
    if (link) children[i] = link;
    else if (!NOT_PROSE.has(child.tagName ?? "")) markAnchors(child);
  }
}

/// The file a document's own link names: any href with no scheme, the way a
/// README links its neighbours. Looser than [anchorToFile] on purpose — in a
/// doc `guide.md`, `../README.md` and `docs/` all mean the file beside it,
/// where prose rules exist to keep an agent's sentences from linking words.
/// A bare relative path gets `./`, so it still reads as a path once marked.
function docAnchorToFile(node: HastNode): HastNode | null {
  if (node.tagName !== "a") return null;
  const href = node.properties?.href;
  if (typeof href !== "string") return null;
  const raw = href.trim().replace(/\?[^#]*/, "");
  if (!raw || URL_SCHEME.test(raw) || raw.startsWith("//") || raw.startsWith("#")) return null;

  // A heading anchor names a place this view cannot scroll to; `#L12` is a line.
  const hash = raw.indexOf("#");
  const bare = hash >= 0 && !/^#L\d+$/.test(raw.slice(hash)) ? raw.slice(0, hash) : raw;
  const { path, line } = splitLocator(decodePath(bare));
  if (!path || path.startsWith("~") || path.startsWith("$")) return null;

  const written = path.startsWith("/") || path.startsWith(".") ? path : `./${path}`;
  return marked(written, node.children ?? [], true, line);
}

export function walk(node: HastNode) {
  const children = node.children;
  if (!children) return;

  // Left null until something actually matches, so a tree with no path in it
  // is walked without being rebuilt.
  let next: HastNode[] | null = null;

  for (let i = 0; i < children.length; i += 1) {
    const child = children[i];

    if (child.type === "element") {
      const link = anchorToFile(child) ?? codePath(child);
      if (link) {
        next ??= children.slice(0, i);
        next.push(link);
        continue;
      }

      if (!NOT_PROSE.has(child.tagName ?? "")) walk(child);
      next?.push(child);
      continue;
    }

    const value = child.type === "text" ? child.value : undefined;
    // Relative paths too, the bubble's own reading. The pass has no working
    // directory to resolve one against, so the span carries it as written and
    // `FilePathSpan` resolves it against the chat's cwd, as a mention is.
    const matches = value ? findAgentPaths(value) : [];
    if (!value || matches.length === 0) {
      next?.push(child);
      continue;
    }

    next ??= children.slice(0, i);

    let at = 0;
    // The label is the match and not `path`: the two differ by the locator,
    // which the link keeps on screen and leaves out of what it opens.
    for (const { start, end, path, line } of matches) {
      if (start > at) next.push({ type: "text", value: value.slice(at, start) });
      next.push(marked(path, [{ type: "text", value: value.slice(start, end) }], false, line));
      at = end;
    }
    if (at < value.length) next.push({ type: "text", value: value.slice(at) });
  }

  if (next) node.children = next;
}

/// The marker `rehypeLocalImages` puts on an image whose source is a file on
/// this machine. The path rides `title` as a file link's does, and the alt text
/// `data-alt`, which is not a child so the path pass never reads it as prose.
export const LOCAL_IMAGE_CLASS = "dray-local-image";

const URL_SCHEME = /^[a-z][a-z0-9+.-]*:/i;

/// The file an image source names, where it names one: an absolute path or a
/// path relative to the session's cwd. `null` for a web URL, a `data:`/`blob:`
/// source, and `~/` or `$HOME/`, which the frontend has no home to resolve
/// against.
export function localImagePath(src: string): string | null {
  const raw = decodePath(src.trim());
  if (!raw || URL_SCHEME.test(raw) || raw.startsWith("//") || raw.startsWith("#")) return null;
  if (raw.startsWith("~") || raw.startsWith("$")) return null;
  return raw;
}

/// Turns an image's `file:///a/b.png` source into `/a/b.png`, before sanitize
/// drops it for its scheme.
function rehypeFileImageUrls() {
  return (tree: HastNode) => unwrapFileUrls(tree);
}

function unwrapFileUrls(node: HastNode) {
  for (const child of node.children ?? []) {
    if (child.type !== "element") continue;
    const src = child.tagName === "img" ? child.properties?.src : undefined;
    if (typeof src === "string" && /^file:\/\/\//i.test(src.trim())) {
      child.properties = { ...child.properties, src: src.trim().slice("file://".length) };
    }
    unwrapFileUrls(child);
  }
}

/// Takes every image naming a local file out of harden's reach.
///
/// Harden reads a source as a URL: `/Users/me/a.png` survives as a path against
/// the page's own origin, where nothing serves it, and a relative one is
/// blocked outright. Swapped for a marked span here, `Markdown` loads
/// the file the way the Files view does.
function rehypeLocalImages() {
  return (tree: HastNode) => markLocalImages(tree);
}

function markLocalImages(node: HastNode) {
  const children = node.children;
  if (!children) return;
  for (let i = 0; i < children.length; i += 1) {
    const child = children[i];
    if (child.type !== "element") continue;
    const src = child.tagName === "img" ? child.properties?.src : undefined;
    const path = typeof src === "string" ? localImagePath(src) : null;
    if (!path) {
      markLocalImages(child);
      continue;
    }
    const alt = child.properties?.alt;
    children[i] = {
      type: "element",
      tagName: "span",
      properties: {
        className: [LOCAL_IMAGE_CLASS],
        title: path,
        ...(typeof alt === "string" && alt ? { dataAlt: alt } : {}),
      },
      children: [],
    };
  }
}

/// The marker `rehypeImageRows` puts on a run of pictures standing on their own,
/// which `Markdown` draws as one side-by-side gallery.
export const IMAGE_ROW_CLASS = "dray-image-row";

function isPicture(node: HastNode): boolean {
  if (node.type !== "element") return false;
  if (node.tagName === "img") return true;
  const classes = node.properties?.className;
  return node.tagName === "span" && Array.isArray(classes) && classes.includes(LOCAL_IMAGE_CLASS);
}

function isGap(node: HastNode): boolean {
  return (node.type === "text" && !node.value?.trim()) || (node.type === "element" && node.tagName === "br");
}

/// A paragraph's pictures where it holds nothing else; `null` otherwise. A
/// picture inside a link is not one — a badge row is links, and the link is
/// what a click there means.
function picturesOf(node: HastNode): HastNode[] | null {
  if (node.type !== "element" || node.tagName !== "p") return null;
  const kept = (node.children ?? []).filter((child) => !isGap(child));
  return kept.length > 0 && kept.every(isPicture) ? kept : null;
}

/// Gathers every run of image-only paragraphs into one marked `div`, so four
/// screenshots on four lines sit side by side instead of each taking a screen.
/// Runs after harden, so an image it blocked is text by then and ends the run.
function rehypeImageRows() {
  return (tree: HastNode) => groupImageRows(tree);
}

function groupImageRows(node: HastNode) {
  const children = node.children;
  if (!children) return;
  const out: HastNode[] = [];
  let row: HastNode | null = null;
  for (const child of children) {
    const pictures = picturesOf(child);
    if (pictures) {
      if (!row) {
        row = { type: "element", tagName: "div", properties: { className: [IMAGE_ROW_CLASS] }, children: [] };
        out.push(row);
      }
      row.children!.push(...pictures);
      continue;
    }
    // The newline between two paragraphs does not end a run.
    if (!(row && isGap(child))) {
      row = null;
      groupImageRows(child);
    }
    out.push(child);
  }
  node.children = out;
}

/// The same pipeline with paths marked, for the one surface where a path names
/// a file on *this* machine.
///
/// A second list rather than a flag, because which surface gets this is the
/// part worth being able to read. An issue description or a PR comment names
/// paths from somebody else's checkout, so linking them there would offer to
/// open files the reader does not have.
export const REHYPE_PLUGINS_WITH_FILE_PATHS = [
  defaultRehypePlugins.raw,
  rehypeFileImageUrls,
  defaultRehypePlugins.sanitize,
  rehypeTableCells,
  rehypeBareUrls,
  rehypeFilePaths,
  rehypeLocalImages,
  HARDEN,
  rehypeImageRows,
] as StreamdownProps["rehypePlugins"];

/// For a markdown file read in the Files view: the links its author wrote to
/// files and its local images resolve, and its prose stays as written.
export const REHYPE_PLUGINS_WITH_FILE_LINKS = [
  defaultRehypePlugins.raw,
  rehypeFileImageUrls,
  defaultRehypePlugins.sanitize,
  rehypeTableCells,
  rehypeBareUrls,
  rehypeFileAnchors,
  rehypeLocalImages,
  HARDEN,
] as StreamdownProps["rehypePlugins"];
