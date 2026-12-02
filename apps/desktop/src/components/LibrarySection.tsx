import { useEffect, useState } from "react";
import {
  DocumentIcon,
  DocumentTextIcon,
  FilmIcon,
  FunnelIcon,
  MagnifyingGlassIcon,
  PaperClipIcon,
  PhotoIcon,
  Squares2X2Icon,
} from "@heroicons/react/16/solid";
import { ArrowLeft, Copy, Minus, Pin, PinOff, Plus, RotateCcw, RotateCw, Trash2 } from "lucide-react";

import { DocModeToggle, DocSaveButton, DocStaleStrip, DocTextarea } from "@/components/DocEditing";
import FileIcon from "@/components/FileIcon";
import MarkdownDoc from "@/components/MarkdownDoc";
import GlobeFilledIcon from "@/components/icons/GlobeFilledIcon";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from "@/components/ui/context-menu";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { libraryDocKey, syncDoc, useDocs } from "@/hooks/useDocs";
import { openInFiles } from "@/hooks/useOpenFiles";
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

/// Two takes on going back to the first page after Load more, picked in a dev
/// build with the switch under the list; a release build draws the row.
type ResetStyle = "row" | "icon";
const RESET_STYLE_KEY = "dray.dev.libraryReset";
const readResetStyle = (): ResetStyle =>
  import.meta.env.DEV && localStorage.getItem(RESET_STYLE_KEY) === "icon" ? "icon" : "row";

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
  const [searching, setSearching] = useState(false);
  const [shownBy, setShownBy] = useState<Record<string, number>>({});
  const [resetStyle, setResetStyle] = useState<ResetStyle>(readResetStyle);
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
  const expanded = visible.length > PAGE;
  const showLess = () => setShownBy((prev) => ({ ...prev, [sessionId]: PAGE }));
  const server = serverOfSession(sessionId);
  const searchOpen = searching || query !== "";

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
      <div className="flex h-11 items-center gap-0.5 px-3 pt-2 text-ui text-muted-foreground">
        <span className="flex min-w-0 flex-1 items-center gap-1.5">
          Library
          {entries.length > 1 && <span className="tabular-nums">{entries.length}</span>}
          {/* The pick is named beside the count, since the icon alone hides it. */}
          {filter !== "all" && <span className="text-foreground">· {GROUP_LABEL[filter]}</span>}
        </span>
        {expanded && resetStyle === "icon" && (
          <HeaderButton label="Show less" active={false} onClick={showLess}>
            <RotateCcw className="size-3.5" strokeWidth={2.75} />
          </HeaderButton>
        )}
        {big && (
          <HeaderButton
            label="Search"
            active={searchOpen}
            onClick={() => {
              setQuery("");
              setSearching(!searchOpen);
            }}
          >
            <MagnifyingGlassIcon className="size-4" />
          </HeaderButton>
        )}
        {filterable && (
          <DropdownMenu>
            <Tooltip>
              <TooltipTrigger asChild>
                <DropdownMenuTrigger asChild>
                  <Button
                    variant="ghost"
                    size="icon-xs"
                    aria-label="Filter"
                    className={cn("hover:text-foreground", filter !== "all" ? "text-foreground" : "text-muted-foreground")}
                  >
                    <FunnelIcon className="size-4" />
                  </Button>
                </DropdownMenuTrigger>
              </TooltipTrigger>
              <TooltipContent>Filter</TooltipContent>
            </Tooltip>
            {/* Focus left on the trigger after a pick reopens its tooltip and
                draws it lit, as if a filter were still being chosen. */}
            <DropdownMenuContent align="end" className="w-40" onCloseAutoFocus={(e) => e.preventDefault()}>
              <DropdownMenuRadioGroup value={filter} onValueChange={(v) => setFilter(v as LibraryFilter)}>
                {(["all", ...groups] as LibraryFilter[]).map((id) => {
                  const Icon = GROUP_ICON[id];
                  return (
                    <DropdownMenuRadioItem key={id} value={id} className="text-ui">
                      <Icon className="size-4 text-muted-foreground" />
                      {GROUP_LABEL[id]}
                    </DropdownMenuRadioItem>
                  );
                })}
              </DropdownMenuRadioGroup>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>

      {big && searchOpen && (
        <div className="px-3 pb-2">
          <label className="flex h-7 items-center gap-1.5 rounded-lg border border-input px-2 text-ui focus-within:border-ring focus-within:ring-3 focus-within:ring-ring/50 dark:bg-input/30">
            <MagnifyingGlassIcon className="size-3.5 shrink-0 text-muted-foreground" />
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onBlur={() => query === "" && setSearching(false)}
              onKeyDown={(e) => {
                if (e.key !== "Escape") return;
                e.stopPropagation();
                setQuery("");
                setSearching(false);
              }}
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
        {expanded && resetStyle === "row" && (
          <button type="button" onClick={showLess} className={FOOT_ROW}>
            <span className={TILE}>
              <Minus className="size-3.5" />
            </span>
            Show less
          </button>
        )}
        {hasMore && (
          <button
            type="button"
            onClick={() => setShownBy((prev) => ({ ...prev, [sessionId]: shown + PAGE }))}
            className={FOOT_ROW}
          >
            <span className={TILE}>
              <Plus className="size-3.5" />
            </span>
            Load more
          </button>
        )}
      </div>

      {import.meta.env.DEV && big && (
        <div className="flex items-center gap-1 px-3 pb-2 font-mono text-[10px] text-muted-foreground">
          Dev · Show less as
          {(["row", "icon"] as const).map((style) => (
            <button
              key={style}
              type="button"
              onClick={() => {
                localStorage.setItem(RESET_STYLE_KEY, style);
                setResetStyle(style);
              }}
              className={cn("rounded px-1", resetStyle === style ? "bg-muted text-foreground" : "hover:text-foreground")}
            >
              {style}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/// The icon's tile, filled in both modes: light gray in light, the card in
/// dark. Its 4px corner plus the row's 4px inset is the row's 8px, so the two
/// curves run parallel.
const FOOT_ROW =
  "flex cursor-default items-center gap-2 rounded-[8px] p-1 text-left text-ui text-muted-foreground transition-colors hover:bg-sidebar-accent/50 hover:text-foreground";

const TILE =
  "flex size-6 shrink-0 items-center justify-center rounded-[4px] bg-muted text-muted-foreground dark:bg-card";

const GROUP_LABEL: Record<LibraryFilter, string> = {
  all: "All",
  ...Object.fromEntries(LIBRARY_GROUPS.map((g) => [g.id, g.label])),
} as Record<LibraryFilter, string>;

const GROUP_ICON: Record<LibraryFilter, React.ComponentType<{ className?: string }>> = {
  all: Squares2X2Icon,
  docs: DocumentTextIcon,
  links: GlobeFilledIcon,
  images: PhotoIcon,
  videos: FilmIcon,
  files: PaperClipIcon,
};

/// An icon button in the section's heading, with its name in a tooltip.
function HeaderButton({
  label,
  active,
  onClick,
  children,
}: {
  label: string;
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={label}
          aria-pressed={active}
          // Keeps focus where it was: the search box's blur would close it
          // before this click reads it as open and opens it again.
          onMouseDown={(e) => e.preventDefault()}
          onClick={onClick}
          className={cn("hover:text-foreground", active ? "text-foreground" : "text-muted-foreground")}
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

function KindIcon({ entry }: { entry: LibraryEntry }) {
  switch (entry.kind) {
    case "link":
      return <GlobeFilledIcon className="size-3.5" />;
    case "doc":
      return <DocumentTextIcon className="size-3.5" />;
    case "text":
      return <DocumentIcon className="size-3.5" />;
    case "image":
      return <PhotoIcon className="size-3.5" />;
    case "video":
      return <FilmIcon className="size-3.5" />;
    default:
      return <FileIcon path={entry.target} className="size-3.5" />;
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
          className="group flex cursor-default items-center gap-2 rounded-[8px] p-1 text-left outline-none select-none transition-colors hover:bg-sidebar-accent/50 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          <span className={TILE}>
            <KindIcon entry={entry} />
          </span>
          {/* The title keeps its width and the folder or address takes what is
              left, so a hover never cuts the name the row is read by. */}
          <span className="flex min-w-0 flex-1 items-baseline gap-2">
            <span className="max-w-full min-w-0 shrink-0 truncate text-ui text-sidebar-foreground">{entry.name}</span>
            {entry.where && (
              <span className="hidden min-w-0 flex-1 truncate text-xs text-muted-foreground group-hover:block group-focus-visible:block">
                {entry.where}
              </span>
            )}
          </span>
          {entry.pinned && <Pin aria-label="Pinned" className="size-3 shrink-0 fill-current text-muted-foreground" />}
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

/// A markdown doc over the whole More tab, in place of its sections, as a
/// routine opens: Back and the doc's name on top, then Save, Read/Edit and
/// Reload. It lives in the docs store under its own key, so editing follows
/// the Docs panel's rules: a draft survives a re-read, and a file that moved
/// under one raises the stale strip.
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
  const store = libraryDocKey(sessionId);
  const doc = useDocs(store).docs.find((d) => d.path === path);
  const [error, setError] = useState<string | null>(null);
  const [revision, setRevision] = useState(0);

  // Read again whenever the Library sees the file move (`entry.at`), which is
  // what keeps a doc the bot rewrites current without a watcher of its own.
  useEffect(() => {
    let live = true;
    invoke<string>("read_doc", { path })
      .then((text) => {
        if (!live) return;
        syncDoc(store, path, text);
        setError(null);
      })
      .catch((e: unknown) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [store, path, revision, entry.at]);

  const ready = doc?.body.status === "ready" ? doc.body : null;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 items-center gap-1 px-2 pt-2.5 pb-1">
        <Button variant="ghost" size="icon-sm" aria-label="Back" onClick={onBack}>
          <ArrowLeft className="size-4" />
        </Button>
        <span className="min-w-0 flex-1 truncate text-ui text-foreground">{entry.name}</span>
        {doc && <DocSaveButton store={store} doc={doc} />}
        {doc && <DocModeToggle store={store} doc={doc} />}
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
      {doc && <DocStaleStrip store={store} doc={doc} />}
      {error && !ready ? (
        <p className="px-3 pt-1 text-ui text-destructive/80">{error}</p>
      ) : !doc || !ready ? (
        <div className="px-3 pt-1">
          <Spinner className="size-4 text-muted-foreground" />
        </div>
      ) : doc.mode === "view" ? (
        <div className="min-h-0 flex-1 overflow-y-auto px-3 pt-1 pb-[calc(0.75rem+var(--panel-foot,0px))]">
          <MarkdownDoc text={ready.draft} />
        </div>
      ) : (
        <div className="min-h-0 flex-1 pb-(--panel-foot)">
          <DocTextarea store={store} doc={doc} />
        </div>
      )}
    </div>
  );
}
