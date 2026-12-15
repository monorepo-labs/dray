import { KeyRound } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";

import AgentIcon, { ProviderIcon } from "@/components/AgentIcon";
import BotAvatar from "@/components/BotAvatar";
import { COLOURS, SHAPES, colourOf, shapeOf, withColour } from "@/lib/botAvatar";
import { AGENT_LABELS } from "@/lib/model";
import { cn } from "@/lib/utils";
import type { BotAvatar as Avatar, Harness, Model, ModelId } from "@/types/events";

/// The names offered under the name field, in this order, as Paper's R4 · 3 has them.
export const BOT_NAMES = ["Max", "Sky", "Developer", "CTO"];

/// A step's body: the headline at the same height on every page, the rest below.
/// `held` leaves its own entrance to its children, so the face the last step
/// showed can stay put while the rest arrives around it.
export function StepBody({ children, held = false }: { children: ReactNode; held?: boolean }) {
  return <div className={cn("flex flex-col items-center pt-16", !held && "ob-in")}>{children}</div>;
}

export function Headline({ lead, rest }: { lead: ReactNode; rest: ReactNode }) {
  return (
    <h1 className="h-10 max-w-[calc(100vw-48px)] min-w-0 truncate text-[clamp(24px,3.6vw,36px)] leading-10 font-light tracking-[-0.03em]">
      {lead} <span className="text-white/40">{rest}</span>
    </h1>
  );
}

/// When onboarding's first face moved. Every face after runs on its clock, so
/// one taking over from another, a carousel switch or a new step, carries on
/// its breath and blink rather than starting them over.
let clock: number | undefined;

/// A bot's face at `size` pixels.
export function Face({ avatar, size, still = false }: { avatar: Avatar; size: number; still?: boolean }) {
  return (
    <span className="flex shrink-0" style={{ width: size, height: size }}>
      <BotAvatar
        seed="onboarding"
        avatar={avatar}
        still={still}
        state={still ? undefined : "alive"}
        pace={0}
        clock={(clock ??= performance.now())}
        rareBlink
        className="size-full"
      />
    </span>
  );
}

type Key = { caps: string[]; label: string; bright?: boolean; onClick?: () => void };

/// The key hints under a step, at one height on every page.
export function Keys({ keys }: { keys: Key[] }) {
  return (
    <div className="absolute inset-x-0 top-[512px] flex h-6 justify-center gap-6">
      {keys.map((k) => (
        <button
          key={k.label}
          type="button"
          tabIndex={-1}
          onClick={k.onClick}
          className={cn("flex items-center gap-2", !k.onClick && "pointer-events-none")}
        >
          {k.caps.map((cap) => (
            <span
              key={cap}
              className={cn(
                "flex h-6 min-w-6 items-center justify-center rounded-[6px] px-1.5 text-[12px] leading-4",
                k.bright ? "text-white/80 shadow-[inset_0_0_0_1px_#FFFFFF4D]" : "text-white/60 shadow-[inset_0_0_0_1px_#FFFFFF26]",
              )}
            >
              {cap}
            </span>
          ))}
          <span className={cn("text-[13px] leading-[18px]", k.bright ? "text-white/80" : "text-white/40")}>{k.label}</span>
        </button>
      ))}
    </div>
  );
}

/// Runs `handlers[e.key]` on a key pressed anywhere, a text field included
/// only where `inFields` says so.
export function useKeys(handlers: Record<string, (() => void) | undefined>, inFields = false) {
  const ref = useRef(handlers);
  ref.current = handlers;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!inFields && e.target instanceof HTMLElement && e.target.closest("input, textarea")) return;
      const run = ref.current[e.key];
      if (!run || e.metaKey || e.ctrlKey || e.altKey || e.isComposing) return;
      e.preventDefault();
      run();
    };
    // Capture, beside the page's hold on the app under it, which stops the rest.
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [inFields]);
}

export const wrap = (i: number, n: number) => ((i % n) + n) % n;

