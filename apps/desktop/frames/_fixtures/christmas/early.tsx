import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC } from "@tauri-apps/api/mocks";
import { Snowflake } from "lucide-react";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import "streamdown/styles.css";

import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { voiceLevel } from "@/lib/voiceLevel";
import type { AgentAvailability, Bot, BotPreview, Harness, Model, Project, SessionIndexItem, SessionStatus } from "@/types/events";
import { ChristmasScene, FRONT_H, FRONT_W, LOGO_W, PAD, fakePeak, type Palette } from "./engine";
import { Frost, type Keep } from "./frost";
import { RowHat } from "./hat";
import HolidaySwitch from "./holiday-switch";
import Jamb from "./jamb";
import { Rime } from "./rime";
import Strings, { type Take } from "./strings";
import Winter from "./winter";

// The whole app in a frame: Tauri's IPC is mocked, as the demo pages do, and
// the Christmas layer is laid over the real page from outside it.

const ago = (min: number) => new Date(Date.now() - min * 60_000).toISOString();
const SITE = "/Users/you/code/dray";

const PROJECTS: Project[] = [{ path: SITE, name: "dray", space: null, lastSelected: ago(5) } as Project];

const BOTS: Bot[] = [
  { id: "dev", name: "Developer", path: "/Users/you/.dray/bots/dev", created: ago(9000), avatar: { shape: "round", hue: 250, colour: "blue" } },
  { id: "marketer", name: "Marketer", path: "/Users/you/.dray/bots/marketer", created: ago(9000), avatar: { shape: "cloud", hue: 80, colour: "amber" } },
  { id: "ceo", name: "CEO", path: "/Users/you/.dray/bots/ceo", created: ago(9000), avatar: { shape: "boxy", hue: 295, colour: "purple" } },
];

const item = (n: number, title: string, cwd: string, modified: string, status: SessionStatus = "idle") =>
  ({
    sessionId: `01a1d000-0000-7000-8000-00000000000${n}`,
    harness: "claude_code",
    cwd,
    projectPath: cwd,
    branch: null,
    worktreeName: null,
    worktreeRemoved: false,
    inPlace: false,
    title,
    titleLocked: false,
    model: "opus",
    effort: null,
    permissionMode: "auto",
    fast: false,
    status,
    forkFrom: null,
    threadId: null,
    issues: [],
    parentSessionId: null,
    created: modified,
    modified,
    archived: false,
    pinned: false,
    hidden: false,
    aside: false,
    continueOff: false,
  }) as SessionIndexItem;

const ITEMS = [
  item(1, "Developer", BOTS[0].path, ago(2)),
  item(2, "Marketer", BOTS[1].path, ago(26)),
  item(3, "CEO", BOTS[2].path, ago(64)),
  item(4, "Reconnect after the Mac wakes", SITE, ago(5), "in_progress"),
  item(5, "Faster first paint on the pulls page", SITE, ago(40)),
  item(6, "Add dark mode to the docs", SITE, ago(300)),
];

const PREVIEWS: Record<string, BotPreview> = {
  [ITEMS[0].sessionId]: { text: "Merged both. Nothing else needs you today.", replies: 0 } as BotPreview,
  [ITEMS[1].sessionId]: { text: "The holiday post is scheduled for the 24th.", replies: 0 } as BotPreview,
  [ITEMS[2].sessionId]: { text: "December summary is in your notes.", replies: 0 } as BotPreview,
};

const MODELS = [
  {
    id: "opus",
    label: "Opus 5.6",
    efforts: ["low", "medium", "high", "xhigh", "max"],
    defaultEffort: "high",
    arg: "opus",
    provider: "anthropic",
    acceptsImages: true,
    secondary: false,
    supportsFast: true,
  },
] as Model[];

const AGENTS: [Harness, string][] = [
  ["claude_code", "Claude Code"],
  ["codex", "Codex"],
];

