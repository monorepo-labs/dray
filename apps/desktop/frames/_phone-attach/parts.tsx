import type { CSSProperties, ReactNode } from "react";
import {
  ArrowLeft, ArrowUp, Camera, ChevronLeft, ChevronRight, Check, ClipboardPaste, Diff, Ellipsis, Folder, GitPullRequest, Globe, Image, Keyboard as KeyboardIcon,
  ListChecks, Play, Plus, RotateCw, Trash2, TriangleAlert, X,
} from "lucide-react";

import AgentIcon from "@/components/AgentIcon";
import BotAvatar from "@/components/BotAvatar";
import { FolderIcon, ServersIcon } from "@/components/DrayIcons";
import FileIcon from "@/components/FileIcon";
import Orb from "@/components/Orb";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";

import type { Item } from "./items";
import VoiceOrb from "./orb";

export type Os = "ios" | "android";
/// Which composer: B, Attach beside the orb, or A, Attach leading the picks row.
export type By = "orb" | "picks";

/// Both apps' type scale (Theme.swift, Theme.kt).
export const T = {
  headline: "text-[17px] leading-[22px] font-semibold",
  spoken: "text-xl leading-[26px] tracking-[-0.3px]",
  body: "text-base leading-[22px]",
  subhead: "text-[15px] leading-5",
  pill: "text-[15px] leading-5 font-semibold",
  footnote: "text-[13px] leading-[18px]",
  strong: "text-[13px] leading-[18px] font-semibold",
};
const QUIET = "text-muted-foreground/65";
/// `Theme.sent`, the reader's own blue, named in P3 as both apps name it.
const SENT = { background: "color(display-p3 0.192 0.454 0.806)", color: "#fcfcfc" };
/// Theme.swift's surfaces. The desktop's own are glass, and a phone's are solid.
const SURFACES = {
  "--background": "#0a0a0a", "--card": "#1a1a1a", "--muted": "#262626", "--secondary": "#262626", "--fill-soft": "#333333",
} as CSSProperties;
const NO_BAR = "[scrollbar-width:none] [&::-webkit-scrollbar]:hidden";

export function Phone({ os = "ios", children }: { os?: Os; children: ReactNode }) {
  const ios = os === "ios";
  return (
    <TooltipProvider>
      <div
        className={cn("relative flex flex-col overflow-hidden bg-background text-foreground", ios ? "h-[874px] w-[402px]" : "h-[915px] w-[412px]")}
        style={{ ...SURFACES, fontFamily: ios ? "-apple-system, BlinkMacSystemFont, sans-serif" : "Roboto, 'Google Sans', system-ui, sans-serif" }}
      >
        <div
          className={cn("z-10 flex shrink-0 justify-between", ios ? "h-[54px] items-end px-9 pb-1.5 text-[17px] font-semibold" : "h-9 items-center px-6 text-sm font-medium")}
          aria-hidden
        >
          <span>9:41</span>
          <span className="flex items-center gap-1.5">
            <span className="flex items-end gap-0.5">
              {[4, 6, 8, 11].map((h) => (
                <span key={h} className="w-[3px] rounded-[1px] bg-foreground" style={{ height: h }} />
              ))}
            </span>
            <span className={cn("flex border border-foreground/50 p-px", ios ? "h-3 w-6 rounded-[4px]" : "h-3 w-5 rounded-[3px]")}>
              <span className="w-4/5 rounded-[2px] bg-foreground" />
            </span>
          </span>
        </div>
        {children}
        <span
          className={cn("absolute left-1/2 z-40 -translate-x-1/2 rounded-full bg-foreground", ios ? "bottom-2 h-[5px] w-36" : "bottom-2.5 h-1 w-[108px]")}
          aria-hidden
        />
      </div>
    </TooltipProvider>
  );
}