/// Each place in the carousel by its distance from the middle: where its centre
/// sits, how big the face is and how bright. ±4 are the hidden places faces
/// slide in from and out to.
const PLACES: Record<number, { x: number; size: number; fade: number }> = {
  0: { x: 0, size: 200, fade: 1 },
  1: { x: 196, size: 112, fade: 0.6 },
  2: { x: 332, size: 80, fade: 0.35 },
  3: { x: 440, size: 56, fade: 0.2 },
  4: { x: 536, size: 56, fade: 0 },
};
const place = (offset: number) => {
  const p = PLACES[Math.min(Math.abs(offset), 4)];
  return { ...p, x: Math.sign(offset) * p.x };
};
const FACE = 200;
const SLIDE = "500ms cubic-bezier(0.32, 0.72, 0, 1)";

/// R4 · 1: a carousel of faces, the picked one big in the middle. It loops:
/// faces are keyed by an unbounded position, not by shape, so a switch slides
/// the same elements along and a face never runs out of reach either way.
export function FaceStep({
  name,
  avatar,
  onChange,
  onDone,
}: {
  name: string | null;
  avatar: Avatar;
  onChange: (avatar: Avatar) => void;
  onDone: () => void;
}) {
  const at = SHAPES.indexOf(shapeOf(avatar));
  const [pos, setPos] = useState(at);
  // A face set from outside (the bot's own, once read) jumps there unanimated.
  if (wrap(pos, SHAPES.length) !== at) setPos(at);
  const move = (by: number) => {
    if (!by) return;
    setPos(pos + by);
    onChange({ ...avatar, shape: SHAPES[wrap(pos + by, SHAPES.length)] });
  };
  useKeys({ ArrowLeft: () => move(-1), ArrowRight: () => move(1), Enter: onDone });
  const shown = Array.from({ length: 9 }, (_, i) => pos + i - 4);
  return (
    <>
      <StepBody>
        <Headline lead={name ? `Hi ${name}.` : "Hi there."} rest="Pick a face for your bot." />
        <div className="relative mt-[72px] h-[200px] w-[1120px]">
          {shown.map((k) => {
            const offset = k - pos;
            const { x, size, fade } = place(offset);
            const shape = SHAPES[wrap(k, SHAPES.length)];
            // Shrink first, slide, then grow: the face leaving the middle
            // scales at once, the one arriving waits for the slide.
            const scaleTiming = offset === 0 ? "345ms cubic-bezier(0.34, 1.4, 0.64, 1) 220ms" : "280ms ease-out";
            return (
              <button
                key={k}
                type="button"
                tabIndex={-1}
                aria-label={shape}
                onClick={() => (offset === 0 ? onDone() : move(offset))}
                className={cn("absolute top-0 left-1/2 flex", Math.abs(offset) > 3 && "pointer-events-none")}
                style={{
                  marginLeft: -FACE / 2,
                  translate: `${x}px 0`,
                  scale: size / FACE,
                  opacity: fade,
                  transition: `translate ${SLIDE}, opacity ${SLIDE}, scale ${scaleTiming}`,
                }}
              >
                <Face avatar={{ ...avatar, shape }} size={FACE} still={offset !== 0} />
              </button>
            );
          })}
        </div>
        <p className="mt-6 text-[15px] leading-6 text-white/40">Your bot</p>
      </StepBody>
      <Keys keys={[{ caps: ["←", "→"], label: "Face" }, { caps: ["↵"], label: "This one", onClick: onDone }]} />
    </>
  );
}

/// How far the colour ring sits from the face's centre.
const RING = 136;

/// How long a face takes to fade fully in or out.
const FADE = 300;

