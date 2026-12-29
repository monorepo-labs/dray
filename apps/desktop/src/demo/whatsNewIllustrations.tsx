import React, { type ReactNode } from "react";
import ReactDOM from "react-dom/client";
import { CommandLineIcon } from "@heroicons/react/16/solid";
import { CircleDot, FileText, GitPullRequest, Plus, SquareTerminal, Volume2 } from "lucide-react";

import AgentIcon from "@/components/AgentIcon";
import SandboxIcon from "@/components/SandboxIcon";
import Spinner from "@/components/ui/spinner";
import { PROVIDERS, providerLabel, type SandboxProvider } from "@/lib/byoBoat";
import { TERMINAL_FONT } from "@/lib/terminalEngine";
import { BoatIcon, ChatIcon, CheckIcon, CloudIcon, FolderIcon, KeyIcon, LaptopIcon, VaultIcon } from "@/components/DrayIcons";
import GitHubIcon from "@/components/GitHubIcon";
import type { Harness } from "@/types/events";
import type { BuiltinHarness } from "@/lib/acpAgents";
import BotAvatar from "@/components/BotAvatar";
import BotFace from "@/components/BotFace";
import BotFacesArt from "@/components/BotFacesArt";
import ServerFilledIcon from "@/components/icons/ServerFilledIcon";
import { AGENT_LABELS, HARNESS_ORDER } from "@/lib/model";
import { cn } from "@/lib/utils";
import DemoThemeBar from "@/demo/ThemeBar";
import { BEFORE_AND_NOW } from "@/demo/whatsNewData";
import { APP_STORE_QR } from "./appStoreQr";
import "../App.css";

/// Illustrations for What's New highlights, drawn in code in the site's own
/// mock style — `Issues`, `PullRequest` and `Browser` in
/// apps/web/src/components/home/Features.tsx and the devices in Everywhere.tsx:
/// flat, square-cornered panels, #0A0A0A mocks on a #FFFFFF1A tile, mono type
/// at 12px, 34px rows, the brand blue for the one thing picked. Each is drawn
/// at the site's own size in a 400×225 tile and zoomed to 2560×1440, the 16:9
/// of a highlight's picture at twice its 1280×720 so it stays sharp on a
/// Retina screen, then captured to an image for the changelog
/// (`demo/whats-new/<art>.png`), since an image is what every surface reading
/// changelog.json can show. `?art=<id>` draws one frame alone at the window's
/// corner, for that capture at a 2560×1440 viewport; without it every take is
/// listed, a row per highlight.

const MONO = "font-mono tracking-[-0.04em]";
const BLUE = "#1612F8";
const CLAUDE = "#D97757";

/// `?tile=white` draws every tile white, for What's New's white cards; the
/// captures carry a `-white` suffix.
const WHITE = new URLSearchParams(location.search).get("tile") === "white";

/// `?art=` is a capture, so a take that moves holds still for it; the listing
/// draws it live, as the app's What's New does.
const CAPTURE = new URLSearchParams(location.search).has("art");

/// The tile, #1C1C1C or white: the What's New card's own fill, so a picture
/// and the title under it read as one surface. `zoom` 6.4 is the 2560×1440
/// capture; the listing draws smaller so takes sit side by side.
function Frame({
  zoom = 6.4,
  ground,
  card,
  bleed,
  pad,
  children,
}: {
  zoom?: number;
  ground?: boolean;
  /// Drawn at a What's New card's own width, 552px, so its edges are card
  /// pixels: 24px left, right and bottom, none on top, where the card's own
  /// 24px under the title is that side. The take inside is laid out at 352px
  /// and zoomed to the 504px between.
  card?: boolean;
  /// As `card`, the take drawing its own edges.
  bleed?: boolean;
  /// As `card`, with the same 24px on top too, so the picture's padding is
  /// equal on every side by itself. The take is laid out at 352×183.
  pad?: boolean;
  children: ReactNode;
}) {
  if (pad)
    return (
      <div style={{ width: 400 * zoom, height: 225 * zoom }} className="shrink-0 overflow-hidden bg-white">
        <div style={{ zoom: (400 * zoom) / 552 }} className="h-[310.5px] w-[552px] bg-white p-6 antialiased">
          <div style={{ zoom: 504 / 352 }}>{children}</div>
        </div>
      </div>
    );
  if (card || bleed)
    return (
      <div style={{ width: 400 * zoom, height: 225 * zoom }} className="shrink-0 overflow-hidden bg-white">
        <div style={{ zoom: (400 * zoom) / 552 }} className={cn("h-[310.5px] w-[552px] bg-white antialiased", card && "px-6 pb-6")}>
          {bleed ? children : <div style={{ zoom: 504 / 352 }}>{children}</div>}
        </div>
      </div>
    );
  return (
    <div style={{ width: 400 * zoom, height: 225 * zoom }} className="shrink-0 overflow-hidden bg-black">
      <div
        style={{ zoom }}
        className={cn(
          "relative flex h-[225px] w-[400px] items-center justify-center overflow-hidden p-6 text-white antialiased",
          WHITE ? "bg-white" : ground ? "bg-[#0A0A0A]" : "bg-[#1C1C1C]",
        )}
      >
        {children}
      </div>
    </div>
  );
}

/// OpenCode's official mark (opencode.ai/brand), as the site's agent grid
/// draws it: a frame with the lower half of its counter in a lighter shade.
/// Every other agent is the app's own `AgentIcon`.
function Mark({ harness, className }: { harness: Harness; className?: string }) {
  if (harness !== "opencode") return <AgentIcon harness={harness} className={className} />;
  return (
    <svg viewBox="0 0 240 300" fill="currentColor" className={cn("shrink-0", className)}>
      <path d="M180 240H60V120H180V240Z" opacity="0.28" />
      <path d="M180 60H60V240H180V60ZM240 300H0V0H240V300Z" />
    </svg>
  );
}

function You({ children, small, light }: { children: ReactNode; small?: boolean; light?: boolean }) {
  return (
    <div
      className={cn(
        MONO,
        "max-w-[85%] self-end",
        light ? "bg-[#E9E9EC] text-[#0A0A0A]" : "bg-[#262626] text-white",
        small ? "px-1.5 py-[3px] text-[9px] leading-3" : "px-2 py-1 text-[11px] leading-[14px]",
      )}
    >
      {children}
    </div>
  );
}

/// An agent's reply under its mark, white on a tile: grey for the agent it
/// was, blue for the one it moved to, `brand` for Claude's own orange.
/// `light` is the light-mode chat, dark text, for white cards.
function Says({
  harness,
  picked,
  brand,
  small,
  light,
  children,
}: {
  harness: Harness;
  picked?: boolean;
  brand?: boolean;
  small?: boolean;
  light?: boolean;
  children: ReactNode;
}) {
  return (
    <div className="flex items-start gap-1.5">
      <span
        className={cn("flex shrink-0 items-center justify-center", small ? "size-3" : "size-[15px]")}
        style={{ background: picked ? BLUE : brand ? CLAUDE : light ? "#E4E4E7" : "#262626" }}
      >
        <Mark
          harness={harness}
          className={cn(
            small ? "size-2" : "size-2.5",
            picked || brand ? "text-white" : light ? "text-[#52525B]" : "text-[#CFCFCF]",
          )}
        />
      </span>
      <span
        className={cn(
          MONO,
          light ? "text-[#3F3F46]" : "text-[#CFCFCF]",
          small ? "text-[9px] leading-3" : "text-[11px] leading-[15px]",
        )}
      >
        {children}
      </span>
    </div>
  );
}

function TaskHeader({ title = "Fix login loop" }: { title?: string }) {
  return (
    <div className="flex h-8 shrink-0 items-center gap-2 border-b border-[#FFFFFF14] px-3">
      <span className="size-1.5 shrink-0 bg-[#3FB950]" />
      <span className={`${MONO} text-xs leading-4 text-white`}>{title}</span>
    </div>
  );
}

/// One chat, read top to bottom: Claude Code answers, a blue line says Codex
/// took over, and Codex answers under it with everything above still there.
function HarnessOneChat() {
  return (
    <div aria-hidden className="flex w-[300px] flex-col bg-[#0A0A0A]">
      <TaskHeader />
      <div className="flex flex-col gap-2 px-3 py-2.5">
        <You>Why does sign-in loop?</You>
        <Says harness="claude_code">The redirect fires twice. Fixed.</Says>
        <div className="flex items-center gap-2">
          <span className="h-px flex-1" style={{ background: BLUE }} />
          <span className={`${MONO} flex h-4 items-center gap-1 px-1.5 text-[9px] leading-3 text-white`} style={{ background: BLUE }}>
            <AgentIcon harness="claude_code" className="size-2 text-white" />
            Claude Code
            <svg width="9" height="6" viewBox="0 0 9 6" className="mx-0.5 shrink-0">
              <path d="M0 3H7.5M5 .5 7.5 3 5 5.5" fill="none" stroke="#FFFFFF" />
            </svg>
            Codex
            <AgentIcon harness="codex" className="size-2 text-white" />
          </span>
          <span className="h-px flex-1" style={{ background: BLUE }} />
        </div>
        <You>Now add a test for it.</You>
        <Says harness="codex" picked>
          Added login.test.ts. Passing.
        </Says>
      </div>
    </div>
  );
}

/// The same chat twice: what Claude Code had, and the same lines carried
/// into Codex with one more exchange under them.
function HarnessCarried() {
  const Pane = ({ harness, name, picked, children }: { harness: Harness; name: string; picked?: boolean; children: ReactNode }) => (
    <div className="flex w-[156px] flex-col self-stretch bg-[#0A0A0A]">
      <div className="flex h-7 shrink-0 items-center gap-1.5 px-2" style={{ background: picked ? BLUE : "#161616" }}>
        <AgentIcon harness={harness} className={cn("size-2.5", picked ? "text-white" : "text-[#CFCFCF]")} />
        <span className={`${MONO} text-[11px] leading-[14px] text-white`}>{name}</span>
      </div>
      <div className="flex flex-col gap-1.5 p-2">{children}</div>
    </div>
  );
  return (
    <div aria-hidden className="flex items-center gap-2">
      <Pane harness="claude_code" name="Claude Code">
        <You small>Why does sign-in loop?</You>
        <Says harness="claude_code" small>
          Redirect fires twice. Fixed.
        </Says>
      </Pane>
      <svg width="20" height="12" viewBox="0 0 20 12" className="shrink-0">
        <path d="M0 6H17M12 1l5 5-5 5" fill="none" stroke={BLUE} strokeWidth="2" />
      </svg>
      <Pane harness="codex" name="Codex" picked>
        <div className="flex flex-col gap-1.5 opacity-50">
          <You small>Why does sign-in loop?</You>
          <Says harness="claude_code" small>
            Redirect fires twice. Fixed.
          </Says>
        </div>
        <You small>Add a test for it.</You>
        <Says harness="codex" picked small>
          Added. Passing.
        </Says>
      </Pane>
    </div>
  );
}