/// iOS draws its bar buttons as glass, Android as bare icons.
export function BarButton({ os = "ios", label, wide = false, children }: { os?: Os; label: string; wide?: boolean; children: ReactNode }) {
  return (
    <Button
      variant="ghost"
      aria-label={label}
      className={cn(
        "h-11 rounded-full p-0 [&_svg:not([class*='size-'])]:size-[22px]",
        wide ? "gap-1.5 px-3.5" : "w-11",
        os === "ios" && "border-border bg-foreground/8 dark:hover:bg-foreground/12",
      )}
    >
      {children}
    </Button>
  );
}

export function TaskBar({ os = "ios" }: { os?: Os }) {
  const ios = os === "ios";
  return (
    <div className={cn("z-10 flex shrink-0 items-center", ios ? "h-14 gap-3 px-4" : "h-14 gap-1 pr-1 pl-1")}>
      <BarButton os={os} label="Back">{ios ? <ChevronLeft className="size-6" /> : <ArrowLeft />}</BarButton>
      <span className="flex min-w-0 flex-1 flex-col gap-px">
        <span className={cn("truncate", T.headline)}>Checkout on phones</span>
        <span className={cn("flex items-center gap-2.5", T.footnote, QUIET)}>
          <span className="flex items-center gap-1"><FolderIcon className="size-[11px]" />storefront</span>
          <span className="flex items-center gap-1"><ServersIcon className="size-[11px]" />MacBook Pro</span>
        </span>
      </span>
      <BarButton os={os} label="Changes"><Diff /></BarButton>
      <BarButton os={os} label="Pull request"><GitPullRequest className="text-accent-add" /></BarButton>
      {!ios && <BarButton os={os} label="Local servers"><Globe /></BarButton>}
    </div>
  );
}

const OPS = { shape: "cloud", hue: 175, colour: "teal" } as never;

export function BotBar({ os = "ios" }: { os?: Os }) {
  const ios = os === "ios";
  const title = (
    <span className={cn("flex items-center gap-1.5", T.headline)}>
      <BotAvatar seed="ops" avatar={OPS} still className="size-8" />
      Ops
    </span>
  );
  return (
    <div className={cn("relative z-10 flex shrink-0 items-center justify-between", ios ? "h-14 px-4" : "h-[60px] pr-2 pl-1")}>
      <BarButton os={os} label="Back">{ios ? <ChevronLeft className="size-6" /> : <ArrowLeft />}</BarButton>
      {ios ? (
        <Button variant="ghost" className="absolute left-1/2 h-11 -translate-x-1/2 rounded-full border-border bg-foreground/8 pr-4 pl-1.5">{title}</Button>
      ) : (
        <span className="flex-1 pl-1">{title}</span>
      )}
      <BarButton os={os} label="Tasks" wide>
        <ListChecks />
        <span className={T.headline}>2</span>
      </BarButton>
    </div>
  );
}

/// The conversation, resting on its newest row and running up under the bar.
export function Transcript({ children }: { children: ReactNode }) {
  return <div className="flex min-h-0 flex-1 flex-col justify-end gap-7 overflow-hidden px-4 pt-3 pb-3 [&>*]:shrink-0">{children}</div>;
}

export function Said({ children }: { children: ReactNode }) {
  return <p className={T.body}>{children}</p>;
}

export function BotSaid({ children }: { children: ReactNode }) {
  return <div className={cn("mr-8 self-start rounded-[20px] bg-card px-3 py-2.5", T.body)}>{children}</div>;
}

export function Worked({ children }: { children: ReactNode }) {
  return (
    <span className={cn("flex items-center gap-1.5 tabular-nums", T.subhead, QUIET)}>
      {children}
      <ChevronRight className="size-3.5" strokeWidth={2.5} />
    </span>
  );
}

export function Working({ children }: { children: ReactNode }) {
  return (
    <span className={cn("flex items-center gap-2 text-muted-foreground", T.subhead)}>
      <Orb state="working" size={20} />
      {children}
    </span>
  );
}