function answer(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "list_projects":
      return PROJECTS;
    case "list_bots":
      return BOTS;
    case "bot_previews":
      return Object.fromEntries(((args.sessionIds as string[]) ?? []).flatMap((id) => (PREVIEWS[id] ? [[id, PREVIEWS[id]]] : [])));
    case "list_session_index_items":
      return ITEMS;
    case "list_models":
      return MODELS;
    case "agent_availability":
      return AGENTS.map(
        ([harness, label]) =>
          ({ harness, label, available: true, reason: "", installCommand: null, docsUrl: null, loginCommand: "", loginHint: null, acp: null }) as AgentAvailability,
      );
    case "list_branches":
      return { current: "main", branches: ["main"], defaultBase: "main", dirty: 0 };
    case "get_session_by_id":
    case "get_session_page": {
      const item = ITEMS.find((i) => i.sessionId === (args.sessionId ?? args.id));
      return item ? { ...item, events: [], olderBefore: null, lite: false } : null;
    }
    case "send_msg":
      return { snapshot: null, queued: null, issues: [] };
    case "start_transcription":
      return null;
    case "transcription_level":
      return fakePeak();
    case "list_servers":
    case "list_drafts":
    case "list_slash_commands":
    case "check_agent_updates":
    case "browser_tabs":
    case "list_open_apps":
    case "list_subagents":
    case "open_questions":
      return [];
    case "server_caches":
      return {};
    case "get_integrations":
      return { linear: null, github: null };
    case "set_app_selection":
    case "reconnect_servers":
    case "warm_file_index":
    case "prewarm_session":
    case "drop_prewarm":
    case "cancel_transcription":
    case "terminal_events":
    case "session_index_item":
      return null;
    default:
      throw `frame: nothing stubbed for ${cmd}`;
  }
}

mockConvertFileSrc("macos");
mockIPC(
  async (cmd, args) => {
    const a = (args ?? {}) as { cmd?: string; args?: Record<string, unknown> };
    return cmd === "server_invoke" ? answer(a.cmd!, a.args ?? {}) : answer(cmd, a as Record<string, unknown>);
  },
  { shouldMockEvents: true },
);

// No What's new card over the sidebar.
localStorage.setItem("ade.changelogSeen", JSON.stringify("99.0.0"));

// After the mock: the app's modules reach for Tauri as they load.
const App = lazy(() => import("@/App"));
const Tips = lazy(() => import("@/components/ui/tooltip").then((m) => ({ default: m.TooltipProvider })));

/// The page as a frosted pane: melted by the reader's own cursor, or by one that
/// moves by itself, for a frame nobody is pointing at.
export type Glass = "cursor" | "shown";

export type Moment = "starting" | "piled" | "send" | "dictating";

const isDark = () => document.documentElement.classList.contains("dark");
const wordmark = () => document.querySelector<HTMLElement>('[data-main-sheet] form > div[aria-hidden][style*="dray-logo"]');
const newTask = () =>
  Array.from(document.querySelectorAll<HTMLButtonElement>("aside button"))
    .find((b) => /^New Task/.test(b.textContent ?? ""))
    ?.click();
const button = (name: string) => document.querySelector<HTMLButtonElement>(`button[aria-label^="${name}"]`);

/// The ways back once it is off: the snowflake stays where it was pressed, and
/// a switch sits with the look of the app in Settings. The frame opens on one.
export type Back = "button" | "setting" | "here";

/// The flake's own margin in its button: with no box to see, it is the flake
/// that lines up with the logo.
const FLAKE_IN = 7;
/// No fill until it is hovered. The night snow is mid grey, so the flake is
/// white there with a little dark under it.
const BARE = "absolute z-10 text-foreground hover:bg-background/80 dark:hover:bg-background/80 dark:[&_svg]:drop-shadow-[0_0_2px_rgb(0_0_0/0.55)]";

