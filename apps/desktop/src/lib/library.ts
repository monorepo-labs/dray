import type { Library, LibraryDoc, LibraryLink } from "@/types/events";

export type LibraryFilter = "all" | "docs" | "links";

export type LibraryItem =
  | { kind: "doc"; key: string; name: string; meta: string | null; at: string; pinned: boolean; doc: LibraryDoc }
  | { kind: "link"; key: string; name: string; meta: string | null; at: string; pinned: boolean; link: LibraryLink };

/// A link's host and path, without the scheme or a lone trailing slash.
export function linkLabel(url: string): string {
  return url.replace(/^https?:\/\//i, "").replace(/(?<=[^/])\/$/, "");
}

function hostOf(url: string): string {
  return linkLabel(url).split(/[/?#]/)[0];
}

function docItem(doc: LibraryDoc, pinned: Set<string>): LibraryItem {
  const parts = doc.rel.split("/");
  const file = parts[parts.length - 1];
  const key = `doc:${doc.rel}`;
  return {
    kind: "doc",
    key,
    // The extension goes, as Attachments drops it: the icon already says it.
    name: doc.title || file.replace(/(.)\.[^.]+$/, "$1"),
    // The category folder the bot sorted it into; nested ones read as a path.
    meta: parts.length > 1 ? parts.slice(0, -1).join("/") : null,
    at: doc.modified,
    pinned: pinned.has(key),
    doc,
  };
}

function linkItem(link: LibraryLink, pinned: Set<string>): LibraryItem {
  const key = `link:${link.id}`;
  return {
    kind: "link",
    key,
    name: link.title || linkLabel(link.url),
    meta: link.title ? hostOf(link.url) : null,
    at: link.added,
    pinned: pinned.has(key),
    link,
  };
}

/// What the section lists under `filter`: pinned items first in the order
/// they were pinned, then the rest newest first.
export function libraryItems(library: Library, filter: LibraryFilter): LibraryItem[] {
  const pinned = new Set(library.pinned);
  const items = [
    ...(filter === "links" ? [] : library.docs.map((d) => docItem(d, pinned))),
    ...(filter === "docs" ? [] : library.links.map((l) => linkItem(l, pinned))),
  ];
  const pinOrder = new Map(library.pinned.map((k, i) => [k, i]));
  const top = items.filter((i) => i.pinned).sort((a, b) => pinOrder.get(a.key)! - pinOrder.get(b.key)!);
  const rest = items.filter((i) => !i.pinned).sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
  return [...top, ...rest];
}
