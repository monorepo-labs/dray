// The feed's own state and the parts of a post, shared by every direction.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Heart, Reply } from "lucide-react";

import BotAvatar from "@/components/BotAvatar";
import Counts from "@/components/changes/Counts";
import { Markdown } from "@/components/chat/Markdown";
import PermissionRequest from "@/components/chat/PermissionRequest";
import QuestionRequest from "@/components/chat/QuestionRequest";
import UserMessage from "@/components/chat/UserMessage";
import VideoPlayer from "@/components/chat/VideoPlayer";
import DictateControl from "@/components/composer/DictateControl";
import SendButton from "@/components/composer/SendButton";
import PrStateIcon from "@/components/PrStateIcon";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { seededAvatar } from "@/lib/botAvatar";
import { cn } from "@/lib/utils";

import { BOTS, type Post } from "./data";
import portalVideo from "./portal.mp4";
import { CsvShot, LaunchShot } from "./shots";

const noop = () => {};

/// How long a post stays once the reader has acted on it.
export const MINUTE = 60;
/// How long one takes to fold away.
const LEAVE_MS = 420;

export type Mine = {
  liked: boolean;
  /// What the reader said: the answer picked, then any replies.
  said: string[];
  replying: boolean;
  draft: string;
  /// Seconds before it goes, or null while it still waits on the reader.
  left: number | null;
  leaving: boolean;
};
const FRESH: Mine = { liked: false, said: [], replying: false, draft: "", left: null, leaving: false };

export type Start = Record<string, Partial<Mine>>;

/// `still` stops the clock, for a frame that shows one moment.
export function useFeed(posts: Post[], start: Start = {}, still = false) {
  const [mine, setMine] = useState<Record<string, Mine>>(() =>
    Object.fromEntries(posts.map((p) => [p.id, { ...FRESH, ...start[p.id] }])),
  );
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const patch = (id: string, next: (m: Mine) => Partial<Mine>) =>
    setMine((all) => ({ ...all, [id]: { ...all[id], ...next(all[id]) } }));

  useEffect(() => {
    if (still) return;
    const clock = setInterval(() => {
      setMine((all) => {
        const next = { ...all };
        for (const [id, m] of Object.entries(all)) {
          // Never while the reader is writing on it.
          if (m.left === null || m.leaving || (m.replying && m.draft)) continue;
          next[id] = m.left <= 1 ? { ...m, left: 0, leaving: true } : { ...m, left: m.left - 1 };
        }
        return next;
      });
    }, 1000);
    return () => clearInterval(clock);
  }, [still]);

  const leaving = Object.keys(mine).filter((id) => mine[id].leaving && !gone.has(id)).join();
  useEffect(() => {
    if (still || !leaving) return;
    const t = setTimeout(() => setGone((g) => new Set([...g, ...leaving.split(",")])), LEAVE_MS);
    return () => clearTimeout(t);
  }, [leaving, still]);

  const shown = posts.filter((p) => !gone.has(p.id));
  return {
    posts: shown,
    /// Still waiting on the reader: what the sidebar counts.
    waiting: shown.filter((p) => mine[p.id].left === null).length,
    asking: shown.filter((p) => asks(p) && !mine[p.id].said.length).map((p) => p.bot ?? p.id),
    of: (id: string) => mine[id],
    like: (id: string) =>
      patch(id, (m) => ({ liked: !m.liked, left: m.liked && !m.said.length ? null : MINUTE })),
    say: (id: string, text: string) =>
      patch(id, (m) => ({ said: [...m.said, text], draft: "", replying: false, left: MINUTE })),
    reply: (id: string) => patch(id, (m) => ({ replying: !m.replying })),
    write: (id: string, draft: string) => patch(id, (m) => ({ draft, left: m.left === null ? null : MINUTE })),
  };
}
export type Feed = ReturnType<typeof useFeed>;

export const asks = (post: Post) => !!(post.answers || post.questions || post.permission);

export function Face({ post, className }: { post: Post; className?: string }) {
  const bot = post.bot && BOTS[post.bot];
  const seed = post.bot ?? post.id;
  return (
    <BotAvatar
      seed={seed}
      avatar={bot ? bot.avatar : seededAvatar(seed)}
      state="alive"
      pace={asks(post) ? 0.5 : 0}
      className={cn("block shrink-0", className)}
    />
  );
}

export const nameOf = (post: Post) => (post.bot ? BOTS[post.bot].name : post.task!);

