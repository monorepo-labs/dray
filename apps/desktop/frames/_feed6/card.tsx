// The app's own question card at the Feed's sizes, in the chat it holds up.
import BotAvatar from "@/components/BotAvatar";
import { BotBubble } from "@/components/chat/BotTranscript";
import { Markdown } from "@/components/chat/Markdown";
import UserMessage from "@/components/chat/UserMessage";
import { ItemTab } from "@/components/layout/ViewTabs";
import type { Question } from "@/types/events";

import { BOTS } from "../_feed/data";
import { Composer } from "../_feed/reach";
import Shell from "../_feed/shell";
import type { Begun } from "../_feed3/questions";
import Questions from "./questions";
import { EVEN } from "./size";

const noop = () => {};

export default function InAChat({ asked, said, question, begun }: { asked: string; said: string; question: Question; begun?: Begun }) {
  return (
    <Shell
      on="developer"
      waiting={1}
      asking={["developer"]}
      tabs={
        <div role="tablist" data-flush="" className="absolute inset-y-0 left-[237px] flex w-[420px] items-center gap-0.5 self-stretch overflow-hidden pl-[3px]">
          <ItemTab
            icon={<BotAvatar seed="developer" avatar={BOTS.developer.avatar} still className="block size-4 shrink-0" />}
            label="Developer"
            active
            strip
            onPick={noop}
          />
        </div>
      }
      footer={<Composer />}
    >
      <div className="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col justify-end gap-4 px-6 pb-6">
        <UserMessage text={asked} />
        <BotBubble>
          <Markdown>{said}</Markdown>
        </BotBubble>
        <section className="flex max-w-md flex-col gap-2.5">
          <h2 className="text-chat font-medium whitespace-pre-line">{question.question}</h2>
          <Questions question={question} size={EVEN} keys begun={begun} onAnswer={noop} />
        </section>
      </div>
    </Shell>
  );
}
