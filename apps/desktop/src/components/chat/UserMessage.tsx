import { Image } from "lucide-react";
import { useContext, type CSSProperties } from "react";

import BotAvatar from "@/components/BotAvatar";
import SessionAvatar from "@/components/SessionAvatar";
import ClampedBody from "@/components/chat/ClampedBody";
import FileLink from "@/components/chat/FileLink";
import ImageRow from "@/components/chat/ImageRow";
import { ReactionBadge } from "@/components/chat/Reactions";
import { JumpContext, ReplyQuote } from "@/components/chat/Replies";
import { InlineButton, InlineLink, inlineMark } from "@/components/chat/InlineMark";
import { useChatSession } from "@/hooks/useChatSession";
import { useSentFiles } from "@/hooks/useSentFiles";
import { absolutePath } from "@/lib/filePath";
import { basename } from "@/lib/format";
import {
  SEGMENT_COLOR,
  highlightSegments,
  issueFace,
  splitMention,
  withIssueTitles,
  withLineBreaks,
  withPaths,
} from "@/lib/highlight";
import { seededAvatar } from "@/lib/botAvatar";
import { useBots } from "@/lib/bots";
import { openIssue, parseIdentifier, sameIssue } from "@/lib/issue";
import { mentionPath } from "@/lib/mention";
import { commandBrand } from "@/lib/pluginBrand";
import { clampLines, stripSenderPrefix } from "@/lib/relay";
import { useSendProgress } from "@/lib/uploads";
import { cn } from "@/lib/utils";
import type { Bot, ImageRef, IssueRef, MessageSender, ReplyRef } from "@/types/events";

/// Where a bot's reaction sits: out to the side of the top corner, in the 15% no
/// bubble reaches and inside the bubble's own height, so it lands without
/// moving the message or anything after it — see `Reactable`.
const BADGE_CORNER = "absolute top-0 -left-6";

