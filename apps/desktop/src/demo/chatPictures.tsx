import React, { useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import { flushSync } from "react-dom";

import Chat from "@/components/Chat";
import { TabBody } from "@/components/RightPanel";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { cachedBytes, IMAGE_BUDGET_BYTES } from "@/lib/imageCache";
import { isPlaceholder, knownSize } from "@/lib/pictureSize";
import type { AgentEvent, SessionSnapshot } from "@/types/events";
import "../App.css";

/// The real `Chat` with two sessions full of 2880×1800 screenshots, the Tauri
/// bridge stubbed. The question: do pictures load by scroll position — near
/// ones drawn before they reach the screen, far ones let go — without the chat
/// moving, the pinned bottom slipping, a hidden pane or a switch back drawing
/// a frame of placeholders, or a viewer missing a picture far off screen?
/// **Run check** answers each, the verdict in the window title for a script
/// reading Safari. `?fresh` forgets every picture size first, as a new install.
///
/// `/pics/url-*` load through their URL, as attachments and `dray browser`
/// shots do; `/pics/read-*` are refused and read through `read_file`, as a
/// picture in `/tmp` is. C's `.svg` is a picture whose size the header reader
/// cannot learn, so it has no placeholder until it loads; with `?fresh` the
/// viewer leg checks it is still in its message's viewer.

if (new URLSearchParams(location.search).has("fresh")) localStorage.removeItem("dray.pictureSizes");

const W = 2880;
const H = 1800;
const DISTINCT = 6;

/// A screenshot-like picture: a bar, text runs, a noisy card, its number.
function drawPicture(n: number): Promise<Blob> {
  const canvas = document.createElement("canvas");
  canvas.width = W;
  canvas.height = H;
  const g = canvas.getContext("2d")!;
  const grad = g.createLinearGradient(0, 0, 0, H);
  grad.addColorStop(0, "#fafafa");
  grad.addColorStop(1, `hsl(${n * 60}, 40%, 85%)`);
  g.fillStyle = grad;
  g.fillRect(0, 0, W, H);
  g.fillStyle = "#222428";
  g.fillRect(0, 0, W, 110);
  g.fillStyle = "#fff";
  g.font = "bold 80px sans-serif";
  g.fillText(`Picture ${n}`, 40, 85);
  g.fillStyle = "#4a4d55";
  for (let line = 0; line < 30; line++) {
    for (let x = 600; x < 2700; x += 160) g.fillRect(x, 200 + line * 50, 40 + ((x * 7 + line * 13) % 110), 18);
  }
  const card = g.createImageData(1000, 640);
  for (let i = 0; i < card.data.length; i += 4) {
    card.data[i] = (n * 40 + (i % 255)) & 255;
    card.data[i + 1] = Math.random() * 255;
    card.data[i + 2] = 120;
    card.data[i + 3] = 255;
  }
  g.putImageData(card, 1700, 300);
  return new Promise((done) => canvas.toBlob((b) => done(b!), "image/png"));
}

const blobs = new Map<number, Promise<Blob>>();
const blob = (n: number) => {
  const k = n % DISTINCT;
  if (!blobs.has(k)) blobs.set(k, drawPicture(k + 1));
  return blobs.get(k)!;
};
const urls = new Map<string, string>();
let reads = 0;

const numberOf = (path: string) => Number(/(\d+)(?:-\d)?\.png$/.exec(path)?.[1] ?? 0);

// Each path its own object URL, so the webview holds each as its own resource,
// as it does distinct files.
async function prepare(paths: string[]) {
  for (const path of paths.filter((p) => p.includes("/url-"))) {
    if (!urls.has(path)) urls.set(path, URL.createObjectURL(await blob(numberOf(path))));
  }
}

(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  convertFileSrc: (path: string) => urls.get(path) ?? `/demo-refused${path}`,
  // `read_file` is answered by the app itself, so it arrives bare.
  invoke: async (cmd: string, args: { path?: string }) => {
    if (cmd !== "read_file") throw new Error(`demo: nothing stubbed for ${cmd}`);
    reads++;
    if (args.path?.endsWith(".svg")) return { kind: "image", dataUrl: `data:image/svg+xml;base64,${btoa(DIAGRAM)}` };
    const b = await blob(numberOf(args.path ?? ""));
    const dataUrl = await new Promise<string>((done) => {
      const r = new FileReader();
      r.onload = () => done(r.result as string);
      r.readAsDataURL(b);
    });
    return { kind: "image", dataUrl };
  },
};

const DIAGRAM =
  '<svg xmlns="http://www.w3.org/2000/svg" width="600" height="400"><rect width="600" height="400" fill="#e8eef8"/><circle cx="300" cy="200" r="120" fill="#4a7bd0"/></svg>';

const LOREM =
  "The agent checked the page again and took a screenshot of what it saw. This paragraph is long enough to wrap, so each turn has real height around its picture.";

let seq = 0;
const event = (sessionId: string, payload: AgentEvent["payload"]): AgentEvent => ({
  id: `${sessionId}-${seq}`,
  sessionId,
  harness: "claude_code",
  seq: seq++,
  ts: new Date(Date.now() - 600_000 + seq * 1000).toISOString(),
  turnId: null,
  subagent: null,
  payload,
});

const turn = (sessionId: string, text: string, reply: string): AgentEvent[] => [
  event(sessionId, { type: "user_message", text, images: [], issues: [], baseline: null, queued: false, from: null, cwd: null } as AgentEvent["payload"]),
  event(sessionId, { type: "assistant_text", block: null, text: reply }),
  event(sessionId, { type: "turn_completed", status: "success", stopReason: "end_turn", finalText: null, usage: null, durationMs: 1000, head: null, authFailed: false } as AgentEvent["payload"]),
];

const pad = (n: number) => String(n).padStart(2, "0");
const TURNS = 20;

/// Twenty turns, so the whole chat sits inside its drawn window and a page
/// landing above never moves the view in the middle of the sweep.
///
/// A: pictures loaded by URL. B: pictures read through `read_file`, a row of
/// three, and one message with a picture at each end, screens apart.
function sessionEvents(which: "A" | "B" | "C"): AgentEvent[] {
  const id = `demo-pictures-${which}`;
  const out: AgentEvent[] = [];
  if (which === "C") {
    const far = Array.from({ length: 60 }, () => LOREM).join("\n\n");
    const reply = `Before:\n\n![before](/pics/read-C01-1.png)\n\n${far}\n\nDiagram:\n\n![diagram](/pics/read-C01-2.svg)\n\n${far}\n\nAfter:\n\n![after](/pics/read-C01-3.png)`;
    return turn(id, "Check the diagram.", reply);
  }
  for (let n = 1; n <= TURNS; n++) {
    const kind = which === "A" ? "url" : "read";
    const one = `/pics/${kind}-${which}${pad(n)}.png`;
    let reply = `Step ${n}. ${LOREM}\n\n![step ${n}](${one})\n\n${LOREM}`;
    if (which === "B" && n === 8) {
      reply = `Step ${n}, three views:\n\n${[1, 2, 3].map((k) => `![view ${k}](/pics/read-B${pad(n)}-${k}.png)`).join(" ")}\n\nAll three match.`;
    }
    if (which === "B" && n === 16) {
      reply = `Before:\n\n![before](/pics/read-B${pad(n)}-1.png)\n\n${Array.from({ length: 24 }, () => LOREM).join("\n\n")}\n\nAfter:\n\n![after](/pics/read-B${pad(n)}-2.png)`;
    }
    out.push(...turn(id, `Check step ${n}.`, reply));
  }
  return out;
}

const pathsIn = (events: AgentEvent[]) =>
  events.flatMap((e) => (e.payload.type === "assistant_text" ? [...e.payload.text.matchAll(/\]\(([^)]+)\)/g)].map((m) => m[1]) : []));