export function StartedTask({ title }: { title: string }) {
  return (
    <span className={cn("flex items-center gap-1.5", T.subhead, QUIET)}>
      Started a new task
      <BotAvatar seed="task-9" avatar={{ shape: "round", hue: 145, colour: "green" } as never} still className="size-4" />
      <span className="text-muted-foreground">{title}</span>
    </span>
  );
}

/// The apps' `UserBubble` as it ships: pictures above the bubble at 72pt, every
/// other file named inside it, dimmed while it waits.
export function Sent({ items = [], queued = false, children }: { items?: Item[]; queued?: boolean; children: ReactNode }) {
  const pictures = items.filter((i) => i.src && !i.length);
  const named = items.filter((i) => !i.src || i.length);
  return (
    <div className="flex flex-col items-end gap-1 pl-12">
      <div className={cn("flex max-w-full flex-col items-end gap-1", queued && "opacity-55")}>
        {pictures.length > 0 && (
          <span className="flex gap-1">
            {pictures.map((i) => (
              <img key={i.name} src={i.src} alt={i.name} className="size-[72px] rounded-[10px] object-cover" />
            ))}
          </span>
        )}
        <div className={cn("rounded-[20px] px-3.5 py-2.5", T.body)} style={SENT}>
          {children}
          {named.length > 0 && (
            <span className="block">
              {named.map((i) => (
                <span key={i.name} className="mr-1.5 underline underline-offset-2">@{i.name}</span>
              ))}
            </span>
          )}
        </div>
      </div>
      {queued && (
        <span className={cn("flex items-center gap-3", T.footnote)}>
          <span className={QUIET}>Queued</span>
          <Button variant="ghost" className={cn("-my-3 -mr-2 h-11 px-2 font-normal", T.footnote)}>Cancel</Button>
        </span>
      )}
    </div>
  );
}

const CIRCLE = "M14 2.5a11.5 11.5 0 1 1 0 23a11.5 11.5 0 1 1 0-23";

function Ring({ of, className }: { of: number; className?: string }) {
  return (
    <svg viewBox="0 0 28 28" className={cn("size-7", className)} fill="none" stroke="currentColor" strokeWidth="3" role="progressbar" aria-valuenow={of} aria-label="Uploading">
      <path d={CIRCLE} opacity=".3" />
      <path d={CIRCLE} pathLength={100} strokeDasharray={`${of} 100`} strokeLinecap="round" />
    </svg>
  );
}

