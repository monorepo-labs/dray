import React, { createContext, useContext, useState } from "react";
import ReactDOM from "react-dom/client";

import BotAvatar from "@/components/BotAvatar";
import BotFace, { COLOURS, FACE_SHAPES, type FaceFinish, swatchBackground } from "@/components/BotFace";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { SHAPES } from "@/lib/botAvatar";
import { cn } from "@/lib/utils";
import "../App.css";

/// Our own bot faces beside the Blobatar ones they replace: every shape in
/// every hue, at each size the app draws a face, and in the new-bot picker.
/// Nothing in the app uses the new faces yet.

/// Flat or gradient, from the switch at the top, for every face on the page;
/// `?finish=gradient` opens on the gradient one.
const Finish = createContext<FaceFinish>("flat");

/// The shadow switch, off unless `?shadow=1`.
const Shadow = createContext(false);

function Face(props: Omit<React.ComponentProps<typeof BotFace>, "finish" | "shadow">) {
  return <BotFace {...props} finish={useContext(Finish)} shadow={useContext(Shadow)} />;
}

/// The clover is ours alone, so its Blobatar cell stays empty.
const blobatarHas = (shape: string) => SHAPES.some((s) => s.name === shape);

const SIZES = [
  { label: "Rows, chat strip, @ menu", px: 16 },
  { label: "Party chip", px: 20 },
  { label: "Picker", px: 36 },
  { label: "Sidebar (32 × 1.18)", px: 38 },
  { label: "New bot preview", px: 96 },
];

function Pair({ shape, hue, px }: { shape: string; hue: number; px: number }) {
  const avatar = { shape, hue };
  return (
    <div className="flex items-center gap-2">
      <div style={{ width: px, height: px }} className="flex items-center justify-center text-xs text-muted-foreground">
        {blobatarHas(shape) ? <BotAvatar still seed={shape} avatar={avatar} className="block size-full scale-[1.18]" /> : "—"}
      </div>
      <div style={{ width: px, height: px }}>
        <Face seed={shape} avatar={avatar} motion={px <= 20 ? "subtle" : "full"} className="block size-full" />
      </div>
    </div>
  );
}

function Section({ title, note, children }: { title: string; note?: string; children: React.ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <div>
        <h2 className="text-ui font-medium text-foreground">{title}</h2>
        {note && <p className="text-xs text-muted-foreground">{note}</p>}
      </div>
      {children}
    </section>
  );
}