/// The user's own text, echoed from the event log rather than local state — the
/// backend synthesizes and persists it, so this renders the same live or replayed.
///
/// A slash command and a file mention are coloured and nothing more — same size,
/// same weight, same line. Each stays part of the sentence it sits in, which a
/// chip or a monospace run made them stop being. The segments come from the same
/// function the composer's editor uses, so a word coloured while typing is
/// still coloured once sent.
///
/// Images sit **outside the bubble**. The bubble is a container for speech, and
/// a picture given a fill and a padding reads as speech with a frame drawn round
/// it; unwrapped, the image is its own edge. They stay inside this component and
/// on its column, so the change is only what the reader sees.
///
/// A message relayed by `dray send` keeps the user's side of the transcript —
/// whoever wrote it, it is not this session's assistant speaking — and is named
/// above the bubble instead of being drawn as a second kind of speech. The name
/// comes off the event's own `from` field and never out of the text: the model
/// on the other end can write any line it likes, so prose is not attribution.
/// The line the backend writes into the prompt for the receiving agent is taken
/// back off here, since the row above already says who is talking — safe to
/// mute precisely because the field, not the prose, is what draws it.
///
/// A long prompt is clamped to three lines by [ClampedBody], which the queued
/// bubble shares — so the same prompt is bounded the same way before and after
/// delivery. A message another agent sent is clamped to one (`clampLines`).
///
/// An issue tag is the one coloured run that is also a *link*: it opens the
/// issue on the issues page, where the reader can read it and move its status
/// without leaving the conversation, and ⌘-click leaves for the tracker. The
/// link comes off the event's own `issues` and never out of the text, so a tag
/// naming an issue that never resolved stays coloured and inert instead of
/// becoming a link to nowhere.
export default function UserMessage({
  eventId,
  text,
  images = [],
  issues = [],
  from = null,
  cwd: writtenIn = null,
  reaction = null,
  replyTo = null,
  lines = clampLines(from),
  onOpenSession,
  onOpenBot,
}: {
  /// The event drawn, which is how a send still waiting on its uploads finds
  /// its bubble.
  eventId?: string;
  text: string;
  images?: ImageRef[];
  /// What this prompt was tagged with. Not drawn — the tags are already in the
  /// sentence — but it is where a tag's link comes from, since a URL recovered
  /// from prose would be a guess.
  issues?: IssueRef[];
  /// The session that relayed this, or `null` for a prompt the user typed.
  from?: MessageSender | null;
  /// The working directory this prompt was written in, where it is not the
  /// session's own. Only a fork records one, and it is what keeps a copied
  /// `@mention` naming the tree it was typed in rather than the fork's own copy
  /// of the same file.
  cwd?: string | null;
  /// A bot's emoji on this message, drawn as a badge on the bubble's corner.
  reaction?: string | null;
  /// What this message replies to, quoted at the top of the bubble.
  replyTo?: ReplyRef | null;
  /// Lines shown before "Show more", read off `from` by default. A bot chat
  /// names the sender on a line of its own and passes no `from`, so it passes
  /// this instead.
  lines?: number;
  /// Opens the sending session. Absent where nothing can navigate, which draws
  /// the attribution as a plain line rather than hiding it.
  onOpenSession?: (sessionId: string) => void;
  /// Opens a tagged bot's chat.
  onOpenBot?: (bot: Bot) => void;
}) {
  // The recorded one wins where there is one. A fork carries its parent's
  // conversation into a different tree, so a mention resolved against the
  // session's own cwd there would open the fork's copy of the file rather than
  // the one this message named.
  const { cwd: sessionCwd, inlineCommands } = useChatSession();
  const cwd = writtenIn ?? sessionCwd;
  const bots = useBots();
  const fromBot = from?.botId ? bots.find((b) => b.id === from.botId) : undefined;
  const body =withLineBreaks(stripSenderPrefix(text, from));
  // The prompt's own links are what bound an issue tag's title, and they are
  // persisted — so a message replayed after a restart reads exactly as it did
  // live, where the composer's in-memory record of what it typed would be gone.
  const claims = useSentFiles(body, cwd);
  const segments = withPaths(
    withIssueTitles(
      highlightSegments(body, inlineCommands, claims),
      (identifier) => issues.find((issue) => sameIssue(issue.identifier, identifier))?.title ?? null,
    ),
  );

  // A prompt running a branded plugin's own command. Null for everything else,
  // which is nearly every message.
  const brand = commandBrand(body);

  // An image with neither an archived copy nor bytes of its own — the file was
  // cleared out from under a transcript that still names it. `ImageRow` drops
  // those, so this row is what is left to say about them.
  const missing = images.filter((image) => !image.path && !image.url);
  const pictured = images.length > missing.length;
  // Dimmed the way a queued prompt is: the same message a moment early.
  const uploading = useSendProgress(eventId ?? "");
  const jump = useContext(JumpContext);
  const jumpTo = replyTo?.eventId;

  return (
    <div className={cn("flex flex-col items-end gap-1.5", uploading !== null && "opacity-55")} data-event-id={eventId}>
      {/* Topmost, above even the attachments: who is talking is read before
          anything they sent. The mark is generated from the session's id rather
          than fetched — a session is not an account and has no picture — so it
          is the same shape every time this session speaks. */}
      {from && (
        <button
          type="button"
          onClick={() => onOpenSession?.(from.sessionId)}
          disabled={!onOpenSession}
          className="flex max-w-[85%] cursor-pointer items-center gap-1 text-ui text-muted-foreground transition-colors hover:text-foreground disabled:cursor-default disabled:hover:text-muted-foreground"
        >
          {/* A bot wears its own face, the one its sidebar row and chat draw. */}
          {fromBot ? (
            <BotAvatar
              still
              seed={fromBot.id}
              avatar={fromBot.avatar ?? seededAvatar(fromBot.id)}
              className="block size-4 shrink-0"
            />
          ) : (
            <SessionAvatar sessionId={from.sessionId} />
          )}
          <span className="truncate">
            {from.title}
            {from.machine && ` on ${from.machine}`}
          </span>
        </button>
      )}

      {/* Above the text, matching the composer's own tray — what was attached is
          read before the sentence written about it, on the way in and on the way
          back out. `end` so the row grows leftwards from the same edge the
          bubble sits on. */}
      {/* A message of images alone has no bubble, so the badge sits on the
          pictures' corner. In the row only where no picture draws either. */}
      {reaction && !body && !pictured && <ReactionBadge emoji={reaction} />}
      {pictured && (
        <div className="relative max-w-full">
          <ImageRow images={images} variant="sent" />
          {/* Further onto a picture, which can fill the column and has no text to cover. */}
          {reaction && !body && <ReactionBadge emoji={reaction} className="absolute top-0 -left-3" />}
        </div>
      )}

      {body && (
        // `none` in dark, where the bubble already reads as raised by being
        // lighter than the transcript behind it. In light every surface sits
        // within a few percent of white, so this is what separates the bubble
        // from the page. `--shadow-card`, not the composer's `--shadow-surface`:
        // this sits *in* the transcript rather than floating at the window's
        // edge, and the crisper one read as an edge cut under it.
        <div
          data-ring
          className={cn(
            "user-bubble max-w-[85%] rounded-xl bg-card px-3 py-2 text-card-foreground shadow-(--shadow-card)",
            reaction && "relative",
          )}
          // The colour rides in and App.css paints it — a palette that fills
          // this bubble has to answer differently to one that doesn't, and only
          // the palette knows which it is. `data-brand` is what the rules match
          // on, since a custom property can't be selected for.
          data-brand={brand ? "" : undefined}
          style={brand ? ({ "--brand": brand } as CSSProperties) : undefined}
        >
          {/* `wrap-anywhere` because a pasted path or URL has no whitespace to
              wrap at, and the bubble's `max-w` caps the box and not what is
              drawn in it — so the glyphs run out over the transcript's own
              background and set the scroll width of the whole column, moving
              every other message sideways. Anywhere rather than `break-words`:
              only `anywhere` shrinks min-content width, which is the part that
              sets that scroll width. */}
          {replyTo && <ReplyQuote reply={replyTo} onJump={jump && jumpTo ? () => jump(jumpTo) : undefined} />}
          <ClampedBody className="text-chat" lines={lines}>
            {/* Plain runs concatenate back to `text` exactly, so the spacing the
                user typed survives — nothing here is rebuilt from a parse.
                A mention is the one run drawn shorter than it was sent: the
                directory is dropped and kept on the tooltip, since a deep path
                is most of a line and says little the filename doesn't. The
                composer can't do this — see `splitMention`. */}
            {segments.map((segment, i) => {
              // Bold, italic, code, strikethrough and links, drawn without
              // their delimiters. First, so the marks are read before the
              // coloured runs — they share no character, so the order is only
              // about keeping the coloured cases below reading as they did.
              const mark = inlineMark(segment, i);
              if (mark) return mark;

              if (segment.kind === "mention") {
                const { name } = splitMention(segment.text);
                const raw = mentionPath(segment.text);
                // Written against the agent's own working directory, which is
                // what the context carries. Inert without one, the same resting
                // state an unresolved issue tag has.
                const path = absolutePath(raw, cwd);

                if (!path) {
                  return (
                    <span
                      key={i}
                      className={SEGMENT_COLOR.mention}
                      title={raw}
                      data-copy={segment.text}
                    >
                      @{name}
                    </span>
                  );
                }

                return (
                  <FileLink
                    key={i}
                    path={path}
                    title={raw}
                    copy={segment.text}
                    className={SEGMENT_COLOR.mention}
                  >
                    @{name}
                  </FileLink>
                );
              }

              // A path the reader typed rather than mentioned. Drawn the way a
              // mention is — `@` and the filename, the directory on the tooltip
              // — since the two name the same thing and a deep path is most of
              // a line. Relative resolves against the same cwd a mention does.
              // A locator stays on the name, inside the link: `@a.ts:12` is one
              // reference, and a link stopping short of it read as broken.
              if (segment.kind === "path") {
                const file = segment.inner ?? segment.text;
                const name =
                  basename(file) +
                  segment.text.slice(file.length);
                const path = absolutePath(file, cwd);

                if (!path) {
                  return (
                    <span
                      key={i}
                      className={SEGMENT_COLOR.path}
                      title={segment.text}
                      data-copy={segment.text}
                    >
                      @{name}
                    </span>
                  );
                }

                return (
                  <FileLink
                    key={i}
                    path={path}
                    line={segment.line}
                    title={segment.text}
                    copy={segment.text}
                    className={SEGMENT_COLOR.path}
                  >
                    @{name}
                  </FileLink>
                );
              }

              if (segment.kind === "issue") {
                const identifier = parseIdentifier(segment.text.slice(1));
                const link = identifier
                  ? issues.find((issue) => sameIssue(issue.identifier, identifier))
                  : undefined;

                // Inert without a link, which is the resting state of a tag
                // whose issue never resolved — a button that opens nothing is
                // worse than a word that was never one.
                if (!link) {
                  return (
                    <span key={i} className={SEGMENT_COLOR.issue}>
                      {issueFace(segment)}
                    </span>
                  );
                }

                return (
                  <InlineButton
                    key={i}
                    // Underlined on hover rather than at rest: the colour
                    // already sets it apart from the sentence, and a permanent
                    // underline through a prompt reads as a correction.
                    className={cn(SEGMENT_COLOR.issue, "hover:underline")}
                    onActivate={(e) => openIssue(link, e)}
                  >
                    {issueFace(segment)}
                  </InlineButton>
                );
              }

              // The title alone — the `&` goes with the id, since neither is
              // something the reader needs to read back. The sigil is what the
              // *picker* is reached by, and by the time a prompt is sent the
              // colour has already said which kind of thing this is. Opens the
              // session like a relayed sender's name does, with the same mark; a
              // session since deleted rolls back and says so in the composer.
              if (segment.kind === "session" && segment.inner) {
                const title = segment.inner.slice(1);
                const sessionId = segment.sessionId;
                if (!sessionId || !onOpenSession) {
                  return (
                    <span key={i} className={SEGMENT_COLOR.session}>
                      {title}
                    </span>
                  );
                }
                return (
                  <InlineButton
                    key={i}
                    className={cn(SEGMENT_COLOR.session, "hover:underline")}
                    onActivate={() => onOpenSession(sessionId)}
                  >
                    <SessionAvatar sessionId={sessionId} className="mr-0.5 inline-block size-4 align-text-bottom" />
                    {title}
                  </InlineButton>
                );
              }

              // A bot tag, drawn as the bot's face and its name now, since a
              // rename leaves the old name behind in the text.
              if (segment.kind === "bot" && segment.inner) {
                const bot = bots.find((b) => b.id === segment.botId);
                const name = bot?.name ?? segment.inner.slice(1);
                if (!bot || !onOpenBot) {
                  return (
                    <span key={i} className={SEGMENT_COLOR.bot}>
                      {name}
                    </span>
                  );
                }
                return (
                  <InlineButton
                    key={i}
                    className={cn(SEGMENT_COLOR.bot, "hover:underline")}
                    onActivate={() => onOpenBot(bot)}
                  >
                    <BotAvatar
                      still
                      seed={bot.id}
                      avatar={bot.avatar}
                      className="mr-0.5 inline-block size-4 align-text-bottom"
                    />
                    {name}
                  </InlineButton>
                );
              }

              if (segment.kind === "url") {
                return (
                  <InlineLink
                    key={i}
                    href={segment.href ?? segment.text}
                    // `break-all`, not the body's `wrap-anywhere`: that breaks a
                    // word only once it fails a line of its own, so a long URL
                    // left the word before it and started on the next line.
                    className={cn(SEGMENT_COLOR.url, "font-medium break-all")}
                  >
                    {segment.text}
                  </InlineLink>
                );
              }

              return (
                <span key={i} className={SEGMENT_COLOR[segment.kind]}>
                  {segment.text}
                </span>
              );
            })}
          </ClampedBody>
          {reaction && <ReactionBadge emoji={reaction} className={BADGE_CORNER} />}
        </div>
      )}

      {/* An image whose file is gone. Named rather than drawn as a broken frame,
          which says nothing about what was sent. */}
      {missing.map((_, i) => (
        <span key={i} className="flex items-center gap-1.5 text-chat text-muted-foreground">
          <Image className="size-3.5 shrink-0" />
          <span className="truncate">image</span>
        </span>
      ))}

      {uploading !== null && (
        <span className="pr-1 text-ui text-muted-foreground tabular-nums">
          Uploading {Math.floor(uploading * 100)}%
        </span>
      )}
    </div>
  );
}
