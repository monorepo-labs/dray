import type { KeyboardEvent, MouseEvent, ReactElement, ReactNode } from "react";

import { highlightSegments, type Segment } from "@/lib/highlight";
import { openLink } from "@/lib/openLink";
import { cn } from "@/lib/utils";

/// The inline marks a prompt bubble draws, or `null` for a segment that is not
/// one.
///
/// Shared by the delivered bubble and the queued one, which the composer's own
/// note already names the reason for: a queued prompt is the same message a
/// moment early, so a run drawn bold once sent and literal while it waits reads
/// as the app changing what the reader wrote.
///
/// The delimiters are dropped here and nowhere else. `Segment.text` keeps them,
/// which is what lets the composer's editor draw the same segments over a
/// value that still holds every one of them.
export function inlineMark(segment: Segment, key: number): ReactElement | null {
  // Read again for the marks inside it. Only marks are drawn there; a tag, a
  // path or a URL stays the text it was typed as.
  const inner = () => highlightSegments(segment.inner ?? "").map((s, i) => inlineMark(s, i) ?? s.text);

  switch (segment.kind) {
    case "strong":
      return (
        <strong key={key} className="font-semibold">
          {inner()}
        </strong>
      );

    case "em":
      return (
        <em key={key} className="italic">
          {inner()}
        </em>
      );

    case "strike":
      // `opacity` rather than a muted colour: struck text sits inside a
      // sentence that keeps its own, and recolouring it would read as a second
      // kind of run rather than as the same words withdrawn.
      return (
        <s key={key} className="opacity-60">
          {inner()}
        </s>
      );

    case "code":
      // Sized off `text-code` like every other code run in the app, with the
      // fill carrying the edge — a border on an inline run sets its own line
      // height and pushes the sentence's lines apart.
      return (
        <code key={key} className="rounded bg-muted/60 px-1 py-0.5 font-mono text-code">
          {segment.inner}
        </code>
      );

    case "link":
      // The same route a bare URL in the bubble takes, so both ask where to
      // open before leaving the app.
      return (
        <InlineLink
          key={key}
          href={segment.href ?? ""}
          title={segment.href}
          className="font-medium underline decoration-current/60 underline-offset-2"
        >
          {inner()}
        </InlineLink>
      );

    default:
      return null;
  }
}

/// A link run inside a sentence, opened through `openLink` like every link in
/// the transcript.
///
/// An anchor and never a `<button>`: a button is an atomic inline-block
/// whatever `display` says, so a long URL left the line, wrapped inside its own
/// box and centred its text there.
export function InlineLink({
  href,
  title,
  className,
  children,
}: {
  href: string;
  title?: string;
  className?: string;
  children: ReactNode;
}) {
  return (
    <a
      href={href}
      title={title}
      className={cn("cursor-pointer", className)}
      onClick={(e) => {
        e.preventDefault();
        if (href) openLink(href, e);
      }}
    >
      {children}
    </a>
  );
}

/// A clickable run inside a sentence that is not a URL — an issue tag, a
/// session, a bot. A `span` for the reason [InlineLink] is an anchor, with the
/// keyboard a button would have given it.
export function InlineButton({
  onActivate,
  className,
  children,
}: {
  onActivate: (e: MouseEvent | KeyboardEvent) => void;
  className?: string;
  children: ReactNode;
}) {
  return (
    <span
      role="button"
      tabIndex={0}
      className={cn("cursor-pointer", className)}
      onClick={onActivate}
      onKeyDown={(e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        onActivate(e);
      }}
    >
      {children}
    </span>
  );
}