/// R4 · 2: the face with every colour in a ring around it. A switch fades the
/// new colour in over the old with a small pop. Every colour's face is mounted
/// at once, stacked, so they breathe and blink in step and the old one can
/// show under the new while it arrives.
export function ColourStep({
  avatar,
  onChange,
  onDone,
}: {
  avatar: Avatar;
  onChange: (avatar: Avatar) => void;
  onDone: () => void;
}) {
  const own = colourOf(avatar);
  const at = Math.max(0, COLOURS.findIndex((c) => c.name === own?.name));
  const pick = (i: number) => onChange(withColour(avatar, COLOURS[wrap(i, COLOURS.length)]));
  useKeys({ ArrowLeft: () => pick(at - 1), ArrowRight: () => pick(at + 1), Enter: onDone });
  // A bare hue from `dray bot new` is in no palette slot, so it gets a layer
  // of its own after the palette's, kept for the step's life: it is the base
  // the first pick fades in over.
  const [custom, setCustom] = useState<Pick<Avatar, "hue" | "colour"> | null>(null);
  if (!own && (custom?.hue !== avatar.hue || custom?.colour !== avatar.colour)) setCustom({ hue: avatar.hue, colour: avatar.colour });
  const shown = own ? at : COLOURS.length;
  const faces = [...COLOURS.map((c) => withColour(avatar, c)), ...(custom ? [{ ...avatar, ...custom }] : [])];

  const layers = useRef<(HTMLDivElement | null)[]>([]);
  const popper = useRef<HTMLDivElement>(null);
  // The visible layers, bottom first. Driven by hand rather than through
  // React, so a switch mid-fade can pick up each layer at the opacity it is
  // drawn at instead of jumping.
  const stack = useRef([shown]);
  const fades = useRef(new Map<number, Animation>());
  const [first] = useState(shown);
  useLayoutEffect(() => {
    const el = (i: number) => layers.current[i];
    const restack = () => stack.current.forEach((i, z) => el(i)?.style.setProperty("z-index", String(z + 1)));
    const drop = (i: number) => {
      fades.current.get(i)?.cancel();
      fades.current.delete(i);
      el(i)?.style.setProperty("opacity", "0");
      el(i)?.style.setProperty("z-index", "0");
      stack.current = stack.current.filter((j) => j !== i);
    };
    const fadeTo = (i: number, target: 0 | 1) => {
      const layer = el(i);
      if (!layer) return;
      const from = Number(getComputedStyle(layer).opacity);
      fades.current.get(i)?.cancel();
      layer.style.opacity = String(target);
      const fade = layer.animate([{ opacity: from }, { opacity: target }], {
        duration: FADE * Math.abs(target - from),
        easing: "ease-out",
      });
      fades.current.set(i, fade);
      fade.finished.then(
        () => {
          fades.current.delete(i);
          if (target === 0) drop(i);
          // Fully drawn, it hides every face under it.
          else for (const j of stack.current.slice(0, stack.current.indexOf(i))) drop(j);
        },
        () => {},
      );
    };
    const s = stack.current;
    if (s[s.length - 1] === shown && !fades.current.has(shown)) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      for (const j of s) if (j !== shown) drop(j);
      fades.current.get(shown)?.cancel();
      stack.current = [shown];
      el(shown)?.style.setProperty("opacity", "1");
      restack();
      return;
    }
    const k = s.indexOf(shown);
    // Picked again before its fade ended: what lies over it fades back out.
    if (k >= 0) for (const j of s.slice(k + 1)) fadeTo(j, 0);
    else {
      s.push(shown);
      restack();
    }
    fadeTo(shown, 1);
    popper.current?.animate([{ transform: "scale(1)" }, { transform: "scale(1.06)" }, { transform: "scale(1)" }], {
      duration: 380,
      easing: "ease-out",
    });
  }, [shown]);
  return (
    <>
      <StepBody held>
        <div className="ob-in">
          <Headline lead="Good pick." rest="Now its colour." />
        </div>
        <div className="relative mt-[72px] size-[200px]">
          <div ref={popper} className="absolute inset-0">
            {faces.map((face, i) => (
              <div
                key={i}
                ref={(el) => void (layers.current[i] = el)}
                className={cn("absolute inset-0", i !== shown && "pointer-events-none")}
                style={{ opacity: i === first ? 1 : 0, zIndex: i === first ? 1 : 0 }}
              >
                <Face avatar={face} size={200} />
              </div>
            ))}
          </div>
          <div className="ob-in pointer-events-none absolute inset-0">
          {COLOURS.map((colour, i) => {
            const picked = !!own && i === at;
            const size = picked ? 36 : 20;
            const angle = (i / COLOURS.length) * 2 * Math.PI;
            return (
              <button
                key={colour.name}
                type="button"
                tabIndex={-1}
                aria-label={colour.label}
                onClick={() => (picked ? onDone() : pick(i))}
                className="pointer-events-auto absolute flex items-center justify-center rounded-full transition-[width,height,left,top] duration-200"
                style={{
                  width: size,
                  height: size,
                  left: 100 + RING * Math.sin(angle) - size / 2,
                  top: 100 - RING * Math.cos(angle) - size / 2,
                  backgroundColor: colour.fill,
                }}
              >
                {picked && (
                  <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden>
                    <path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="#0B2A14" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" />
                  </svg>
                )}
              </button>
            );
          })}
          </div>
        </div>
      </StepBody>
      <Keys keys={[{ caps: ["←", "→"], label: "Colour" }, { caps: ["↵"], label: "This one", onClick: onDone }]} />
    </>
  );
}

