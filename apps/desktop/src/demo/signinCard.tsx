import { mockIPC } from "@tauri-apps/api/mocks";
import React, { type ReactNode } from "react";
import ReactDOM from "react-dom/client";

import EventRow from "@/components/chat/EventRow";
import { SecretCard } from "@/components/chat/SecretRequest";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { SecretPartiesContext, type SecretParties } from "@/hooks/useSecretParties";
import type { SecretRequestedPayload } from "@/lib/transcript";
import type { AgentEvent } from "@/types/events";
import "../App.css";

/// The three sign-in cards `dray secret signin` draws (a device code, a link
/// alone, a code pasted back), in a task's own chat and in its bot's, and the
/// lines a closed one leaves. The server is faked in the page: answering
/// waits as the round trip would and changes nothing else.

const TASK = "01a21700-demo-task-sign-in";
const BOT = { id: "01a213f2-8a97-775f-b633-8793b2e29311", title: "Dray Bot", avatar: { shape: "round", hue: 210 } };

const parties: SecretParties = {
  botOf: () => BOT,
  open: (party) => console.info("open", party.title),
};

mockIPC(async (cmd) => {
  if (cmd === "answer_secret_requests") await new Promise((r) => setTimeout(r, 600));
  return null;
});

const ask = (over: Partial<SecretRequestedPayload>): SecretRequestedPayload => ({
  type: "secret_requested",
  requestId: "q",
  name: "GITHUB_SIGNIN",
  reason: "So gh can push the branch and open the PR.",
  url: "https://github.com/login/device",
  signIn: { service: "GitHub", code: "2F14-494A" },
  ...over,
});

const remote = { sessionId: TASK, title: "Fix the flaky worktree test", machine: "boat-dray", machineId: "boat", requestId: "r1" };

let seq = 0;
const line = (payload: unknown): AgentEvent =>
  ({ id: `e${seq}`, sessionId: TASK, harness: "claude_code", seq: seq++, ts: "", turnId: null, subagent: null, payload }) as AgentEvent;
const answered = (outcome: string, service: string, extra: Record<string, unknown> = {}) =>
  line({ type: "secret_answered", requestId: `a${seq}`, name: `${service.toUpperCase()}_SIGNIN`, outcome, signIn: service, ...extra });
const LINES: { label: string; event: AgentEvent }[] = [
  { label: "Done", event: answered("signed_in", "GitHub") },
  { label: "Code pasted back", event: answered("saved", "Claude") },
  { label: "Declined", event: answered("declined", "Vercel") },
  { label: "Done, for a task elsewhere", event: answered("signed_in", "GitHub", { task: remote }) },
  {
    label: "The task's own line, asked in its bot's chat",
    event: line({ type: "secret_requested", requestId: "b", name: "GITHUB_SIGNIN", reason: "", bot: true, signIn: { service: "GitHub" } }),
  },
];

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3 px-6">
      <h2 className="border-t border-border pt-4 text-ui font-medium">{title}</h2>
      {children}
    </section>
  );
}

function Demo() {
  return (
    <TooltipProvider>
      <SecretPartiesContext value={parties}>
        <div className="mx-auto flex max-w-3xl flex-col gap-8 px-0 py-10 pb-40">
          <h1 className="px-6 text-lg font-medium">Sign-in card</h1>
          <Section title="Device code">
            <SecretCard sessionId={TASK} asks={[ask({})]} autoFocus={false} />
          </Section>
          <Section title="Device code, in the bot's chat">
            <SecretCard sessionId={TASK} asks={[ask({ requestId: "q2", task: remote })]} autoFocus={false} />
          </Section>
          <Section title="Link only">
            <SecretCard
              sessionId={TASK}
              asks={[
                ask({
                  requestId: "q3",
                  name: "VERCEL_SIGNIN",
                  reason: "So vercel can deploy apps/docs.",
                  url: "https://vercel.com/oauth/device?user_code=XKCD-1234",
                  signIn: { service: "Vercel" },
                }),
              ]}
              autoFocus={false}
            />
          </Section>
          <Section title="Code pasted back">
            <SecretCard
              sessionId={TASK}
              asks={[
                ask({
                  requestId: "q4",
                  name: "CLAUDE_SIGNIN",
                  reason: "So Claude Code can run on boat-dray.",
                  url: "https://claude.ai/oauth/authorize?code=true",
                  signIn: { service: "Claude", paste: true },
                }),
              ]}
              autoFocus={false}
            />
          </Section>
          <Section title="Lines a closed card leaves">
            <div className="flex flex-col gap-4">
              {LINES.map((r) => (
                <div key={r.event.id} className="flex flex-col gap-1">
                  <span className="text-[11px] tracking-wide text-muted-foreground/70 uppercase">{r.label}</span>
                  <EventRow event={r.event} resultByCallId={new Map()} />
                </div>
              ))}
            </div>
          </Section>
        </div>
        <DemoThemeBar />
      </SecretPartiesContext>
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