/// One picked thing: a picture or a video as itself at the size it will send at,
/// anything else as its glyph and name. A tap opens it, or tries a failed one again.
export function Tile({ item, on = "bg-card", small = false }: { item: Item; on?: string; small?: boolean }) {
  const { name, src, length, size, state, progress = 0 } = item;
  const bad = state === "failed" || state === "large";
  // Never going over, so it is named like a file, with what it weighs.
  const picture = src && state !== "large";
  return (
    <div className="relative shrink-0">
      <Button
        variant="ghost"
        aria-label={state === "failed" ? `Try ${name} again` : state === "large" ? `${name}, too large` : `Open ${name}`}
        className={cn(
          "relative overflow-hidden rounded-[10px] border-0 p-0 whitespace-normal hover:opacity-90",
          small ? "h-14" : "h-[72px]",
          picture ? (small ? "w-14" : "w-[72px]") : cn("flex-col items-start justify-between border border-border", small ? cn("gap-0 px-2 py-1.5", state === "large" ? "w-[156px]" : "w-[140px]") : "w-[156px] p-2.5", on, "dark:hover:bg-muted"),
        )}
      >
        {picture ? (
          <>
            <img src={src} alt="" className="absolute inset-0 size-full object-cover" />
            {length && !state && (
              <span className="absolute inset-x-0 bottom-0 flex items-center gap-1 bg-linear-to-t from-black/75 to-transparent px-1.5 pt-4 pb-1 text-xs font-semibold text-white tabular-nums">
                <Play className="size-2.5 fill-current" />
                {length}
              </span>
            )}
            {state && (
              <span className={cn("absolute inset-0 flex bg-background/75", small ? "items-end p-1.5" : "items-center justify-center", bad ? "text-destructive" : "text-foreground")}>
                {state === "uploading" ? <Ring of={progress} className={small ? "size-[22px]" : undefined} /> : <RotateCw className={small ? "size-[22px]" : "size-6"} strokeWidth={2.5} />}
              </span>
            )}
          </>
        ) : (
          <>
            <span className={cn("flex items-center", small ? "h-5" : "h-6", bad && "text-destructive")}>
              {state === "uploading" ? <Ring of={progress} className="size-6" /> : state === "failed" ? (
                <RotateCw className="size-5" strokeWidth={2.5} />
              ) : state === "large" ? (
                <span className={cn("flex items-center gap-1.5 tabular-nums", T.strong)}>
                  <TriangleAlert className="size-[18px]" strokeWidth={2.25} />
                  {size} / 100 MB
                </span>
              ) : (
                <FileIcon path={name} className={small ? "size-5" : "size-6"} />
              )}
            </span>
            <span className={cn("w-full truncate text-left font-normal", T.footnote)}>
              {name}
            </span>
          </>
        )}
        {bad && <span className="pointer-events-none absolute inset-0 rounded-[10px] border-[1.5px] border-destructive" />}
      </Button>
      <Button variant="ghost" aria-label={`Remove ${name}`} className="absolute top-0 right-0 size-9 items-start justify-end rounded-[10px] border-0 p-1 hover:bg-transparent dark:hover:bg-transparent">
        <span className={cn("flex size-[22px] items-center justify-center rounded-full", picture ? "bg-black/65 text-white" : "bg-foreground/12 text-foreground")}>
          <X className="size-3" strokeWidth={3} />
        </span>
      </Button>
    </div>
  );
}

/// Runs edge to edge and scrolls sideways. `end` keeps a short row on the reader's side, over their bubble.
export function Tray({ items, end = false, small = false, bleed = "-mx-5 px-5", on }: { items: Item[]; end?: boolean; small?: boolean; bleed?: string; on?: string }) {
  return (
    <div className={cn("flex gap-2 overflow-x-auto", NO_BAR, bleed, end && "[&>:first-child]:ml-auto")}>
      {items.map((i) => (
        <Tile key={i.name} item={i} on={on} small={small} />
      ))}
    </div>
  );
}

/// The words waiting as the bubble they will send as.
export function Waiting({ children }: { children: ReactNode }) {
  return (
    <Button variant="ghost" aria-label="Edit message" className={cn("h-auto max-w-[290px] justify-start self-end rounded-[20px] rounded-br-[6px] border-0 px-3.5 py-2.5 text-left font-normal whitespace-normal", T.body)} style={SENT}>
      {children}
    </Button>
  );
}

function Actions({ os, send, off = false }: { os: Os; send: string; off?: boolean }) {
  const ios = os === "ios";
  const shape = cn("rounded-full border-0", ios ? cn("h-[52px] flex-1", T.headline) : cn("h-12 px-[22px]", T.pill));
  return (
    <div className="flex w-full justify-center gap-3">
      <Button variant="secondary" className={shape}>Cancel</Button>
      <Button disabled={off} className={cn(shape, ios ? "gap-2 bg-white text-black hover:bg-white/90 disabled:opacity-30" : "bg-primary text-primary-foreground hover:bg-primary/90 disabled:opacity-40")}>
        {ios && send === "Send" && <ArrowUp className="size-[18px]" strokeWidth={3} />}
        {send}
      </Button>
    </div>
  );
}

/// A bare icon in the picks row, drawn at 24 with a finger's hit area around it.
/// `full` is 44; the dots take 40.
function PickIcon({ label, full = false, children }: { label: string; full?: boolean; children: ReactNode }) {
  return (
    <Button variant="ghost" aria-label={label} className={cn("-my-2 h-11 rounded-full p-0 text-muted-foreground [&_svg:not([class*='size-'])]:size-[18px]", full ? "-mx-2.5 w-11" : "-mx-2 w-10")}>
      {children}
    </Button>
  );
}

