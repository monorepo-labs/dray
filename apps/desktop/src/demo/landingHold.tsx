import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { flushSync } from "react-dom";

import Chat from "@/components/Chat";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { retireStreamingBlock, startStreamingBlock } from "@/hooks/useStreamingBlock";
import { provisionalId } from "@/lib/provisional";
import type { AgentEvent, SessionSnapshot } from "@/types/events";
import "../App.css";

/// The real `Chat` as a long reply lands under some work and the turn folds.
/// The question: does the line under the reader stay where it is, on every
/// frame? **Run check** asks it for 2, 5, 7 and 20 rows of work, with the
/// reader above the work, further above with all of it on screen, in it, in the
/// reply and at the end, then scrolled up in a bot chat. In each it also sends
/// from up the page, which must end at the end, and presses a quote as a turn
/// folds, which must reach the quoted message. The verdict goes in the window
/// title so a script can read it out of Safari too.

const SESSION = "demo-landing-hold";
const ROWS = [2, 5, 7, 20];
const READERS = ["above", "over", "inside", "reply", "end"] as const;
type Reader = (typeof READERS)[number];

let seq = 0;
const event = (payload: unknown): AgentEvent => ({
  id: `e${seq}`,
  sessionId: SESSION,
  harness: "claude_code",
  seq: seq++,
  ts: new Date(Date.now() - 600_000 + seq * 1000).toISOString(),
  turnId: null,
  subagent: null,
  payload: payload as AgentEvent["payload"],
});

const prompt = (text: string) =>
  event({ type: "user_message", text, images: [], issues: [], baseline: null, queued: false, from: null, cwd: null });
const said = (text: string) => event({ type: "assistant_text", block: null, text });
const done = (finalText: string | null) =>
  event({ type: "turn_completed", status: "success", stopReason: "end_turn", finalText, usage: null, durationMs: 1000, head: null, authFailed: false });

/// Sentences and commands by turns, so no two calls join into one row.
const work = (turn: number, rows: number) =>
  Array.from({ length: rows }, (_, i) =>
    i % 2
      ? [said(`Step ${turn}-${i} is a sentence.`)]
      : [
          event({ type: "tool_call_started", callId: `c${turn}-${i}`, name: "Bash", toolType: "shell", input: { command: `echo step-${turn}-${i}` }, rawInput: null, title: null }),
          event({ type: "tool_call_completed", callId: `c${turn}-${i}`, result: { text: "ok", isError: false, exitCode: 0, durationMs: null, structured: null, images: [] } }),
        ],
  ).flat();

const LINE = "It is long enough to wrap onto a second line, so the reply runs well past the height of the window it lands in.";
const reply = (turn: number) =>
  Array.from({ length: 30 }, (_, i) => `Part ${turn}-${i} of the reply. ${LINE}`).join("\n\n") + `\n\nThe end of ${turn}.`;

const snapshot = (events: AgentEvent[]) =>
  ({ events, olderBefore: null, sessionId: SESSION, harness: "claude_code", cwd: "/tmp", projectPath: "/tmp", branch: null, worktreeName: null, worktreeRemoved: false, title: "Demo", titleLocked: false }) as unknown as SessionSnapshot;

const frames = async (n: number) => {
  for (; n; n--) await new Promise(requestAnimationFrame);
};

const scroller = () => document.querySelector<HTMLElement>("[data-chat-box] .overflow-y-auto")!;

/// How far below the top of the view `text` is drawn, or null where it is not.
function topOf(text: string): number | null {
  const walker = document.createTreeWalker(scroller(), NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const at = node.data.indexOf(text);
    if (at < 0 || node.parentElement!.closest("[inert]")) continue;
    range.setStart(node, at);
    range.setEnd(node, at + text.length);
    const box = range.getBoundingClientRect();
    if (box.height) return box.top - scroller().getBoundingClientRect().top;
  }
  return null;
}