/// The chat as Claude Code left it, and the composer's harness menu open
/// under it with Codex picked for the message being typed. On a white tile
/// it is the light-mode chat, as the site draws its mocks in light: a pale
/// panel held by a hairline, dark text, the same orange and blue.
function HarnessComposer() {
  const light = WHITE;
  const rows: [Harness, string][] = [
    ["claude_code", "Claude Code"],
    ["codex", "Codex"],
    ["grok", "Grok"],
  ];
  return (
    <div
      aria-hidden
      className={cn("flex w-[300px] flex-col", light ? "bg-[#F7F7F8] shadow-[0_0_0_1px_#00000014]" : "bg-[#0A0A0A]")}
    >
      <div className="flex flex-col gap-2 px-3 pt-2.5 pb-2">
        <You light={light}>Why does sign-in loop?</You>
        <Says harness="claude_code" brand light={light}>
          The redirect fires twice. Fixed.
        </Says>
      </div>
      <div
        className={cn(
          "mr-2 flex w-[150px] flex-col self-end border",
          light
            ? "border-[#0000001A] bg-white shadow-[0_4px_12px_#00000014]"
            : "border-[#333333] bg-[#141414] shadow-[0_8px_24px_#000000A0]",
        )}
      >
        {rows.map(([h, name]) => {
          const picked = h === "codex";
          return (
            <div key={h} className="flex h-6 items-center gap-2 px-2" style={{ background: picked ? BLUE : undefined }}>
              <AgentIcon
                harness={h}
                className={cn("size-2.5", picked ? "text-white" : light ? "text-[#71717A]" : "text-[#8A8A8A]")}
              />
              <span
                className={cn(
                  MONO,
                  "text-[11px] leading-[14px]",
                  picked ? "text-white" : light ? "text-[#3F3F46]" : "text-[#CFCFCF]",
                )}
              >
                {name}
              </span>
            </div>
          );
        })}
      </div>
      <div
        className={cn(
          "m-2 mt-1 flex h-9 items-center gap-2 border px-2",
          light ? "border-[#0000001A] bg-white" : "border-[#333333] bg-[#141414]",
        )}
      >
        <span className={cn(MONO, "text-[11px] leading-[14px]", light ? "text-[#0A0A0A]" : "text-white")}>Now add a test</span>
        <span className={cn("h-3 w-px", light ? "bg-[#0A0A0A]" : "bg-white")} />
        <span className={`${MONO} ml-auto flex h-5 items-center gap-1 px-1.5 text-[10px] leading-3 text-white`} style={{ background: BLUE }}>
          <AgentIcon harness="codex" className="size-2.5 text-white" />
          Codex
        </span>
      </div>
    </div>
  );
}

const PANEL = (light: boolean) => (light ? "bg-[#F7F7F8] shadow-[0_0_0_1px_#00000014]" : "bg-[#0A0A0A]");

/// The composer's input line, OpenCode on its agent chip.
function Composer({ light, text }: { light: boolean; text: string }) {
  return (
    <div
      className={cn(
        "m-2 mt-1 flex h-9 items-center gap-2 border px-2",
        light ? "border-[#0000001A] bg-white" : "border-[#333333] bg-[#141414]",
      )}
    >
      <span className={cn(MONO, "text-[11px] leading-[14px]", light ? "text-[#0A0A0A]" : "text-white")}>{text}</span>
      <span className={cn("h-3 w-px", light ? "bg-[#0A0A0A]" : "bg-white")} />
      <span className={`${MONO} ml-auto flex h-5 items-center gap-1 px-1.5 text-[10px] leading-3 text-white`} style={{ background: BLUE }}>
        <Mark harness="opencode" className="size-2.5 text-white" />
        OpenCode
      </span>
    </div>
  );
}

/// The composer's agent menu open on all six, OpenCode last and picked, over
/// the message it will run: `HarnessComposer` without the chat, since the news
/// is the row, not a move.
function OpenCodeComposer() {
  const light = WHITE;
  return (
    <div aria-hidden className={cn("flex w-[300px] flex-col pt-2", PANEL(light))}>
      <div
        className={cn(
          "mr-2 flex w-[160px] flex-col self-end border",
          light
            ? "border-[#0000001A] bg-white shadow-[0_4px_12px_#00000014]"
            : "border-[#333333] bg-[#141414] shadow-[0_8px_24px_#000000A0]",
        )}
      >
        {HARNESS_ORDER.map((h) => {
          const picked = h === "opencode";
          return (
            <div key={h} className="flex h-[22px] items-center gap-2 px-2" style={{ background: picked ? BLUE : undefined }}>
              <Mark harness={h} className={cn("size-2.5", picked ? "text-white" : light ? "text-[#71717A]" : "text-[#8A8A8A]")} />
              <span className={cn(MONO, "text-[11px] leading-[14px]", picked ? "text-white" : light ? "text-[#3F3F46]" : "text-[#CFCFCF]")}>
                {AGENT_LABELS[h]}
              </span>
              {picked && <span className={`${MONO} ml-auto text-[9px] leading-3 text-white/70`}>New</span>}
            </div>
          );
        })}
      </div>
      <Composer light={light} text="Clean up the auth module" />
    </div>
  );
}

/// A task OpenCode already answered, the composer still on it.
function OpenCodeChat() {
  const light = WHITE;
  return (
    <div aria-hidden className={cn("flex w-[300px] flex-col", PANEL(light))}>
      <div className="flex flex-col gap-2 px-3 pt-2.5 pb-2">
        <You light={light}>Why is the orders page slow?</You>
        <Says harness="opencode" picked light={light}>
          An N+1 in the loader. Batched it.
        </Says>
      </div>
      <Composer light={light} text="Add a test for it" />
    </div>
  );
}

/// The six agents as tiles, the way the site's agent grid shows them,
/// OpenCode's the blue one.
function OpenCodeRow() {
  const light = WHITE;
  return (
    <div aria-hidden className="grid grid-cols-3 gap-2">
      {HARNESS_ORDER.map((h) => {
        const picked = h === "opencode";
        return (
          <div
            key={h}
            className={cn(
              "flex h-[72px] w-[104px] flex-col items-center justify-center gap-2",
              !picked && (light ? "bg-[#F4F4F5]" : "bg-[#0A0A0A]"),
            )}
            style={picked ? { background: BLUE } : undefined}
          >
            <Mark harness={h} className={cn("size-5", picked ? "text-white" : light ? "text-[#52525B]" : "text-[#CFCFCF]")} />
            <span className={cn(MONO, "text-[11px] leading-[14px]", picked ? "text-white" : light ? "text-[#3F3F46]" : "text-[#CFCFCF]")}>
              {AGENT_LABELS[h]}
            </span>
          </div>
        );
      })}
    </div>
  );
}

/// OpenCode's mark alone, centred, its counter's shade lighter on white as the
/// site draws it in light.
function OpenCodeLogo() {
  return (
    <svg aria-hidden viewBox="0 0 240 300" className={cn("h-[88px]", WHITE ? "text-[#0A0A0A]" : "text-white")} fill="currentColor">
      <path d="M180 240H60V120H180V240Z" opacity={WHITE ? 0.2 : 0.28} />
      <path d="M180 60H60V240H180V60ZM240 300H0V0H240V300Z" />
    </svg>
  );
}

/// The App Store link as a scannable code, dark on white with the four-module
/// quiet zone the spec asks for, since the tile around it is dark.
function Qr({ size }: { size: number }) {
  const n = APP_STORE_QR.length + 8;
  let d = "";
  APP_STORE_QR.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) if (row[x] === "1") d += `M${x + 4} ${y + 4}h1v1h-1z`;
  });
  return (
    <svg width={size} height={size} viewBox={`0 0 ${n} ${n}`} shapeRendering="crispEdges" className="shrink-0">
      <rect width={n} height={n} fill="#FFFFFF" />
      <path d={d} fill="#000000" />
    </svg>
  );
}

function ScanToInstall() {
  return (
    <div className="absolute top-1/2 right-7 flex -translate-y-1/2 flex-col items-center gap-2">
      <Qr size={100} />
      <span className={cn(MONO, "text-[11px] leading-[14px]", WHITE ? "text-[#0A0A0A]" : "text-white")}>Scan to install</span>
    </div>
  );
}

/// An iPhone as the site draws one, bleeding off the tile's foot.
function Phone({ left, width = 140, children }: { left: number; width?: number; children: ReactNode }) {
  return (
    <div className="absolute top-5 h-[300px] rounded-[24px] bg-[#2A2A2A] p-[5px]" style={{ left, width }}>
      <div className="relative h-full overflow-hidden rounded-[19px] bg-[#0A0A0A]">
        <div className="absolute top-[7px] left-1/2 h-[11px] w-[38px] -translate-x-1/2 rounded-full bg-[#1F1F1F]" />
        <div className="flex flex-col gap-2 px-2.5 pt-7">{children}</div>
      </div>
    </div>
  );
}

function PhoneTask({ title, dot }: { title: string; dot: string }) {
  return (
    <div className="flex items-center gap-1.5">
      <span className="size-1.5 shrink-0" style={{ background: dot }} />
      <span className={`${MONO} text-[10px] leading-3 text-white`}>{title}</span>
    </div>
  );
}

/// A permission card on the phone, Allow in blue: the agent asked, and the
/// reader answers from wherever they are.
function IPhonePermission() {
  return (
    <div aria-hidden className="absolute inset-0">
      <Phone left={70}>
        <PhoneTask title="Ship the release" dot={BLUE} />
        <Says harness="codex" small>
          Tests pass. Pushing the tag.
        </Says>
        <div className="flex flex-col gap-1.5 border border-[#333333] bg-[#161616] p-2">
          <span className={`${MONO} text-[8px] leading-[10px] text-[#8A8A8A]`}>Codex wants to run</span>
          <span className={`${MONO} text-[10px] leading-3 text-white`}>git push --tags</span>
          <div className="mt-0.5 flex gap-1">
            <span className={`${MONO} flex h-[18px] flex-1 items-center justify-center text-[9px] text-white`} style={{ background: BLUE }}>
              Allow
            </span>
            <span className={`${MONO} flex h-[18px] flex-1 items-center justify-center bg-[#262626] text-[9px] text-[#CFCFCF]`}>
              Deny
            </span>
          </div>
        </div>
      </Phone>
      <ScanToInstall />
    </div>
  );
}

function Alert({ title, body, mark }: { title: string; body: string; mark: string }) {
  return (
    <div className="flex items-center gap-2 bg-[#1F1F1F] p-[7px]">
      <span className="size-[14px] shrink-0" style={{ background: mark }} />
      <div className="flex min-w-0 flex-col">
        <span className={`${MONO} text-[9px] leading-3 text-white`}>{title}</span>
        <span className={`${MONO} truncate text-[8px] leading-[10px] text-[#8A8A8A]`}>{body}</span>
      </div>
    </div>
  );
}

/// An iPhone 16 Pro Max drawn to its own proportions (a 440×956pt screen,
/// 62pt corners, the Dynamic Island 126×37pt at 11pt), titanium rim and side
/// buttons, bleeding off the tile's foot, a real screenshot on its screen.
function RealPhone({ left, width = 150, src }: { left: number; width?: number; src: string }) {
  const pt = (width - 10) / 440;
  const radius = 62 * pt;
  const button = (side: "left" | "right", top: number, height: number) => (
    <span
      className="absolute w-[2px] rounded-[1px] bg-gradient-to-b from-[#5A5A5E] via-[#3A3A3C] to-[#5A5A5E]"
      style={{ [side]: -1.5, top: top * pt, height: height * pt }}
    />
  );
  return (
    <div className="absolute top-4" style={{ left, width }}>
      {button("left", 150, 50)}
      {button("left", 235, 85)}
      {button("left", 335, 85)}
      {button("right", 270, 135)}
      {button("right", 560, 70)}
      <div
        className={cn("relative bg-gradient-to-br from-[#8E8E93] via-[#3A3A3C] to-[#6E6E73] p-[1.5px]", WHITE ? "shadow-[0_16px_32px_#00000040]" : "shadow-[0_20px_40px_#000000C0]")}
        style={{ height: 956 * pt + 10, borderRadius: radius + 5 }}
      >
        <div className="h-full bg-black p-[3.5px]" style={{ borderRadius: radius + 3.5 }}>
          <div className="relative h-full overflow-hidden bg-black" style={{ borderRadius: radius }}>
            <img src={src} alt="" className="absolute inset-0 size-full object-cover object-top" />
            <span
              className="absolute left-1/2 -translate-x-1/2 rounded-full bg-black"
              style={{ top: 11 * pt, width: 126 * pt, height: 37 * pt }}
            />
          </div>
        </div>
      </div>
    </div>
  );
}

