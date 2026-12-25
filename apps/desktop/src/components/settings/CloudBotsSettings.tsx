import { ArrowUpRight, ChevronDown } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import AgentIcon from "@/components/AgentIcon";
import AgentSignIn from "@/components/AgentSignIn";
import CloudBotsIntro from "@/components/settings/CloudBotsIntro";
import CloudBotsSetup from "@/components/settings/CloudBotsSetup";
import { CloudIcon, ServersIcon } from "@/components/DrayIcons";
import GitHubIcon from "@/components/GitHubIcon";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import Spinner from "@/components/ui/spinner";
import AddAgentMenu, { MORE_AGENTS, moreAgentsOn } from "@/components/settings/AddAgentMenu";
import {
  buyHours,
  type CloudBots,
  harnessOfSignIn,
  manageBots,
  retryCloudBots,
  SIGN_IN_AGENTS,
  keptSignIns,
  signedIn,
  type SignInAgent,
  type SignIns,
  signInLabel,
  subscribe,
  useCloudBots,
} from "@/lib/cloudBots";
import { serverOfBot, useBots } from "@/lib/bots";
import { useCloud } from "@/lib/cloud";
import { useServers } from "@/lib/servers";
import { askSignIn } from "@/lib/signInNudge";
import type { ServerId } from "@/lib/transport";
import type { SessionIndexItem } from "@/types/events";

/// Settings › Cloud while Cloud is for bots alone (#1862): the plan, its
/// hours and more of them, and who the bots' machine is signed in as. Paid
/// with no bot on Cloud yet, the setup steps lead instead of the machine.
export default function CloudBotsSettings({ onOpenChat }: { onOpenChat: (chat: SessionIndexItem) => void }) {
  const { bots, error } = useCloudBots();
  const machine = useServers().find((s) => s.cloudBot);
  const hasBot = useBots().some((b) => machine && serverOfBot(b) === machine.id);
  // Held while Create or Move runs: the bot lands on Cloud before its chat
  // opens, and the steps going first left the page blank-faced for seconds.
  const [adding, setAdding] = useState(false);
  const { on: listed } = useCloud();
  if (error?.includes("signed_out")) return <SignedOut />;
  if (!bots) {
    return error ? (
      <div className="flex items-center gap-2 px-1">
        <p className="min-w-0 flex-1 text-ui break-words text-destructive">{error}</p>
        <Button variant="outline" size="sm" onClick={() => void retryCloudBots()}>
          Retry
        </Button>
      </div>
    ) : null;
  }
  // Not before the machines are listed: the steps make one where none shows.
  const setup = !!bots.plan && listed && (!hasBot || adding);
  return (
    <>
      {setup && <CloudBotsSetup onOpenChat={onOpenChat} onAdding={setAdding} />}
      <PlanSection bots={bots} />
      {bots.plan && <HoursSection bots={bots} />}
      {!setup && <MachineSection />}
    </>
  );
}

function SignedOut() {
  return (
    <SettingsCard>
      <CardRow icon={<IconTile dim><CloudIcon /></IconTile>} title="Signed out" dim>
        <Button size="sm" onClick={askSignIn}>
          Sign in
        </Button>
      </CardRow>
    </SettingsCard>
  );
}

const shortDate = (iso: string) => new Date(iso).toLocaleDateString(undefined, { month: "short", day: "numeric" });
const hoursOf = (n: number) => `${Math.floor(n).toLocaleString("en-US")} h`;
const usd = (cents: number) => `$${cents % 100 ? (cents / 100).toFixed(2) : cents / 100}`;

function PlanSection({ bots }: { bots: CloudBots }) {
  const [waiting, setWaiting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const start = () => {
    setWaiting(true);
    setError(null);
    subscribe()
      .catch((e) => setError(String(e)))
      .finally(() => setWaiting(false));
  };
  const plan = bots.plan;
  const hours = bots.hours;
  if (!plan) {
    return (
      <>
        <CloudBotsIntro price={usd(bots.priceCents)} disabled={!bots.payments || !bots.org} waiting={waiting} onSubscribe={start} />
        {error && <p className="px-1 text-ui break-words text-destructive">{error}</p>}
      </>
    );
  }
  return (
    <SettingsSection title="Plan">
      <SettingsCard>
        <CardRow
          icon={<IconTile><CloudIcon /></IconTile>}
          title={`${plan.name} · ${usd(bots.priceCents)} a month`}
          detail={`${plan.ends ? "Ends" : "Renews"} ${shortDate(plan.periodEnd)}`}
        >
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setError(null);
              void manageBots().catch((e) => setError(String(e)));
            }}
          >
            Manage
            <ArrowUpRight className="text-muted-foreground" />
          </Button>
        </CardRow>
        {hours && (
          <div className="flex flex-col gap-2 p-3">
            <div className="flex items-baseline gap-1 text-ui">
              <span className="text-2xl font-semibold tracking-[-0.02em]">{hoursOf(hours.used)}</span>
              <span className="text-muted-foreground">/ {hoursOf(hours.included)}</span>
            </div>
            <div className="h-1.5 overflow-hidden rounded-[3px] bg-foreground/10">
              <div
                className="h-full rounded-[3px] bg-foreground"
                style={{ width: `${Math.min(100, (hours.used / Math.max(1, hours.included)) * 100)}%` }}
              />
            </div>
          </div>
        )}
      </SettingsCard>
      {error && <p className="px-1 text-ui break-words text-destructive">{error}</p>}
    </SettingsSection>
  );
}