const noop = () => {};

function Demo() {
  const [events, setEvents] = useState<AgentEvent[]>([]);
  const [busy, setBusy] = useState(false);
  const [bot, setBot] = useState(false);
  const [verdict, setVerdict] = useState("");
  const [running, setRunning] = useState(true);

  /// One at a time: every run writes the same transcript and preview.
  const run = async (job: () => Promise<unknown>) => {
    setRunning(true);
    try {
      await job();
    } finally {
      setRunning(false);
    }
  };

  /// One turn landing under one reader. Answers how far their line went.
  const land = async (turn: number, rows: number, reader: Reader) => {
    const text = reply(turn);
    const before = [prompt("Earlier"), said(reply(0)), done(null), prompt(`Ask ${turn}`)];
    const steps = work(turn, rows);
    flushSync(() => (setBusy(true), setEvents([...before, ...steps.slice(0, -2)])));
    await frames(2);
    flushSync(() => setEvents([...before, ...steps]));
    startStreamingBlock(SESSION, { index: 0, type: "text", text, name: null, callId: null });
    await frames(30);

    const el = scroller();
    el.scrollTop = el.scrollHeight;
    await frames(3);
    // The first of these still drawn is the line that must not move.
    const lines = {
      above: [`Ask ${turn}`],
      over: [`Ask ${turn}`],
      inside: [`tep-${turn}-${rows - 2}`, `tep ${turn}-${rows - 1}`, `tep ${turn}-${rows - 2}`, `tep-${turn}-${rows - 1}`, `Part ${turn}-0 `],
      reply: [`Part ${turn}-4 `],
      end: [`The end of ${turn}.`],
    }[reader];
    const first = lines.find((line) => topOf(line) !== null)!;
    if (reader !== "end") {
      el.dispatchEvent(new WheelEvent("wheel", { deltaY: -1, bubbles: true }));
      // Above, with the turn before still at the top of the view.
      const down = { above: 60, over: el.clientHeight / 2, inside: 8, reply: 8 }[reader];
      el.scrollTop += topOf(first)! - down;
      await frames(4);
    }
    const from = new Map(lines.map((line) => [line, topOf(line)]));
    let worst = 0;
    const watch = async (n: number) => {
      for (; n; n--) {
        const line = lines.find((l) => from.get(l) != null && topOf(l) !== null);
        // Infinity, so a frame with nothing drawn stays the worst one.
        const moved = line ? topOf(line)! - from.get(line)! : Infinity;
        if (Math.abs(moved) > Math.abs(worst)) worst = moved;
        await frames(1);
      }
    };
    retireStreamingBlock(SESSION);
    flushSync(() => setEvents((all) => [...all, said(text)]));
    await watch(30);
    flushSync(() => (setBusy(false), setEvents((all) => [...all, done(text)])));
    await watch(20);
    return Math.round(worst * 10) / 10;
  };

  /// The reader sends from up the page. Answers how far short of the end they
  /// were left.
  const send = async (turn: number) => {
    await land(turn, 2, "above");
    // Between frames, as a key press is: in one, the resize observer pins again
    // before the scroll event is heard, and hides a send that left them there.
    await new Promise((r) => setTimeout(r, 5));
    flushSync(() => setEvents((all) => [...all, { ...prompt("Sent from up the page"), id: provisionalId() }]));
    await frames(10);
    const el = scroller();
    return el.scrollHeight - el.scrollTop - el.clientHeight;
  };

  /// The reader, at the end, presses a quote as the turn folds under them. The
  /// chat gets shorter there, which stops a glide the browser has under way.
  /// Answers how far from the middle the quoted message came to rest.
  const jump = async (turn: number) => {
    const text = reply(turn);
    const older = [prompt("Earlier"), said(reply(0)), done(null)];
    const quoted = prompt("The quoted one");
    const between = [said(reply(0)), done(null)];
    const ask = prompt(`Ask ${turn}`);
    ask.payload = { ...ask.payload, replyTo: { text: "The quoted one", eventId: quoted.id } } as AgentEvent["payload"];
    const all = [...older, quoted, ...between, ask, ...work(turn, 7), said(text)];
    flushSync(() => (setBusy(true), setEvents(all)));
    await frames(30);
    const el = scroller();
    el.scrollTop = el.scrollHeight;
    await frames(3);
    el.querySelector<HTMLElement>(`[data-event-id="${ask.id}"] button`)!.click();
    // The glide starts in the next frame. The fold lands right after it, before
    // the page has heard of any scroll: a frame later the glide survives it.
    await frames(1);
    await new Promise((r) => setTimeout(r, 0));
    flushSync(() => (setBusy(false), setEvents([...all, done(text)])));
    await new Promise((r) => setTimeout(r, 1800));
    const box = el.querySelector(`[data-event-id="${quoted.id}"]`)!.getBoundingClientRect();
    const view = el.getBoundingClientRect();
    return Math.round(box.top + box.height / 2 - view.top - view.height / 2);
  };

  const runCheck = async () => {
    const results: string[] = [];
    let turn = 1;
    for (const isBot of [false, true]) {
      flushSync(() => setBot(isBot));
      for (const rows of isBot ? [7] : ROWS) {
        for (const reader of READERS) {
          // A bot chat draws no work, and its working line comes back under a
          // landed reply, so its end does move.
          if (isBot && (reader === "inside" || reader === "end")) continue;
          const moved = await land(turn++, rows, reader);
          // The window's edges sit on whole pixels, each half a pixel out at most.
          const slack = reader === "end" ? 1.5 : 0.5;
          results.push(`${isBot ? "bot " : ""}${rows} ${reader}: ${Math.abs(moved) <= slack ? "held" : Number.isFinite(moved) ? `moved ${moved}px` : "gone"}`);
        }
      }
      const name = isBot ? "bot " : "";
      const short = await send(turn++);
      results.push(`${name}send: ${short <= 1 ? "held" : `${short}px short of the end`}`);
      const off = await jump(turn++);
      results.push(`${name}jump: ${Math.abs(off) <= 1 ? "held" : `${off}px off`}`);
    }
    const text = `${results.every((r) => r.endsWith("held")) ? "PASS" : "FAIL"} — ${results.join(", ")}`;
    setVerdict(text);
    document.title = text;
  };

  // `?run` starts the check on load, for a script driving Safari.
  useEffect(() => {
    const check = new URLSearchParams(location.search).has("run");
    // Cancelled on cleanup, or StrictMode's second mount starts a second one.
    const timer = setTimeout(() => void run(() => (check ? runCheck() : land(1, 7, "reply"))), 500);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <TooltipProvider>
      <div className="flex h-screen flex-col gap-3 p-6 pb-20">
        <div className="flex flex-wrap items-center gap-2">
          <h1 className="mr-2 text-lg font-medium">A reply landing under a reader</h1>
          {ROWS.map((rows) => (
            <Button key={rows} size="sm" variant="outline" disabled={running} onClick={() => void run(() => land(seq, rows, "reply"))}>
              {rows} rows
            </Button>
          ))}
          <Button size="sm" disabled={running} onClick={() => void run(runCheck)}>
            Run check
          </Button>
        </div>
        <p className="text-ui text-muted-foreground">{verdict}</p>
        <div className="min-h-0 flex-1 rounded-xl border border-border" data-chat-box>
          {events.length > 0 && (
            <Chat
              session={snapshot(events)}
              busy={busy}
              bot={bot}
              onOpenSubagent={noop}
              onOpenSession={noop}
              onOpenSubagentPanel={noop}
              onOpenPlan={noop}
              onRespondPermission={noop}
              onAnswerQuestions={noop}
            />
          )}
        </div>
      </div>
      <DemoThemeBar />
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