/// The app itself in the phone: the bot chat from its App Store screenshots
/// (`01-bot-chat`, the 6.9-inch export, kept at its full 1320px so the
/// 2x capture only ever shrinks it), a merge and two waiting tasks on it.
function IPhoneApp() {
  return (
    <div aria-hidden className="absolute inset-0">
      <RealPhone left={70} src="/demo/whats-new/ios-bot-chat.png" />
      <ScanToInstall />
    </div>
  );
}

/// An agent's question answered on the phone, one choice picked in blue,
/// with the alert that brought the reader there still at the top.
function IPhoneQuestion() {
  return (
    <div aria-hidden className="absolute inset-0">
      <Phone left={70}>
        <PhoneTask title="Add saved searches" dot={BLUE} />
        <div className="flex flex-col gap-1.5 border border-[#333333] bg-[#161616] p-2">
          <span className={`${MONO} text-[10px] leading-3 text-white`}>Where should they live?</span>
          {["Postgres", "SQLite", "Both"].map((o, i) => (
            <span
              key={o}
              className={cn(MONO, "flex h-[18px] items-center px-1.5 text-[9px]", i === 0 ? "text-white" : "bg-[#262626] text-[#CFCFCF]")}
              style={i === 0 ? { background: BLUE } : undefined}
            >
              {i + 1}. {o}
            </span>
          ))}
        </div>
      </Phone>
      <div className="absolute top-[30px] left-[44px] w-[160px] shadow-[0_8px_24px_#000000A0]">
        <Alert title="Claude Code asks" body="Add saved searches" mark={BLUE} />
      </div>
      <ScanToInstall />
    </div>
  );
}

/// The colours every relay take shares: a white card on the pale panel, or
/// a dark one on the black.
function relayInk() {
  const light = WHITE;
  return {
    light,
    card: light ? "bg-white shadow-[0_0_0_1px_#0000001A]" : "bg-[#141414]",
    dim: light ? "text-[#71717A]" : "text-[#8A8A8A]",
    ink: light ? "text-[#0A0A0A]" : "text-white",
    line: light ? "#D4D4D8" : "#3F3F46",
  };
}

/// A device as a square block: a glyph drawn in two rectangles, its name.
function DeviceBlock({ name, kind }: { name: string; kind: "laptop" | "phone" }) {
  const { card, ink, line } = relayInk();
  return (
    <div className={cn("flex w-[92px] shrink-0 flex-col items-center gap-2.5 py-4", card)}>
      {kind === "laptop" ? (
        <svg width="40" height="28" viewBox="0 0 40 28" aria-hidden>
          <rect x="6" y="2" width="28" height="19" fill="none" stroke={line} strokeWidth="2.5" />
          <rect x="1" y="23" width="38" height="3" fill={line} />
        </svg>
      ) : (
        <svg width="20" height="32" viewBox="0 0 20 32" aria-hidden>
          <rect x="1.5" y="1.5" width="17" height="29" fill="none" stroke={line} strokeWidth="2.5" />
          <rect x="7" y="25" width="6" height="2" fill={line} />
        </svg>
      )}
      <span className={cn(MONO, "text-[10px] leading-3", ink)}>{name}</span>
    </div>
  );
}

/// The link itself. The server and the phone, the old link broken in
/// grey and the new one, through the relay, in blue: the one thing that
/// changed, and what reconnecting makes.
function RelayLink() {
  const { light, dim, line } = relayInk();
  return (
    <div aria-hidden className={cn("flex w-[320px] items-stretch gap-[2px] p-2", PANEL(light))}>
      <DeviceBlock name="MacBook" kind="laptop" />
      <div className="flex min-w-0 flex-1 flex-col justify-center gap-5 px-3">
        <div className="flex flex-col gap-1.5">
          <svg width="100%" height="10" aria-hidden>
            <line x1="0" y1="5" x2="40%" y2="5" stroke={line} strokeWidth="2" strokeDasharray="4 3" />
            <line x1="60%" y1="5" x2="100%" y2="5" stroke={line} strokeWidth="2" strokeDasharray="4 3" />
            <svg x="50%" y="0" width="10" height="10" viewBox="0 0 10 10" overflow="visible">
              <path d="M-4 1 4 9M4 1-4 9" stroke={WHITE ? "#71717A" : "#8A8A8A"} strokeWidth="1.8" />
            </svg>
          </svg>
          <span className={cn(MONO, "text-center text-[9px] leading-3", dim)}>Old address</span>
        </div>
        <div className="flex flex-col gap-1.5">
          <div className="h-[3px] w-full" style={{ background: BLUE }} />
          <span className={cn(MONO, "text-center text-[9px] leading-3", light ? "text-[#0A0A0A]" : "text-white")}>Reconnected</span>
        </div>
      </div>
      <DeviceBlock name="iPhone" kind="phone" />
    </div>
  );
}

/// The page's own stripes (`Stripes`: 2px every 6px on screen), at the scale
/// a 400-wide tile is drawn on What's New's cards.
const stripes = (ink: string) => `repeating-linear-gradient(90deg, ${ink} 0 1.5px, transparent 1.5px 4.5px)`;

/// For a reader with nothing to reconnect: how long the link takes to come
/// back once the network returns, opentunnel against the relay, the short
/// blue bar the news. The times are #1669's silent-drop test on the deployed
/// relay, the mean of every run: 19.1s and 1.9s, shown as about 20 and 2.
function RelayComeback() {
  const { light, card, dim, ink, line } = relayInk();
  const bar = (label: string, seconds: number, now: boolean) => (
    <div className="flex items-center gap-3">
      <span className={cn(MONO, "w-11 shrink-0 text-[10px] leading-3", now ? ink : dim)}>{label}</span>
      <div className="relative h-6 flex-1">
        <div
          className="absolute inset-y-0 left-0"
          style={{
            width: `${(seconds / 20) * 100}%`,
            background: `${stripes(now ? "#0000001F" : "#0000000F")}, ${now ? BLUE : line}`,
          }}
        />
      </div>
      <span className={cn(MONO, "w-8 shrink-0 text-right text-[11px] leading-[14px]", now ? ink : dim)}>~{seconds}s</span>
    </div>
  );
  return (
    <div aria-hidden className={cn("flex w-[320px] flex-col gap-[2px] p-2", PANEL(light))}>
      <div className={cn("flex items-center justify-between px-3 py-2.5", card)}>
        <span className={cn(MONO, "text-[11px] leading-[14px]", ink)}>Back online after a network drop</span>
      </div>
      <div className={cn("flex flex-col gap-3 px-3 pt-4 pb-3", card)}>
        {bar("Before", 20, false)}
        {bar("Now", 2, true)}
        <div className="ml-14 mr-11 flex justify-between">
          {["0s", "5s", "10s", "15s", "20s"].map((t) => (
            <span key={t} className={cn(MONO, "text-[8px] leading-[10px]", dim)}>
              {t}
            </span>
          ))}
        </div>
      </div>
    </div>
  );
}

/// The look the 0.39 takes are drawn in: square cards 2px apart on a
/// near-black ground, Dray blue the only colour, mono for the UI drawn inside
/// and Inter light for the one big word or number. On white, pale grey cards
/// on the white card itself.
const DRAY_BLUE = "#1414FF";
function brandInk() {
  const light = WHITE;
  return {
    card: light ? "bg-[#F4F4F5]" : "bg-[#1C1C1C]",
    well: light ? "bg-white" : "bg-[#0A0A0A]",
    ink: light ? "text-[#0A0A0A]" : "text-white",
    dim: light ? "text-[#71717A]" : "text-[#8A8A8A]",
    faint: light ? "#D4D4D8" : "#3A3A3A",
  };
}
const HEAD: React.CSSProperties = { fontFamily: "Inter, sans-serif", fontWeight: 300, letterSpacing: "-0.03em" };

/// Bots on Cloud: this Mac off, the Cloud column still answering. Off and
/// Available are the two words; the blue is Cloud and the bot at work.
function CloudBots() {
  const { card, ink, dim, faint } = brandInk();
  const bot = (name: string, status: string, line: string, working: boolean) => (
    <div className={cn("flex items-center gap-2.5 px-3 py-2.5", card)}>
      <span
        className={cn(MONO, "flex size-6 shrink-0 items-center justify-center text-[11px]", working ? "text-white" : dim)}
        style={{ background: working ? DRAY_BLUE : faint }}
      >
        {name[0]}
      </span>
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        <div className="flex items-center justify-between">
          <span className={cn(MONO, "text-[11px] leading-[14px]", ink)}>{name}</span>
          <span className={cn(MONO, "text-[9px] leading-3", working ? ink : dim)}>{status}</span>
        </div>
        <span className={cn(MONO, "truncate text-[9px] leading-3", dim)}>{line}</span>
      </div>
    </div>
  );
  return (
    <div aria-hidden className="grid w-[352px] grid-cols-[116px_1fr] gap-[2px]">
      <div className={cn("flex flex-col justify-between p-3", card)}>
        <div className="flex flex-col gap-2">
          <svg width="34" height="24" viewBox="0 0 40 28">
            <rect x="6" y="2" width="28" height="19" fill="none" stroke={faint} strokeWidth="2.5" />
            <rect x="1" y="23" width="38" height="3" fill={faint} />
          </svg>
          <span className={cn(MONO, "text-[10px] leading-3", dim)}>This Mac</span>
        </div>
        <span className={cn("text-[34px] leading-9", dim)} style={HEAD}>
          Off
        </span>
      </div>
      <div className="flex flex-col gap-[2px]">
        <div className={cn("flex flex-col gap-2 p-3", card)}>
          <div className="flex items-center gap-1.5">
            <span className="flex size-4 items-center justify-center" style={{ background: DRAY_BLUE }}>
              <CloudIcon className="size-2.5 text-white" />
            </span>
            <span className={cn(MONO, "text-[10px] leading-3", ink)}>Cloud</span>
          </div>
          <span className={cn("text-[26px] leading-7", ink)} style={HEAD}>
            Available
          </span>
        </div>
        {bot("Scout", "Working", "Fixing the login loop", true)}
        {bot("Ledger", "Replied", "Invoices sent for May", false)}
      </div>
    </div>
  );
}

function Laptop({ stroke, size = 34 }: { stroke: string; size?: number }) {
  return (
    <svg width={size} height={(size * 28) / 40} viewBox="0 0 40 28" className="shrink-0">
      <rect x="6" y="2" width="28" height="19" fill="none" stroke={stroke} strokeWidth="2.5" />
      <rect x="1" y="23" width="38" height="3" fill={stroke} />
    </svg>
  );
}

function PhoneGlyph({ stroke }: { stroke: string }) {
  return (
    <svg width="16" height="26" viewBox="0 0 20 32" className="shrink-0">
      <rect x="1.5" y="1.5" width="17" height="29" fill="none" stroke={stroke} strokeWidth="2.5" />
      <rect x="7" y="25" width="6" height="2" fill={stroke} />
    </svg>
  );
}