/// R4 · 3: the face, its name typed under it, and names to Tab through.
export function NameStep({
  avatar,
  name,
  error,
  onChange,
  onDone,
}: {
  avatar: Avatar;
  name: string;
  error: string | null;
  onChange: (name: string) => void;
  onDone: () => void;
}) {
  const next = () => onChange(BOT_NAMES[wrap(BOT_NAMES.indexOf(name) + 1, BOT_NAMES.length)]);
  const done = () => name.trim() && onDone();
  useKeys({ Tab: next, Enter: done }, true);
  const caret = colourOf(avatar)?.fill ?? "#ffffff";
  return (
    <>
      <StepBody held>
        <div className="ob-in">
          <Headline lead="Nice." rest="Now give it a name." />
        </div>
        <div className="mt-[72px]">
          <Face avatar={avatar} size={200} />
        </div>
        <div className="ob-in flex flex-col items-center">
        <input
          autoFocus
          value={name}
          maxLength={40}
          spellCheck={false}
          aria-label="Bot name"
          onChange={(e) => onChange(e.target.value)}
          className="mt-6 h-14 w-[640px] bg-transparent text-center text-[48px] leading-14 font-light tracking-[-0.03em] text-white outline-none"
          style={{ caretColor: caret }}
        />
        <div className="mt-3 flex gap-6">
          {BOT_NAMES.map((n) => (
            <button
              key={n}
              type="button"
              tabIndex={-1}
              onClick={() => onChange(n)}
              className={cn("text-[15px] leading-5 transition-colors hover:text-white/60", n === name ? "text-white/70" : "text-white/30")}
            >
              {n}
            </button>
          ))}
        </div>
        {error && <p className="mt-4 text-[13px] leading-[18px] text-[#e84447]">{error}</p>}
        </div>
      </StepBody>
      <Keys keys={[{ caps: ["⇥"], label: "Another name", onClick: next }, { caps: ["↵"], label: "Done", onClick: done }]} />
    </>
  );
}

/// The harness page's state: the agent picked, its model and provider, and what
/// the rows offer, read the way the composer's picker reads them.
export type HarnessChoice = {
  harness: Harness;
  model: ModelId;
  provider: string | null;
  providers: string[];
  /// What each provider is called on its segment, and whether it is an API key.
  names: Record<string, { label: string; key: boolean }>;
  models: Model[];
};

