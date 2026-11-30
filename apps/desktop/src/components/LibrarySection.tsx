import { useEffect, useState } from "react";
import { DocumentIcon, DocumentTextIcon, FilmIcon, PhotoIcon } from "@heroicons/react/16/solid";
import { ArrowLeft, Copy, Pin, PinOff, Plus, RotateCw, Search, Trash2 } from "lucide-react";

import FileIcon from "@/components/FileIcon";
import MarkdownDoc from "@/components/MarkdownDoc";
import GlobeFilledIcon from "@/components/icons/GlobeFilledIcon";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from "@/components/ui/context-menu";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { openInFiles } from "@/hooks/useOpenFiles";
import { relativeTime } from "@/lib/format";
import {
  groupsIn,
  isMarkdown,
  LIBRARY_GROUPS,
  libraryEntries,
  narrow,
  type LibraryEntry,
  type LibraryFilter,
} from "@/lib/library";
import { openLink } from "@/lib/openLink";
import { invoke, qualify, serverOfSession } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { Library } from "@/types/events";

/// Past this many items the section grows a search and filters, and shows
/// this many at a time behind Load more.
const PAGE = 10;

export type LibraryProps = {
  library: Library;
  /// The bot's chat: a file opens in its Files view, on its server.
  sessionId: string;
  error: string | null;
  onPin: (key: string, pinned: boolean) => Promise<boolean>;
  onRemove: (id: string) => Promise<boolean>;
  /// A markdown doc opens over the More tab, in [LibraryDoc].
  onOpenDoc: (entry: LibraryEntry) => void;
};

/// A bot's Library (#1741), a section of the More tab: every file in its
/// `docs/` folder and whatever it filed with `dray bot library add`, pinned
/// ones on top. Drawn only with something in it, as every More section is.
export default function LibrarySection({ library, sessionId, error, onPin, onRemove, onOpenDoc }: LibraryProps) {
  const [picked, setFilter] = useState<LibraryFilter>("all");
  const [query, setQuery] = useState("");
  const [shownBy, setShownBy] = useState<Record<string, number>>({});
  const shown = shownBy[sessionId] ?? PAGE;

  const entries = libraryEntries(library);
  // Search and filters only once there is more than a glance's worth.
  const big = entries.length > PAGE;
  const groups = groupsIn(entries);
  const filterable = big && groups.length > 1;
  const filter = filterable && (picked === "all" || groups.includes(picked)) ? picked : "all";
  const found = big ? narrow(entries, filter, query) : entries;
  const visible = found.slice(0, shown);
  const hasMore = found.length > visible.length;
  const server = serverOfSession(sessionId);

  const open = (entry: LibraryEntry, e: { metaKey: boolean; ctrlKey: boolean }) => {
    if (entry.kind === "link") return openLink(entry.target, e);
    // ⌘-click takes a markdown doc to the Files view, as it takes a link out of the app.
    if (isMarkdown(entry.target) && !(e.metaKey || e.ctrlKey)) return onOpenDoc(entry);
    openInFiles(sessionId, qualify(entry.target, server));
  };

  return (
    <div className="flex shrink-0 flex-col">
      {/* The heading `RunHeading` draws over Background tasks and Subagents,
          with the filters at its far end, as Attachments has them. */}
      <div className="flex items-center px-3 pt-4 pb-2 text-ui text-muted-foreground">
        <span className="flex items-center gap-1.5">
          Library
          {entries.length > 1 && <span className="tabular-nums">{entries.length}</span>}
        </span>
        {filterable && (
          <div role="group" aria-label="Show" className="ml-auto flex gap-2.5">
            {[{ id: "all" as const, label: "All" }, ...LIBRARY_GROUPS.filter((g) => groups.includes(g.id))].map(
              ({ id, label }) => (
                <button
                  key={id}
                  type="button"
                  aria-pressed={filter === id}
                  onClick={() => setFilter(id)}
                  className={cn("transition-colors", filter === id ? "text-foreground" : "hover:text-foreground")}
                >
                  {label}
                </button>
              ),
            )}
          </div>
        )}
      </div>

      {big && (
        <div className="px-3 pb-2">
          <label className="flex h-7 items-center gap-1.5 rounded-lg border border-input px-2 text-ui focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/50 dark:bg-input/30">
            <Search className="size-3.5 shrink-0 text-muted-foreground" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === "Escape" && query && (e.stopPropagation(), setQuery(""))}
              placeholder="Search"
              aria-label="Search the library"
              className="min-w-0 flex-1 bg-transparent outline-none placeholder:text-muted-foreground"
            />
          </label>
        </div>
      )}

      {error && <p className="px-3 pb-2 text-ui text-destructive/80">{error}</p>}

      <div className="flex flex-col gap-0.5 px-2 pb-2">
        {visible.length === 0 && <p className="px-1.5 py-1 text-ui text-muted-foreground">Nothing matches.</p>}
        {visible.map((entry) => (
          <LibraryRow
            key={entry.key}
            entry={entry}
            onOpen={(e) => open(entry, e)}
            onPin={() => void onPin(entry.key, !entry.pinned)}
            onRemove={entry.filed ? () => void onRemove(entry.key.slice("item:".length)) : undefined}
          />
        ))}
        {hasMore && (
          <button
            type="button"
            onClick={() => setShownBy((prev) => ({ ...prev, [sessionId]: shown + PAGE }))}
            className="flex cursor-default items-center gap-2.5 rounded-[10px] p-1 text-left text-ui text-muted-foreground transition-colors hover:bg-sidebar-accent/50 hover:text-foreground"
          >
            <span className={TILE}>
              <Plus className="size-4" />
            </span>
            Load more
          </button>
        )}
      </div>
    </div>
  );
}