/// Who posted, about which task, and when. The task opens its chat.
export function Byline({ post, stacked, className }: { post: Post; stacked?: boolean; className?: string }) {
  const about = post.bot ? post.task : "pennant";
  return (
    <div className={cn("flex min-w-0 items-baseline gap-2", className)}>
      <div className={cn("flex min-w-0 flex-1", stacked ? "flex-col" : "items-baseline gap-2")}>
        <Button variant="ghost" className="h-auto min-w-0 shrink-0 justify-start rounded-sm border-0 p-0 text-chat leading-snug font-semibold hover:bg-transparent hover:underline dark:hover:bg-transparent">
          <span className="truncate">{nameOf(post)}</span>
        </Button>
        {about && (
          <Button
            variant="ghost"
            className="h-auto min-w-0 shrink justify-start rounded-sm border-0 p-0 text-ui font-normal text-muted-foreground hover:bg-transparent hover:underline dark:hover:bg-transparent"
          >
            <span className="truncate">{about}</span>
          </Button>
        )}
      </div>
      <span className="shrink-0 text-ui text-muted-foreground tabular-nums">{post.age}</span>
    </div>
  );
}

export function Words({ post, className }: { post: Post; className?: string }) {
  if (!post.text) return null;
  return (
    <div className={cn("text-chat", post.answers && "font-medium", className)}>
      <Markdown>{post.text}</Markdown>
    </div>
  );
}

/// The picture or video it came with. `bare` where the card is its edge.
export function Media({ post, bare, ratio }: { post: Post; bare?: boolean; ratio?: number }) {
  if (!post.picture) return null;
  if (post.picture === "portal")
    return (
      <div className={cn("[&_video]:max-h-none [&_video]:w-full [&>span]:mt-0 [&>span]:w-full", bare && "[&>span]:rounded-none [&>span]:border-0")}>
        <VideoPlayer src={portalVideo} name="portal.mp4" />
      </div>
    );
  return (
    <div className={cn("overflow-hidden", !bare && "rounded-xl border border-border")}>
      {post.picture === "csv" ? <CsvShot ratio={ratio} /> : <LaunchShot ratio={ratio} />}
    </div>
  );
}

/// The pull request behind work to review. What a like does to it is left open,
/// so nothing here offers or promises a merge.
export function PrLine({ post, className }: { post: Post; className?: string }) {
  if (!post.pr) return null;
  return (
    <div className={cn("flex items-center gap-1.5 text-ui text-muted-foreground tabular-nums", className)}>
      <PrStateIcon pr={{ state: "OPEN", isDraft: false }} strokeWidth={1.5} />
      <Button variant="ghost" className="h-auto rounded-sm border-0 p-0 text-ui font-normal hover:bg-transparent hover:underline dark:hover:bg-transparent">
        #{post.pr.number}
      </Button>
      <Counts added={post.pr.added} removed={post.pr.removed} className="ml-1" />
    </div>
  );
}

/// What it needs picked, gone once it is.
export function Ask({ post, feed, large, className }: { post: Post; feed: Feed; large?: boolean; className?: string }) {
  const done = feed.of(post.id).said.length > 0;
  if (!asks(post) || (done && post.answers)) return null;
  // Answered, what was asked stays above the answer; only the buttons go.
  if (done && post.questions) return <p className="mt-0.5 text-chat font-medium">{post.questions[0].question}</p>;
  const say = (text: string) => feed.say(post.id, text);
  if (post.permission)
    return (
      <PermissionRequest
        description={post.permission.description}
        argument={post.permission.command}
        options={done ? [] : post.permission.options}
        onRespond={(id) => say(post.permission!.options.find((o) => o.id === id)!.label)}
        className={cn("rounded-none border-0 bg-transparent p-0 shadow-none", done && "[&>div]:hidden", className)}
      />
    );
  if (post.questions)
    return (
      <div className={cn(className, "mt-1")}>
        <QuestionRequest
          requestId={post.id}
          questions={post.questions}
          onAnswer={(a) => say(Object.values(a).join(", "))}
          autoFocus={false}
        />
      </div>
    );
  return (
    <div className={cn("flex flex-col gap-2", className)}>
      {post.answers!.map((a) => (
        <Button
          key={a.label}
          variant="outline"
          onClick={() => say(a.label)}
          className={cn("h-auto flex-col items-start gap-0.5 px-3.5 py-2.5 text-left", large && "rounded-xl px-5 py-4")}
        >
          <span className={large ? "text-lg" : "text-sm"}>{a.label}</span>
          <span className={cn("font-normal text-muted-foreground", large ? "text-chat" : "text-ui")}>{a.description}</span>
        </Button>
      ))}
    </div>
  );
}

/// The reader's answer and replies, in their own bubbles.
export function Said({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const { said } = feed.of(post.id);
  if (!said.length) return null;
  return (
    <div className={cn("flex flex-col gap-2", className)}>
      {said.map((text, i) => (
        <div key={i} className="animate-in fade-in slide-in-from-bottom-1">
          <UserMessage text={text} />
        </div>
      ))}
    </div>
  );
}

/// The minute, as a ring that empties. Full and still while the reader writes.
export function Minute({ left }: { left: number }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <span role="img" aria-label={`Goes in ${left} seconds`} className="flex size-7 items-center justify-center text-muted-foreground">
          <svg viewBox="0 0 16 16" fill="none" strokeWidth={1.75} strokeLinecap="round" stroke="currentColor" className="size-4 -rotate-90">
            <path d="M14 8A6 6 0 1 1 2 8A6 6 0 1 1 14 8" className="opacity-25" />
            <path
              d="M14 8A6 6 0 1 1 2 8A6 6 0 1 1 14 8"
              pathLength={MINUTE}
              strokeDasharray={`${left} ${MINUTE}`}
              className="transition-[stroke-dasharray] duration-1000 ease-linear"
            />
          </svg>
        </span>
      </TooltipTrigger>
      <TooltipContent>Goes in {left}s. Writing keeps it here.</TooltipContent>
    </Tooltip>
  );
}

