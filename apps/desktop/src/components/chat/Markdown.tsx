import { qualify } from "@/lib/transport";
import { memo, useMemo, useState } from "react";
import { Streamdown, defaultComponents, type Components, type ThemeInput } from "streamdown";

import FileLink from "@/components/chat/FileLink";
import { BlocksOf, ShownContext, type Shown } from "@/components/chat/LongMarkdown";
import ImageGallery, {
  GalleryPicture,
  MessageMedia,
  useInImageRow,
  useMessageMedia,
} from "@/components/chat/ImageGallery";
import { MarkdownTable } from "@/components/chat/MarkdownTable";
import ProofImage from "@/components/chat/ProofImage";
import ProofVideo from "@/components/chat/ProofVideo";
import { useCodeTheme } from "@/hooks/useCodeTheme";
import { createSharedCodePlugin, streamingCodePlugin } from "@/lib/codePlugin";
import type { CodeThemePair } from "@/lib/codeTheme";
import { pathServer, useChatSession } from "@/hooks/useChatSession";
import { absolutePath, isFilePath, isMediaMention, isRelativePath } from "@/lib/filePath";
import { mediaKind, RECORDING, SCREENSHOT } from "@/lib/mediaPath";
import { basename } from "@/lib/format";
import { SEGMENT_COLOR } from "@/lib/highlight";
import { openLink } from "@/lib/openLink";
import {
  FILE_CODE_CLASS,
  FILE_LINK_CLASS,
  FILE_PATH_CLASS,
  IMAGE_ROW_CLASS,
  LOCAL_IMAGE_CLASS,
  REHYPE_PLUGINS,
  REHYPE_PLUGINS_WITH_FILE_LINKS,
  REHYPE_PLUGINS_WITH_FILE_PATHS,
} from "@/lib/markdownPlugins";
import { cn } from "@/lib/utils";

type MarkdownProps = {
  children: string;
  /// True while deltas are still arriving, so incomplete blocks render as
  /// prose instead of flickering through half-parsed markdown.
  streaming?: boolean;
  /// Element overrides, for a caller whose markdown holds something this
  /// renderer cannot resolve on its own — an issue description, whose images
  /// and files sit behind the tracker's auth and have to be fetched with a key.
  components?: Components;
  /// Draw an absolute path in the prose as something that opens.
  ///
  /// Off by default and on for the assistant's own messages alone. Everywhere
  /// else this renders — an issue description, a PR review comment — the paths
  /// come from somebody else's checkout, so a link there would offer to open a
  /// file the reader has not got.
  ///
  /// `"written"` opens only the file links the author wrote and loads local
  /// images, for a markdown file read on its own machine: its prose is the
  /// author's, so a path in a sentence stays text.
  linkFilePaths?: boolean | "written";
  /// Draw what [ShownContext] holds in place of `children`, which Streamdown
  /// is then given nothing of to read.
  cut?: boolean;
  className?: string;
};

const ONE_BLOCK = (text: string) => [text];

// A plugin's `getThemes()` outranks the `shikiTheme` prop, so the pair has to
// reach it through construction. Cached per pair because each instance owns its
// own token cache — rebuilding one on every render would throw that away and
// re-tokenize every visible block.
const pluginCache = new Map<string, ReturnType<typeof createSharedCodePlugin>>();
const streamingCache = new Map<string, ReturnType<typeof createSharedCodePlugin>>();

function codePlugin(pair: CodeThemePair, streaming: boolean) {
  const key = `${pair.light}:${pair.dark}`;
  let plugin = pluginCache.get(key);
  if (!plugin) {
    plugin = createSharedCodePlugin(pair);
    pluginCache.set(key, plugin);
  }
  if (!streaming) return plugin;

  // Wraps the plain one rather than standing beside it, so a block settled
  // while streaming is already in the cache the committed message reads.
  let wrapped = streamingCache.get(key);
  if (!wrapped) {
    wrapped = streamingCodePlugin(plugin);
    streamingCache.set(key, wrapped);
  }
  return wrapped;
}