function CloudChip({ label = "Cloud" }: { label?: string }) {
  const { ink } = brandInk();
  return (
    <span className="flex items-center gap-1.5">
      <span className="flex size-4 shrink-0 items-center justify-center" style={{ background: DRAY_BLUE }}>
        <CloudIcon className="size-2.5 text-white" />
      </span>
      <span className={cn(MONO, "text-[10px] leading-3", ink)}>{label}</span>
    </span>
  );
}

/// Cloud A: the bot's chat itself, answering. This Mac sits off beside it,
/// and the chat's header says where the bot runs.
function CloudChat() {
  const { card, well, ink, dim, faint } = brandInk();
  return (
    <div aria-hidden className="grid w-[352px] grid-cols-[104px_1fr] gap-[2px]">
      <div className={cn("flex flex-col justify-between p-3", card)}>
        <div className="flex flex-col gap-2">
          <Laptop stroke={faint} />
          <span className={cn(MONO, "text-[10px] leading-3", dim)}>This Mac</span>
        </div>
        <span className={cn("text-[34px] leading-9", dim)} style={HEAD}>
          Off
        </span>
      </div>
      <div className="flex flex-col gap-[2px]">
        <div className={cn("flex h-9 items-center justify-between px-3", card)}>
          <span className="flex items-center gap-2">
            <span className={cn(MONO, "flex size-5 items-center justify-center text-[10px] text-white")} style={{ background: DRAY_BLUE }}>
              S
            </span>
            <span className={cn(MONO, "text-[11px] leading-[14px]", ink)}>Scout</span>
          </span>
          <CloudChip />
        </div>
        <div className={cn("flex flex-col gap-2.5 p-3", card)}>
          <span className={cn(MONO, "self-end px-2 py-1 text-[10px] leading-[13px]", well, ink)}>Is the hotfix out?</span>
          <span className={cn(MONO, "text-[10px] leading-[14px]", ink)}>
            Merged and deployed.
            <br />
            <span className={dim}>Checkout works again.</span>
          </span>
          <span className={cn(MONO, "self-end px-2 py-1 text-[10px] leading-[13px]", well, ink)}>Thanks</span>
        </div>
      </div>
    </div>
  );
}

/// Cloud B, the pick: where things run. The phone reaches the bots on Cloud
/// along a blue line; the line to the computer is broken, since it is off.
/// Devices are named generically, since Cloud serves any computer and phone.
function CloudPath() {
  const { card, ink, dim, faint } = brandInk();
  const line = (on: boolean) => (
    <div className="flex w-6 shrink-0 items-center">
      {on ? (
        <div className="h-[2px] w-full" style={{ background: DRAY_BLUE }} />
      ) : (
        <svg width="24" height="2" className="overflow-visible">
          <line x1="0" y1="1" x2="24" y2="1" stroke={faint} strokeWidth="2" strokeDasharray="3 3" />
        </svg>
      )}
    </div>
  );
  return (
    <div aria-hidden className="flex w-[360px] items-stretch">
      <div className={cn("flex w-[76px] shrink-0 flex-col items-center justify-center gap-2.5 py-4", card)}>
        <Laptop stroke={faint} size={30} />
        <span className={cn(MONO, "text-center text-[10px] leading-3", dim)}>
          Computer
          <br />
          Off
        </span>
      </div>
      {line(false)}
      <div className={cn("flex flex-1 flex-col gap-[2px] p-[2px]")} style={{ background: DRAY_BLUE }}>
        <div className="flex h-8 items-center gap-1.5 px-2.5">
          <CloudIcon className="size-3 text-white" />
          <span className={cn(MONO, "text-[10px] leading-3 text-white")}>Dray Cloud</span>
        </div>
        {/* Real bot faces, on the app's own Green and Orange picks. */}
        {[
          { name: "Developer", face: { shape: "round", hue: 145, colour: "green" } },
          { name: "CTO", face: { shape: "boxy", hue: 50, colour: "orange" } },
        ].map(({ name, face }) => (
          <div key={name} className={cn("flex h-9 items-center gap-2 px-2.5", card)}>
            <BotAvatar seed={name} avatar={face} className="size-6 shrink-0" />
            <span className={cn(MONO, "text-[10px] leading-3", ink)}>{name}</span>
          </div>
        ))}
      </div>
      {line(true)}
      <div className={cn("flex w-[76px] shrink-0 flex-col items-center justify-center gap-2.5 py-4", card)}>
        <PhoneGlyph stroke={WHITE ? "#0A0A0A" : "#FFFFFF"} />
        <span className={cn(MONO, "text-[10px] leading-3", ink)}>Phone</span>
      </div>
    </div>
  );
}

/// Cloud C: overnight. The Mac went to sleep at 23:40; at 03:12 the bot on
/// Cloud is still working and reporting, the newest line in blue.
function CloudNight() {
  const { card, ink, dim } = brandInk();
  const row = (time: string, text: string, now?: boolean) => (
    <div className={cn("flex h-8 items-center gap-3 px-3", card)}>
      <span className={cn(MONO, "w-9 shrink-0 text-[10px] leading-3", now ? ink : dim)}>{time}</span>
      <span className={cn(MONO, "flex-1 truncate text-[10px] leading-3", now ? ink : dim)}>{text}</span>
      {now && <span className="size-1.5 shrink-0" style={{ background: DRAY_BLUE }} />}
    </div>
  );
  return (
    <div aria-hidden className="flex w-[340px] flex-col gap-[2px]">
      <div className={cn("flex items-end justify-between px-3 pt-3 pb-2.5", card)}>
        <span className={cn("text-[34px] leading-9", ink)} style={HEAD}>
          03:12
        </span>
        <div className="flex flex-col items-end gap-1.5">
          <CloudChip label="Scout on Cloud" />
          <span className={cn(MONO, "text-[9px] leading-3", dim)}>This Mac asleep since 23:40</span>
        </div>
      </div>
      {row("02:40", "Nightly tests failed on main")}
      {row("02:58", "Opened a fix: flaky date parse")}
      {row("03:12", "Checks pass. Ready for you", true)}
    </div>
  );
}

/// Three measurements, a card each: the number now in Inter, what it was in
/// mono, and a bar whose grey track is before and blue fill is now. From the
/// release's own runs: a warm start's first word (Claude Code, haiku), idle
/// CPU on a Mac, and every token of a new thread's "hi" on Opus.
function FasterLighter() {
  const { card, ink, dim, faint } = brandInk();
  const row = (label: string, now: string, was: string, share: number) => (
    <div className={cn("flex flex-col gap-2 px-3 pt-2.5 pb-3", card)}>
      <div className="flex items-end justify-between">
        <span className={cn(MONO, "text-[10px] leading-3", dim)}>{label}</span>
        <span className="flex items-baseline gap-2">
          <span className={cn(MONO, "text-[10px] leading-3 line-through", dim)}>{was}</span>
          <span className={cn("text-[24px] leading-6", ink)} style={HEAD}>
            {now}
          </span>
        </span>
      </div>
      <div className="h-[3px] w-full" style={{ background: faint }}>
        <div className="h-full" style={{ width: `${share * 100}%`, background: DRAY_BLUE }} />
      </div>
    </div>
  );
  return (
    <div aria-hidden className="flex w-[340px] flex-col gap-[2px]">
      {row("New task, first word", "1.3s", "2.6s", 1.337 / 2.642)}
      {row("Idle CPU", "4.9%", "11.8%", 4.9 / 11.8)}
      {row("Tokens to answer “hi”", "19.4K", "36.2K", 19.4 / 36.2)}
    </div>
  );
}

/// The grouped secret card: one heading, a row per name with its masked
/// field, and one Share in blue for all of them.
function SecretsCard() {
  const { card, well, ink, dim } = brandInk();
  const row = (name: string, dots: number, caret?: boolean) => (
    <div className={cn("flex h-[34px] items-center gap-2 px-3", card)}>
      <span className={cn(MONO, "w-[128px] shrink-0 text-[10px] leading-3", ink)}>{name}</span>
      <div className={cn("flex h-[22px] min-w-0 flex-1 items-center px-2", well)}>
        <span className={cn(MONO, "text-[10px] leading-3 tracking-[0.1em]", ink)}>{"•".repeat(dots)}</span>
        {caret && <span className={cn("ml-px h-3 w-px", WHITE ? "bg-[#0A0A0A]" : "bg-white")} />}
      </div>
    </div>
  );
  return (
    <div aria-hidden className="flex w-[340px] flex-col gap-[2px]">
      <div className={cn("flex h-[34px] items-center justify-between px-3", card)}>
        <span className={cn(MONO, "text-[11px] leading-[14px]", ink)}>Cloudflare R2</span>
        <span className={cn(MONO, "text-[10px] leading-3", dim)}>3 secrets</span>
      </div>
      {row("R2_ACCOUNT_ID", 12)}
      {row("R2_ACCESS_KEY_ID", 16)}
      {row("R2_SECRET_ACCESS_KEY", 9, true)}
      <div className={cn("flex h-[38px] items-center justify-end px-3", card)}>
        <span className={cn(MONO, "flex h-6 items-center px-3 text-[10px] leading-3 text-white")} style={{ background: DRAY_BLUE }}>
          Share
        </span>
      </div>
    </div>
  );
}

/// The 0.40 takes: `brandInk`'s cards, with Inter for every word, light for
/// the headline and regular for the UI's own labels.
const UI = "[font-family:Inter,sans-serif] tracking-[-0.01em]";

/// A task's sandbox as a row: the Boat glyph and the task's name, blue for
/// the one at work.
function SandboxRow({ name, on }: { name: string; on?: boolean }) {
  const { card, ink, dim } = brandInk();
  return (
    <div className={cn("flex h-8 items-center gap-2 px-3", on ? "text-white" : card)} style={on ? { background: DRAY_BLUE } : undefined}>
      <BoatIcon className={cn("size-3 shrink-0", on ? "text-white" : dim)} />
      <span className={cn(UI, "truncate text-[10px] leading-4", on ? "text-white" : ink)}>{name}</span>
    </div>
  );
}

/// Bring your own Boat A: the whole setup in order. Boat connected across the
/// top, then the agents signed in once, the project's base, and a sandbox per
/// task, the one at work in blue.
function BoatPath() {
  const { card, ink, dim } = brandInk();
  const head = (text: string) => (
    <span className={cn("text-[18px] leading-6", ink)} style={HEAD}>
      {text}
    </span>
  );
  const agents: [ReactNode, string][] = [
    [<AgentIcon harness="claude_code" className="size-3" />, "Claude"],
    [<AgentIcon harness="codex" className="size-3" />, "Codex"],
    [<GitHubIcon className="size-3" />, "GitHub"],
  ];
  return (
    <div aria-hidden className="flex w-[352px] flex-col gap-[2px]">
      <div className={cn("flex h-12 items-center justify-between px-3", card)}>
        <span className="flex items-center gap-2">
          <span className="flex size-6 items-center justify-center bg-white">
            <BoatIcon className="size-4 text-[#0A0A0A]" />
          </span>
          <span className={cn("text-[22px] leading-7", ink)} style={HEAD}>
            Boat
          </span>
        </span>
        <span className={cn(UI, "flex items-center gap-1.5 text-[10px] leading-4", dim)}>
          <span className="size-1.5" style={{ background: DRAY_BLUE }} />
          Connected
        </span>
      </div>
      <div className="grid grid-cols-[100px_100px_1fr] gap-[2px]">
        <div className={cn("flex flex-col gap-3 p-3", card)}>
          {head("Sign-ins")}
          <div className="flex flex-col gap-2">
            {agents.map(([mark, name]) => (
              <span key={name} className={cn(UI, "flex items-center gap-2 text-[10px] leading-4", ink)}>
                <span className={cn("flex", dim)}>{mark}</span>
                {name}
              </span>
            ))}
          </div>
        </div>
        <div className={cn("flex flex-col gap-3 p-3", card)}>
          {head("Base")}
          <span className={cn(UI, "flex items-center gap-2 text-[10px] leading-4", ink)}>
            <FolderIcon className={cn("size-3 shrink-0", dim)} />
            Hello-World
          </span>
        </div>
        <div className="flex flex-col gap-[2px]">
          <div className={cn("flex h-12 items-center px-3", card)}>{head("Tasks")}</div>
          <SandboxRow name="Fix login loop" on />
          <SandboxRow name="Add dark mode" />
          <SandboxRow name="Bump dependencies" />
        </div>
      </div>
    </div>
  );
}

