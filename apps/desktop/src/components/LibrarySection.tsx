import { useState } from "react";
import { Globe, Pin, PinOff, Plus } from "lucide-react";

import FileIcon from "@/components/FileIcon";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from "@/components/ui/context-menu";
import { Input } from "@/components/ui/input";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { openPath } from "@/hooks/useDocs";
import { relativeTime } from "@/lib/format";
import { libraryItems, type LibraryFilter, type LibraryItem } from "@/lib/library";
import { openLink } from "@/lib/openLink";
import { cn } from "@/lib/utils";
import type { Library } from "@/types/events";

/// How many unpinned items the list opens on, and how many each Load more adds.
const LOAD_MORE = 10;

const FILTERS: { id: LibraryFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "docs", label: "Docs" },
  { id: "links", label: "Links" },
];

export type LibraryProps = {
  library: Library | null;
  /// The bot's chat: a doc opens in its Docs tab or Files view, on its server.
  sessionId: string;
  error: string | null;
  onPin: (key: string, pinned: boolean) => Promise<boolean>;
  onAddLink: (url: string, title: string) => Promise<boolean>;
  onRemoveLink: (id: string) => Promise<boolean>;
};

/// A bot's Library (#1741), a section of the More tab: every file in its
/// `docs/` folder and every link filed for it, pinned ones on top. Drawn in
/// every bot chat, empty or not, since its + is where the reader files a link.
export default function LibrarySection({ library, sessionId, error, onPin, onAddLink, onRemoveLink }: LibraryProps) {
  const [picked, setFilter] = useState<LibraryFilter>("all");
  const [shownBy, setShownBy] = useState<Record<string, number>>({});
  const [adding, setAdding] = useState(false);
  const shown = shownBy[sessionId] ?? LOAD_MORE;

  const docs = library?.docs.length ?? 0;
  const links = library?.links.length ?? 0;
  // As Attachments does: filters only where they can split the set.
  const filterable = docs > 0 && links > 0;
  const filter = filterable ? picked : "all";
  const items = library ? libraryItems(library, filter) : [];
  const pinnedCount = items.filter((i) => i.pinned).length;
  const visible = items.slice(0, pinnedCount + shown);
  const hasMore = items.length > visible.length;

  return (
    <div className="flex shrink-0 flex-col">
      <div className="flex items-center gap-2.5 px-3 pt-4 pb-2 text-ui text-muted-foreground">
        <span className="flex items-center gap-1.5">
          Library
          {items.length > 1 && <span className="tabular-nums">{items.length}</span>}
        </span>
        <div className="ml-auto flex items-center gap-2.5">
          {filterable && (
            <div role="group" aria-label="Show" className="flex gap-2.5">
              {FILTERS.map(({ id, label }) => (
                <button
                  key={id}
                  type="button"
                  aria-pressed={filter === id}
                  onClick={() => setFilter(id)}
                  className={cn("transition-colors", filter === id ? "text-foreground" : "hover:text-foreground")}
                >
                  {label}
                </button>
              ))}
            </div>
          )}
          <Tooltip>
            <TooltipTrigger asChild>
              <Button
                variant="ghost"
                size="icon-xs"
                aria-label="Add link"
                aria-expanded={adding}
                onClick={() => setAdding((a) => !a)}
                className="-my-1 text-muted-foreground hover:text-foreground"
              >
                <Plus className="size-3.5" />
              </Button>
            </TooltipTrigger>
            <TooltipContent>Add link</TooltipContent>
          </Tooltip>
        </div>
      </div>

      {error && <p className="px-3 pb-2 text-ui text-destructive/80">{error}</p>}

      {adding && (
        <AddLinkForm
          onCancel={() => setAdding(false)}
          onAdd={async (url, title) => {
            const ok = await onAddLink(url, title);
            if (ok) setAdding(false);
            return ok;
          }}
        />
      )}

      {/* Rows as Attachments draws them: a 24px tile 4px from every edge. */}
      <div className="flex flex-col gap-0.5 px-2 pb-2">
        {library && items.length === 0 && !adding && (
          <p className="px-1.5 py-1 text-ui text-muted-foreground">None yet.</p>
        )}
        {visible.map((item) => (
          <LibraryRow
            key={item.key}
            item={item}
            onOpen={(e) => (item.kind === "doc" ? openPath(sessionId, item.doc.path) : openLink(item.link.url, e))}
            onPin={() => void onPin(item.key, !item.pinned)}
            onRemove={item.kind === "link" ? () => void onRemoveLink(item.link.id) : undefined}
          />
        ))}
        {hasMore && (
          <button
            type="button"
            onClick={() => setShownBy((prev) => ({ ...prev, [sessionId]: shown + LOAD_MORE }))}
            className="flex cursor-default items-center gap-2 rounded-[8px] p-1 text-left text-ui text-muted-foreground transition-colors hover:bg-sidebar-accent/50 hover:text-foreground"
          >
            <span className="flex size-6 shrink-0 items-center justify-center rounded-[4px] ring-[0.5px] ring-border dark:bg-card">
              <Plus className="size-3.5" />
            </span>
            Load more
          </button>
        )}
      </div>
    </div>
  );
}