const SESSIONS = { A: sessionEvents("A"), B: sessionEvents("B"), C: sessionEvents("C") };
const ALL_PATHS = [...pathsIn(SESSIONS.A), ...pathsIn(SESSIONS.B), ...pathsIn(SESSIONS.C)];
const DIAGRAM_PATH = "/pics/read-C01-2.svg";

const snapshot = (which: "A" | "B" | "C"): SessionSnapshot =>
  ({
    events: SESSIONS[which],
    olderBefore: null,
    sessionId: `demo-pictures-${which}`,
    harness: "claude_code",
    cwd: "/tmp",
    projectPath: "/tmp",
    branch: null,
    worktreeName: null,
    worktreeRemoved: false,
    title: `Pictures ${which}`,
    titleLocked: false,
  }) as unknown as SessionSnapshot;

const frames = (n: number) =>
  new Promise<void>((done) => {
    const step = (left: number) => (left ? requestAnimationFrame(() => step(left - 1)) : done());
    step(n);
  });
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

const scroller = () => document.querySelector<HTMLElement>("[data-chat-box] .overflow-y-auto");
const chatImages = () => [...document.querySelectorAll<HTMLImageElement>("[data-chat-box] img")];
const isReal = (img: HTMLImageElement) => !!img.getAttribute("src") && !isPlaceholder(img.src);