/// Bring your own Boat B: where it is picked. The composer's machine menu
/// open on Boat, the one blue, over the message it will run, its field held
/// by a focus ring so it reads as an input and its send button saying what
/// pressing it does.
function BoatMenu() {
  const { card, well, ink, dim } = brandInk();
  // Dray's --ring: oklch(0.55 0 0) in light, oklch(0.62 0 0) in dark.
  const RING = WHITE ? "#737373" : "#8E8E8E";
  const rows: [ReactNode, string, boolean][] = [
    [<LaptopIcon className="size-4 shrink-0" />, "This Mac", false],
    [<BoatIcon className="size-4 shrink-0" />, "Boat", true],
  ];
  return (
    <div aria-hidden className={cn("flex w-[320px] flex-col gap-3 p-3", card)}>
      <div className="flex flex-col gap-[2px]">
        {rows.map(([icon, name, on]) => (
          <span
            key={name}
            className={cn("flex h-10 items-center gap-3 px-3", on ? "text-white" : cn(well, ink))}
            style={on ? { background: DRAY_BLUE } : undefined}
          >
            <span className={cn("flex", !on && dim)}>{icon}</span>
            <span className="text-[18px] leading-6" style={HEAD}>
              {name}
            </span>
          </span>
        ))}
      </div>
      {/* The app's own focus ring (`focus-visible:border-ring ring-3
          ring-ring/50`): a 1px edge and a soft 3px halo at half strength, in
          the Dray theme's --ring, which is grey rather than blue. */}
      <div
        className={cn("flex h-12 items-center gap-2 pr-2 pl-3", well)}
        style={{ boxShadow: `0 0 0 1px ${RING}, 0 0 0 4px ${RING}80` }}
      >
        <span className={cn(UI, "text-[11px] leading-4", ink)}>Fix login loop</span>
        <span className={cn("-ml-1 h-4 w-px", WHITE ? "bg-[#0A0A0A]" : "bg-white")} />
        <span
          className={cn(
            UI,
            "ml-auto flex h-8 items-center gap-1 px-3 text-[11px] leading-4",
            WHITE ? "bg-[#0A0A0A] text-white" : "bg-white text-[#0A0A0A]",
          )}
        >
          New task
          <svg width="12" height="12" viewBox="0 0 24 24" className="shrink-0">
            <path d="M4 12h14M12 5l7 7-7 7" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="square" />
          </svg>
        </span>
      </div>
    </div>
  );
}

/// Prompt suggestions: Claude Code's last reply, and under it the empty
/// composer, focused, holding the next prompt it expects as grey ghost text,
/// with Tab in blue to take it.
function PromptSuggestion() {
  const { card, well, ink, dim } = brandInk();
  const RING = WHITE ? "#737373" : "#8E8E8E";
  return (
    <div aria-hidden className="flex w-[320px] flex-col gap-[2px]">
      <div className={cn("flex items-center gap-2 px-3 py-3", card)}>
        <span className={cn("flex size-5 shrink-0 items-center justify-center", WHITE ? "bg-[#E4E4E7]" : "bg-[#262626]")}>
          <AgentIcon harness="claude_code" className={cn("size-3", dim)} />
        </span>
        <span className={cn(UI, "text-[11px] leading-4", ink)}>Fixed the redirect. Tests pass.</span>
      </div>
      <div className={cn("p-3", card)}>
        <div
          className={cn("flex h-14 items-center gap-3 pr-3 pl-3", well)}
          style={{ boxShadow: `0 0 0 1px ${RING}, 0 0 0 4px ${RING}80` }}
        >
          <span className={cn("h-5 w-px shrink-0", WHITE ? "bg-[#0A0A0A]" : "bg-white")} />
          <span className={cn("-ml-2 flex-1 truncate text-[18px] leading-6", dim)} style={HEAD}>
            Open a pull request
          </span>
          <span className={cn(UI, "flex h-6 items-center px-2 text-[10px] leading-4 text-white")} style={{ background: DRAY_BLUE }}>
            Tab
          </span>
        </div>
      </div>
    </div>
  );
}

/// A bot's Tasks panel, a card per status group under its label in the order
/// the tab sorts by: Needs you across the top in blue, then Ready to merge,
/// Almost ready, Idle and Working, a task each.
function TasksLabels() {
  const { card, ink, dim, faint } = brandInk();
  const task = (name: string, on?: boolean) => (
    <span className={cn(UI, "flex items-center gap-2 text-[10px] leading-4", on ? "text-white" : dim)}>
      <span className="size-2 shrink-0" style={{ background: on ? "#FFFFFF" : faint }} />
      {name}
    </span>
  );
  const label = (text: string, on?: boolean) => (
    <span className={cn("text-[16px] leading-5", on ? "text-white" : ink)} style={HEAD}>
      {text}
    </span>
  );
  const group = (text: string, name: string) => (
    <div className={cn("flex flex-col gap-1 p-3", card)}>
      {label(text)}
      {task(name)}
    </div>
  );
  return (
    <div aria-hidden className="grid w-[352px] grid-cols-2 gap-[2px]">
      <div className="col-span-2 flex h-10 items-center justify-between px-3" style={{ background: DRAY_BLUE }}>
        {label("Needs you", true)}
        {task("Bump dependencies", true)}
      </div>
      {group("Ready to merge", "Fix login loop")}
      {group("Almost ready", "Add dark mode")}
      {group("Idle", "Rename CLI flags")}
      {group("Working", "Write onboarding docs")}
    </div>
  );
}

/// Antigravity A: where it is picked. The composer's agent menu, all seven
/// with Antigravity last and blue, beside the model it brings and that
/// model's effort ladder, High picked. Cards 4px apart on a 4px grid.
function AgyPicker() {
  const { card, well, ink, dim } = brandInk();
  return (
    <div aria-hidden className="flex w-[352px] gap-1">
      <div className={cn("flex w-[120px] shrink-0 flex-col p-1", card)}>
        {HARNESS_ORDER.map((h) => {
          const on = h === "antigravity";
          return (
            <span
              key={h}
              className={cn(UI, "flex h-6 items-center gap-2 px-2 text-xs leading-4 whitespace-nowrap", on ? "text-white" : ink)}
              style={on ? { background: DRAY_BLUE } : undefined}
            >
              <AgentIcon harness={h} className={cn("size-3", on ? "text-white" : dim)} />
              {AGENT_LABELS[h]}
            </span>
          );
        })}
      </div>
      <div className="flex flex-1 flex-col gap-1">
        <div className={cn("flex flex-1 flex-col justify-between p-3", card)}>
          <span className={cn(UI, "text-xs leading-4", dim)}>Model</span>
          <span className={cn("text-[20px] leading-6", ink)} style={HEAD}>
            Gemini 4 Hydrogen
          </span>
        </div>
        <div className={cn("flex flex-col gap-2 p-3", card)}>
          <span className={cn(UI, "text-xs leading-4", dim)}>Effort</span>
          <div className="grid grid-cols-4 gap-1">
            {["Low", "Medium", "High", "XHigh"].map((level) => {
              const on = level === "High";
              return (
                <span
                  key={level}
                  className={cn(UI, "flex h-8 items-center justify-center text-xs leading-4", on ? "text-white" : cn(well, ink))}
                  style={on ? { background: DRAY_BLUE } : undefined}
                >
                  {level}
                </span>
              );
            })}
          </div>
        </div>
      </div>
    </div>
  );
}

/// Antigravity B: the mark in Google's four colours, the only colour on the
/// tile, and the three places it now runs beside it: tasks, bots and Boat.
function AgyMark() {
  const { card, ink, dim } = brandInk();
  const places: [ReactNode, string][] = [
    [<ChatIcon className={cn("size-4", dim)} />, "Tasks"],
    [
      <BotAvatar seed="Developer" avatar={{ shape: "round", hue: 145, colour: "green" }} still className="size-5" />,
      "Bots",
    ],
    [<BoatIcon className={cn("size-4", dim)} />, "Boat"],
  ];
  return (
    <div aria-hidden className="flex w-[352px] gap-1">
      <div className={cn("flex w-[176px] shrink-0 flex-col items-center justify-center gap-4", card)}>
        <AgentIcon harness="antigravity" brand className="size-16" />
        <span className={cn("text-[22px] leading-7", ink)} style={HEAD}>
          Antigravity
        </span>
      </div>
      <div className="flex flex-1 flex-col gap-1">
        {places.map(([icon, name]) => (
          <div key={name} className={cn("flex flex-1 items-center gap-3 px-4", card)}>
            <span className="flex size-5 items-center justify-center">{icon}</span>
            <span className={cn("text-[18px] leading-6", ink)} style={HEAD}>
              {name}
            </span>
            <AgentIcon harness="antigravity" brand className="ml-auto size-4" />
          </div>
        ))}
      </div>
    </div>
  );
}

/// Antigravity's mark alone, centred, in Google's four colours, as
/// `OpenCodeLogo` draws OpenCode's.
function AgyLogo() {
  return <AgentIcon harness="antigravity" brand className="size-[88px]" />;
}

/// The 0.46 takes, in `brandInk`'s look on white whatever the theme: flat
/// square blocks 2px apart, Inter Light for the key word, Dray blue on the one
/// thing that matters where it suits, brand or app colours elsewhere. The
/// terminal's lines alone are mono.
const INK = { card: "bg-[#F4F4F5]", well: "bg-white", ink: "text-[#0A0A0A]", dim: "text-[#71717A]" };
const BLUE_FILL = { background: DRAY_BLUE };
/// What a `card` frame leaves inside its edges, in the 352px a take is laid
/// out at, which every 0.46 take fills whole.
const BOX = "h-[200px] w-[352px]";

/// Terminal tabs: the task's tabs, Terminal picked in blue and + beside it, over the
/// terminal itself, a dev server up in its own mono type.
function TerminalTab() {
  const { card, well, ink, dim } = INK;
  const tab = (icon: ReactNode, name: string, on?: boolean) => (
    <span
      className={cn("flex h-12 items-center gap-2 px-3", on ? "text-white" : cn(card, dim))}
      style={on ? BLUE_FILL : undefined}
    >
      {icon}
      <span className="text-[18px] leading-6" style={HEAD}>
        {name}
      </span>
    </span>
  );
  const line = "whitespace-pre text-[11px] leading-4";
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px]", BOX)}>
      {/* Each tab as wide as its label, and + for a new one, so the row reads as tabs. */}
      <div className="flex gap-[2px]">
        {tab(<ChatIcon className="size-4 shrink-0" />, "Chat")}
        {tab(<CommandLineIcon className="size-4 shrink-0" />, "Terminal", true)}
        <span className={cn("flex size-12 items-center justify-center", card, dim)}>
          <Plus className="size-4" strokeWidth={2} />
        </span>
      </div>
      <div className={cn("flex flex-1 flex-col p-3", card)}>
        <div className={cn("flex flex-1 flex-col px-3 py-2", well, ink)} style={{ fontFamily: TERMINAL_FONT }}>
          <span className={line}>
            <span className={dim}>pennant $</span> pnpm dev
          </span>
          <span className={line}> </span>
          <span className={line}>{"  Ready in 412 ms"}</span>
          <span className={line}>
            {"  Local  "}
            <span style={{ color: DRAY_BLUE }}>http://localhost:3000</span>
          </span>
          <span className={line}> </span>
          <span className={line}>
            <span className={dim}>pennant $</span>{" "}
            <span className="inline-block h-4 w-[7px] bg-[#0A0A0A] align-top" />
          </span>
        </div>
      </div>
    </div>
  );
}

