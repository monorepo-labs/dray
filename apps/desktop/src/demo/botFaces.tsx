import React, { createContext, useContext, useState } from "react";
import ReactDOM from "react-dom/client";

import BotAvatar from "@/components/BotAvatar";
import BotFace, { type EyeStyle, FACE_SHAPES, bodyColour } from "@/components/BotFace";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { HUES, SHAPES } from "@/lib/botAvatar";
import { cn } from "@/lib/utils";
import "../App.css";

/// Our own bot faces beside the Blobatar ones they replace: every shape in
/// every hue, at each size the app draws a face, and in the new-bot picker.
/// Nothing in the app uses the new faces yet.

/// Which eyes every face on the page draws, from the switch at the top;
/// `?eyes=big` opens on the big ones.
const Eyes = createContext<EyeStyle>("current");

function Face(props: Omit<React.ComponentProps<typeof BotFace>, "eyes">) {
  return <BotFace {...props} eyes={useContext(Eyes)} />;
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
        <Face seed={shape} avatar={avatar} className="block size-full" />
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
            {HUES.map((h) => (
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
              {HUES.map((h) => (
                <td key={h.hue}>
                  <Face seed={name} avatar={{ shape: name, hue: h.hue }} className="block size-10" />
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/// The new-bot dialog's preview and shape grid, drawn with the new faces.
function Picker() {
  const [shape, setShape] = useState<string>("cloud");
  const [hue, setHue] = useState<number>(250);
  return (
    <div className="flex w-96 flex-col gap-5 rounded-2xl border border-border bg-popover p-6 shadow-card">
      <Face seed="new-bot" avatar={{ shape, hue }} className="mx-auto size-24" />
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
            <Face seed="new-bot" avatar={{ shape: name, hue }} className="size-9" />
          </button>
        ))}
      </div>
      <div role="radiogroup" aria-label="Colour" className="flex flex-wrap justify-center gap-2.5">
        {HUES.map((h) => (
          <button
            key={h.hue}
            type="button"
            role="radio"
            aria-checked={hue === h.hue}
            aria-label={h.name}
            onClick={() => setHue(h.hue)}
            style={{ background: bodyColour(h.hue) }}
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

const EYE_STYLES: { value: EyeStyle; label: string }[] = [
  { value: "current", label: "Current eyes" },
  { value: "big", label: "Big eyes" },
];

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

function Demo() {
  const [hue, setHue] = useState<number>(185);
  const [eyes, setEyes] = useState<EyeStyle>(() =>
    new URLSearchParams(location.search).get("eyes") === "big" ? "big" : "current",
  );
  return (
    <Eyes.Provider value={eyes}>
    <TooltipProvider>
      <div className="flex min-h-screen flex-col gap-8 bg-background p-8 pb-48 text-foreground">
        <header className="flex flex-col gap-1">
          <h1 className="text-lg font-semibold">Bot faces</h1>
          <p className="text-ui text-muted-foreground">
            Our own upright faces, after Grok Bot's set. Same shape names and hues, so every saved bot keeps its pick.
          </p>
          <div className="mt-2 flex items-center gap-2">
            {EYE_STYLES.map((e) => (
              <Chip key={e.value} on={eyes === e.value} onClick={() => setEyes(e.value)}>
                {e.label}
              </Chip>
            ))}
          </div>
        </header>

        <Section title="Blobatar today, ours beside it" note="Each pair: Blobatar on the left, at the 1.18 scale the app draws it, ours on the right.">
          <div className="flex flex-wrap items-center gap-2">
            {HUES.map((h) => (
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
    </Eyes.Provider>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