/// Pictures on screen that draw nothing: a placeholder, or a picture not yet loaded.
function blankImages(): HTMLImageElement[] {
  const el = scroller();
  if (!el) return [];
  const view = el.getBoundingClientRect();
  return chatImages().filter((img) => {
    const box = img.getBoundingClientRect();
    if (box.bottom <= view.top || box.top >= view.bottom || box.height === 0) return false;
    return !isReal(img) || !img.complete || img.naturalWidth === 0;
  });
}
const blanksOnScreen = () => blankImages().length;
/// What a blank picture was: let go (a placeholder) or still loading, and its alt.
const describe = (img: HTMLImageElement) => `${isReal(img) ? "loading" : "placeholder"} ${img.alt}`;

const mb = (bytes: number) => Math.round(bytes / 1048576);

function Demo() {
  const [which, setWhich] = useState<"A" | "B" | "C">("A");
  const [shown, setShown] = useState(true);
  const [ready, setReady] = useState(false);
  const [verdict, setVerdict] = useState("");
  const [meter, setMeter] = useState("");

  useEffect(() => {
    void prepare(ALL_PATHS).then(() => setReady(true));
  }, []);

  useEffect(() => {
    const timer = setInterval(() => {
      const imgs = chatImages();
      setMeter(
        `${imgs.filter(isReal).length}/${imgs.length} pictures drawn · ${mb(cachedBytes())} of ${mb(IMAGE_BUDGET_BYTES)}MB held · ${reads} read_file calls · ${ALL_PATHS.filter((p) => knownSize(p)).length}/${ALL_PATHS.length} sizes known`,
      );
    }, 250);
    return () => clearInterval(timer);
  }, []);

  /// Scrolls from the bottom to the top and back in half screens, counting
  /// pictures on screen drawn blank, and steps where the view moved on its
  /// own: a picture's height correcting the scroll.
  const sweep = async () => {
    const el = scroller();
    if (!el) throw new Error("no chat on screen");
    el.scrollTop = el.scrollHeight;
    await frames(5);
    let blanks = 0;
    const why: string[] = [];
    let moved = 0;
    let peak = 0;
    const step = el.clientHeight / 2;
    const stops: number[] = [];
    for (let top = el.scrollHeight - el.clientHeight; top > 0; top -= step) stops.push(top);
    stops.push(0);
    for (const top of [...stops, ...stops.slice().reverse()]) {
      el.scrollTop = top;
      const asked = el.scrollTop;
      await frames(3);
      if (Math.abs(el.scrollTop - asked) > 1) moved++;
      // Near pictures are decoded ahead, so on screen they draw within a few frames.
      if (blanksOnScreen() > 0) {
        await frames(6);
        const left = blankImages();
        if (left.length > 0) {
          blanks++;
          why.push(...left.map(describe));
        }
      }
      peak = Math.max(peak, cachedBytes());
    }
    return { blanks, moved, peak, why };
  };

  /// Learned at idle for the chat on screen, one picture at a time.
  const waitForSizes = async (s: "A" | "B") => {
    const paths = pathsIn(SESSIONS[s]);
    const until = performance.now() + 30_000;
    while (paths.some((p) => !knownSize(p)) && performance.now() < until) await sleep(200);
    return paths.filter((p) => !knownSize(p)).length;
  };

  const runCheck = async () => {
    const results: string[] = [];
    let pass = true;
    const note = (ok: boolean, text: string) => {
      pass &&= ok;
      results.push(text);
    };
    try {
      for (const s of ["A", "B"] as const) {
        flushSync(() => setWhich(s));
        await frames(5);
        const unknown = await waitForSizes(s);
        note(unknown === 0, `${s} sizes: ${unknown ? `${unknown} unknown` : "all learned at idle"}`);
        const { blanks, moved, peak, why } = await sweep();
        note(blanks === 0, `${s} sweep: ${blanks} blank stops${why.length ? ` (${why.join("; ")})` : ""}`);
        note(moved === 0, `${s} corrections: ${moved}`);
        note(peak <= IMAGE_BUDGET_BYTES, `${s} peak ${mb(peak)}MB`);
        const el = scroller()!;
        el.scrollTop = el.scrollHeight;
        await frames(5);
        const gap = Math.round(el.scrollHeight - el.scrollTop - el.clientHeight);
        note(gap < 40, `${s} bottom: ${gap < 40 ? "pinned" : `${gap}px short`}`);
      }

      // A hidden pane comes back drawn, in its first frame.
      flushSync(() => setShown(false));
      await frames(10);
      flushSync(() => setShown(true));
      await frames(1);
      const hiddenBlanks = blanksOnScreen();
      note(hiddenBlanks === 0, `hidden pane: ${hiddenBlanks} blank on show`);

      // A switch away and back draws the pictures in view in its first frame.
      let switchBlanks = 0;
      for (let i = 0; i < 3; i++) {
        flushSync(() => setWhich("A"));
        await frames(10);
        flushSync(() => setWhich("B"));
        await frames(10);
        flushSync(() => setWhich("A"));
        await frames(1);
        switchBlanks += blanksOnScreen();
      }
      note(switchBlanks === 0, `switch back: ${switchBlanks} blank`);

      // The viewer opened on a picture still has its sibling screens away.
      flushSync(() => setWhich("B"));
      await frames(5);
      const after = chatImages().find((img) => img.alt === "after");
      if (!after) throw new Error("no 'after' picture");
      after.scrollIntoView({ block: "center" });
      await frames(10);
      after.closest("button")!.click();
      await sleep(1500);
      const strip = document.querySelectorAll("[role=dialog] button img").length;
      note(strip >= 2, `viewer: ${strip} in its strip`);
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await frames(10);

      // A picture of no known size, screens from both its neighbours, is in
      // the viewer and loads once stepped to.
      flushSync(() => setWhich("C"));
      await frames(10);
      const sizeless = !knownSize(DIAGRAM_PATH);
      const last = chatImages().find((img) => img.alt === "after");
      if (!last) throw new Error("no 'after' picture in C");
      last.scrollIntoView({ block: "center" });
      await frames(10);
      last.closest("button")!.click();
      await sleep(500);
      const items = document.querySelectorAll("[role=dialog] button[aria-label^='Show']").length;
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
      let shownDiagram = false;
      for (const until = performance.now() + 3000; !shownDiagram && performance.now() < until; await sleep(100)) {
        const big = document.querySelector<HTMLImageElement>(`[role=dialog] img[alt="${DIAGRAM_PATH.split("/").pop()}"]`);
        shownDiagram = !!big && big.complete && big.naturalWidth > 0;
      }
      note(
        sizeless && items === 3 && shownDiagram,
        `sizeless picture${sizeless ? "" : " (size already known, run with ?fresh)"}: ${items} of 3 in the viewer, ${shownDiagram ? "drawn" : "not drawn"} when stepped to`,
      );
      document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await frames(10);
    } catch (e) {
      note(false, (e as Error).message);
    }
    const text = `${pass ? "PASS" : "FAIL"} — ${results.join(", ")}`;
    setVerdict(text);
    document.title = text;
  };

  // `?run` starts the check on load, for a script driving Safari.
  useEffect(() => {
    if (!ready || !new URLSearchParams(location.search).has("run")) return;
    const timer = setTimeout(() => void runCheck(), 500);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ready]);

  const noop = () => {};

  return (
    <TooltipProvider>
      <div className="flex h-screen flex-col gap-3 p-6 pb-20">
        <div className="flex flex-col gap-1">
          <h1 className="text-lg font-medium">Chat pictures by scroll position</h1>
          <p className="text-ui text-muted-foreground">
            Pictures near the view load ahead of it, far ones are let go to a placeholder of their size. Nothing should
            move, blank or reload.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="outline" onClick={() => setWhich((w) => (w === "A" ? "B" : w === "B" ? "C" : "A"))}>
            Switch to {which === "A" ? "B" : which === "B" ? "C" : "A"}
          </Button>
          <Button size="sm" variant="outline" onClick={() => setShown((s) => !s)}>
            {shown ? "Hide pane" : "Show pane"}
          </Button>
          <Button size="sm" onClick={() => void runCheck()} disabled={!ready}>
            Run check
          </Button>
          <span className="text-ui text-muted-foreground tabular-nums">{meter}</span>
        </div>
        {verdict && <p className="text-ui">{verdict}</p>}
        <div className="flex min-h-0 flex-1 flex-col rounded-xl border border-border" data-chat-box>
          {ready && (
            <TabBody active={shown}>
              <div className="min-h-0 flex-1">
                <Chat
                  session={snapshot(which)}
                  active={shown}
                  onOpenSubagent={noop}
                  onOpenSession={noop}
                  onOpenSubagentPanel={noop}
                  onOpenPlan={noop}
                  onRespondPermission={noop}
                  onAnswerQuestions={noop}
                />
              </div>
            </TabBody>
          )}
          {!shown && <p className="m-auto text-ui text-muted-foreground">Another tab</p>}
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