/// Dray's own window on the new-task page, with the Christmas layer on it.
export default function DrayAtChristmas({ moment, palette, pictured, lights, glass, post = false, off = false, take, rime = false, back: way, winter = false, cell = 0 }: { moment: Moment; palette?: Palette; pictured?: string; lights?: "logo" | "top" | "none"; glass?: Glass; post?: boolean; off?: boolean; take?: Take; rime?: boolean; back?: Back; winter?: boolean; cell?: number }) {
  return (
    <div className="h-screen w-screen overflow-hidden bg-background [&_[data-dev-badge]]:hidden">
      <Suspense fallback={null}>
        <Tips>
          <App />
          <Layer moment={moment} palette={palette} pictured={pictured} lights={lights} glass={glass} post={post} off={off} take={take} rime={rime} back={way} winter={winter} cell={cell} />
        </Tips>
      </Suspense>
    </div>
  );
}

/// What `post` adds to the wander: it ends on the button and presses it.
const PRESS_AT = 11.4;
const LOOP = 16;

/// A cursor's wander over the pane: into the deep corner, along the foot, and
/// up the cold side, resting between.
function stroll(t: number, w: number, h: number) {
  const stops = [
    [0.18, 0.84],
    [0.3, 0.7],
    [0.09, 0.93],
    [0.5, 0.9],
    [0.8, 0.8],
    [0.93, 0.5],
    [0.9, 0.12],
    [0.72, 0.09],
    [0.6, 0.55],
  ];
  const leg = 1.7;
  const i = Math.floor(t / leg);
  const [a, b] = [stops[i % stops.length], stops[(i + 1) % stops.length]];
  const p = Math.min(1, (t % leg) / (leg * 0.72));
  const e = p * p * (3 - 2 * p);
  const arc = Math.sin(e * Math.PI) * 0.035;
  return { x: (a[0] + (b[0] - a[0]) * e + arc) * w, y: (a[1] + (b[1] - a[1]) * e - arc) * h };
}

/// Someone playing with it: through the corner, then loose loops over the open
/// page, and off to the side to watch it freeze over.
function play(t: number, w: number, h: number) {
  const stops: [number, number][] = [
    [0.3, 0.62], [0.16, 0.8], [0.035, 0.95], [0.09, 0.86], [0.02, 0.88], [0.2, 0.93], [0.36, 0.72], [0.5, 0.58],
    [0.62, 0.72], [0.5, 0.86], [0.4, 0.72], [0.56, 0.6], [0.76, 0.7], [0.84, 0.86], [0.7, 0.92], [0.66, 0.76], [0.8, 0.6], [0.92, 0.66], [0.94, 0.7], [0.94, 0.7], [0.94, 0.7],
  ];
  const s = Math.min(stops.length - 1.001, t / 0.52);
  const i = Math.floor(s);
  const f = s - i;
  const p = [i - 1, i, i + 1, i + 2].map((k) => stops[Math.min(stops.length - 1, Math.max(0, k))]);
  const at = (q: 0 | 1) =>
    0.5 * (2 * p[1][q] + (p[2][q] - p[0][q]) * f + (2 * p[0][q] - 5 * p[1][q] + 4 * p[2][q] - p[3][q]) * f * f + (3 * p[1][q] - p[0][q] - 3 * p[2][q] + p[3][q]) * f ** 3);
  return { x: at(0) * w, y: at(1) * h };
}