// Copy is the only control worth keeping, and code's is the only one of
// Streamdown's used: the table's copy control is ours ([MarkdownTable]), whose
// format menu opens on hover where Streamdown's needs a click. Download and
// fullscreen are off entirely rather than hidden with CSS, so they can't be
// tabbed to either.
const CONTROLS = { table: false, code: { copy: true, download: false } };

// A link opens in Dray's browser; ⌘-click leaves for the system one.
// Passing `a` replaces Streamdown's renderer and its classes with it, so the
// look is restated here — the same classes `FileLink` copies for a file link.
function Anchor({ href, children, className, ...rest }: React.ComponentProps<"a">) {
  return (
    <a
      {...rest}
      href={href}
      className={cn(
        "wrap-anywhere font-medium text-primary underline underline-offset-2",
        // A URL written out breaks wherever the line ends, as the bubble's
        // does; a link of words still wraps between them.
        typeof children === "string" && /^(https?:\/\/|www\.)/i.test(children) && "break-all",
        className,
      )}
      onClick={(e) => {
        if (!href) return;
        e.preventDefault();
        openLink(href, e);
      }}
    >
      {children}
    </a>
  );
}

/// Streamdown is built on the same shadcn tokens as the rest of the app, so it
/// inherits the palette; only typography scale is ours to set.
function MarkdownImpl({
  children,
  streaming = false,
  components,
  linkFilePaths = false,
  cut = false,
  className,
}: MarkdownProps) {
  // Shiki takes a [light, dark] pair and picks by the `.dark` class our theme
  // already sets, so this needs no mode of its own — only the user's pick.
  const { pair } = useCodeTheme();
  const shikiTheme = useMemo(
    (): [ThemeInput, ThemeInput] => [pair.light as ThemeInput, pair.dark as ThemeInput],
    [pair.light, pair.dark],
  );
  const plugins = useMemo(() => ({ code: codePlugin(pair, streaming) }), [pair, streaming]);

  // The caller's own overrides win, so a surface needing its own `span` or
  // `table` is not quietly handed this one instead.
  const overrides = useMemo(
    () => ({
      table: MarkdownTable,
      a: Anchor,
      ...(linkFilePaths === "written"
        ? { span: DocPathSpan }
        : linkFilePaths
          ? { span: FilePathSpan, div: ImageRowDiv, img: MarkdownImage }
          : null),
      ...components,
    }),
    [linkFilePaths, components],
  );

  const rendered = (
    <Streamdown
      mode={streaming || cut ? "streaming" : "static"}
      {...(cut && { BlockComponent: BlocksOf, parseMarkdownIntoBlocksFn: ONE_BLOCK, parseIncompleteMarkdown: false })}
      isAnimating={streaming}
      plugins={plugins}
      components={overrides}
      controls={CONTROLS}
      rehypePlugins={
        linkFilePaths === "written"
          ? REHYPE_PLUGINS_WITH_FILE_LINKS
          : linkFilePaths
            ? REHYPE_PLUGINS_WITH_FILE_PATHS
            : REHYPE_PLUGINS
      }
      shikiTheme={shikiTheme}
      lineNumbers={false}
      className={cn(
        // `group/md` so the copy control can fade in on hover of the message —
        // Streamdown leaves it visible at rest otherwise.
        "group/md text-chat",

        // One size for every element in the message. Streamdown's prose styles
        // scale headings and small print off their own scale, so each is pinned
        // back to `text-chat`; `font-bold`/`italic` still apply, which is what
        // carries hierarchy now that size no longer does.
        "[&_h1]:text-chat [&_h2]:text-chat [&_h3]:text-chat [&_h4]:text-chat [&_h5]:text-chat [&_h6]:text-chat",
        "[&_p]:text-chat [&_li]:text-chat [&_blockquote]:text-chat [&_td]:text-chat [&_th]:text-chat",
        "[&_small]:text-chat [&_figcaption]:text-chat",
        // Headings keep their weight but lose the size jump, so the vertical
        // rhythm has to shrink or they read as isolated lines.
        "[&_h1]:mt-4 [&_h1]:mb-2 [&_h2]:mt-4 [&_h2]:mb-2 [&_h3]:mt-3 [&_h3]:mb-1.5",

        // Code is the one thing that scales independently.
        "[&_code]:font-mono [&_code]:text-code [&_pre]:font-mono [&_pre_code]:text-code",
        // Streamdown only puts layout classes on a line span when `lineNumbers`
        // is on, and they carry the block display along with the gutter. Turning
        // numbering off leaves the spans inline, so the whole block collapses
        // onto one line — restore just the display, not the gutter.
        "[&_pre_code>span]:block",

        // Code: Streamdown nests a bordered card around another bordered box.
        // Strip the outer chrome and let the inner `pre` be the block.
        "[&_[data-streamdown=code-block]]:gap-0",
        "[&_[data-streamdown=code-block]]:bg-transparent [&_[data-streamdown=code-block]]:p-0",
        "[&_[data-streamdown=code-block-header]]:hidden",
        // The action bar already floats via `sticky` + `-mt-10`, which pulls it
        // up into the header's row. With the header hidden that space is gone
        // and the bar lands above the block, so the negative margin is dropped
        // and the bar overlays the first line instead. It's an unnamed wrapper,
        // hence the positional selector.
        "[&_[data-streamdown=code-block]>div:has([data-streamdown=code-block-actions])]:mt-2",
        "[&_[data-streamdown=code-block]>div:has([data-streamdown=code-block-actions])]:-mb-10",
        // The code block's border, radius, and scroll containment live in
        // App.css — they have to outrank Streamdown's own utilities, which these
        // arbitrary variants can't do at equal specificity.
        // Copy control: no chrome at rest, a subtle fill only under the cursor.
        "[&_[data-streamdown=code-block-actions]]:border-0 [&_[data-streamdown=code-block-actions]]:bg-transparent",
        "[&_[data-streamdown=code-block-actions]]:supports-[backdrop-filter]:bg-transparent",
        "[&_[data-streamdown=code-block-actions]]:p-0",
        "[&_[data-streamdown=code-block-copy-button]]:rounded-md [&_[data-streamdown=code-block-copy-button]]:p-1.5",
        "[&_[data-streamdown=code-block-copy-button]]:hover:bg-muted/60",
        "[&_[data-streamdown=code-block-copy-button]_svg]:size-3.5",
        // The copy control's reveal-on-hover lives in App.css too — it keys off
        // the code block itself, not this whole message.

        // Table: no enclosing box. The wrapper and scroll box are ours
        // ([MarkdownTable]) and carry no chrome of their own; only what
        // Streamdown still renders inside them needs clearing — the header's
        // fill, and cells with no structure of their own, so rows get the
        // rules instead.
        "[&_[data-streamdown=table-header]]:bg-transparent",
        "[&_th]:border-b [&_th]:border-border/60",
        "[&_tbody_tr]:border-b [&_tbody_tr]:border-border/30",
        // Each column is still capped, or one long-prose cell runs its whole
        // paragraph out on a single line and the reader scrolls a paragraph's
        // width to finish a sentence. The cap rides the block
        // `rehypeTableCells` puts inside every cell (see markdownPlugins for
        // why the `td` itself cannot carry it), spelled here so all table
        // styling reads in one place. Break-word rather than anywhere: only a
        // word wider than the whole cap breaks — a file path in a cell — so a
        // column can never collapse below its longest ordinary word.
        "[&_.dray-table-cell]:max-w-md [&_.dray-table-cell]:wrap-break-word",
        // The header cell's `whitespace-nowrap` has to lift, or a capped
        // header column overflows instead of wrapping.
        "[&_th]:whitespace-normal",
        // With cells now several lines tall, a middle-aligned short cell floats
        // opposite the middle of a paragraph beside it.
        "[&_td]:align-top",

        // Prose has the defect the table cells above had, one level out: a bare
        // path in a sentence has no break opportunity, so it runs past the
        // column and scrolls the whole transcript sideways. Streamdown already
        // carries `wrap-anywhere` on links, so only what it leaves plain is
        // named here — element by element rather than on the container, since
        // `overflow-wrap` inherits and a code block is meant to scroll its
        // lines rather than break them.
        "[&_p]:wrap-anywhere [&_li]:wrap-anywhere [&_blockquote]:wrap-anywhere",
        "[&_h1]:wrap-anywhere [&_h2]:wrap-anywhere [&_h3]:wrap-anywhere",
        "[&_h4]:wrap-anywhere [&_h5]:wrap-anywhere [&_h6]:wrap-anywhere",
        "[&_[data-streamdown=inline-code]]:wrap-anywhere",

        // Streamdown draws an item's paragraphs inline, so the first sits by
        // its marker, and the next ran straight on from it.
        "[&_li>p~p]:mt-2 [&_li>p~p]:block",

        // Streamdown sets its own vertical rhythm; strip the leading and
        // trailing margin so a message sits flush in the transcript's gap.
        "[&>*:first-child]:mt-0 [&>*:last-child]:mb-0",
        className,
      )}
    >
      {children}
    </Streamdown>
  );
  // An agent's own message, whose pictures and recordings are one set to look through.
  return linkFilePaths === true ? <MessageMedia>{rendered}</MessageMedia> : rendered;
}