export type Place = "chat" | "bot" | "task";
export type Names = { model: string; effort: string; machine: string; project: string };
const NAMES: Names = { model: "Opus 5.6", effort: "High", machine: "MacBook Pro", project: "storefront" };

/// Where a new task runs, on a line of its own once Attach and the keyboard share the picks row.
function Where({ names }: { names: Names }) {
  return (
    <div className={cn("-mb-1.5 flex h-7 w-full items-center justify-center gap-4 text-muted-foreground", T.footnote)}>
      <span className="flex min-w-0 items-center gap-[5px]"><ServersIcon className="size-3 shrink-0" /><span className="truncate">{names.machine}</span></span>
      <span className="flex min-w-0 items-center gap-[5px]"><FolderIcon className="size-3 shrink-0" /><span className="truncate">{names.project}</span></span>
    </div>
  );
}

export function Picks({ place = "chat", plus = false, keyboard = false, busy = false, start = false, names = NAMES }: { place?: Place; plus?: boolean; keyboard?: boolean; busy?: boolean; start?: boolean; names?: Names }) {
  return (
    <div className={cn("flex h-7 w-full items-center gap-4 whitespace-nowrap text-muted-foreground", start ? "pl-4" : "justify-center", T.footnote)}>
      {plus && <PickIcon label="Attach" full><Plus className="size-[22px]" /></PickIcon>}
      <span className="flex min-w-0 items-center gap-[5px]">
        <AgentIcon harness="claude_code" brand className="size-[13px] shrink-0" />
        <span className={cn("truncate text-foreground", T.strong)}>{names.model}</span>
        <span className={cn("shrink-0", QUIET)}>{names.effort}</span>
      </span>
      {place === "task" && !plus && (
        <>
          <span className="flex items-center gap-[5px]"><ServersIcon className="size-3" />{names.machine}</span>
          <span className="flex items-center gap-[5px]"><FolderIcon className="size-3" />{names.project}</span>
        </>
      )}
      {/* On A every pick already opens the sheet, so nothing else has to. */}
      {!plus && <PickIcon label="More picks"><Ellipsis strokeWidth={3} /></PickIcon>}
      {keyboard && <PickIcon label="Keyboard" full><KeyboardIcon /></PickIcon>}
      {busy && (
        <Button variant="secondary" aria-label="Stop" className="size-7 rounded-full p-0">
          <span className="size-2.5 rounded-[2px] bg-foreground" />
        </Button>
      )}
    </div>
  );
}

function Beside({ label, children }: { label: string; children: ReactNode }) {
  return (
    <Button variant="secondary" aria-label={label} className="size-12 rounded-full border-0 [&_svg:not([class*='size-'])]:size-[22px]">
      {children}
    </Button>
  );
}

/// The dock at a chat's foot. `by: "orb"` flanks the orb with Attach and the
/// keyboard; `by: "picks"` leaves the dock as it ships and leads the picks row with Attach.
export function Dock({
  os = "ios", place = "chat", by = "orb", items = [], text, busy = false, off = false, over, names,
}: {
  names?: Names; os?: Os; place?: Place; by?: By; items?: Item[]; text?: string; busy?: boolean; off?: boolean; over?: ReactNode;
}) {
  const orb = by === "orb";
  const ready = !!text || items.length > 0;
  const covers = place === "task";
  return (
    <div className={cn("relative z-10 flex shrink-0 flex-col items-center gap-3.5 px-5 pt-3", os === "ios" ? "pb-[30px]" : "pb-11", covers && "min-h-0 flex-1 justify-end")}>
      {covers && text && (
        <p className={cn("w-full self-start text-foreground/70", os === "ios" ? T.spoken : "text-[28px] leading-[34px]")}>{text}</p>
      )}
      {items.length > 0 && (
        <div className={cn("w-full", covers && "pt-2.5")}><Tray items={items} end={orb && !covers} small={!orb} /></div>
      )}
      {!covers && text && <Waiting>{text}</Waiting>}
      <div className={cn("relative flex items-center gap-8", covers && "py-2.5")}>
        {orb && <Beside label="Attach"><Plus className="size-6" /></Beside>}
        <VoiceOrb size={covers && os === "ios" ? 120 : 76} />
        {orb && <Beside label="Keyboard"><KeyboardIcon /></Beside>}
        {orb && over}
      </div>
      {ready && <div className="w-full pt-1.5"><Actions os={os} send={covers ? "Start task" : "Send"} off={off} /></div>}
      {covers && !orb && <Where names={names ?? NAMES} />}
      <div className="relative w-full">
        <Picks place={place} plus={!orb} keyboard={!orb} busy={busy} names={names} />
        {!orb && over}
      </div>
    </div>
  );
}