/// The two canvases, put inside the main sheet: one under its contents for the
/// falling snow, one over the logo for what sits on it. Nothing in the page's
/// own layout moves.
function Layer({ moment, palette, pictured, lights, glass, post = false, off = false, take, rime = false, back: way, winter = false, cell = 0 }: { moment: Moment; palette?: Palette; pictured?: string; lights?: "logo" | "top" | "none"; glass?: Glass; post?: boolean; off?: boolean; take?: Take; rime?: boolean; back?: Back; winter?: boolean; cell?: number }) {
  const [host, setHost] = useState<HTMLElement | null>(null);
  const [back, setBack] = useState<HTMLCanvasElement | null>(null);
  const [pane, setPane] = useState<HTMLCanvasElement | null>(null);
  const [front, setFront] = useState<HTMLCanvasElement | null>(null);

  const pointer = useRef<SVGSVGElement>(null);
  const offButton = useRef<HTMLButtonElement>(null);
  // On, going, or gone: the ice takes a second to run back.
  const [holiday, setHoliday] = useState<"on" | "going" | "off" | "coming">(off ? "off" : "on");
  const going = useRef(false);
  going.current = holiday === "going";
  // Turned on by hand it comes up as it went; there from the start it is just there.
  const [byHand, setByHand] = useState(false);
  const turn = (on: boolean) => {
    if (holiday !== (on ? "off" : "on")) return;
    setByHand(on);
    setHoliday(on ? "coming" : "going");
  };
  useEffect(() => {
    if (holiday !== "going" && holiday !== "coming") return;
    const id = setTimeout(() => setHoliday(holiday === "going" ? "off" : "on"), holiday === "going" ? 1000 : 60);
    return () => clearTimeout(id);
  }, [holiday]);

  useEffect(() => {
    const id = setInterval(() => {
      const mark = wordmark();
      // The app opens on the first bot's chat.
      if (!mark) newTask();
      const sheet = mark?.closest<HTMLElement>("[data-main-sheet]")?.querySelector<HTMLElement>(":scope > div:last-child");
      if (!sheet) return;
      sheet.style.position = "relative";
      sheet.style.isolation = "isolate";
      setHost(sheet);
      clearInterval(id);
    }, 60);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    if (!host || !back || !front || (glass && !pane)) return;
    const start = moment === "starting" ? 0.07 : 1;
    const scene = new ChristmasScene({
      snow: take || winter ? 0.62 : start,
      quiet: !!take || winter,
      palette,
      lights,
      pane: !!glass,
      dark: isDark,
      voice: () => (moment === "dictating" && button("Stop and transcribe") ? voiceLevel(fakePeak()) : null),
    });
    const scale = Math.max(2, window.devicePixelRatio || 1);
    front.width = FRONT_W * (cell ? 1 / cell : scale);
    front.height = FRONT_H * (cell ? 1 / cell : scale);
    const frost = pane && rime ? new Rime(pane, isDark, byHand ? 0 : 1, cell) : pane && new Frost(pane, { dark: isDark, grown: post ? 0.45 : 0.84, fill: 90, look: take ? "trace" : post ? "window" : "pane" });
    const themed = new MutationObserver(() => frost?.touch());
    themed.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });
    const point = (e: PointerEvent) => {
      const box = host.getBoundingClientRect();
      const [x, y] = [e.clientX - box.left, e.clientY - box.top];
      frost?.point(x >= 0 && y >= 0 && x <= box.width && y <= box.height ? { x, y } : null);
    };
    const gone = () => frost?.point(null);
    if (glass === "cursor") {
      window.addEventListener("pointermove", point);
      document.documentElement.addEventListener("pointerleave", gone);
    }
    const began = performance.now();
    let raf = 0;
    let last = began;
    let sent = false;
    const place = () => {
      const mark = wordmark();
      const box = host.getBoundingClientRect();
      scene.resize(box.width, box.height);
      if (back.width !== Math.round(box.width * scale) || back.height !== Math.round(box.height * scale)) {
        back.width = Math.round(box.width * scale);
        back.height = Math.round(box.height * scale);
      }
      if (!mark) return false;
      const at = mark.getBoundingClientRect();
      const words = mark.closest("form")!.getBoundingClientRect();
      const top = at.bottom - box.top;
      scene.quiet = { x: words.left - box.left, y: top, w: words.width, h: words.bottom - box.top - top };
      const keep: Keep[] = [{ ...scene.quiet, y: at.top - box.top, h: words.bottom - at.top, near: 105 }];
      const b = offButton.current?.getBoundingClientRect();
      if (b) keep.push({ x: b.left - box.left, y: b.top - box.top, w: b.width, h: b.height, near: 34 });
      frost?.resize(box.width, box.height, scale, keep);
      const [left, over] = [`${at.left - box.left - PAD.x}px`, `${at.top - box.top - PAD.top}px`];
      if (front.style.left !== left) front.style.left = left;
      if (front.style.top !== over) front.style.top = over;
      return true;
    };
    place();
    scene.skip(6);
    let painted = "";
    let pressed = false;
    const frame = (now: number) => {
      const here = place();
      // The page changing under it is the send: the logo's own box is gone.
      if (!here && !sent) {
        scene.shake();
        frost?.leave();
      }
      if (here && sent) {
        scene.reset(start);
        frost?.reset(0.84);
      }
      sent = !here;
      const dt = Math.min(0.05, (now - last) / 1000);
      scene.step(dt);
      if (glass === "shown" && pointer.current) {
        const t = Math.max(0, now - began) / 1000;
        let at = (rime ? play : stroll)(t, host.clientWidth, host.clientHeight);
        const b = post && t > PRESS_AT - 1.2 ? offButton.current?.getBoundingClientRect() : null;
        if (b) {
          const box = host.getBoundingClientRect();
          const p = Math.min(1, (t - PRESS_AT + 1.2) / 0.9);
          const e = p * p * (3 - 2 * p);
          const from = stroll(PRESS_AT - 1.2, box.width, box.height);
          const to = { x: b.left - box.left + b.width * 0.6, y: b.top - box.top + b.height * 0.55 };
          at = { x: from.x + (to.x - from.x) * e, y: from.y + (to.y - from.y) * e };
        }
        if (post && t > PRESS_AT && !pressed) {
          pressed = true;
          offButton.current?.click();
        }
        frost?.point(at);
        pointer.current.style.transform = `translate(${at.x}px, ${at.y}px)`;
      }
      if (going.current) frost?.thaw();
      frost?.step(dt);
      last = now;
      scene.drawBack(back.getContext("2d")!, scale);
      const still = scene.resting() ? `${isDark()} ${front.width}` : "";
      if (!still || still !== painted) scene.drawFront(front.getContext("2d")!, cell ? 1 / cell : scale);
      painted = still;
      raf = requestAnimationFrame(frame);
    };
    raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      themed.disconnect();
      window.removeEventListener("pointermove", point);
      document.documentElement.removeEventListener("pointerleave", gone);
    };
  }, [host, back, front, pane, glass, post, take, rime, moment, palette, lights, byHand, cell]);

  useEffect(() => {
    if (!host) return;
    let live = true;
    const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
    void (async () => {
      const { writeDraft } = await import("@/hooks/useDraft");
      // The first bot types in one frame and has replies waiting in another, so
      // the hat is seen with the typing dots and the unread count. After the
      // app has left its chat, which reads it.
      const status = { send: "in_progress", dictating: "completed" }[moment as string];
      if (status) {
        await wait(300);
        PREVIEWS[ITEMS[0].sessionId].replies = moment === "dictating" ? 2 : 0;
        await emit("session_status", { sessionId: ITEMS[0].sessionId, status, modified: ITEMS[0].modified });
      }
      if (moment === "dictating") {
        await wait(400);
        if (live) button("Dictate")?.click();
      }
      // Sent, watched, and back to a new task, over and over.
      while (live && moment === "send") {
        writeDraft(null, "Write the release notes for 0.52 and open a PR");
        await wait(2600);
        if (!live) return;
        wordmark()?.closest("form")?.requestSubmit();
        await wait(3200);
        if (!live) return;
        newTask();
        await wait(500);
      }
    })();
    return () => {
      live = false;
    };
  }, [host, moment]);

  // The one that moves by itself comes round again, to be watched twice.
  useEffect(() => {
    if (holiday !== "off" || off || glass !== "shown") return;
    const id = setTimeout(() => setHoliday("on"), (LOOP - PRESS_AT - 1) * 1000);
    return () => clearTimeout(id);
  }, [holiday, off, glass]);

  // The logo's own left edge, which the + and the text box stand on too.
  const [edge, setEdge] = useState(0);
  useEffect(() => {
    if (!host || !winter) return;
    const read = () => {
      const mark = wordmark();
      if (mark) setEdge(mark.getBoundingClientRect().left - host.getBoundingClientRect().left);
    };
    read();
    const watch = new ResizeObserver(read);
    watch.observe(host);
    return () => watch.disconnect();
  }, [host, winter]);

  // The picked look: the snowflake bare on the snow, and no hat on the bot.
  const picked = winter && !cell;
  const say = holiday === "off" || holiday === "coming" ? "Turn on holiday mode" : "Turn off holiday mode";
  const controls = (
    <>
      {host &&
        (take || winter) &&
        createPortal(
          <Tooltip defaultOpen={way === "button"}>
            <TooltipTrigger asChild>
              <Button
                ref={offButton}
                type="button"
                variant={winter && !picked ? "outline" : "ghost"}
                size="icon-sm"
                aria-label={say}
                onClick={() => turn(holiday === "off")}
                className={picked ? BARE : winter ? "absolute z-10 bg-background dark:bg-background dark:hover:bg-muted" : "absolute z-10 text-muted-foreground"}
                style={{ ...(winter ? { left: edge - (picked ? FLAKE_IN : 0) } : { right: 10 }), bottom: 10, ...(holiday === "going" && !way && { opacity: 0, transition: "opacity 700ms ease" }) }}
              >
                <Snowflake />
              </Button>
            </TooltipTrigger>
            <TooltipContent side={winter ? "right" : "left"}>{say}</TooltipContent>
          </Tooltip>,
          host,
        )}
      {way && <HolidaySwitch open={way === "setting"} on={holiday === "on" || holiday === "coming"} onChange={turn} />}
    </>
  );

  if (holiday === "off") return way ? controls : null;
  const fade = { opacity: holiday === "on" ? 1 : 0, transition: "opacity 700ms ease" };
  return (
    <>
      {controls}
      {host && winter && createPortal(<Winter host={host} on={holiday === "on"} cell={cell} />, host)}
      {host &&
        createPortal(
          <>
            <canvas ref={setBack} aria-hidden className="pointer-events-none absolute inset-0 -z-10 size-full" style={fade} />
            {glass && <canvas ref={setPane} aria-hidden className="pointer-events-none absolute inset-0 size-full" style={{ zIndex: -5 }} />}
            {post && (
              <Button
                ref={offButton}
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => setHoliday("going")}
                className="absolute z-10 text-muted-foreground"
                style={{ right: 12, bottom: 12, ...(holiday === "going" && fade) }}
              >
                <Snowflake />
                Turn off holiday mode
              </Button>
            )}
            {glass === "shown" && (
              <svg ref={pointer} aria-hidden viewBox="0 0 16 20" className="pointer-events-none absolute top-0 left-0 z-20 h-5 w-4">
                <path d="M1 1V15.5L4.9 12L7.6 18.2L10.2 17.1L7.5 11H13Z" fill="#000" stroke="#fff" strokeWidth="1.3" strokeLinejoin="round" />
              </svg>
            )}
            <canvas
              ref={setFront}
              aria-hidden
              className="pointer-events-none absolute z-10"
              style={{ width: FRONT_W, height: FRONT_H, left: -LOGO_W * 4, imageRendering: cell ? "pixelated" : undefined, ...fade }}
            />
          </>,
          host,
        )}
      {host && take && <Strings take={take} host={host} on={holiday === "on"} />}
      {host && post && <Jamb host={host} on={holiday === "on"} />}
      {!picked && <RowHat picture={pictured} leaving={holiday !== "on"} />}
    </>
  );
}