/// Every `span` in the rendered markdown, passed through untouched unless
/// `rehypeFilePaths` or `rehypeLocalImages` marked it.
///
/// A pass-through rather than a narrow override, because `span` is an ordinary
/// element in markdown output and taking it over wholesale would swallow
/// whatever else put one there.
function FilePathSpan({
  className,
  title,
  children,
  "data-line": dataLine,
  "data-alt": dataAlt,
  trusted = false,
  ...props
}: React.ComponentProps<"span"> & {
  "data-line"?: string;
  "data-alt"?: string;
  /// The span's path is a link a document's author wrote, so any shape opens:
  /// `guide.md` and `docs/` name neighbours there, where in prose they are words.
  trusted?: boolean;
}) {
  // The path rides `title`, since a converted markdown link's text is its own
  // label rather than the path. Re-checked here rather than trusted: the class
  // is a plain attribute, and raw HTML in agent output can carry one.
  const classes = className?.split(" ") ?? [];
  // A relative path resolves against the session's own working directory, the
  // one thing the prose does not carry; inert without one, since a path
  // resolved against wherever the app happens to run opens the wrong file.
  const session = useChatSession();
  const { cwd } = session;
  const server = pathServer(session);
  if (classes.includes(LOCAL_IMAGE_CLASS) && title) {
    const path = absolutePath(title, cwd);
    const label = <span className="text-muted-foreground">{dataAlt || title}</span>;
    if (!path) return label;
    return (
      <ProofImage path={qualify(path, server)} alt={dataAlt} fallback={label} />
    );
  }
  const opens = trusted
    ? classes.includes(FILE_LINK_CLASS)
    : isFilePath(title ?? "") || isRelativePath(title ?? "") || isMediaMention(title ?? "");
  if (classes.includes(FILE_PATH_CLASS) && title && opens) {
    const path = absolutePath(title, cwd);
    const line = Number(dataLine);
    const written = classes.includes(FILE_LINK_CLASS);
    const asWritten = written || classes.includes(FILE_CODE_CLASS);
    // A bare path is drawn the way the reader's own mention is — `@`, the
    // filename and its locator, the directory on the tooltip — since the two
    // name the same thing and a deep path is most of a line. A link the agent
    // *wrote* keeps the label it wrote, and inline code its text, since that
    // is copied as a literal. The locator is what is left of the marked text
    // past the path, so `:12` and `#L12` come through as typed.
    const label = textOf(children);
    // An `@` mention's match keeps its `@`, which the face below puts back.
    const read = label?.startsWith(`@${title}`) ? label.slice(1) : label;
    const locator = read?.startsWith(title) ? read.slice(title.length) : "";
    const name = basename(title);
    const body = asWritten ? children : `@${name}${locator}`;
    // The face is not what was written, so a copy reads the text it replaced.
    const copy = asWritten ? undefined : (label ?? title);
    if (!path) {
      return (
        <span
          className={asWritten ? undefined : SEGMENT_COLOR.mention}
          title={title}
          data-copy={copy}
        >
          {body}
        </span>
      );
    }
    const link = (
      <FileLink
        path={path}
        line={Number.isInteger(line) && line > 0 ? line : undefined}
        writtenAsLink={written}
        copy={copy}
        className={asWritten ? undefined : SEGMENT_COLOR.mention}
      >
        {body}
      </FileLink>
    );
    const qualified = qualify(path, server);
    // A video plays and a picture shows where the agent names it, from any
    // folder on its machine, so checking its work is looking, not finding a
    // file. A document's own links preview recordings alone, as they did.
    const media = trusted
      ? RECORDING.test(path)
        ? "video"
        : SCREENSHOT.test(path)
          ? "image"
          : null
      : mediaKind(path);
    if (media === "video") {
      return (
        <>
          {link}
          <ProofVideo path={qualified} name={name} />
        </>
      );
    }
    if (media === "image") {
      return (
        <>
          {link}
          <ProofImage path={qualified} />
        </>
      );
    }
    return link;
  }

  return (
    <span className={className} title={title} {...props}>
      {children}
    </span>
  );
}