/// The app's own text field, holding what is attached above the words.
export function Field({ items = [], text, placeholder = "Message", by = "orb", voice = false, bottom = "pb-[30px]" }: { items?: Item[]; text?: string; placeholder?: string; by?: By; voice?: boolean; bottom?: string }) {
  const send = (
    <Button aria-label="Send" disabled={!text && !items.length} className="m-1.5 size-8 rounded-full border-0 bg-foreground p-0 text-background hover:bg-foreground/90 disabled:opacity-30">
      <ArrowUp className="size-[18px]" strokeWidth={3} />
    </Button>
  );
  const plus = (
    <Button variant="ghost" aria-label="Attach" className="size-11 shrink-0 rounded-full text-muted-foreground"><Plus className="size-6" /></Button>
  );
  const words = <span className={cn("min-w-0 flex-1 py-[11px]", T.body, !text && QUIET)}>{text ?? placeholder}</span>;
  return (
    <div className={cn("z-10 flex shrink-0 flex-col gap-3.5 px-5 pt-3", bottom)}>
      <div className="flex flex-col rounded-[20px] border border-border bg-card">
        {items.length > 0 && <div className="overflow-hidden rounded-t-[19px] pt-2.5"><Tray items={items} small={by === "picks"} bleed="px-2.5" on="bg-muted" /></div>}
        {voice ? (
          <>
            <span className="flex px-4">{words}</span>
            <span className="flex items-center">
              {plus}
              <span className="flex-1" />
              <VoiceOrb size={36} />
              {send}
            </span>
          </>
        ) : (
          <span className={cn("flex items-end", by === "picks" && "pl-4")}>{by === "orb" && plus}{words}{send}</span>
        )}
      </div>
      <Picks start plus={by === "picks"} />
    </div>
  );
}

const SOURCES = [["Photos", Image], ["Camera", Camera], ["Files", Folder]] as const;

/// The system's own menu, over the button that opened it. Paste shows while a picture is copied.
export function AttachMenu({ os = "ios", by = "orb", paste = false }: { os?: Os; by?: By; paste?: boolean }) {
  const ios = os === "ios";
  const row = cn("w-full justify-start gap-3.5 rounded-none border-0 px-4 font-normal [&_svg]:size-[21px]", ios ? "h-11 text-[17px]" : "h-12 text-base");
  return (
    <div
      role="menu"
      className={cn(
        by === "orb" ? "bottom-[calc(50%+34px)] left-0" : "bottom-[calc(50%+26px)] left-[78px]",
        "absolute z-30 flex flex-col overflow-hidden shadow-2xl shadow-black/60",
        ios ? "w-[220px] rounded-[26px] border border-border bg-muted/85 py-2.5 backdrop-blur-2xl" : "w-[250px] rounded-[4px] bg-muted py-2",
      )}
    >
      {SOURCES.map(([label, Icon]) => (
        <Button key={label} role="menuitem" variant="ghost" className={row}><Icon />{label}</Button>
      ))}
      {paste && (
        <>
          <span className={cn("h-px bg-border", ios ? "mx-4 my-2" : "my-1")} />
          <Button role="menuitem" variant="ghost" className={row}><ClipboardPaste />Paste</Button>
        </>
      )}
    </div>
  );
}