/// The icon's tile, Attachments' own: a hairline ring in light, a filled card
/// in dark. Its 6px corner plus the row's 4px inset is the row's 10px, so the
/// two curves run parallel.
const TILE =
  "flex size-8 shrink-0 items-center justify-center rounded-[6px] text-muted-foreground ring-[0.5px] ring-border dark:bg-card";

function KindIcon({ entry }: { entry: LibraryEntry }) {
  switch (entry.kind) {
    case "link":
      return <GlobeFilledIcon className="size-4" />;
    case "doc":
      return <DocumentTextIcon className="size-4" />;
    case "text":
      return <DocumentIcon className="size-4" />;
    case "image":
      return <PhotoIcon className="size-4" />;
    case "video":
      return <FilmIcon className="size-4" />;
    default:
      return <FileIcon path={entry.target} />;
  }
}

function LibraryRow({
  entry,
  onOpen,
  onPin,
  onRemove,
}: {
  entry: LibraryEntry;
  onOpen: (e: { metaKey: boolean; ctrlKey: boolean }) => void;
  onPin: () => void;
  onRemove?: () => void;
}) {
  const link = entry.kind === "link";
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <div
          role="button"
          tabIndex={0}
          aria-label={`Open ${entry.name}`}
          onClick={(e) => onOpen(e)}
          onKeyDown={(e) => {
            if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
              e.preventDefault();
              onOpen(e);
            }
          }}
          className="flex cursor-default items-center gap-2.5 rounded-[10px] p-1 text-left outline-none select-none transition-colors hover:bg-sidebar-accent/50 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <span className={TILE}>
            <KindIcon entry={entry} />
          </span>
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="flex items-center gap-2">
              <span className="min-w-0 flex-1 truncate text-ui text-sidebar-foreground">{entry.name}</span>
              <span className="flex shrink-0 items-center gap-1 text-xs text-muted-foreground tabular-nums">
                {entry.pinned && <Pin aria-label="Pinned" className="size-3 fill-current" />}
                {relativeTime(entry.at)}
              </span>
            </span>
            {entry.where && <span className="truncate text-xs text-muted-foreground">{entry.where}</span>}
          </span>
        </div>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-44">
        <ContextMenuItem className="text-ui" onSelect={onPin}>
          {entry.pinned ? <PinOff /> : <Pin />}
          {entry.pinned ? "Unpin" : "Pin"}
        </ContextMenuItem>
        <ContextMenuItem className="text-ui" onSelect={() => void navigator.clipboard.writeText(entry.target)}>
          <Copy />
          {link ? "Copy link" : "Copy path"}
        </ContextMenuItem>
        {onRemove && (
          <ContextMenuItem variant="destructive" className="text-ui" onSelect={onRemove}>
            <Trash2 />
            Remove
          </ContextMenuItem>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

/// A markdown doc read over the whole More tab, in place of its sections, as
/// a routine opens: Back and the doc's name on top, nothing else. ⌘-click in
/// the list takes it to the Files view instead, which edits.
export function LibraryDoc({
  entry,
  sessionId,
  onBack,
}: {
  entry: LibraryEntry;
  sessionId: string;
  onBack: () => void;
}) {
  const path = qualify(entry.target, serverOfSession(sessionId));
  const [read, setRead] = useState<{ text: string } | { error: string } | null>(null);
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    let live = true;
    invoke<string>("read_doc", { path })
      .then((text) => live && setRead({ text }))
      .catch((e: unknown) => live && setRead({ error: String(e) }));
    return () => {
      live = false;
    };
  }, [path, revision]);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-1 px-2 pt-2.5 pb-1">
        <Button variant="ghost" size="icon-sm" aria-label="Back" onClick={onBack}>
          <ArrowLeft className="size-4" />
        </Button>
        <span className="min-w-0 flex-1 truncate text-ui text-foreground">{entry.name}</span>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label="Reload"
              className="text-muted-foreground"
              onClick={() => setRevision((r) => r + 1)}
            >
              <RotateCw className="size-3.5" />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Reload</TooltipContent>
        </Tooltip>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-3 pt-1 pb-3">
        {read === null ? (
          <Spinner className="size-4 text-muted-foreground" />
        ) : "error" in read ? (
          <p className="text-ui text-destructive/80">{read.error}</p>
        ) : (
          <MarkdownDoc text={read.text} />
        )}
      </div>
    </div>
  );
}