const QUIET = "text-ui font-normal text-muted-foreground";

/// A question has no like until it is answered, or it could be
/// liked and left with its agent still stopped.
export const likes = (post: Post, feed: Feed) => !asks(post) || feed.of(post.id).said.length > 0;

export function LikeIcon({ on }: { on: boolean }) {
  return (
    <Heart
      key={String(on)}
      data-icon="inline-start"
      className={cn(on && "animate-in fill-current text-destructive duration-300 zoom-in-50")}
    />
  );
}

/// Like and Reply, and the minute once there is one.
export function Actions({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const m = feed.of(post.id);
  return (
    <div data-actions="" className={cn("flex items-center gap-1", className)}>
      {likes(post, feed) && (
        <Button variant="ghost" size="sm" aria-pressed={m.liked} onClick={() => feed.like(post.id)} className={cn(QUIET, m.liked && "text-foreground")}>
          <LikeIcon on={m.liked} />
          {m.liked ? "Liked" : "Like"}
        </Button>
      )}
      <Button variant="ghost" size="sm" aria-expanded={m.replying} onClick={() => feed.reply(post.id)} className={QUIET}>
        <Reply data-icon="inline-start" />
        Reply
      </Button>
      {m.left !== null && (
        <span className="ml-auto">
          <Minute left={m.left} />
        </span>
      )}
    </div>
  );
}

/// The composer's card at a post's size, with its own mic and send.
export function ReplyBox({ post, feed, always, className }: { post: Post; feed: Feed; always?: boolean; className?: string }) {
  const m = feed.of(post.id);
  const input = useRef<HTMLInputElement>(null);
  const drawn = useRef(false);
  useEffect(() => {
    // A frame that starts on written words shows them at rest.
    if (m.replying && (drawn.current || !m.draft)) input.current?.focus({ preventScroll: true });
    drawn.current = true;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [m.replying]);
  if (!m.replying && !always) return null;
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (m.draft.trim()) feed.say(post.id, m.draft.trim());
      }}
      className={cn(
        "flex items-center gap-1 rounded-2xl border border-edge-surface bg-composer p-2 pl-4 shadow-[var(--shadow-composer,var(--shadow-surface))]",
        className,
      )}
    >
      <Input
        ref={input}
        value={m.draft}
        onChange={(e) => feed.write(post.id, e.target.value)}
        placeholder={post.bot ? `Reply to ${nameOf(post)}` : "Reply to this task"}
        aria-label={`Reply to ${nameOf(post)}`}
        className="h-7 min-w-0 flex-1 border-0 bg-transparent p-0 text-prompt shadow-none focus-visible:ring-0 md:text-prompt dark:bg-transparent"
      />
      <DictateControl
        state="idle"
        startedAt={null}
        savedAudio={null}
        onStart={noop}
        onStop={noop}
        onCancel={noop}
        onRetry={noop}
        onReveal={noop}
        canAgain={false}
        onAgain={noop}
      />
      <SendButton disabled={!m.draft.trim()} title="Send" />
    </form>
  );
}

/// Fades a post, then closes the room it took, so the next one slides up into
/// it. `held` stops it halfway, for the frame of one leaving.
export function Leaving({ on, held, children }: { on: boolean; held?: boolean; children: ReactNode }) {
  return (
    <div
      inert={on}
      className="grid"
      style={{
        gridTemplateRows: on ? (held ? "0.42fr" : "0fr") : "1fr",
        opacity: on ? (held ? 0.35 : 0) : 1,
        transition: `grid-template-rows ${LEAVE_MS - 120}ms cubic-bezier(.3,.7,.2,1) 120ms, opacity 180ms ease-out`,
      }}
    >
      <div className={cn("min-h-0", on && "overflow-hidden", on && held && "[&_[data-actions]]:invisible")}>{children}</div>
    </div>
  );
}

export function Empty() {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-1 pb-24 text-center">
      <div className="mb-4 flex gap-1.5">
        {Object.entries(BOTS).map(([id, bot]) => (
          <BotAvatar key={id} seed={id} avatar={bot.avatar} state="idle" className="block size-9" />
        ))}
      </div>
      <h2 className="text-lg font-medium tracking-tight">Nothing needs you</h2>
      <p className="text-chat text-muted-foreground">Your bots and tasks post here when they do.</p>
    </div>
  );
}