const KEYS = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// The system keyboard, drawn enough to show what is left above it.
export function Keys({ os = "ios" }: { os?: Os }) {
  const ios = os === "ios";
  const key = cn("flex items-center justify-center bg-foreground/14", ios ? "h-[43px] rounded-[8px] text-[23px]" : "h-[46px] rounded-[7px] text-xl");
  return (
    <div className={cn("flex shrink-0 flex-col gap-[11px] px-1.5 pt-3", ios ? "rounded-t-[26px] bg-[#1f1f1f] pb-[74px]" : "bg-[#1b1b1b] pb-10")} aria-hidden>
      {KEYS.map((line, i) => (
        <span key={line} className={cn("flex gap-1.5", i === 1 && "px-5", i === 2 && "gap-1.5")}>
          {i === 2 && <span className={cn(key, "mr-2 w-11 text-base")}>⇧</span>}
          {[...line].map((c) => <span key={c} className={cn(key, "flex-1")}>{c}</span>)}
          {i === 2 && <span className={cn(key, "ml-2 w-11 text-base")}>⌫</span>}
        </span>
      ))}
      <span className="flex gap-1.5">
        <span className={cn(key, "w-[92px] text-base")}>123</span>
        <span className={cn(key, "flex-1")} />
        <span className={cn(key, "w-[92px] text-base")}>⏎</span>
      </span>
    </div>
  );
}

/// The keyboard's sheet. Attach sits over the keys, what is picked beside it.
export function TextSheet({ os = "ios", by = "orb", items, text, paste = false }: { os?: Os; by?: By; items: Item[]; text: string; paste?: boolean }) {
  const ios = os === "ios";
  const done = <Button variant="ghost" className={cn("-mx-2.5 h-11 px-2.5", ios ? T.headline : T.pill)}>Done</Button>;
  return (
    <div className="absolute inset-0 z-20 flex flex-col justify-end bg-black/50">
      <div className="flex flex-col rounded-t-[28px] bg-card">
        <span className={cn("mt-1.5 self-center rounded-full bg-muted-foreground/50", ios ? "h-[5px] w-9" : "mt-4 mb-2 h-1 w-8")} aria-hidden />
        <div className="relative flex h-[52px] items-center justify-between px-5">
          {ios ? done : <span className={T.headline}>Edit message</span>}
          {ios && <span className={cn("absolute left-1/2 -translate-x-1/2", T.headline)}>Edit message</span>}
          {ios ? (
            <Button aria-label="Send" className="size-8 rounded-full border-0 bg-foreground p-0 text-background"><ArrowUp className="size-[18px]" strokeWidth={3} /></Button>
          ) : done}
        </div>
        <div className={cn("relative h-[132px] px-5 pt-1", T.body)}>
          {text}
          <span className="ml-px inline-block h-5 w-0.5 translate-y-1 rounded-full bg-accent-command" />
          {paste && (
            <span className={cn("absolute top-[60px] left-24 z-10 flex h-11 items-center border border-border bg-muted px-1 shadow-xl shadow-black/50", ios ? "rounded-full" : "rounded-[8px]")}>
              <Button variant="ghost" className={cn("h-9 rounded-full px-4 font-normal", T.subhead)}>Paste</Button>
              <span className="h-5 w-px bg-border" />
              <Button variant="ghost" className={cn("h-9 rounded-full px-4 font-normal", T.subhead)}>Select All</Button>
            </span>
          )}
        </div>
        <div className={cn("flex items-center pb-3", by === "orb" ? "gap-3 pl-5" : "gap-1.5 pl-[9px]")}>
          {by === "orb" ? (
            <Button variant="secondary" aria-label="Attach" className="size-11 rounded-full border-0"><Plus className="size-6" /></Button>
          ) : (
            <Button variant="ghost" aria-label="Attach" className="size-11 rounded-full p-0 text-muted-foreground"><Plus className="size-[22px]" /></Button>
          )}
          <div className="min-w-0 flex-1"><Tray items={items} small={by === "picks"} bleed="pr-5" on="bg-muted" /></div>
        </div>
        <Keys os={os} />
      </div>
    </div>
  );
}

