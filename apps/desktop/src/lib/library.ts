import type { Library } from "@/types/events";

/// What a row draws its icon for. `file` is anything else, drawn with the
/// Files view's own icon for its type.
export type LibraryKind = "doc" | "text" | "image" | "video" | "link" | "file";

/// What the filters split by. Text files go with docs: to a reader both are
/// something to read.
export type LibraryGroup = "docs" | "links" | "images" | "videos" | "files";
export type LibraryFilter = "all" | LibraryGroup;

export const LIBRARY_GROUPS: { id: LibraryGroup; label: string }[] = [
  { id: "docs", label: "Docs" },
  { id: "links", label: "Links" },
  { id: "images", label: "Images" },
  { id: "videos", label: "Videos" },
  { id: "files", label: "Files" },
];

export type LibraryEntry = {
  /// `doc:<rel>` or `item:<id>`, which is also what a pin names.
  key: string;
  kind: LibraryKind;
  name: string;
  /// The second line: a doc's folder under `docs/`, a link's address, a
  /// filed file's folder. `null` for a doc at the top of `docs/`.
  where: string | null;
  at: string;
  pinned: boolean;
  /// The URL for a link, the absolute path for anything else.
  target: string;
  /// Filed with `dray bot library add`, so it can be taken out again. A file
  /// in `docs/` is the bot's to delete.
  filed: boolean;
};

const DOC = /\.(md|markdown|mdx|pdf|docx?|rtf|odt|pages)$/i;
const TEXT = /\.(txt|log|csv|tsv)$/i;
const IMAGE = /\.(png|jpe?g|gif|webp|svg|avif|heic|bmp|ico)$/i;
const VIDEO = /\.(mp4|mov|webm|mkv|m4v|avi|m4a)$/i;

export function kindOfPath(path: string): LibraryKind {
  if (DOC.test(path)) return "doc";
  if (TEXT.test(path)) return "text";
  if (IMAGE.test(path)) return "image";
  if (VIDEO.test(path)) return "video";
  return "file";
}

export function isMarkdown(path: string): boolean {
  return /\.(md|markdown|mdx)$/i.test(path);
}

export function groupOf(kind: LibraryKind): LibraryGroup {
  switch (kind) {
    case "doc":
    case "text":
      return "docs";
    case "link":
      return "links";
    case "image":
      return "images";
    case "video":
      return "videos";
    default:
      return "files";
  }
}

/// A link's host and path, without the scheme or a lone trailing slash.
export function linkLabel(url: string): string {
  return url.replace(/^https?:\/\//i, "").replace(/(?<=[^/])\/$/, "");
}

function split(path: string): { dir: string; file: string } {
  const at = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return { dir: at > 0 ? path.slice(0, at) : "", file: path.slice(at + 1) };
}

/// The extension goes, as Attachments drops it: the icon already says it.
function bare(file: string): string {
  return file.replace(/(.)\.[^.]+$/, "$1");
}

/// Every doc and filed item as one list: pinned first in the order they were
/// pinned, then the rest newest first.
export function libraryEntries(library: Library): LibraryEntry[] {
  const pinned = new Set(library.pinned);
  const entries: LibraryEntry[] = [
    ...library.docs.map((doc): LibraryEntry => {
      const parts = doc.rel.split("/");
      const key = `doc:${doc.rel}`;
      return {
        key,
        kind: kindOfPath(doc.rel),
        name: doc.title || bare(parts[parts.length - 1]),
        where: parts.length > 1 ? parts.slice(0, -1).join("/") : null,
        at: doc.modified,
        pinned: pinned.has(key),
        target: doc.path,
        filed: false,
      };
    }),
    ...library.items.map((item): LibraryEntry => {
      const key = `item:${item.id}`;
      const link = item.kind === "link";
      const { dir, file } = split(item.target);
      return {
        key,
        kind: link ? "link" : kindOfPath(item.target),
        name: item.title || (link ? linkLabel(item.target) : bare(file)),
        where: link ? linkLabel(item.target) : dir || null,
        at: item.added,
        pinned: pinned.has(key),
        target: item.target,
        filed: true,
      };
    }),
  ];
  const pinOrder = new Map(library.pinned.map((k, i) => [k, i]));
  const top = entries.filter((e) => e.pinned).sort((a, b) => pinOrder.get(a.key)! - pinOrder.get(b.key)!);
  const rest = entries.filter((e) => !e.pinned).sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  return [...top, ...rest];
}

/// The groups `entries` holds, in the filter row's order.
export function groupsIn(entries: LibraryEntry[]): LibraryGroup[] {
  const present = new Set(entries.map((e) => groupOf(e.kind)));
  return LIBRARY_GROUPS.map((g) => g.id).filter((g) => present.has(g));
}

/// `entries` under a filter and a search, every word of which must appear in
/// the name or the second line.
export function narrow(entries: LibraryEntry[], filter: LibraryFilter, query: string): LibraryEntry[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return entries.filter((e) => {
    if (filter !== "all" && groupOf(e.kind) !== filter) return false;
    const hay = `${e.name} ${e.where ?? ""}`.toLowerCase();
    return words.every((w) => hay.includes(w));
  });
}