/// Your own sandbox account: the providers to run tasks on, Boat among them,
/// Instabox picked in blue. Each mark's inner strokes take its row's fill.
function SandboxPick() {
  const { card, well, ink, dim } = INK;
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px] p-3", BOX, card)}>
      {PROVIDERS.map((p) => {
        const on = p === "instabox";
        return (
          <span
            key={p}
            className={cn("flex flex-1 items-center gap-3 px-3", on ? "text-white" : cn(well, ink))}
            style={{ ...(on ? BLUE_FILL : null), ["--card" as string]: on ? DRAY_BLUE : "#FFFFFF" }}
          >
            <SandboxIcon provider={p} className={cn("size-4 shrink-0", !on && dim)} />
            <span className="text-[18px] leading-6" style={HEAD}>
              {providerLabel(p)}
            </span>
          </span>
        );
      })}
    </div>
  );
}

/// Bases that set themselves up: a base's build as its steps, the done ones
/// checked in the app's green, Auto fix at work under the app's spinner and
/// Save base still to come.
function BaseSetup() {
  const { card, ink, dim } = INK;
  const steps: [string, "done" | "running" | "waiting"][] = [
    ["Clone", "done"],
    ["Install", "done"],
    ["Build web", "done"],
    ["Auto fix", "running"],
    ["Save base", "waiting"],
  ];
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px]", BOX)}>
      {steps.map(([step, state]) => (
        <span key={step} className={cn("flex flex-1 items-center gap-3 px-3", card, state === "waiting" ? dim : ink)}>
          {state === "done" ? (
            // The app's light --accent-add, fixed: a capture frame has no theme to read it from.
            <CheckIcon className="size-4 shrink-0" style={{ color: "oklch(0.585 0.174 163)" }} />
          ) : state === "running" ? (
            <Spinner className="size-4 shrink-0" />
          ) : (
            <svg viewBox="0 0 24 24" aria-hidden className="size-4 shrink-0 text-[#D4D4D8]">
              <circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" strokeWidth="2" />
            </svg>
          )}
          <span className="text-[18px] leading-6" style={HEAD}>
            {step}
          </span>
        </span>
      ))}
    </div>
  );
}

/// GitLab's tanuki in its own three oranges, as its press kit draws it.
function GitLabLogo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 25 24" aria-hidden className={className}>
      <path
        d="m24.507 9.5-.034-.09L21.082.562a.896.896 0 0 0-1.694.091l-2.29 7.01H7.825L5.535.653a.898.898 0 0 0-1.694-.09L.451 9.411.416 9.5a6.297 6.297 0 0 0 2.09 7.278l.012.01.03.022 5.16 3.867 2.56 1.935 1.554 1.176a1.051 1.051 0 0 0 1.268 0l1.555-1.176 2.56-1.935 5.197-3.89.014-.01A6.297 6.297 0 0 0 24.507 9.5Z"
        fill="#E24329"
      />
      <path
        d="m24.507 9.5-.034-.09a11.44 11.44 0 0 0-4.56 2.051l-7.447 5.632 4.742 3.584 5.197-3.89.014-.01A6.297 6.297 0 0 0 24.507 9.5Z"
        fill="#FC6D26"
      />
      <path
        d="m7.707 20.677 2.56 1.935 1.555 1.176a1.051 1.051 0 0 0 1.268 0l1.555-1.176 2.56-1.935-4.743-3.584-4.755 3.584Z"
        fill="#FCA326"
      />
      <path
        d="M5.01 11.461a11.43 11.43 0 0 0-4.56-2.05L.416 9.5a6.297 6.297 0 0 0 2.09 7.278l.012.01.03.022 5.16 3.867 4.745-3.584-7.444-5.632Z"
        fill="#FC6D26"
      />
    </svg>
  );
}

/// GitLab: its tanuki in its own colours and its name across the top, its
/// merge requests and issues side by side under it.
function GitLabWork() {
  const { card, well, ink, dim } = INK;
  const column = (title: string, icon: ReactNode, rows: string[]) => (
    <div className={cn("flex flex-col gap-2 p-3", card)}>
      <span className={cn("text-[16px] leading-5", ink)} style={HEAD}>
        {title}
      </span>
      <div className="flex flex-1 flex-col gap-[2px]">
        {rows.map((row) => (
          <span key={row} className={cn(UI, "flex flex-1 items-center gap-2 px-2 text-[11px] leading-4", well, ink)}>
            <span className={cn("flex", dim)}>{icon}</span>
            <span className="truncate">{row}</span>
          </span>
        ))}
      </div>
    </div>
  );
  return (
    <div aria-hidden className={cn("flex flex-col gap-3", BOX)}>
      {/* Straight on the white card, at the tile's top edge like every other take. */}
      <div className={cn("flex items-center gap-3", ink)}>
        <GitLabLogo className="size-6" />
        <span className="text-[22px] leading-6" style={HEAD}>
          GitLab
        </span>
      </div>
      <div className="grid flex-1 grid-cols-2 gap-[2px]">
        {column("Merge requests", <GitPullRequest className="size-3" strokeWidth={2} />, ["Fix login loop", "Add dark mode"])}
        {column("Issues", <CircleDot className="size-3" strokeWidth={2} />, ["Login loops on Safari", "Export to CSV"])}
      </div>
    </div>
  );
}

/// The 0.47 takes, in the 0.46 look: `INK`'s blocks on white, Inter alone,
/// Dray blue on the one row that matters.

/// A row of a 0.47 list: a mark and a name in Inter Light, `note` small at
/// its end, blue where `on`.
function ListRow({ icon, name, note, on }: { icon: ReactNode; name: string; note?: string; on?: boolean }) {
  const { well, ink, dim } = INK;
  return (
    <span
      className={cn("flex flex-1 items-center gap-3 px-3", on ? "text-white" : cn(well, ink))}
      style={{ ...(on ? BLUE_FILL : null), ["--card" as string]: on ? DRAY_BLUE : "#FFFFFF" }}
    >
      <span className={cn("flex shrink-0", !on && dim)}>{icon}</span>
      <span className="text-[18px] leading-6" style={HEAD}>
        {name}
      </span>
      {note && <span className={cn(UI, "ml-auto text-[11px] leading-4", on ? "text-white/80" : dim)}>{note}</span>}
    </span>
  );
}

/// A registry agent's own mark, as the app's Add agent menu draws it: its
/// SVG as a mask over the text colour. Copied from the ACP registry into
/// `demo/whats-new/acp/`, so a capture needs no network.
function RegistryMark({ id }: { id: string }) {
  const mask = `url("/demo/whats-new/acp/${id}.svg") center / contain no-repeat`;
  return <span className="block size-4 bg-current" style={{ mask, WebkitMask: mask }} />;
}

/// Any ACP agent: three off the ACP registry with their own marks, and omp,
/// added as the reader's own command, in blue.
function AcpAgents() {
  const { card } = INK;
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px] p-3", BOX, card)}>
      <ListRow icon={<RegistryMark id="amp" />} name="Amp" note="ACP registry" />
      <ListRow icon={<RegistryMark id="gemini" />} name="Gemini CLI" note="ACP registry" />
      <ListRow icon={<RegistryMark id="goose" />} name="goose" note="ACP registry" />
      <ListRow icon={<SquareTerminal className="size-4" strokeWidth={2} />} name="omp" note="omp acp" on />
    </div>
  );
}

/// Rejected sandbox plugins take: a provider's folder, its manifest and its program, as
/// Cubicle's in docs/sandbox-plugins/ are named, and
/// beside it the provider it makes, Cubicle, picked in blue under Boat and
/// E2B.
function SandboxPluginFolder() {
  const { card, well, ink, dim } = INK;
  const file = (name: string) => (
    <span className={cn(UI, "flex flex-1 items-center gap-2 px-3 text-[11px] leading-4", well, ink)}>
      <FileText className={cn("size-3 shrink-0", dim)} strokeWidth={2} />
      {name}
    </span>
  );
  return (
    <div aria-hidden className={cn("flex items-center gap-3", BOX)}>
      <div className={cn("flex h-full w-[136px] shrink-0 flex-col gap-[2px] p-3", card)}>
        <span className={cn("flex h-10 items-center gap-2", ink)}>
          <FolderIcon className={cn("size-4 shrink-0", dim)} />
          <span className="text-[18px] leading-6" style={HEAD}>
            cubicle
          </span>
        </span>
        {file("plugin.json")}
        {file("plugin.mjs")}
      </div>
      <svg width="16" height="16" viewBox="0 0 24 24" className={cn("shrink-0", dim)}>
        <path d="M4 12h14M12 5l7 7-7 7" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="square" />
      </svg>
      <div className={cn("flex h-full flex-1 flex-col gap-[2px] p-3", card)}>
        <ListRow icon={<SandboxIcon provider="boat" className="size-4" />} name="Boat" />
        <ListRow icon={<SandboxIcon provider="e2b" className="size-4" />} name="E2B" />
        <ListRow icon={<SandboxIcon provider="cubicle" className="size-4" />} name="Cubicle" on />
      </div>
    </div>
  );
}

/// Sandbox plugins: the providers as slots, the four built in, Cubicle
/// plugged in through its plugin in blue, and an empty slot for yours.
function SandboxPlugins() {
  const { card, ink, dim } = INK;
  const slot = (p: SandboxProvider, on?: boolean) => (
    <span
      key={p}
      className={cn("flex flex-col justify-between p-3", on ? "text-white" : cn(card, ink))}
      style={{ ...(on ? BLUE_FILL : null), ["--card" as string]: on ? DRAY_BLUE : "#F4F4F5" }}
    >
      <SandboxIcon provider={p} className={cn("size-5", !on && dim)} />
      <span className="text-[20px] leading-6" style={HEAD}>
        {p === "cubicle" ? "Cubicle" : providerLabel(p)}
      </span>
    </span>
  );
  return (
    <div aria-hidden className={cn("grid grid-cols-3 grid-rows-2 gap-[2px]", BOX)}>
      {(["boat", "instabox", "agent37", "e2b"] as SandboxProvider[]).map((p) => slot(p))}
      {slot("cubicle", true)}
      <span className={cn("flex flex-col justify-between p-3 outline-1 -outline-offset-1 outline-dashed outline-[#A1A1AA]", dim)}>
        <Plus className="size-5" strokeWidth={2} />
        <span className="text-[20px] leading-6" style={HEAD}>
          Yours
        </span>
      </span>
    </div>
  );
}