/// The apps' own viewer, with Remove where Share is, since nothing is sent yet.
export function Viewer({ os = "ios", items, at }: { os?: Os; items: Item[]; at: number }) {
  const now = items[at];
  return (
    <>
      <div className="z-10 flex h-14 shrink-0 items-center justify-between px-4">
        <BarButton label="Close"><X /></BarButton>
        <span className={cn("tabular-nums", T.subhead)}>{at + 1} of {items.length}</span>
        <BarButton label="Remove"><Trash2 /></BarButton>
      </div>
      <div className="flex min-h-0 flex-1 items-center justify-center">
        <img src={now.src} alt={now.name} className="max-h-full max-w-full" />
      </div>
      <div className={cn("flex shrink-0 flex-col items-center gap-[18px] pt-4", os === "ios" ? "pb-11" : "pb-9")}>
        <span className="flex gap-2">
          {items.map((i, n) => (
            <Button
              key={i.name}
              variant="ghost"
              aria-label={`Image ${n + 1} of ${items.length}`}
              className={cn("size-11 overflow-visible rounded-lg border-0 p-0", n === at ? "ring-[1.5px] ring-foreground ring-offset-2 ring-offset-background" : "opacity-45")}
            >
              <img src={i.src} alt="" className="size-full rounded-lg object-cover" />
            </Button>
          ))}
        </span>
        <span className={cn("flex gap-1.5", T.footnote)}>
          <span className="text-muted-foreground">Attached</span>
          <span className={QUIET}>{now.name}</span>
        </span>
      </div>
    </>
  );
}

/// The system's photo picker, for how several and a video come back at once.
export function PhotoPicker({ roll, picked }: { roll: Item[]; picked: string[] }) {
  return (
    <div className="absolute inset-0 z-20 flex flex-col bg-black/50 pt-[62px]">
      <div className="relative flex min-h-0 flex-1 flex-col rounded-t-[38px] bg-card">
        <div className="flex h-[72px] shrink-0 items-center justify-between px-4">
          <BarButton label="Close"><X /></BarButton>
          <span className={cn("flex h-9 items-center rounded-full bg-foreground/8 p-0.5", T.subhead)}>
            <span className="flex h-8 items-center rounded-full bg-foreground/16 px-4 font-semibold">Photos</span>
            <span className="px-4">Collections</span>
          </span>
          <Button aria-label="Add" className="size-11 rounded-full border-0 bg-[#0a84ff] p-0 text-white hover:bg-[#0a84ff]/90"><Check className="size-[22px]" strokeWidth={2.5} /></Button>
        </div>
        <div className="grid min-h-0 flex-1 grid-cols-3 content-start gap-0.5 overflow-hidden">
          {roll.map((i) => {
            const n = picked.indexOf(i.name) + 1;
            return (
              <Button key={i.name} variant="ghost" aria-label={i.name} aria-pressed={n > 0} className="relative aspect-square h-auto w-full rounded-none border-0 p-0">
                <img src={i.src} alt="" className="absolute inset-0 size-full object-cover" />
                {n > 0 && <span className="absolute inset-0 bg-white/20" />}
                {i.length && <span className="absolute inset-x-0 bottom-0 bg-linear-to-t from-black/60 to-transparent px-2 pt-6 pb-1.5 text-left text-[13px] font-semibold text-white tabular-nums">{i.length}</span>}
                {n > 0 && (
                  <span className="absolute right-1.5 bottom-1.5 flex size-6 items-center justify-center rounded-full border-[1.5px] border-white bg-[#0a84ff] text-[13px] font-semibold text-white tabular-nums">{n}</span>
                )}
              </Button>
            );
          })}
        </div>
      </div>
    </div>
  );
}