function Sizes({ hue }: { hue: number }) {
  return (
    <div className="overflow-x-auto rounded-xl border border-border bg-card p-4">
      <table className="border-separate border-spacing-x-5 border-spacing-y-3">
        <thead>
          <tr>
            <th />
            {SIZES.map((size) => (
              <th key={size.px} className="text-left text-xs font-normal text-muted-foreground">
                {size.label} · {size.px}px
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {FACE_SHAPES.map((name) => (
            <tr key={name}>
              <td className="pr-2 text-xs text-muted-foreground">{name}</td>
              {SIZES.map((size) => (
                <td key={size.px}>
                  <Pair shape={name} hue={hue} px={size.px} />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function EveryHue() {
  return (
    <div className="overflow-x-auto rounded-xl border border-border bg-card p-4">
      <table className="border-separate border-spacing-3">
        <thead>
          <tr>
            <th />
            {COLOURS.map((h) => (
              <th key={h.hue} className="text-xs font-normal text-muted-foreground">
                {h.name}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {FACE_SHAPES.map((name) => (
            <tr key={name}>
              <td className="pr-2 text-xs text-muted-foreground">{name}</td>
              {COLOURS.map((h) => (
                <td key={h.hue}>
                  <Face seed={`${name}-${h.hue}`} avatar={{ shape: name, hue: h.hue }} motion="full" className="block size-10" />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/// Every state the faces move through, as Grok Bot's face does in Yogesh's
/// video, with how to bring each one on.
const STATES = [
  {
    name: "Idle",
    how: "Always, on its own.",
    what: "A slow breath every 5s: up 7.5% over 1.3s, held, back over 1.3s, easing in and out. At the top of it the eyes glance left, then right, then home.",
  },
  {
    name: "Blink",
    how: "Every 2s, idle or hovered.",
    what: "Shut in 110ms, held 30ms, open in 150ms, eased: the pill squashes to a dot, then a dash, then back.",
  },
  {
    name: "Follow",
    how: "Move the pointer over a face.",
    what: "The breath pauses and the eyes turn toward the pointer, gliding after it (most of the way in 70ms, settled in about 0.2s). They slide over the face like a ball turning and the face tilts a little as they look aside.",
  },
  {
    name: "Home",
    how: "Move the pointer off.",
    what: "The eyes glide back to the middle the same way and the breath picks up where it paused.",
  },
  {
    name: "Small sizes",
    how: "Rows, chips, the @ menu: 20px and under.",
    what: "The same motion at less than half the breath and glance, which at full size reads as twitching there.",
  },
];

function Motion({ hue }: { hue: number }) {
  return (
    <div className="flex flex-col gap-5 rounded-xl border border-border bg-card p-5">
      <div className="flex flex-wrap items-end gap-6">
        {FACE_SHAPES.map((name) => (
          <div key={name} className="flex flex-col items-center gap-2">
            <Face seed={`motion-${name}`} avatar={{ shape: name, hue }} motion="full" className="block size-24" />
            <div className="flex items-center gap-2">
              <Face seed={`motion-m-${name}`} avatar={{ shape: name, hue }} motion="full" className="block size-[38px]" />
              <Face seed={`motion-s-${name}`} avatar={{ shape: name, hue }} motion="subtle" className="block size-4" />
            </div>
          </div>
        ))}
      </div>
      <dl className="grid max-w-3xl grid-cols-[8rem_1fr] gap-x-4 gap-y-2 text-xs">
        {STATES.map((s) => (
          <React.Fragment key={s.name}>
            <dt className="font-medium text-foreground">{s.name}</dt>
            <dd className="text-muted-foreground">
              <span className="text-foreground">{s.how}</span> {s.what}
            </dd>
          </React.Fragment>
        ))}
      </dl>
    </div>
  );
}

/// The new-bot dialog's preview and shape grid, drawn with the new faces.
function Picker() {
  const finish = useContext(Finish);
  const [shape, setShape] = useState<string>("cloud");
  const [hue, setHue] = useState<number>(250);
  return (
    <div className="flex w-96 flex-col gap-5 rounded-2xl border border-border bg-popover p-6 shadow-card">
      <Face seed="new-bot" avatar={{ shape, hue }} motion="full" className="mx-auto size-24" />
      <div role="radiogroup" aria-label="Shape" className="grid grid-cols-5 justify-items-center gap-2">
        {FACE_SHAPES.map((name) => (
          <button
            key={name}
            type="button"
            role="radio"
            aria-checked={shape === name}
            aria-label={name}
            onClick={() => setShape(name)}
            className={cn(
              "flex size-12 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-muted/60",
              shape === name && "bg-[var(--fill-soft,var(--muted))] hover:bg-[var(--fill-soft,var(--muted))]",
            )}
          >
            <Face seed={`pick-${name}`} avatar={{ shape: name, hue }} motion="full" className="size-9" />
          </button>
        ))}
      </div>
      <div role="radiogroup" aria-label="Colour" className="grid grid-cols-6 justify-items-center gap-2.5">
        {COLOURS.map((h) => (
          <button
            key={h.hue}
            type="button"
            role="radio"
            aria-checked={hue === h.hue}
            aria-label={h.name}
            onClick={() => setHue(h.hue)}
            style={{ background: swatchBackground(h.hue, finish) }}
            className={cn(
              "size-7 cursor-pointer rounded-full ring-offset-2 ring-offset-popover",
              hue === h.hue && "ring-2 ring-ring/70",
            )}
          />
        ))}
      </div>
    </div>
  );
}

function Chip({ on, onClick, children }: { on: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        "rounded-full border border-border px-2.5 py-1 text-xs",
        on ? "bg-foreground text-background" : "text-muted-foreground hover:bg-muted/60",
      )}
    >
      {children}
    </button>
  );
}

const FINISHES: { value: FaceFinish; label: string }[] = [
  { value: "flat", label: "Flat" },
  { value: "gradient", label: "Gradient" },
];

function Demo() {
  const [hue, setHue] = useState<number>(185);
  const [finish, setFinish] = useState<FaceFinish>(() =>
    new URLSearchParams(location.search).get("finish") === "gradient" ? "gradient" : "flat",
  );
  const [shadow, setShadow] = useState(() => new URLSearchParams(location.search).get("shadow") === "1");
  return (
    <Finish.Provider value={finish}>
    <Shadow.Provider value={shadow}>
    <TooltipProvider>
      <div className="flex min-h-screen flex-col gap-8 bg-background p-8 pb-48 text-foreground">
        <header className="flex flex-col gap-1">
          <h1 className="text-lg font-semibold">Bot faces</h1>
          <p className="text-ui text-muted-foreground">
            Our own upright faces, traced from Yogesh's front views. Same shape names and hues, so every saved bot keeps its pick.
          </p>
          <div className="mt-2 flex items-center gap-2">
            {FINISHES.map((f) => (
              <Chip key={f.value} on={finish === f.value} onClick={() => setFinish(f.value)}>
                {f.label}
              </Chip>
            ))}
            <span className="mx-1 h-4 w-px bg-border" />
            <Chip on={shadow} onClick={() => setShadow((on) => !on)}>
              Shadow {shadow ? "on" : "off"}
            </Chip>
          </div>
        </header>

        <Section title="Motion" note="Every face on this page moves. Move the pointer over one and its eyes follow.">
          <Motion hue={hue} />
        </Section>

        <Section title="Blobatar today, ours beside it" note="Each pair: Blobatar on the left, at the 1.18 scale the app draws it, ours on the right.">
          <div className="flex flex-wrap items-center gap-2">
            {COLOURS.map((h) => (
              <Chip key={h.hue} on={hue === h.hue} onClick={() => setHue(h.hue)}>
                {h.name}
              </Chip>
            ))}
          </div>
          <Sizes hue={hue} />
        </Section>

        <Section title="Every shape in every hue" note="40px.">
          <EveryHue />
        </Section>

        <Section title="New bot dialog" note="The real dialog's preview and grids, with our faces. Click to pick.">
          <Picker />
        </Section>
      </div>
      <DemoThemeBar />
    </TooltipProvider>
    </Shadow.Provider>
    </Finish.Provider>
  );
}

/// `?solo=<shape>` draws that one face alone, its body the size and colour of
/// Grok Bot's in Yogesh's video, on the video's backdrop, so a recording of it
/// can play beside the video frame for frame.
function Solo({ shape }: { shape: string }) {
  const params = new URLSearchParams(location.search);
  const finish = params.get("finish") === "gradient" ? "gradient" : "flat";
  return (
    <div className="flex h-screen items-center justify-center" style={{ background: "#1e1e1e" }}>
      <BotFace seed="solo" avatar={{ shape, hue: 361 }} motion="full" finish={finish} shadow={params.get("shadow") === "1"} className="block size-[272px]" />
    </div>
  );
}

const solo = new URLSearchParams(location.search).get("solo");

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{solo ? <Solo shape={solo} /> : <Demo />}</React.StrictMode>,
);