/// Every `div` in a message, passed through unless `rehypeImageRows` marked it a
/// row of pictures.
function ImageRowDiv({ className, node: _node, ...props }: React.ComponentProps<"div"> & { node?: unknown }) {
  if (className?.split(" ").includes(IMAGE_ROW_CLASS)) {
    return <ImageGallery>{props.children}</ImageGallery>;
  }
  return <div className={className} {...props} />;
}

const DefaultImage = defaultComponents.img as React.ComponentType<React.ComponentProps<"img">>;

/// A web image in a message: a gallery tile where it stands on its own, and
/// Streamdown's own inline image where it sits in a sentence, a badge's case.
function MarkdownImage(props: React.ComponentProps<"img"> & { node?: unknown }) {
  const { src, alt } = props;
  // Streamdown's stand-in for an image still streaming in; its own img draws it.
  const ready = typeof src === "string" && src !== "streamdown:incomplete-image";
  const [failed, setFailed] = useState(false);
  const inRow = useInImageRow();
  const slot = useMessageMedia(inRow && ready && !failed ? { src, name: alt || "image" } : null);
  // A failed load goes back to Streamdown too, which says the image is unavailable.
  if (!slot || !inRow || !ready || failed) return <DefaultImage {...props} />;
  return <GalleryPicture src={src} alt={alt} slot={slot} lazy onError={() => setFailed(true)} />;
}

function DocPathSpan(props: React.ComponentProps<typeof FilePathSpan>) {
  return <FilePathSpan {...props} trusted />;
}

/// The one text node a marked span holds, or `null` where it holds anything
/// else. A single child reaches a component bare and several reach it as an
/// array, so both shapes are read.
function textOf(node: React.ReactNode): string | null {
  if (typeof node === "string") return node;
  if (Array.isArray(node) && node.length === 1) return textOf(node[0]);
  return null;
}

// Every event re-renders the running turn, so identical text must not re-parse.
export const Markdown = memo(MarkdownImpl);

/// A message whose text is already cut into blocks ([longReply]).
export function CutMarkdown({ shown, className }: { shown: Shown; className?: string }) {
  return (
    <ShownContext value={shown}>
      <Markdown cut streaming={shown.streaming} linkFilePaths className={className}>
        .
      </Markdown>
    </ShownContext>
  );
}