function LibraryRow({
  item,
  onOpen,
  onPin,
  onRemove,
}: {
  item: LibraryItem;
  onOpen: (e: { metaKey: boolean; ctrlKey: boolean }) => void;
  onPin: () => void;
  onRemove?: () => void;
}) {
  const meta = [item.meta, relativeTime(item.at)].filter(Boolean).join(" · ");
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <div
          role="button"
          tabIndex={0}
          aria-label={`Open ${item.name}`}
          onClick={(e) => onOpen(e)}
          onKeyDown={(e) => {
            if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
              e.preventDefault();
              onOpen(e);
            }
          }}
          className="group flex cursor-default items-center gap-2 rounded-[8px] p-1 text-left outline-none select-none transition-colors hover:bg-sidebar-accent/50 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <span className="flex size-6 shrink-0 items-center justify-center rounded-[4px] ring-[0.5px] ring-border dark:bg-card">
            {item.kind === "doc" ? (
              <FileIcon path={item.doc.rel} className="size-3.5" />
            ) : (
              <Globe className="size-3.5 text-muted-foreground" />
            )}
          </span>
          <span className="min-w-0 flex-1 truncate text-ui text-sidebar-foreground">{item.name}</span>
          <span className="max-w-[45%] shrink-0 truncate text-xs text-muted-foreground tabular-nums">{meta}</span>
          <Tooltip>
            <TooltipTrigger asChild>
              <button
                type="button"
                aria-label={item.pinned ? `Unpin ${item.name}` : `Pin ${item.name}`}
                aria-pressed={item.pinned}
                onClick={(e) => {
                  e.stopPropagation();
                  onPin();
                }}
                className={cn(
                  "flex size-5 shrink-0 items-center justify-center rounded-[4px] text-muted-foreground transition-colors hover:text-foreground focus-visible:opacity-100",
                  item.pinned ? "text-foreground/70" : "opacity-0 group-hover:opacity-100",
                )}
              >
                {/* Pinned shows the pin itself at rest, and offers to take it out on hover. */}
                {item.pinned ? (
                  <>
                    <Pin className="size-3.5 fill-current group-hover:hidden" />
                    <PinOff className="hidden size-3.5 group-hover:block" />
                  </>
                ) : (
                  <Pin className="size-3.5" />
                )}
              </button>
            </TooltipTrigger>
            <TooltipContent>{item.pinned ? "Unpin" : "Pin"}</TooltipContent>
          </Tooltip>
        </div>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-44">
        <ContextMenuItem className="text-ui" onSelect={onPin}>
          {item.pinned ? "Unpin" : "Pin"}
        </ContextMenuItem>
        {item.kind === "link" && (
          <ContextMenuItem className="text-ui" onSelect={() => void navigator.clipboard.writeText(item.link.url)}>
            Copy link
          </ContextMenuItem>
        )}
        {onRemove && (
          <ContextMenuItem className="text-ui text-destructive" onSelect={onRemove}>
            Remove
          </ContextMenuItem>
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

function AddLinkForm({
  onAdd,
  onCancel,
}: {
  onAdd: (url: string, title: string) => Promise<boolean>;
  onCancel: () => void;
}) {
  const [url, setUrl] = useState("");
  const [title, setTitle] = useState("");
  const [saving, setSaving] = useState(false);
  const submit = async () => {
    if (!url.trim() || saving) return;
    setSaving(true);
    await onAdd(url, title);
    setSaving(false);
  };
  return (
    <form
      className="flex flex-col gap-1.5 px-3 pb-2"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          onCancel();
        }
      }}
    >
      <Input
        autoFocus
        value={url}
        onChange={(e) => setUrl(e.target.value)}
        placeholder="Link"
        aria-label="Link"
        className="h-7 text-ui md:text-ui"
      />
      <Input
        value={title}
        onChange={(e) => setTitle(e.target.value)}
        placeholder="Name"
        aria-label="Name"
        className="h-7 text-ui md:text-ui"
      />
      <div className="flex justify-end gap-1.5">
        <Button type="button" variant="ghost" size="xs" onClick={onCancel}>
          Cancel
        </Button>
        <Button type="submit" size="xs" disabled={!url.trim() || saving}>
          Add
        </Button>
      </div>
    </form>
  );
}
