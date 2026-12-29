// Feed from elsewhere in the app: the row, and what it wears when posts wait.
import type { ReactNode } from "react";
import { ChevronDown, Plus } from "lucide-react";

import BotAvatar from "@/components/BotAvatar";
import { BotBubble } from "@/components/chat/BotTranscript";
import { Markdown } from "@/components/chat/Markdown";
import UserMessage from "@/components/chat/UserMessage";
import DictateControl from "@/components/composer/DictateControl";
import SendButton from "@/components/composer/SendButton";
import { IssuesIcon, NewBotIcon, NewTaskIcon, PullsIcon } from "@/components/icons/SidebarIcons";
import { ItemTab } from "@/components/layout/ViewTabs";
import { Button } from "@/components/ui/button";
import { Kbd, KbdGroup } from "@/components/ui/kbd";
import { TooltipProvider } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import { BOTS, LAUNCH } from "./data";
import Shell, { FeedIcon, FeedRow } from "./shell";
import { LaunchShot } from "./shots";

const noop = () => {};

export function Composer() {
  return (
    <div className="mx-auto w-full max-w-3xl px-6 pb-3">
      <div className="flex items-center gap-1 rounded-2xl border border-edge-surface bg-composer px-3 py-3 shadow-[var(--shadow-composer,var(--shadow-surface))]">
        <span className="flex-1 px-1 py-1 text-prompt text-muted-foreground">Follow-up. @bots. /skills. &amp;tasks.</span>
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
        <SendButton disabled title="Send" />
      </div>
      <div className="flex items-center gap-0.5 px-1 pt-1.5">
        <Button variant="ghost" size="icon-sm" aria-label="Attach files" className="text-muted-foreground">
          <Plus />
        </Button>
        <Button variant="ghost" size="sm" className="gap-1 px-1.5 text-ui text-muted-foreground">
          Opus 5.5 · High
          <ChevronDown className="size-3" />
        </Button>
        <Button variant="ghost" size="sm" className="px-1.5 text-ui text-muted-foreground">
          Auto
        </Button>
      </div>
    </div>
  );
}

const Said = ({ children }: { children: string }) => (
  <BotBubble>
    <Markdown>{children}</Markdown>
  </BotBubble>
);

/// The Marketer's chat, with posts waiting on the feed.
export function FromAChat() {
  return (
    <Shell
      on="marketer"
      waiting={6}
      asking={["developer", "signin-test"]}
      tabs={
        <div role="tablist" data-flush="" className="absolute inset-y-0 left-[237px] flex w-[420px] items-center gap-0.5 self-stretch overflow-hidden pl-[3px]">
          <ItemTab
            icon={<BotAvatar seed="marketer" avatar={BOTS.marketer.avatar} still className="block size-4 shrink-0" />}
            label="Marketer"
            active
            strip
            onPick={noop}
          />
        </div>
      }
      footer={<Composer />}
    >
      <div className="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col justify-end gap-4 px-6 pb-6">
        <UserMessage text="Can you write the launch post for yearly plans?" />
        <Said>On it. I'll read what people wrote in about yearly billing first.</Said>
        <Said>34 people asked for it since June. Most didn't ask for a discount: they want one invoice instead of twelve. I'd open with that, and put the two free months second.</Said>
        <UserMessage text="Yes, open with the one invoice." />
        <BotBubble>
          <Markdown>{LAUNCH.text!}</Markdown>
          <div className="mt-2 mb-1 overflow-hidden rounded-xl border border-border">
            <LaunchShot />
          </div>
        </BotBubble>
      </div>
    </Shell>
  );
}

const ROW = "flex h-7 items-center gap-1 border border-transparent px-1.5 text-ui font-medium text-sidebar-foreground/80 [&_svg]:size-4 [&_svg]:opacity-80";
const OTHERS = [
  { Icon: NewTaskIcon, label: "New Task", key: "N" },
  { Icon: IssuesIcon, label: "Issues", key: "I" },
  { Icon: PullsIcon, label: "Pull requests", key: "P" },
  { Icon: NewBotIcon, label: "New bot", key: null },
];

function Strip({ on, waiting }: { on?: boolean; waiting: number }) {
  return (
    <div className="flex w-60 flex-col gap-px px-2 py-3">
      <FeedRow on={on} waiting={waiting} />
      {OTHERS.map(({ Icon, label, key }) => (
        <div key={label} className={ROW}>
          <Icon />
          {label}
          {key && (
            <KbdGroup className="ml-auto">
              <Kbd>⌘</Kbd>
              <Kbd>{key}</Kbd>
            </KbdGroup>
          )}
        </div>
      ))}
    </div>
  );
}

/// The sidebar folded to icons, where a count has no room: a bot row's own dot.
function Folded({ waiting }: { waiting: number }) {
  return (
    <div className="flex w-14 flex-col gap-px px-2 py-3">
      <Button variant="ghost" size="sm" aria-label={waiting ? `Feed, ${waiting} waiting for you` : "Feed"} className="relative w-full text-sidebar-foreground/80">
        <FeedIcon className="size-4" />
        {waiting > 0 && <span className="absolute top-0.5 right-2 size-2 rounded-full bg-accent-command ring-2 ring-background" />}
      </Button>
      {OTHERS.map(({ Icon, label }) => (
        <div key={label} className={cn(ROW, "justify-center")}>
          <Icon />
        </div>
      ))}
    </div>
  );
}

const State = ({ caption, children }: { caption: string; children: ReactNode }) => (
  <section className="flex flex-col gap-2.5">
    <h2 className="px-1 text-ui font-medium text-muted-foreground">{caption}</h2>
    <div className="w-fit rounded-2xl border border-border">{children}</div>
  </section>
);

export function RowStates() {
  return (
    <TooltipProvider>
      <main className="flex items-start gap-8 bg-background p-10 text-foreground">
        <State caption="Posts waiting">
          <Strip waiting={6} />
        </State>
        <State caption="Nothing waiting">
          <Strip waiting={0} />
        </State>
        <State caption="On the feed">
          <Strip on waiting={6} />
        </State>
        <State caption="Folded, waiting">
          <Folded waiting={6} />
        </State>
        <State caption="Folded">
          <Folded waiting={0} />
        </State>
      </main>
    </TooltipProvider>
  );
}
