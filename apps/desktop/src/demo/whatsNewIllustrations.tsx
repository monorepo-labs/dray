import React, { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import ReactDOM from "react-dom/client";
import { Blobatar } from "@blobatar/react";
import { idle } from "blobatar/expression";
import { ChatBubbleOvalLeftIcon, CommandLineIcon, DocumentPlusIcon } from "@heroicons/react/16/solid";
import { MoreHorizontal } from "lucide-react";

import AgentIcon from "@/components/AgentIcon";
import { ItemTab } from "@/components/layout/ViewTabs";
import { ListGroup, RepoMenu } from "@/components/ListGroup";
import { PullRow } from "@/components/PullsView";
import SandboxIcon from "@/components/SandboxIcon";
import { CardRow, IconTile, SettingsCard } from "@/components/settings/SettingsCard";
import { StepMark } from "@/components/settings/SandboxesSettings";
import Subtasks from "@/components/chat/Subtasks";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import { useTheme } from "@/hooks/useTheme";
import { PROVIDERS, providerLabel, type SandboxProvider } from "@/lib/byoBoat";
import type { BuildStep } from "@/lib/cloudAccount";
import type { CrewRow } from "@/lib/crew";
import type { InboxRow } from "@/lib/prInbox";
import { themeFor } from "@/lib/terminal";
import { TERMINAL_FONT } from "@/lib/terminalEngine";
import { BoatIcon, ChatIcon, CloudIcon, FolderIcon, LaptopIcon } from "@/components/DrayIcons";
import GitHubIcon from "@/components/GitHubIcon";
import type { Harness, PrListing, PrMark, SessionIndexItem } from "@/types/events";
import { avatarProps } from "@/lib/botAvatar";
import { AGENT_LABELS, HARNESS_ORDER } from "@/lib/model";
import { cn } from "@/lib/utils";
import DemoThemeBar from "@/demo/ThemeBar";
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

/// The tile, #1C1C1C or white: the What's New card's own fill, so a picture
/// and the title under it read as one surface. `zoom` 6.4 is the 2560×1440
/// capture; the listing draws smaller so takes sit side by side.
function Frame({ zoom = 6.4, ground, children }: { zoom?: number; ground?: boolean; children: ReactNode }) {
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
          { name: "Developer", face: avatarProps({ shape: "round", hue: 145 }) },
          { name: "CTO", face: avatarProps({ shape: "boxy", hue: 50 }) },
        ].map(({ name, face }) => (
          <div key={name} className={cn("flex h-9 items-center gap-2 px-2.5", card)}>
            <Blobatar name={name} aria-hidden expression={idle} animate="hover" {...face} className="size-6 shrink-0" />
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
      <Blobatar name="Developer" aria-hidden expression={idle} {...avatarProps({ shape: "round", hue: 145 })} className="size-5" />,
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

/// The 0.46 takes: the app's own components as they draw on screen, in the
/// theme the page starts in, with only their inputs faked. Labels alone, no
/// mono bar the terminal's own lines, every gap on the 4px grid.
/// `scale` shrinks a tall one so it keeps the tile's 24px margin.
function Real({ scale, children }: { scale?: number; children: ReactNode }) {
  useTheme();
  return (
    <TooltipProvider>
      <div aria-hidden style={{ zoom: scale }} className="pointer-events-none flex text-foreground subpixel-antialiased">
        {children}
      </div>
    </TooltipProvider>
  );
}

/// The app's window sheet, which every 0.46 take sits on.
function Sheet({ className, children }: { className?: string; children: ReactNode }) {
  return (
    <div className={cn("flex flex-col overflow-hidden rounded-xl bg-background shadow-card ring-1 ring-border", className)}>
      {children}
    </div>
  );
}

const TAB_MARK = "size-4 shrink-0 text-muted-foreground";
const noop = () => {};

/// Terminal tabs: a task's tab row, its chat and Diff with Terminal lit, over
/// the terminal's sheet in the terminal's own colours (`themeFor`): a dev
/// server started and up.
function TerminalTabs() {
  const box = useRef<HTMLDivElement>(null);
  const [theme, setTheme] = useState<ReturnType<typeof themeFor> | null>(null);
  useLayoutEffect(() => {
    if (box.current) setTheme(themeFor(box.current));
  }, []);
  return (
    <Real>
      <Sheet className="w-[352px]">
        <div className="flex h-10 items-center gap-1 border-b border-border px-2">
          <ItemTab icon={<ChatBubbleOvalLeftIcon className={TAB_MARK} />} label="Fix login loop" active={false} onPick={noop} />
          <ItemTab icon={<DocumentPlusIcon className={TAB_MARK} />} label="Diff" active={false} fixed onPick={noop} />
          <ItemTab icon={<CommandLineIcon className={TAB_MARK} />} label="Terminal" active fixed onPick={noop} onClose={noop} />
        </div>
        <div
          ref={box}
          className="flex h-32 flex-col px-3 py-2 text-foreground"
          // The terminal's own type: a terminal is the one picture where mono is the real look.
          style={{
            fontFamily: TERMINAL_FONT,
            fontSize: 12,
            lineHeight: 1.2,
            ...(theme && { background: theme.background, color: theme.foreground }),
          }}
        >
          <span className="whitespace-pre">
            <span style={{ color: theme?.green }}>pennant</span> $ pnpm dev
          </span>
          <span className="whitespace-pre"> </span>
          <span className="whitespace-pre">  Ready in 412 ms</span>
          <span className="whitespace-pre">
            {"  Local  "}
            <span style={{ color: theme?.cyan }}>http://localhost:3000</span>
          </span>
          <span className="whitespace-pre"> </span>
          <span className="whitespace-pre">
            <span style={{ color: theme?.green }}>pennant</span> ${" "}
            <span className="inline-block h-[1.2em] w-[0.6em] align-top" style={{ background: theme?.cursor }} />
          </span>
        </div>
      </Sheet>
    </Real>
  );
}

/// Your own sandbox account: Settings › Sandboxes' card, a row per provider
/// as the page draws it, Instabox connected and the rest ready to connect.
function SandboxAccounts() {
  const tile = (p: SandboxProvider, connected = false) => (
    <IconTile status={connected ? "connected" : undefined}>
      <SandboxIcon provider={p} />
    </IconTile>
  );
  return (
    <Real scale={0.8}>
      <Sheet className="w-[400px] p-3">
        <SettingsCard>
          {PROVIDERS.map((p) =>
            p === "instabox" ? (
              <CardRow key={p} icon={tile(p, true)} title={providerLabel(p)}>
                <Button variant="ghost" size="icon-sm">
                  <MoreHorizontal />
                </Button>
              </CardRow>
            ) : (
              <CardRow key={p} icon={tile(p)} title={providerLabel(p)}>
                <Button size="sm" variant="outline">
                  Connect
                </Button>
              </CardRow>
            ),
          )}
        </SettingsCard>
      </Sheet>
    </Real>
  );
}

/// Bases that set themselves up: a base's build as its dialog lists it, step
/// by step, Auto fix done and the base being saved.
function BaseBuild() {
  const steps: [BuildStep["state"], string][] = [
    ["done", "Sandbox"],
    ["done", "Clone pennant"],
    ["done", "Install"],
    ["done", "Build web"],
    ["done", "Auto fix"],
    ["running", "Save base"],
  ];
  return (
    <Real scale={0.8}>
      <Sheet className="w-[400px] gap-3 p-4">
        <span className="flex items-center gap-2 text-ui font-medium [&>svg]:size-4">
          <FolderIcon />
          <span className="flex-1">pennant base</span>
          <span className="flex h-5 items-center gap-1 rounded-md bg-(--veil-raised) px-1.5 text-xs font-medium text-muted-foreground [&>svg]:size-3">
            <SandboxIcon provider="boat" />
            Boat
          </span>
        </span>
        <SettingsCard className="min-w-0 bg-(--veil-raised)">
          {steps.map(([state, name]) => (
            <div key={name} className="flex h-6 items-center gap-3 px-3">
              <StepMark state={state} />
              <span className="flex-1 text-ui font-medium">{name}</span>
            </div>
          ))}
        </SettingsCard>
      </Sheet>
    </Real>
  );
}

const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const mr = (number: number, title: string, mark: Partial<PrMark> = {}, listing: Partial<PrListing> = {}): InboxRow => ({
  key: `pennant/pennant!${number}`,
  repo: "pennant/pennant",
  mark: {
    number,
    url: "",
    headRefName: "",
    isDraft: false,
    state: "OPEN",
    checksState: "PASSING" as PrMark["checksState"],
    mergeable: null,
    mergeStateStatus: null,
    reviewDecision: null,
    ...mark,
  },
  listing: {
    title,
    author: "Sam Lee",
    authorAvatar: null,
    updatedAt: ago(12),
    additions: 0,
    deletions: 0,
    commentCount: 0,
    isCrossRepository: false,
    viewerDidAuthor: true,
    reviewRequested: false,
    ...listing,
  },
});

/// GitLab: the Pull requests page on a GitLab project, GitLab's mark on the
/// repo pick and its merge requests listed as pull requests are.
function GitLabRequests() {
  const row = (r: InboxRow) => (
    <PullRow key={r.key} row={r} sessions={[]} botOf={() => undefined} onOpenSession={noop} showRepo={false} picked={false} onPick={noop} />
  );
  return (
    <Real scale={0.9}>
      <Sheet className="w-[392px] py-2 @container">
        <div className="flex items-center px-3 pb-2">
          <RepoMenu gitlab repo="pennant/pennant" repos={[{ id: "pennant/pennant", name: "pennant/pennant" }]} onPick={noop} placeholder="" />
        </div>
        <ListGroup label="Open" count={3}>
          {row(mr(128, "Fix login loop"))}
          {row(mr(127, "Add dark mode", { isDraft: true }, { author: "Ana Ruiz", updatedAt: ago(140) }))}
          {row(mr(124, "Bump dependencies", {}, { author: "Ana Ruiz", updatedAt: ago(1560) }))}
        </ListGroup>
      </Sheet>
    </Real>
  );
}

const subtask = (title: string, busy = false): CrewRow => ({
  item: { sessionId: title, title } as SessionIndexItem,
  busy,
  asking: false,
  unread: false,
  background: false,
  serving: [],
});

/// Subtasks: the card a task draws over its composer, one subtask working.
function SubtasksCard() {
  return (
    <Real>
      <Sheet className="w-[352px] pt-3">
        <Subtasks rows={[subtask("Write API tests", true), subtask("Update the docs"), subtask("Add a migration")]} onOpen={noop} />
      </Sheet>
    </Real>
  );
}

const ROWS: { title: string; takes: Record<string, { name: string; Art: () => ReactNode; ground?: boolean }> }[] = [
  { title: "Terminal tabs", takes: { "terminal-tab": { name: "A task's Terminal tab, lit beside its chat and Diff", Art: TerminalTabs } } },
  { title: "Your own sandbox account", takes: { "sandbox-accounts": { name: "Settings › Sandboxes, Instabox connected", Art: SandboxAccounts } } },
  { title: "Bases that set themselves up", takes: { "base-build": { name: "A base's build, Auto fix done, saving", Art: BaseBuild } } },
  { title: "GitLab", takes: { "gitlab-requests": { name: "Merge requests on the Pull requests page", Art: GitLabRequests } } },
  { title: "Subtasks", takes: { "subtasks-card": { name: "The Subtasks card, one working", Art: SubtasksCard } } },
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

// A capture is zoomed 6.4 times, so a canvas (the working orb) paints at that
// density too, or it comes out as blurred pixels.
if (new URLSearchParams(location.search).has("art")) Object.defineProperty(window, "devicePixelRatio", { get: () => 6.4 });

function Demo() {
  const one = new URLSearchParams(location.search).get("art");
  const art = ROWS.flatMap((r) => Object.entries(r.takes)).find(([id]) => id === one);
  if (art) {
    const { Art, ground } = art[1];
    return (
      <Frame ground={ground}>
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
            {Object.entries(takes).map(([id, { name, Art, ground }]) => (
              <figure key={id} className="flex flex-col gap-2">
                <Frame zoom={1.4} ground={ground}>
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