/// Browser profiles: each with its own marble face, as the app draws one.
/// Default in blue is where every task signs in; Work is a space's own.
function BrowserProfiles() {
  const { card } = INK;
  // The app's marble faces come from boring-avatars, which arrives with
  // #1990; until then three are drawn here in its palette, bot faces' colours.
  const face = (a: string, b: string, c: string) => (
    <span
      className="block size-5 rounded-full"
      style={{ background: `radial-gradient(circle at 30% 70%, ${c} 0 22%, transparent 55%), radial-gradient(circle at 75% 25%, ${b} 0 25%, transparent 60%), ${a}` }}
    />
  );
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px] p-3", BOX, card)}>
      <ListRow icon={face("#3e82f4", "#895df3", "#55b5a4")} name="Default" note="Every task" on />
      <ListRow icon={face("#e9993a", "#e74897", "#3e82f4")} name="Work" note="Pennant space" />
      <ListRow icon={face("#55b5a4", "#e9993a", "#895df3")} name="Personal" />
    </div>
  );
}

/// Island Labs, as #2254 draws it: a bot's face in the screen's corner with
/// its replies beside it in `Bubbles.swift`'s blue bubbles, read aloud, and
/// under them the island's open key, held to talk.
function IslandLabs() {
  const { card, ink, dim } = INK;
  // `Bubble`'s fill: the app's dark `.user-bubble`, oklch(0.562 0.17 252).
  const BUBBLE = "#0076D4";
  const bubble = (text: string) => (
    <span className={cn(UI, "self-start rounded-[18px] px-3.5 py-2 text-[14px] leading-6 text-white")} style={{ background: BUBBLE }}>
      {text}
    </span>
  );
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px]", BOX)}>
      {/* As `BubblesView` lines them up: the face's centre on the first bubble's. */}
      <div className="flex flex-1 items-center gap-2">
        <BotFace seed="Scout" avatar={{ shape: "round", hue: 250, colour: "blue" }} className="mb-11 size-14 shrink-0" />
        <div className="flex flex-col gap-1">
          {bubble("Fixed the login loop.")}
          {bubble("The pull request is up, checks passing.")}
        </div>
      </div>
      <div className="grid h-12 grid-cols-2 gap-[2px]">
        <span className={cn("flex items-center gap-2 px-3", card, ink)}>
          <span className={cn(UI, "flex h-6 items-center bg-white px-2 text-[11px] leading-4 shadow-[0_0_0_1px_#0000001F]")}>⌃ control</span>
          <span className="text-[16px] leading-5" style={HEAD}>
            Hold to talk
          </span>
        </span>
        <span className={cn("flex items-center gap-2 px-3", card, ink)}>
          <Volume2 className={cn("size-4 shrink-0", dim)} strokeWidth={2} />
          <span className="text-[16px] leading-5" style={HEAD}>
            Read aloud
          </span>
        </span>
      </div>
    </div>
  );
}

/// Any machine: the composer's machine list for pennant, devbox picked in blue
/// though it has no copy, and the line that says sending adds it there.
function MachinePick() {
  const { card, ink, dim } = INK;
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px]", BOX)}>
      <div className={cn("flex flex-1 flex-col gap-[2px] p-3", card)}>
        <ListRow icon={<LaptopIcon className="size-4" />} name="This Mac" />
        <ListRow icon={<ServerFilledIcon className="size-4" />} name="devbox" note="Not added" on />
        <ListRow icon={<ServerFilledIcon className="size-4" />} name="studio" note="Not added" />
      </div>
      <div className={cn("flex h-12 items-center gap-2 px-3", card)}>
        <FolderIcon className={cn("size-4 shrink-0", dim)} />
        <span className={cn(UI, "text-[11px] leading-4", ink)}>Sending adds pennant to devbox</span>
        <span className={cn(UI, "ml-auto flex h-8 items-center gap-1 bg-[#0A0A0A] px-3 text-[11px] leading-4 text-white")}>
          New task
          <svg width="12" height="12" viewBox="0 0 24 24" className="shrink-0">
            <path d="M4 12h14M12 5l7 7-7 7" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="square" />
          </svg>
        </span>
      </div>
    </div>
  );
}

/// The next release's takes, in the 0.47 look with equal padding all round
/// (`pad`): what a `pad` frame leaves inside its edges at 352px wide.
const PAD_BOX = "h-[183px] w-[352px]";

const RIGHT_ARROW = (
  <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden className="shrink-0 text-[#A1A1AA]">
    <path d="M4 12h14M12 5l7 7-7 7" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="square" />
  </svg>
);

/// Session import: the seven agents Dray imports from as a list, flowing into
/// Dray in blue.
function ImportSessions() {
  const { card, ink, dim } = INK;
  const agents: BuiltinHarness[] = ["claude_code", "codex", "pi", "omp", "opencode", "grok", "fx"];
  return (
    <div aria-hidden className={cn("flex items-center gap-3", PAD_BOX)}>
      <div className="flex h-full min-w-0 flex-1 flex-col gap-[2px]">
        {agents.map((h) => (
          <span key={h} className={cn("flex flex-1 items-center gap-3 px-3", card, ink)}>
            <Mark harness={h} className={cn("size-3.5", dim)} />
            <span className="text-[16px] leading-5" style={HEAD}>
              {AGENT_LABELS[h]}
            </span>
          </span>
        ))}
      </div>
      {RIGHT_ARROW}
      <span className="flex h-full w-[120px] shrink-0 flex-col justify-between p-3 text-white" style={BLUE_FILL}>
        <ChatIcon className="size-5" />
        <span className="text-[28px] leading-8" style={HEAD}>
          Dray
        </span>
      </span>
    </div>
  );
}

/// The vault: one saved key, its name in Inter Light over its value hidden
/// as dots, a blue lock in the corner.
function VaultKey() {
  const { card, ink, dim } = INK;
  return (
    <div aria-hidden className={cn("relative flex flex-col justify-center gap-6 px-6", PAD_BOX, card, ink)}>
      <span className="absolute top-0 right-0 flex size-14 items-center justify-center text-white" style={BLUE_FILL}>
        <VaultIcon className="size-6" />
      </span>
      <span className="flex items-center gap-3">
        <KeyIcon className={cn("size-5 shrink-0", dim)} />
        <span className="text-[26px] leading-8" style={HEAD}>
          OPENAI_API_KEY
        </span>
      </span>
      <span className="flex gap-2.5 pl-8">
        {Array.from({ length: 14 }, (_, i) => (
          <span key={i} className="block size-3 rounded-full bg-[#0A0A0A]" />
        ))}
      </span>
    </div>
  );
}

/// omp's brand mark alone: `PiMark` from omp.sh's own site, copied whole
/// into `demo/whats-new/omp-mark.svg`.
function OmpLogo() {
  return (
    <div aria-hidden className={cn("flex items-center justify-center", PAD_BOX)}>
      <img src="/demo/whats-new/omp-mark.svg" alt="" className="size-40" />
    </div>
  );
}

/// Jira's and Trello's current marks, their one-colour cuts from Atlassian's
/// own `@atlaskit/logo` (Apache 2.0): the glyph is a hole in the tile, so it
/// takes whatever is behind it.
function AtlassianMark({ of, className }: { of: "jira" | "trello"; className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden className={cn("shrink-0", className)}>
      <path
        d={
          of === "jira"
            ? "M18 0a6 6 0 0 1 6 6v12a6 6 0 0 1-6 6H6a6 6 0 0 1-6-6V6a6 6 0 0 1 6-6zM4.321 12.434c0 1.782 1.425 3 3.412 3h1.319v1.326c0 2 1.188 3.433 2.959 3.433v-7.129c0-.369-.238-.63-.605-.63zm3.5-3.52c0 1.781 1.425 2.977 3.412 2.977h1.318v1.326c0 2 1.21 3.433 2.98 3.433V9.521c0-.369-.259-.608-.626-.608zm3.52-3.544c0 1.782 1.426 3 3.413 3h1.317v1.304c0 2 1.188 3.433 2.96 3.433V5.98c0-.348-.238-.609-.605-.609z"
            : "M18 0a6 6 0 0 1 6 6v12a6 6 0 0 1-6 6H6a6 6 0 0 1-6-6V6a6 6 0 0 1 6-6zM5.379 4.43a.95.95 0 0 0-.948.949v11.907c0 .523.424.948.948.948H9.39a.95.95 0 0 0 .947-.948V5.38a.95.95 0 0 0-.947-.948zm9.23 0a.95.95 0 0 0-.947.949v6.44c0 .523.423.948.947.949h4.012a.95.95 0 0 0 .948-.949V5.38a.95.95 0 0 0-.948-.948z"
        }
      />
    </svg>
  );
}

/// Atlassian's blue, off Jira's tile.
const ATLASSIAN = "#1868DB";

/// Grok Bot's app icon, as X Corp's own Google Play listing has it: the app's
/// face, not the Grok model's mark.
function GrokBotIcon({ className }: { className?: string }) {
  return <img src="/demo/whats-new/grok-bot.png" alt="" className={cn("rounded-[22%]", className)} />;
}

/// MCP: three assistants side by side on the one blue address they all
/// connect to.
function McpAddress() {
  const { card, ink } = INK;
  const assistants: [string, ReactNode][] = [
    ["Claude", <Mark harness="claude_code" className="size-7" />],
    ["ChatGPT", <Mark harness="codex" className="size-7" />],
    ["Grok Bot", <GrokBotIcon className="size-7" />],
  ];
  return (
    <div aria-hidden className={cn("flex flex-col gap-[2px]", PAD_BOX)}>
      <div className="grid flex-1 grid-cols-3 gap-[2px]">
        {assistants.map(([name, icon]) => (
          <span key={name} className={cn("flex flex-col justify-between p-3", card, ink)}>
            {icon}
            <span className="text-[22px] leading-6 whitespace-nowrap" style={HEAD}>
              {name}
            </span>
          </span>
        ))}
      </div>
      <span className="flex h-[76px] items-center justify-center text-white" style={BLUE_FILL}>
        <span className="text-[34px] leading-10" style={HEAD}>
          mcp.drayhq.com/mcp
        </span>
      </span>
    </div>
  );
}

/// Issue trackers: Jira and Trello, and an open slot for any other.
function Trackers() {
  const name = (text: string) => (
    <span className="text-[34px] leading-9" style={HEAD}>
      {text}
    </span>
  );
  return (
    <div aria-hidden className={cn("grid grid-cols-3 gap-[2px]", PAD_BOX)}>
      {(["jira", "trello"] as const).map((of) => (
        <span key={of} className="flex flex-col justify-between p-3 text-white" style={{ background: ATLASSIAN }}>
          <AtlassianMark of={of} className="size-11" />
          {name(of === "jira" ? "Jira" : "Trello")}
        </span>
      ))}
      <span className={cn("flex flex-col justify-between p-3 outline-1 -outline-offset-1 outline-dashed outline-[#A1A1AA]", INK.ink)}>
        <svg viewBox="0 0 44 44" className="size-11">
          <path d="M22 0v44M0 22h44" stroke="currentColor" strokeWidth="3" />
        </svg>
        {name("Any")}
      </span>
    </div>
  );
}

