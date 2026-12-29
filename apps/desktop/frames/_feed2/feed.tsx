// The second round: a reply is only a message, so it never answers a prompt,
// and nothing on a post shows the time it has left.
import { useEffect, useState, type ReactNode } from "react";
import { Reply } from "lucide-react";

import Counts from "@/components/changes/Counts";
import { Markdown } from "@/components/chat/Markdown";
import PermissionRequest from "@/components/chat/PermissionRequest";
import QuestionRequest from "@/components/chat/QuestionRequest";
import PrStateIcon from "@/components/PrStateIcon";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import type { Post } from "../_feed/data";
import { asks, LikeIcon, MINUTE, type Mine as FirstMine } from "../_feed/feed";

export type Mine = FirstMine & {
  /// The option picked, or Skipped. Only this closes a prompt.
  answer: string | null;
  /// What is being typed under "Something else…".
  other: string;
};
const FRESH: Mine = { liked: false, said: [], replying: false, draft: "", left: null, leaving: false, answer: null, other: "" };
const LEAVE_MS = 420;

export type Start = Record<string, Partial<Mine>>;

export function useFeed(posts: Post[], start: Start = {}, still = false) {
  const [mine, setMine] = useState<Record<string, Mine>>(() =>
    Object.fromEntries(posts.map((p) => [p.id, { ...FRESH, ...start[p.id] }])),
  );
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const open = (id: string, m: Mine) => asks(posts.find((p) => p.id === id)!) && m.answer === null;
  const patch = (id: string, next: (m: Mine) => Partial<Mine>) =>
    setMine((all) => ({ ...all, [id]: { ...all[id], ...next(all[id]) } }));

  useEffect(() => {
    if (still) return;
    const clock = setInterval(() => {
      setMine((all) => {
        const next = { ...all };
        for (const [id, m] of Object.entries(all)) {
          if (m.left === null || m.leaving || m.draft.trim()) continue;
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
    waiting: shown.filter((p) => (asks(p) ? open(p.id, mine[p.id]) : !mine[p.id].liked && !mine[p.id].said.length && !mine[p.id].leaving)).length,
    asking: shown.filter((p) => open(p.id, mine[p.id])).map((p) => p.bot ?? p.id),
    of: (id: string) => mine[id],
    open: (id: string) => open(id, mine[id]),
    like: (id: string) =>
      patch(id, (m) => ({ liked: !m.liked, left: m.liked && !m.said.length && !m.answer ? null : MINUTE })),
    answer: (id: string, answer: string) => patch(id, () => ({ answer, other: "", left: MINUTE })),
    writeOther: (id: string, other: string) => patch(id, () => ({ other })),
    /// A message to the bot or task. A prompt still open stays, since its agent
    /// is still stopped on it.
    say: (id: string, text: string) =>
      patch(id, (m) => ({ said: [...m.said, text], draft: "", replying: false, left: open(id, m) ? null : MINUTE })),
    /// Goes now, and nobody is told.
    read: (id: string) => patch(id, () => ({ left: 0, leaving: true })),
    reply: (id: string) => patch(id, (m) => ({ replying: !m.replying })),
    write: (id: string, draft: string) => patch(id, (m) => ({ draft, left: m.left === null ? null : MINUTE })),
  };
}
export type Feed = ReturnType<typeof useFeed>;

/// What the post says: its text, or what a permission prompt is for.
export function Words({ post, large }: { post: Post; large?: boolean }) {
  const text = post.text ?? post.permission?.description;
  if (!text) return null;
  return (
    <div className={cn(large ? "[&_p]:text-2xl! [&_p]:leading-snug! [&_p]:tracking-tight" : "[&_p]:text-base! [&_p]:leading-normal!")}>
      <Markdown>{text}</Markdown>
    </div>
  );
}

/// The command or the options, there until one is picked, whatever is written
/// in the meantime. `children` end the row Allow and Deny sit on.
export function Ask({ post, feed, large, className, children }: { post: Post; feed: Feed; large?: boolean; className?: string; children?: ReactNode }) {
  const open = feed.open(post.id);
  if (post.permission)
    return (
      <div className={cn("flex flex-col gap-3", className)}>
        <p className={cn("overflow-x-auto rounded-xl bg-muted/50 px-3.5 py-2.5 font-mono whitespace-pre", large ? "py-4 text-sm" : "text-xs")}>
          {post.permission.command}
        </p>
        {open && (
          <div className="flex items-end gap-1">
            <PermissionRequest
              description=""
              argument={null}
              options={post.permission.options}
              onRespond={(id) => feed.answer(post.id, post.permission!.options.find((o) => o.id === id)!.label)}
              className={cn(
                "min-w-0 rounded-none border-0 bg-transparent p-0 shadow-none [&>div]:mt-0 [&>p]:hidden",
                large && "[&_button]:h-9 [&_button]:px-3.5 [&_button]:text-sm",
              )}
            />
            {children}
          </div>
        )}
      </div>
    );
  if (post.questions)
    return open ? (
      <div className={cn("[&_[data-slot=questionnaire-title]]:mb-2.5! [&_[data-slot=questionnaire-title]]:font-normal! [&_[data-slot=questionnaire-title]]:text-base! [&>div]:max-w-none", className)}>
        <QuestionRequest
          requestId={`${post.id}-2`}
          questions={post.questions}
          onAnswer={(a) => feed.answer(post.id, Object.values(a).join(", ") || "Skipped")}
          autoFocus={false}
        />
      </div>
    ) : (
      <p className={cn("text-base", className)}>{post.questions[0].question}</p>
    );
  if (!post.answers || !open) return null;
  return (
    <div className={cn("flex flex-col gap-1.5", className)}>
      {post.answers.map((a) => (
        <Button
          key={a.label}
          variant="secondary"
          onClick={() => feed.answer(post.id, a.label)}
          className={cn(
            "h-auto min-h-11 justify-start gap-2.5 rounded-xl bg-muted/50 px-3.5 py-2 text-left whitespace-normal shadow-none hover:bg-muted",
            large && "min-h-14 px-5 text-base",
          )}
        >
          {a.label}
          <span className="font-normal text-muted-foreground">{a.description}</span>
        </Button>
      ))}
      <Other post={post} feed={feed} large={large} />
    </div>
  );
}

/// The last option, typed: what the app's own card calls "Something else…". It
/// is drawn as an option and sent by a button that says Answer, so it never
/// reads as the reply box under it.
function Other({ post, feed, large }: { post: Post; feed: Feed; large?: boolean }) {
  const text = feed.of(post.id).other;
  const send = () => text.trim() && feed.answer(post.id, text.trim());
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}
      className={cn("flex min-h-11 items-center gap-2 rounded-xl border border-transparent bg-muted/50 pr-2 transition-colors focus-within:bg-muted hover:bg-muted", large && "min-h-14")}
    >
      <textarea
        rows={1}
        value={text}
        placeholder="Something else…"
        aria-label="Another answer"
        onChange={(e) => feed.writeOther(post.id, e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
          e.preventDefault();
          send();
        }}
        className={cn(
          "max-h-40 min-w-0 flex-1 resize-none bg-transparent py-2.5 pl-3.5 text-sm outline-none field-sizing-content placeholder:text-muted-foreground",
          large && "pl-5 text-base",
        )}
      />
      {text.trim() && (
        <Button type="submit" size="sm" className="animate-in fade-in">
          Answer
        </Button>
      )}
    </form>
  );
}

/// Like and Reply as their glyphs, on the words' own edge. What the post has
/// left to say sits at the other end: its pull request, or Skip.
export function Actions({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  const m = feed.of(post.id);
  const open = feed.open(post.id);
  return (
    <div data-actions="" className={cn("-ml-2 flex items-center gap-1 text-muted-foreground", className)}>
      {!open && (
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon" aria-label="Like" aria-pressed={m.liked} onClick={() => feed.like(post.id)} className="[&_svg]:size-[18px]">
              <LikeIcon on={m.liked} />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Like</TooltipContent>
        </Tooltip>
      )}
      <ReplyButton post={post} feed={feed} />
      {open && post.answers && <Skip post={post} feed={feed} className="-mr-2.5 ml-auto" />}
      <PullRequest post={post} className="ml-auto" />
    </div>
  );
}

export function ReplyButton({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Reply"
          aria-expanded={feed.of(post.id).replying}
          onClick={() => feed.reply(post.id)}
          className={cn("text-muted-foreground [&_svg]:size-[18px]", className)}
        >
          <Reply />
        </Button>
      </TooltipTrigger>
      <TooltipContent>Reply</TooltipContent>
    </Tooltip>
  );
}

export function Skip({ post, feed, className }: { post: Post; feed: Feed; className?: string }) {
  return (
    <Button variant="ghost" size="sm" onClick={() => feed.answer(post.id, "Skipped")} className={cn("text-ui font-normal text-muted-foreground", className)}>
      Skip
    </Button>
  );
}

export function PullRequest({ post, className }: { post: Post; className?: string }) {
  if (!post.pr) return null;
  return (
    <span className={cn("flex items-center gap-1.5 text-ui text-muted-foreground tabular-nums", className)}>
      <PrStateIcon pr={{ state: "OPEN", isDraft: false }} strokeWidth={1.5} />
      <Button variant="ghost" className="h-auto rounded-sm border-0 p-0 text-ui font-normal hover:bg-transparent hover:underline dark:hover:bg-transparent">
        #{post.pr.number}
      </Button>
      <Counts added={post.pr.added} removed={post.pr.removed} className="ml-1" />
    </span>
  );
}