/// The vendor's mark for a provider, or a key for one signed in by API key, as
/// R3 · 4c and 4d draw them. fx's providers keep the composer's own marks.
function ProviderMark({ harness, provider, keyed, dim }: { harness: Harness; provider: string; keyed: boolean; dim: boolean }) {
  const className = cn("size-4 shrink-0", dim && "opacity-45");
  if (harness === "fx") return <ProviderIcon provider={provider} className={className} />;
  if (keyed) return <KeyRound className={className} strokeWidth={1.8} />;
  const vendor: Harness | null = provider.startsWith("openai")
    ? "codex"
    : provider === "anthropic"
      ? "claude_code"
      : provider === "opencode"
        ? "opencode"
        : provider === "xai"
          ? "grok"
          : null;
  return vendor ? <AgentIcon harness={vendor} brand className={className} /> : null;
}

/// R3 · 4: which agent the bot runs on, then its provider and model. Only
/// shown with more than one agent signed in.
export function HarnessStep({
  name,
  avatar,
  harnesses,
  choice,
  onChange,
  onDone,
}: {
  name: string;
  avatar: Avatar;
  harnesses: Harness[];
  choice: HarnessChoice;
  onChange: (harness: Harness, model?: ModelId, provider?: string) => void;
  onDone: () => void;
}) {
  const at = harnesses.indexOf(choice.harness);
  const move = (by: number) => onChange(harnesses[wrap(at + by, harnesses.length)]);
  useKeys({ ArrowLeft: () => move(-1), ArrowRight: () => move(1), Enter: onDone });
  const { providers, models } = choice;
  return (
    <>
      <StepBody>
        <div className="flex h-10 items-center gap-4">
          <Face avatar={avatar} size={40} />
          <Headline lead={`${name}’s ready.`} rest="Which harness should I run on?" />
        </div>
        <div className="mt-12 flex gap-4">
          {harnesses.map((h) => {
            const picked = h === choice.harness;
            return (
              <button key={h} type="button" tabIndex={-1} onClick={() => onChange(h)} className="flex w-[88px] flex-col items-center gap-2">
                <span className={cn("flex size-16 items-center justify-center rounded-2xl text-white transition-colors", picked && "bg-white/10")}>
                  <AgentIcon harness={h} brand className={cn("size-7 transition-opacity", !picked && "opacity-45")} />
                </span>
                <span className={cn("text-[13px] leading-[18px]", picked ? "text-white" : "text-white/40")}>{AGENT_LABELS[h]}</span>
              </button>
            );
          })}
        </div>
        <div className="mt-10 flex min-h-[84px] flex-col gap-3">
          {providers.length > 1 && (
            <PickRow label="Provider">
              {providers.map((p) => (
                <Segment key={p} picked={p === choice.provider} onClick={() => onChange(choice.harness, undefined, p)}>
                  <ProviderMark harness={choice.harness} provider={p} keyed={!!choice.names[p]?.key} dim={p !== choice.provider} />
                  {choice.names[p]?.label ?? p}
                </Segment>
              ))}
            </PickRow>
          )}
          {models.length > 0 && (
            <PickRow label="Model">
              {models.map((m) => (
                <Segment key={m.id} picked={m.id === choice.model} onClick={() => onChange(choice.harness, m.id)}>
                  {m.label}
                </Segment>
              ))}
            </PickRow>
          )}
        </div>
      </StepBody>
      <Keys keys={[{ caps: ["←", "→"], label: "Harness" }, { caps: ["↵"], label: "Done", onClick: onDone }]} />
    </>
  );
}

function PickRow({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-4">
      <span className="w-[72px] shrink-0 text-right text-[13px] leading-[18px] text-white/30">{label}</span>
      <div className="flex gap-1">{children}</div>
    </div>
  );
}

function Segment({ picked, onClick, children }: { picked: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      onClick={onClick}
      className={cn(
        "flex h-9 items-center gap-2 rounded-[10px] px-4 text-[15px] leading-5 transition-colors",
        picked ? "bg-white/10 text-white" : "text-white/40 hover:text-white/70",
      )}
    >
      {children}
    </button>
  );
}
