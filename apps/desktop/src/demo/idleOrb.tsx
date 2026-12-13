import React, { useEffect, useRef, useState } from "react";
import ReactDOM from "react-dom/client";

import Orb from "@/components/Orb";
import { Button } from "@/components/ui/button";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { useTheme } from "@/hooks/useTheme";
import { DEFAULT_THEME, hasLightMode } from "@/lib/theme";
import "../App.css";

/// The idle task orb as the composer draws it beside a bot's task count, and
/// eight times over: it blinks and holds still between, asking for no frames
/// (#2140). The counter says how many frames the page ran, and Run check flips
/// the mode to see a sleeping orb take the new ink at once.
let frames = 0;
const raf = window.requestAnimationFrame.bind(window);
window.requestAnimationFrame = (run) =>
  raf((now) => {
    frames++;
    run(now);
  });

/// The mean colour of what a canvas has drawn, or null while it is blank.
function inkOf(canvas: HTMLCanvasElement): string | null {
  const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
  let [r, g, b, n] = [0, 0, 0, 0];
  for (let i = 0; i < data.length; i += 4) {
    if (data[i + 3]! < 128) continue;
    r += data[i]!;
    g += data[i + 1]!;
    b += data[i + 2]!;
    n++;
  }
  return n ? [r, g, b].map((v) => Math.round(v / n)).join(",") : null;
}

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

function Page() {
  const { theme, mode, setTheme, setMode } = useTheme();
  const idle = useRef<HTMLSpanElement>(null);
  const [working, setWorking] = useState(false);
  const [rate, setRate] = useState("counting…");
  const [verdict, setVerdict] = useState("");

  useEffect(() => {
    let last = frames;
    const timer = setInterval(() => {
      setRate(`${frames - last} frames in the last 10s`);
      last = frames;
    }, 10_000);
    return () => clearInterval(timer);
  }, []);

  /// Flips the mode and reads the ink 300ms on: far less than the ~2.2s a
  /// sleeping orb waits for its next blink. A dark-only palette has no other
  /// mode to flip to, so the check borrows Dray's, and puts back what it moved.
  const check = async () => {
    const canvas = idle.current!.querySelector("canvas")!;
    setVerdict("checking…");
    if (!hasLightMode(theme)) setTheme(DEFAULT_THEME);
    await wait(700);
    const before = inkOf(canvas);
    setMode(document.documentElement.dataset.mode === "dark" ? "light" : "dark");
    await wait(300);
    const after = inkOf(canvas);
    setMode(mode);
    setTheme(theme);
    const pass = before !== null && after !== null && before !== after;
    setVerdict(`${pass ? "PASS" : "FAIL"}: ink ${before} → ${after} 300ms after the mode flipped`);
  };

  return (
    <TooltipProvider>
      <main className="mx-auto flex max-w-xl flex-col gap-8 p-10 text-[13px]">
        <header className="flex flex-col gap-1">
          <h1 className="text-[15px] font-medium">Idle task orb</h1>
          <p className="text-muted-foreground">
            Blinks every 2.6s and holds one pose between, asking for no frames. {rate}.
          </p>
        </header>
        <section className="flex items-center gap-10">
          <span ref={idle} className="flex items-center gap-1 text-muted-foreground">
            <Orb state="idle" variant="blink" size={14} className="text-muted-foreground" />
            10
          </span>
          <Orb state="idle" variant="blink" size={112} className="text-muted-foreground" />
          {working && <Orb state="working" size={112} />}
        </section>
        <section className="flex items-center gap-3">
          <Button size="sm" variant="secondary" onClick={() => setWorking((on) => !on)}>
            {working ? "Hide working orb" : "Show working orb"}
          </Button>
          <Button size="sm" variant="secondary" onClick={() => void check()}>
            Run check
          </Button>
          <span className="text-muted-foreground">{verdict}</span>
        </section>
      </main>
      <DemoThemeBar />
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Page />
  </React.StrictMode>,
);
