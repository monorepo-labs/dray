import { Cpu, HardDrive, MemoryStick } from "lucide-react";
import type { ReactNode } from "react";

import BotAvatar from "@/components/BotAvatar";
import { CheckIcon, CloudIcon, LaptopIcon, MoonIcon } from "@/components/DrayIcons";
import { CardRow, IconTile, SettingsCard } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import Spinner from "@/components/ui/spinner";
import { IS_MAC } from "@/lib/platform";
import { serverName } from "@/lib/servers";
import { LOCAL } from "@/lib/transport";
import { cn } from "@/lib/utils";

/// Settings › Cloud before the reader subscribes (Paper, "Cloud · C2", with
/// C1's title): the same 2 AM message to a bot on this machine and on Cloud,
/// what changes when the laptop is shut, and the plan.

const TITLE = "Reach your bots any time, even with your computer off";

export default function CloudBotsIntro({
  price,
  disabled,
  waiting,
  onSubscribe,
}: {
  /// "$12".
  price: string;
  disabled: boolean;
  waiting: boolean;
  onSubscribe: () => void;
}) {
  const here = serverName(LOCAL);
  return (
    <>
      <div className="flex flex-col gap-5 rounded-xl bg-[var(--settings-card,var(--card))] px-4 pt-4 pb-6">
        <div className="flex gap-3">
          <Panel
            icon={<LaptopIcon className="size-3.5 text-muted-foreground" />}
            name={here}
            state={
              <>
                <MoonIcon className="size-3 text-muted-foreground" />
                <span className="text-muted-foreground">Asleep</span>
              </>
            }
          >
            <div className="flex h-5 items-center gap-1.5 text-xs text-muted-foreground">
              <MoonIcon className="size-3 opacity-70" />
              Waiting for your {IS_MAC ? "Mac" : "computer"}
            </div>
          </Panel>
          <Panel
            icon={<CloudIcon className="size-3.5" />}
            name="Cloud"
            state={
              <>
                <span className="size-1.5 shrink-0 rounded-full bg-accent-add" />
                Awake
              </>
            }
          >
            <div className="flex items-start gap-2">
              <BotAvatar seed="Developer" avatar={{ shape: "nub", hue: 250 }} still className="size-6 shrink-0" />
              <div className="flex flex-col gap-1">
                <span className="text-xs font-medium text-muted-foreground">Developer</span>
                <span className="text-ui">Yes. All 412 tests passed and it is live.</span>
              </div>
            </div>
          </Panel>
        </div>
        <div className="flex flex-col gap-2 px-2">
          <h3 className="text-xl font-medium tracking-[-0.02em]">{TITLE}</h3>
          <p className="text-sm text-muted-foreground">
            On {here} a bot sleeps with your laptop. On Cloud it is always on, so you can reach it from your phone any time and its routines run on schedule.
          </p>
        </div>
      </div>

      <div className="flex flex-col rounded-xl bg-[var(--settings-card,var(--card))]">
        <div className="flex h-9 items-center px-4">
          <span className="flex-1" />
          <Column icon={<LaptopIcon className="size-3.5" />} muted>
            {here}
          </Column>
          <Column icon={<CloudIcon className="size-3.5" />}>Cloud</Column>
        </div>
        <Compare label="Laptop closed" here="Bots stop" cloud="Still available" />
        <Compare label="Routines overnight" here="Skipped" cloud="On time" />
        <Compare label="Start tasks on Sandbox" here="Waits" cloud="Answered" />
      </div>

      <SettingsCard>
        <CardRow
          icon={
            <IconTile>
              <CloudIcon />
            </IconTile>
          }
          title={
            <span className="flex items-baseline gap-1.5">
              Bots
              <span className="font-normal text-muted-foreground">{price} a month + tax</span>
            </span>
          }
          detail={
            <span className="flex items-center gap-3">
              <Spec icon={<Cpu />}>2 vCPU</Spec>
              <Spec icon={<MemoryStick />}>4 GB</Spec>
              <Spec icon={<HardDrive />}>20 GB</Spec>
            </span>
          }
        >
          <Button size="sm" disabled={disabled || waiting} onClick={onSubscribe}>
            {waiting && <Spinner className="size-3.5" />}
            Subscribe
          </Button>
        </CardRow>
      </SettingsCard>
    </>
  );
}

/// One machine's side of the 2 AM message: its name and state, the message,
/// and what came back.
function Panel({ icon, name, state, children }: { icon: ReactNode; name: string; state: ReactNode; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-4 rounded-lg border border-foreground/[0.06] bg-popover p-4">
      <div className="flex h-6 items-center gap-2">
        {icon}
        <span className="flex-1 truncate text-ui font-medium">{name}</span>
        <span className="flex h-6 shrink-0 items-center gap-1.5 rounded-xl border border-foreground/[0.06] px-2 text-xs font-medium">{state}</span>
      </div>
      <div className="flex flex-col gap-3">
        <span className="text-center text-xs text-muted-foreground">2:14 AM</span>
        <div className="flex justify-end">
          <span className="max-w-46 rounded-[14px] bg-muted px-3 py-2 text-ui">Did the nightly deploy pass?</span>
        </div>
        {children}
      </div>
    </div>
  );
}

function Column({ icon, muted, children }: { icon: ReactNode; muted?: boolean; children: ReactNode }) {
  return (
    <span className={cn("flex w-40 shrink-0 items-center gap-1.5 text-xs font-medium", muted && "text-muted-foreground")}>
      {icon}
      {children}
    </span>
  );
}

function Compare({ label, here, cloud }: { label: string; here: string; cloud: string }) {
  return (
    <div className="flex h-11 items-center border-t border-background px-4">
      <span className="flex-1 text-ui">{label}</span>
      <span className="flex w-40 shrink-0 items-center gap-1.5 text-ui text-muted-foreground">
        <span className="size-3.5 shrink-0 rounded-full border-2 border-foreground/15" />
        {here}
      </span>
      <span className="flex w-40 shrink-0 items-center gap-1.5 text-ui font-medium">
        <span className="flex size-3.5 shrink-0 items-center justify-center rounded-full bg-accent-add text-white">
          <CheckIcon className="size-2.5" />
        </span>
        {cloud}
      </span>
    </div>
  );
}

function Spec({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <span className="flex items-center gap-1 [&>svg]:size-3">
      {icon}
      {children}
    </span>
  );
}