/// Hours past the plan's, bought as credit and spent at the machine's rate.
function HoursSection({ bots }: { bots: CloudBots }) {
  const [error, setError] = useState<string | null>(null);
  return (
    <SettingsSection title="Extra hours">
      <SettingsCard>
        <CardRow icon={<IconTile><CloudIcon /></IconTile>} title={hoursOf(bots.hours?.extra ?? 0)}>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button size="sm" disabled={!bots.payments} className="gap-1">
                Buy hours
                <ChevronDown className="size-3.5" strokeWidth={2.4} />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-44">
              {bots.creditDollars.map((dollars) => (
                <DropdownMenuItem
                  key={dollars}
                  className="gap-3 text-ui"
                  onSelect={() => {
                    setError(null);
                    void buyHours(dollars).catch((e) => setError(String(e)));
                  }}
                >
                  <span className="flex-1">{hoursOf((dollars * 100) / bots.centsPerHour)}</span>
                  <span className="text-muted-foreground">${dollars}</span>
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        </CardRow>
      </SettingsCard>
      {error && <p className="px-1 text-ui break-words text-destructive">{error}</p>}
    </SettingsSection>
  );
}

/// The machine the bots share, and each agent's sign-in on it: Claude Code,
/// Codex and GitHub always, any other agent once signed in there, and Add
/// agent for the rest, as Settings › Sandboxes has it.
function MachineSection() {
  const machine = useServers().find((s) => s.cloudBot);
  const server = machine?.id ?? null;
  const [who, setWho] = useState<SignIns | null>(() => (server ? keptSignIns(server) : null));
  const [open, setOpen] = useState<SignInAgent | null>(null);
  const connected = machine?.status === "connected";
  // Asleep, it answers nothing, so the rows keep what it last said; reading
  // never wakes it. They catch up as it connects, which a sign-in brings about.
  const read = useCallback(() => {
    if (!server) return;
    if (!connected) setWho(keptSignIns(server));
    else void signedIn(server).then(setWho);
  }, [server, connected]);
  useEffect(read, [read]);
  if (!machine) return null;
  const added = MORE_AGENTS.filter((a) => who?.[a.id]);
  const rows: SignInAgent[] = [...SIGN_IN_AGENTS.map((a) => a.agent), ...added.map((a) => a.id)];
  return (
    <SettingsSection
      title="Machine"
      action={<AddAgentMenu agents={moreAgentsOn(machine).filter((a) => !added.includes(a))} onPick={setOpen} />}
    >
      <SettingsCard>
        <CardRow icon={<IconTile><ServersIcon /></IconTile>} title={machine.name} detail="2 vCPU · 4 GB · 20 GB" />
      </SettingsCard>
      <SignInRows server={machine.id} who={who} reading={connected} rows={rows} open={open} setOpen={setOpen} onSignedIn={read} />
    </SettingsSection>
  );
}

function SignInRows({
  server,
  who,
  reading,
  rows,
  open,
  setOpen,
  onSignedIn,
}: {
  server: ServerId;
  who: SignIns | null;
  /// A read is coming: false while asleep, where nothing known means nothing shown.
  reading: boolean;
  rows: SignInAgent[];
  open: SignInAgent | null;
  setOpen: (agent: SignInAgent | null) => void;
  onSignedIn: () => void;
}) {
  return (
    <SettingsCard>
      {rows.map((agent) => (
        <CardRow
          key={agent}
          icon={
            <IconTile>
              {agent === "gh" ? <GitHubIcon className="size-4" /> : <AgentIcon harness={harnessOfSignIn(agent)!} brand className="size-4" />}
            </IconTile>
          }
          title={signInLabel(agent)}
          detail={who === null ? reading && <Spinner className="size-3" /> : (who[agent] ?? "Not signed in")}
        >
          <Button variant="outline" size="sm" onClick={() => setOpen(agent)}>
            {who?.[agent] ? "Sign in again" : "Sign in"}
          </Button>
        </CardRow>
      ))}
      <AgentSignIn
        server={server}
        agent={open}
        onClose={(done) => {
          setOpen(null);
          if (done) onSignedIn();
        }}
      />
    </SettingsCard>
  );
}