/// Less memory, more speed: a row a metric, how many times less it takes now
/// first, then what it took over what it takes, the bars true to the numbers.
/// Drawn at 504×262.5, the card pixels a `pad` frame leaves inside its edges.
function LessMemory() {
  const wide = 504;
  const high = 262.5;
  const gap = 3;
  const tall = (high - gap * 3) / 4;
  const pad = 10;
  const bar = (tall - pad * 2 - 2) / 2;
  const left = 257;
  const long = wide - 14 - left;
  const big = 52;
  const small = 15;
  // Inter's cap height, which is what centres a line in its row or bar.
  const drop = (size: number, room: number) => (room + size * 0.727) / 2;
  const word: React.CSSProperties = { ...HEAD, fontSize: small, letterSpacing: "-0.01em" };
  return (
    <svg aria-hidden viewBox={`0 0 ${wide} ${high}`} width={352} className="block">
      {BEFORE_AND_NOW.map(({ label, unit, before, now }, i) => {
        const short = (long * now) / before;
        return (
          <g key={label} transform={`translate(0 ${i * (tall + gap)})`}>
            <rect width={wide} height={tall} fill="#F0F0FF" />
            <text x={12} y={drop(big, tall)} fill={DRAY_BLUE} style={{ ...HEAD, fontSize: big, fontWeight: 500, letterSpacing: "-0.05em" }}>
              {Number((before / now).toFixed(1))}x
            </text>
            <text x={122} y={drop(small, tall)} fill="#0A0A0A" style={word}>
              {label}
            </text>
            <rect x={left} y={pad} width={long} height={bar} fill="#BFBFFA" />
            <text x={left + long - 8} y={pad + drop(small, bar)} fill="#0A0A0A" textAnchor="end" style={word}>
              {before} {unit}
            </text>
            <rect x={left} y={tall - pad - bar} width={short} height={bar} fill={DRAY_BLUE} />
            <text x={left + short + 8} y={tall - pad - bar + drop(small, bar)} fill={DRAY_BLUE} style={word}>
              {now} {unit}
            </text>
          </g>
        );
      })}
    </svg>
  );
}

/// The Feed: one post as any social app draws it, a bot's face, its name and
/// the time over what it says, a photo edge to edge, and Like already pressed.
/// The photo is a night, so it is dark mode and a photo at once. Flat face,
/// one blue. Drawn at 504×262.5, as `LessMemory`.
function FeedPost() {
  const word = (size: number, weight = 300): React.CSSProperties => ({ ...HEAD, fontSize: size, fontWeight: weight });
  const [top, tall] = [86, 125];
  const foot = top + tall;
  return (
    <svg aria-hidden viewBox="0 0 504 262.5" width={352} className="block">
      <rect width={504} height={262.5} fill="#F0F0FF" />
      <circle cx={45} cy={44} r={29} fill={DRAY_BLUE} />
      {[32.5, 49.9].map((x) => (
        <rect key={x} x={x} y={36} width={7.6} height={16.5} rx={3.8} fill="#FFFFFF" />
      ))}
      <text x={86} y={35.4} fill="#0A0A0A" style={word(23, 500)}>
        Developer
        <tspan dx={8} fill="#71717A" fontWeight={300}>
          2m
        </tspan>
      </text>
      <text x={86} y={67.9} fill="#0A0A0A" style={word(30)}>
        Dark mode is ready.
      </text>
      <rect y={top} width={504} height={tall} fill={DRAY_BLUE} />
      <path fill="#FFFFFF" d="M372.96 103.5a31.25 31.25 0 1 0 42.19 42.19a32.81 32.81 0 0 1-42.19-42.19z" />
      <path fill="#5A5AFF" d={`M151.2 ${foot}L262.08 138.5L372.96 ${foot}Z`} />
      <path fill="#BFBFFA" d={`M0 ${foot}V176L120.96 116L267.12 ${foot}Z`} />
      {/* The app's own filled heart and reply arrow. */}
      <path
        fill={DRAY_BLUE}
        transform="translate(16 224.4) scale(1.45) translate(-2 -4)"
        d="M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"
      />
      <text x={53} y={245.1} fill={DRAY_BLUE} style={word(23, 500)}>
        Like
      </text>
      <path
        fill="#71717A"
        transform="translate(123 224.8) scale(2.09) translate(-1.35 -2.35)"
        d="M6.32 2.68a.85.85 0 0 1 1.43.62v2.2c3.95.3 6.6 2.75 7 7.02.06.62-.72.93-1.1.44-1.45-1.85-3.25-2.62-5.9-2.68v2.42a.85.85 0 0 1-1.43.62L1.63 8.62a.85.85 0 0 1 0-1.24z"
      />
      <text x={159} y={245.1} fill="#0A0A0A" style={word(23)}>
        Reply
      </text>
    </svg>
  );
}

const ROWS: {
  title: string;
  takes: Record<string, { name: string; Art: () => ReactNode; ground?: boolean; card?: boolean; bleed?: boolean; pad?: boolean }>;
}[] = [
  { title: "Feed", takes: { feed: { name: "One post as a social app draws it, liked", Art: FeedPost, pad: true } } },
  { title: "Less memory, more speed", takes: { "less-memory": { name: "Four metrics, a pair of bars each and how many times less", Art: LessMemory, pad: true } } },
  { title: "MCP", takes: { "mcp-address": { name: "Claude, ChatGPT and Grok Bot on the one address", Art: McpAddress, pad: true } } },
  { title: "Issue trackers", takes: { trackers: { name: "Jira, Trello and a slot for any other", Art: Trackers, pad: true } } },
  { title: "Import sessions", takes: { "import-sessions": { name: "Seven agents' sessions flowing into Dray", Art: ImportSessions, pad: true } } },
  { title: "The vault", takes: { "vault-key": { name: "One key, its value hidden as dots, a blue lock", Art: VaultKey, pad: true } } },
  { title: "omp built in", takes: { "omp-logo": { name: "omp's brand mark alone, from omp.sh", Art: OmpLogo, pad: true } } },
  { title: "Any ACP agent", takes: { "acp-agents": { name: "Amp, Gemini CLI and goose off the registry; omp, your own command, picked", Art: AcpAgents, card: true } } },
  {
    title: "Sandbox plugins",
    takes: {
      "sandbox-plugins": { name: "The pick · Provider slots: four built in, Cubicle plugged in, one for yours", Art: SandboxPlugins, card: true },
      "sandbox-plugin-folder": { name: "Rejected · Cubicle's folder, and Cubicle picked beside Boat and E2B", Art: SandboxPluginFolder, card: true },
    },
  },
  { title: "Browser profiles", takes: { "browser-profiles": { name: "Default for every task, Work for a space, Personal; each its own face", Art: BrowserProfiles, card: true } } },
  { title: "Island Labs", takes: { "island-labs": { name: "A bot's replies as bubbles beside its face, read aloud; hold to talk", Art: IslandLabs, card: true } } },
  { title: "Any of your machines", takes: { "machine-pick": { name: "Rejected, card dropped · devbox picked though it has no copy; sending adds it", Art: MachinePick, card: true } } },
  { title: "Bot faces", takes: { "bot-faces": { name: "Developer, Designer and CTO on white, Developer working", Art: () => <BotFacesArt still={CAPTURE} />, bleed: true } } },
  { title: "Terminal tabs", takes: { "terminal-tab": { name: "Chat and Terminal tabs, + for another, a dev server in it", Art: TerminalTab, card: true } } },
  { title: "Your own sandbox account", takes: { "sandbox-accounts": { name: "Boat, Instabox, Agent37, E2B; Instabox picked", Art: SandboxPick, card: true } } },
  { title: "Bases that set themselves up", takes: { "base-build": { name: "A base's steps: done, Auto fix at work, Save base to come", Art: BaseSetup, card: true } } },
  { title: "GitLab", takes: { "gitlab-requests": { name: "GitLab, its merge requests and issues", Art: GitLabWork, card: true } } },
  {
    title: "Google Antigravity",
    takes: {
      "agy-logo": { name: "C, the pick · The logo alone", Art: AgyLogo, ground: true },
      "agy-picker": { name: "Rejected · Picked in the agent menu, its model and effort", Art: AgyPicker, ground: true },
      "agy-mark": { name: "Rejected · The mark, and tasks, bots and Boat", Art: AgyMark, ground: true },
    },
  },
  {
    title: "Bring your own Boat",
    takes: {
      "boat-menu": { name: "B, the pick · Boat picked in the composer, New task to send", Art: BoatMenu, ground: true },
      "boat-path": { name: "Rejected · Connected, signed in, a base, a sandbox per task", Art: BoatPath, ground: true },
    },
  },
  {
    title: "Prompt suggestions",
    takes: { "prompt-suggestion": { name: "The next prompt as ghost text, Tab to take it", Art: PromptSuggestion, ground: true } },
  },
  {
    title: "Status labels in a bot's Tasks",
    takes: { "tasks-labels": { name: "Rejected, no highlight for it · A card per status", Art: TasksLabels, ground: true } },
  },
  {
    title: "Bots on Dray Cloud",
    takes: {
      "cloud-chat": { name: "A · The bot's chat answering, this Mac off", Art: CloudChat, ground: true },
      "cloud-path": { name: "B · Phone to Cloud in blue, the Mac's line broken", Art: CloudPath, ground: true },
      "cloud-night": { name: "C · 03:12, the Mac asleep, the bot still reporting", Art: CloudNight, ground: true },
      "cloud-bots": { name: "Rejected · This Mac off, bots on Cloud still at work", Art: CloudBots, ground: true },
    },
  },
  {
    title: "Faster and lighter",
    takes: { "faster-lighter": { name: "First word, idle CPU and tokens, before and now", Art: FasterLighter, ground: true } },
  },
  {
    title: "Several secrets in one card",
    takes: { "secrets-card": { name: "One card, a row per secret, one Share", Art: SecretsCard, ground: true } },
  },
  {
    title: "Reconnect your servers (the relay)",
    takes: {
      "relay-link": { name: "Remote access on: the link, broken and made again", Art: RelayLink },
      "relay-comeback": { name: "Remote access off: back online after a drop", Art: RelayComeback },
    },
  },
  {
    title: "Switch a task's harness mid-session",
    takes: {
      "harness-chat": { name: "A · One chat, the mark changes", Art: HarnessOneChat },
      "harness-carried": { name: "B · Carried into Codex", Art: HarnessCarried },
      "harness-composer": { name: "C · Picked in the composer", Art: HarnessComposer },
    },
  },
  {
    title: "Dray on iPhone",
    takes: {
      "iphone-permission": { name: "A · Allow from anywhere", Art: IPhonePermission },
      "iphone-app": { name: "B · The app in a real frame", Art: IPhoneApp },
      "iphone-question": { name: "C · Answer a question", Art: IPhoneQuestion },
    },
  },
  {
    title: "OpenCode in Dray",
    takes: {
      "opencode-composer": { name: "A · Picked in the composer", Art: OpenCodeComposer },
      "opencode-chat": { name: "B · OpenCode answers", Art: OpenCodeChat },
      "opencode-row": { name: "C · Sixth in the row", Art: OpenCodeRow },
      "opencode-logo": { name: "D · The logo alone", Art: OpenCodeLogo },
    },
  },
];

function Demo() {
  const one = new URLSearchParams(location.search).get("art");
  const art = ROWS.flatMap((r) => Object.entries(r.takes)).find(([id]) => id === one);
  if (art) {
    const { Art, ground, card, bleed, pad } = art[1];
    return (
      <Frame ground={ground} card={card} bleed={bleed} pad={pad}>
        <Art />
      </Frame>
    );
  }
  return (
    <div className="flex min-h-screen flex-col gap-12 bg-black p-10 text-white">
      {ROWS.map(({ title, takes }) => (
        <section key={title} className="flex flex-col gap-4">
          <h2 className="text-lg text-white">{title}</h2>
          <div className="flex flex-wrap gap-6">
            {Object.entries(takes).map(([id, { name, Art, ground, card, bleed, pad }]) => (
              <figure key={id} className="flex flex-col gap-2">
                <Frame zoom={1.4} ground={ground} card={card} bleed={bleed} pad={pad}>
                  <Art />
                </Frame>
                <figcaption className="text-ui text-white/60">
                  {name} · <span className="font-mono">?art={id}</span>
                </figcaption>
              </figure>
            ))}
          </div>
        </section>
      ))}
      {/* The listing alone: a `?art=` frame is a capture and must hold nothing else. */}
      <DemoThemeBar />
    </div>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
