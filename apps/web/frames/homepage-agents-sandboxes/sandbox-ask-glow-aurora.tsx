import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";

import { Download, Sparkles } from "lucide-react";
import { BotFace } from "@/components/app/Bot";
import { Section, Title } from "@/components/home/Section";

// The homepage's label type, copied from home/Section.
const LABEL = "font-mono text-[11px] leading-[14px] tracking-[0.06em] uppercase";

/// Agent37's mark is black and white, so it has a light twin.
function Logo({ name, className }: { name: string; className?: string }) {
  if (name === "agent37")
    return (
      <>
        <img alt="" src="/everywhere/logo-agent37.svg" className={`shrink-0 light:hidden ${className}`} />
        <img alt="" src="/everywhere/logo-agent37-light.svg" className={`hidden shrink-0 light:block ${className}`} />
      </>
    );
  return <img alt="" src={`/everywhere/logo-${name}.svg`} className={`shrink-0 ${className}`} />;
}

// Cubicle's icon from its plugin repo (the marketplace listing's `icon`), drawn inline.
const CUBICLE_QUARTER = "M24 20H118a4 4 0 0 1 4 4V122a4 4 0 0 1-4 4H25a3 3 0 0 1-3-3V118a3 3 0 0 1 3-3H78V75A16 16 0 0 0 62 59H24a4 4 0 0 1-4-4V24a4 4 0 0 1 4-4Z";
function CubicleMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 256 256" fill="#b05930" className={`shrink-0 ${className}`}>
      <path d={CUBICLE_QUARTER} />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 1 256 0)" />
      <path d={CUBICLE_QUARTER} transform="matrix(1 0 0 -1 0 256)" />
      <path d={CUBICLE_QUARTER} transform="matrix(-1 0 0 -1 256 256)" />
    </svg>
  );
}


const SANDBOXES: [string, (c: string) => ReactNode][] = [
  ["Boat", (c) => <Logo name="boat" className={c} />],
  ["E2B", (c) => <Logo name="e2b" className={c} />],
  ["Instabox", (c) => <Logo name="instabox" className={c} />],
  ["Agent37", (c) => <Logo name="agent37" className={c} />],
  ["Cubicle", (c) => <CubicleMark className={c} />],
];

function Page({ children }: { children: ReactNode }) {
  return (
    <div data-home className="min-h-screen bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <Section id="sandboxes" className="py-20">
        <Title lead="Run tasks on any sandbox.">Built in, from the marketplace or build one yourself.</Title>
        {children}
      </Section>
    </div>
  );
}

/// The reader's own message, as the Bots section draws it.
function Sent({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <p className={`rounded-[18px] bg-[#1612F8] px-4 py-2.5 text-[17px] leading-6 text-white ${className}`}>{children}</p>;
}

// Daytona's mark, cut from the logotype in daytonaio/daytona's assets and
// drawn as a mask, so it takes the text colour the way Daytona shows it.
const DAYTONA = `url("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAQAAAAEACAQAAAD2e2DtAAAAB3RJTUUH6gwTBjAe3ZPwFgAADs1JREFUeNrtnXuwVVUdxz/n3gsKomapWZpoKmmCWuiMOjY25hhamvlo0tE/LC4KIj7CRMUEHChS8QFCQvmYZrSxsibGIEt85CvKgVEnSiVBfOYLedq93Pvrj7Pvuede7jn7tdY5a639+55/xHP32nutz2evtfbj7A2aDJHyZ3/5vZxb/m9NgRLhHy6LRWStnKoKFCoR/v1kiZSzTk5TBQqT7fCrAkXKgPhVgaKkJn5VoAipi18VCD2x+FWBkBPhP0CWSv2oAiEmwn+wPC7xUQVCSwX/EwnwqwKhJTV+VSCkVPD/NQV+VSCUZMZfVuDbqoDXydT5V+ctOUsV8Da58asCPifCP1KezIFfFfA1Ef5R8mxO/KqAjzGKXxXwLcbxqwI+xQr+sgJnS4sK4His4RcRWS0jVQCnYxX/VpkqQ1QAh2MZ/7UyWOcADqcx+FUAR2MV/2aZonu/07GMf7K0KX6Ho/gLHcVf6FjGf2UZvwrgaHTvL3Qi/F+Svyn+AibC/2V5TvEXMI3BrwI4GsVf6GjnX+go/kJH8Rc6Ef7ROvYXMhH+4+QF3fsLmAr+VRbwb5ArFH9MxMAn99pt4Z8krf7ib2vYmkq05lha6Mq+KADHsYiDjddqI1O5gy4oGS+6MWmcAPtyA7tmXLaVh7k926KNwa+JiSCj5P0cHe292bpY7fzj0tKwNQnbcizdnW2VgHb+ddM4ARqeCP/xir9eGjcHaHAi/CdwJwcaL3wDU5kfxtgfqABW8X/AVdxVHpR83/8DFcAy/sncDSHAhyDnAIo/TYITQPGnS2ACWMd/D4SEPzABGoBfwsIflACKP0uCEcAq/vf4QZj4gzkMtIr/XS7jPggRfyA9gOLPngAEUPx54r0Aij9fPBdA8eeN1wJE+E9U/NnjsQAR/jEsUvzZ460AFfwL2M944YXB7+15gMbgx/P7/XpST2MvBbCM/0oeZMdm19FISnTRUf9PPBTAMv5L+SRLwrjdi1ZWMKW+At4JYL3zv595fLXZtTSWQXGzPM8mgQ0Z+zPdgu5oYnsyrwSI8J/BQrtTvyLFoyEgwn8m89jLeOHvcDn3N7uGzYhHAgC28L/NJfym2VVrTrwaAjjLLv7wT/tsH18EEOAs5ip+0/FFgBbOVPw24osABzFL8duILwK8xl1sMVym4scfAbZyMzOMKvCW4gd/BCixjTnMYKuh8tZwoeIHv84DdDIHuJ4huUtaw3iWguL3S4AeBX7E0FylKP6q+DIEEOHqZE7OuYDi7xOPBDCigOLvF68E6KNAlumg4t8unglQpcD01L2A4h8g3gmQeSB4VfEPFL+OAqKUkLRHBK9wIcvKy2qq42EPAKl7AcVfM54KkEoBxV8n3gqQWAHFXzceC1ClwDQ21/gTxR8TrwWoUmAqmwb4WvHHJuVRQO9v5Vxp0hICXcwFbmBYn68Uf4Kk6gEi/ENocelnkyUoK3Bdn15A8SdKCgEi5MNZxPlV/3YgAyig+BMm7YmgfZnPKYyhm1+CONO8/QaCfPg9nxf1SeyLuhIKEO3t+7KAU4BPcQs4qkCJ8/hhrr1/FY9a+HVwNzsxlHcbqlcrK+J+6ZiojfrhL+d9JnNv0qdnCozkEfbMXJV7uCB+PQIwmD15PXHVBiqhzcIJ8m52YhqHM4lVuV6fl369HbmHwejNW8PloX5vzfpAxkop2VuzBBkp7+R4Q9fdyWYceV8zaeIFlwN+hshPpENEHpWDrK3Dwis3e5tkhPxlACyJFWiUAK6lH36pVsCLVPA/VgNMQgWKKUDUejvJ7Ap+vxSIxZ9YgSIKELXeLjJPOvvVxg8FEuFPqEDxBKjgv0O6BqiP+wokxp9IgaIJEIPffQVS4U+gQLEESIBfROQJGeWoAqnxxypQJAES4hcRWS6HOahAVIFD5PGUkD6srUBxBEiB300FogocKk9lwFSzFyiKACnxu6dALvx1FCiGAFHr7SYLEuN3S4Hc+GsqUAQBKvh/Lt0pa+eGAhX8T+cAJTLgXCB8AXLgLytweJMVMIZ/QAVCFyAnfhcUMIhfROQDaZeW3uqELYAB/CIiz8noJiogyBdzjf39s14u7lUgZAEM4RcRWSFHNk0BGS1PGsQvIvJRrwLhCmAQf3MVkCWG8fdRQJBR8t/wBDCMvwkK9N78dBP7MNJw6bswC1hAN9DFR+yQ8Vn8g4w/I9BkduNGvmfs5sgjWEQ7/2jU/ZaVdQgcwyIONb6GDVzDAroZyiEMzryV77DaldtPqyOwO7O5wDCrlWUFGnpTuyDIsfKi5YGgWXe22Wu1k2S9hTZr/FwgauZjbCsQVgQZLFfIJlUgLhtksgwKTwFBkLbwFHjeQnW2yJSyAmElUmCSfBSSAkfJSlUgVYu1yETZEJICR8oKVSBVm6kC6RQIS4JIgYtVAVUgqLmADgRp20wVSKjA1TI4NAXE7kCwUo4OSYGtcr3soANBqrwoxzRHgSPkGQvV+VgV8EcBs7eKqAIeKpDvTuFYBcKKKqAKqALpFQhLgjAV0LlA2jazp8BXglQgrFhV4GU5sVkDgem7h4NVIGqxVrlIPrTQZq80S4EvpHpuQKEViNqsJO1WFFjdLAXSPToitQJhSaAKqAKqQHoFwooqUHAFxK4CTZsO2lNgRx0IUuU/cnJICvxPZsqQYBUYK+9ZaLO1ckpICnQErAByTq5fStfKmkAVCCtRm31XFVAFVIEECswKeCCwo0BwcwGHFZC8H1UgkQIzyweF7iW61DMo86et+dNBQ08giFY1goUcb7ydO7idGWx07x2AAjCO77At0+IlNjGVUczN8TKtWlnLBP5YXknDGiPqBZZZMLpLbpMh7vUBgiC35qjXJjlWkLPlTQttlnAgMPYWu8i0l2jnzxZaOtuzhRqRPFu2DQF+zUTeNL5dlZf8NX4u8Hl52KjL2+RWGebiLEAQZE6Omq3vubdPzpA3mtcLuK2As/iNCmBLgaadFzClQAV/uAKgCsTjdzOmBLCsgLcDgeP4TQpgXYHT/FPAefxmBbCswOtyenMU2F/+kGmDO2WOu2N/nzoaEyBUBT4rD6be2A6ZLUPdhl+poUEBVAGv8NsQQBXwCL8dARqjQKMbKbkCHuG3JYB1Bb7V4NZNoUAFf7EFsKzAOjmvd03GLgbVTnSZ6E0m8ru6f9jJLUxnC5Scu/Db6ET1f5BLLFwm2psTGl6hSi/w2/i935/Y6wGq2ux0ec3o/t8ti2SPZjUWspf8KhT8tgWotNk3DSrQJQtkt+a9mA5BPj2AAl7ity+AcQW6ZL7s0sR2rqGAZ1O/fvWxKoBRBSr4m/+C2moFPN37K7WxLIAxBbLt/blvfK712VPuj/D/pOe2b9OfXFgTLd8YASpb9I0cCtTE3xa79hJDLBwsbmIqwziZhcyhhWGGS9/Gx1kXrb4658rBaKm8VQ8xngV8LkMB3dzJFDYM9FW8ADtzKyMs3JTZzR50cjQPGNerlUeYlm2LI/xfYzR3sNlJBe5geMqFq/BvX594AQZxlPE3ivZmtJVS385GLsI/hnnsx+5MY4uDCmzlZxyUYsEu7uRqNtT6hUD83id0NbvyqZNpiyP8p7KQA2jlcqYxFIeOTSKAyxjHy4kX6uRmrqqNvyGngv1IBf/8aJRt61HAnUQQH0usQPnk+qZ6f6ICAH3w71P5n229vYArSaVA5dpKvR+IqQDUwA9+K5AIvwpAHfzgrwKJr6wWXoC6+MFPBTqZ04M/LgUXIBY/uK1AO6u2+3IbtzCj3PnHp9ACREDPYEEd/OCyAo/Tzj/7fNHBjUnG/p4UWIAI5pnMY+/YP3ZXgacYV6VAB7N79v5kp7AKK0AF/1w+k2iBNmdPDfUq0MFsZvFxmpvqCipAavzg8qmhp2hnFZ29+JMn/lpAgMmEH8oK4OQ1gqcZxxH8Iv1V0AIKkBk/9Cgw3cErhU/yZM+/06RwQ0Au/FBWYCbDHJwOkuWG+oL1ALnxA7QxkRLX1r/I0thk740K1QMYwQ/QysXlXsD/FEgAY/ghIAUKMwQYxQ9lBeAah59gmCgFEcA4figr0M3Oza5bvhRCACv4AVqZyMZm1y5fCjAHsIYfYB2vNLt++RK8AFbxr2U8TzS7hvkSuAAR/nOYZwX/RfzJmROCGRP0HKCC/zbM/yJ+DeNZinsvMUiZgHsAq/jXRvi9T8ACAPbwXxQG/tAF0L0/NvEClDycJ7QCcK61vX8JeD/4R4mH28FjrPPqhGcrf6ebc7jV4tQvEPxJBNjIpZ7VVihxPjfZ7Pz9apB6SdK9+/br4BLtzOYTxssNbu+HWAH8qqqUN9kO/tWML78Pza82iYt/E7waiY76S7TzU3Y1XvxqLuSR8grCSjACADbxj2NZeQWhJZDzAJXO39beHyj+QASwjj/Izr+cAIYAAWhhrOLPEs97gOh3eq2Mt4L/FcaFjd97AQBoZQI/toD/3yGP/T3xegiI9v4JzLRwa+aLjOMZCBu/1wJYxt/OsxA6fo+HAMVvJp4KoPhNxUsBFL+5eCiA4jcZ7wRQ/GbjlQBiF/9KxhYNv4+Hgbbwr6Cd56BY+L3qAazu/QXF75EAit9OPBFA8duKB3OA6GYvxW8lnvQAtHEpsxS/+TgvgAC0cRk3WHgkU+HxOy9ABf90C8/oVfw4LoDitx+HBVD8jYizAij+xsTlw8AdmGTl+fyKvyrO9gDA/lyk+G3HZQFe4jreNVym4u8XlwXo5j4m8obBEpfzfcXfN84KECF6gPG8bqjI5YxlRVXZGhwWoIJpMROMKLCcdl6oKlcDOC2AUQWW087zVWVqojgtgDEFljPWGv48RbY030eXzwMAlXdiLYa67/etl+WMtdj5v8W/Mj5FqcQGNtvYpHQb4UESveK5ViziF4Cdc5yr6GY9nV4gaHak/DlVXpN0eVoOE2svexUjH02iRM01Rl5NgX+ZjNBGDiaRAl9PrMAyOVDxB5VUCij+EJNYAcUfahIpsEwOUvzBJlYB3ftDT10FFH8RUlOBhxV/QTKgAktlf8VfmGynwFLZT/EXKpECJ8lqEVmi+AuYSIEzZbGe9M2W/wOJjKhjpkXXxwAAAABJRU5ErkJggg==") center / contain no-repeat`;
function DaytonaMark({ className }: { className?: string }) {
  return <span aria-hidden className={`block shrink-0 bg-current ${className}`} style={{ mask: DAYTONA, WebkitMask: DAYTONA }} />;
}

const BUILT_IN = SANDBOXES.slice(0, 4);
const CUBICLE = SANDBOXES[4];

/// A task as the sidebar draws it: the orb, its title, and the machine it runs on.
function RunningTask({ title, className = "" }: { title: string; className?: string }) {
  return (
    <span className={`flex items-center gap-3 rounded-[14px] bg-[#1C1C1C] px-4 py-3 text-[15px] light:bg-white light:shadow-[0_1px_3px_#00000026] ${className}`}>
      <span className="relative flex size-3 items-center justify-center">
        <span className="absolute size-3 rounded-full bg-[#1612F8] opacity-40" />
        <span className="size-1.5 rounded-full bg-[#3B38FF]" />
      </span>
      <span className="flex-1">{title}</span>
      <span className="flex items-center gap-1.5 rounded-full bg-[#FFFFFF12] py-1 pr-2.5 pl-2 text-[13px] text-[#CFCFCF] light:bg-[#F2F2F4] light:text-[#3F3F46]">
        <DaytonaMark className="size-3.5" />
        Daytona
      </span>
    </span>
  );
}

const TILE = "relative flex size-[88px] shrink-0 items-center justify-center rounded-[22px] bg-[#1A1A1A] shadow-[inset_0_1px_0_#FFFFFF14] light:bg-[#F2F2F4] light:shadow-none";
const BADGE = "absolute -right-1.5 -bottom-1.5 flex size-7 items-center justify-center rounded-full border-[3px] border-black light:border-white";

/// One sandbox tile. Built in is plain; a marketplace one wears a download
/// badge; one Dray built is blue with a sparkle.
function Tile({ children, kind = "builtin", className = "" }: { children: ReactNode; kind?: "builtin" | "market" | "built"; className?: string }) {
  const built = kind === "built";
  return (
    <span
      className={`${TILE} ${built ? "!bg-[#1612F8] text-white" : ""} ${className}`}
      style={built ? { boxShadow: "0 16px 48px -8px #1612F8B3" } : undefined}
    >
      {children}
      {kind === "market" && (
        <span className={`${BADGE} bg-[#3A3A3A] text-white light:bg-[#0A0A0A]`}>
          <Download className="size-3.5" strokeWidth={2.5} />
        </span>
      )}
      {built && (
        <span className={`${BADGE} bg-white text-[#1612F8]`}>
          <Sparkles className="size-3.5" strokeWidth={2.5} />
        </span>
      )}
    </span>
  );
}

const CAPTION = "font-mono text-[11px] tracking-[0.06em] uppercase text-[#7C7C7C]";

export const frame = { id: "Z2Xon", title: "Any sandbox · Ask Dray · glow aurora", width: 1440, of: "frame:homepage-agents-sandboxes/sandbox-ask", status: "final" };

// The homepage's own grid, card and type classes, copied from home/Section;
// the chat's bubble shapes from home/Bots, set larger.
const GRID = "mt-12 grid gap-[2px] lg:mt-20";
const CELL = "bg-[#FFFFFF1A] light:bg-[#EFEFF1]";
const NAME = "text-[17px] leading-6 tracking-[-0.01em] text-white light:text-[#0A0A0A]";
const INSTALL = "inline-flex h-9 items-center rounded-full bg-[#FFFFFF1A] px-4 text-[14px] leading-5 font-medium text-white light:bg-[#0000000F] light:text-[#0A0A0A]";
const SENT = "rounded-[18px] bg-[#1612F8] px-4 py-2.5 text-[17px] leading-6 text-white";
const TASK = "Fix the flaky upload test";
const ROW_H = 104;

const BOT_BUBBLE = "max-w-[440px] rounded-[18px] bg-[#262626] px-4 py-2.5 text-[17px] leading-6 text-[#EDEDED] light:bg-white light:text-[#27272A]";

// The chat's script, in ms from the section coming into view: the ask, the
// cell glowing once it lands, the reply, then the task running on it.
const AT = { ask: 0, glow: 300, reply: 800, task: 3300 };
// The site's blue (the sent bubble's), lit from the cell's bottom edge and
// faded out by mid-cell over the grid's own fill.
const BLUE = (a: number) => `rgb(22 18 248 / ${a})`;
// Stops follow a smoothstep and add grain, so the fade on a dark cell shows no rings.
const fade = (rgb: string, peak: number) =>
  [0, 12, 25, 38, 50, 62, 75, 88, 100]
    .map((at) => {
      const x = 1 - at / 100;
      return `rgb(${rgb} / ${(peak * x * x * (3 - 2 * x)).toFixed(3)}) ${at}%`;
    })
    .join(", ");
const GLOW = `radial-gradient(ellipse 50% 72% at 50% 100% in oklab, ${fade("22 18 248", 0.8)})`;
const GRAIN = "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='160'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.9' numOctaves='2' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' filter='url(%23n)'/%3E%3C/svg%3E\")";
const CORE = `radial-gradient(ellipse 50% 100% at 50% 100% in oklab, ${fade("96 92 255", 0.7)})`;
const RIM = [
  `radial-gradient(circle 120px at 0% 100%, rgb(140 138 255 / .45), ${BLUE(0.12)} 50%, transparent 80%)`,
  `radial-gradient(circle 120px at 100% 100%, rgb(140 138 255 / .45), ${BLUE(0.12)} 50%, transparent 80%)`,
  `linear-gradient(to top, rgb(150 148 255 / .6), ${BLUE(0.15)} 2px, transparent 8px)`,
].join(", ");

/// Keeps the element moving through `frames` for as long as `run` holds.
function useLoop(run: boolean, frames: Keyframe[], ms: number, phase = 0) {
  const ref = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!run || !ref.current) return;
    const a = ref.current.animate(frames, { duration: ms, iterations: Infinity, direction: "alternate", easing: "ease-in-out", delay: -phase });
    return () => a.cancel();
  }, [run]); // eslint-disable-line react-hooks/exhaustive-deps
  return ref;
}

/// Plays once: off until the section is a third on screen, then on for good.
/// Reduced motion lands on the final state with no transition.
function useOnceInView() {
  const ref = useRef<HTMLDivElement>(null);
  const [on, setOn] = useState(false);
  const [still, setStill] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setStill(true);
      setOn(true);
      return;
    }
    const io = new IntersectionObserver(
      ([entry]) => {
        if (!entry.isIntersecting) return;
        setOn(true);
        io.disconnect();
      },
      { threshold: 0.35 },
    );
    io.observe(el);
    return () => io.disconnect();
  }, []);
  return { ref, on, still };
}

/// Milliseconds since `on` turned true, stepped at each beat of the script.
function useBeats(on: boolean, still: boolean) {
  const [t, setT] = useState(-1);
  useEffect(() => {
    if (!on) return;
    if (still) return setT(Infinity);
    const timers = Object.values(AT).map((ms) => setTimeout(() => setT((now) => Math.max(now, ms)), ms));
    return () => timers.forEach(clearTimeout);
  }, [on, still]);
  return t;
}

function appear(shown: boolean, still: boolean): CSSProperties {
  return {
    opacity: shown ? 1 : 0,
    transform: shown ? "none" : "translateY(8px)",
    transition: still ? "none" : "opacity 300ms ease-out, transform 300ms ease-out",
  };
}

/// nreso, its chat played once on entering view: the ask, Dray saying it is
/// building a plugin, three blue lights drifting along the cell's bottom on
/// their own clocks while it builds, then the glow settling faint and still as the task comes in,
/// running on Daytona. It stays on that last state.
export default function SandboxAskLive() {
  const { ref, on, still } = useOnceInView();
  const t = useBeats(on, still);
  const building = t >= AT.glow && t < AT.task;
  const left = useLoop(building, [
    { transform: "translateX(-10%) scale(.8, .7)", opacity: 0.6 },
    { transform: "translateX(35%) scale(1.15, 1.1)", opacity: 1 },
  ], 1700);
  const mid = useLoop(building, [
    { transform: "translateX(20%) scale(1.1, .9)", opacity: 1 },
    { transform: "translateX(-25%) scale(.75, 1.15)", opacity: 0.5 },
  ], 1300, 400);
  const right = useLoop(building, [
    { transform: "translateX(10%) scale(.85, 1.05)", opacity: 0.7 },
    { transform: "translateX(-40%) scale(1.2, .8)", opacity: 1 },
  ], 2100, 900);
  return (
    <Page>
      <div ref={ref} className={`grid-cols-2 ${GRID}`}>
        <div className="grid grid-cols-2 gap-[2px]">
          {BUILT_IN.map(([name, mark]) => (
            <div key={name} className={`flex h-[176px] flex-col items-center justify-center gap-4 ${CELL}`}>
              {mark("size-12")}
              <span className={NAME}>{name}</span>
            </div>
          ))}
          <div className={`col-span-2 flex h-[148px] flex-col justify-between p-6 ${CELL}`}>
            <div className="flex items-center gap-5">
              {CUBICLE[1]("size-10")}
              {[0, 1, 2, 3, 4].map((i) => (
                <span key={i} className="size-10 bg-[#FFFFFF14] light:bg-[#0000000D]" style={{ opacity: 1 - i * 0.18 }} />
              ))}
            </div>
            <span className={NAME}>Install from the marketplace</span>
          </div>
        </div>
        <div className={`relative flex flex-col overflow-hidden ${CELL}`}>
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0"
            style={{ opacity: building ? 1 : t >= AT.task ? 0.3 : 0, transition: still ? "none" : "opacity 700ms ease-out" }}
          >
            <span className="absolute inset-y-0 -inset-x-1/4 opacity-50" style={{ background: GLOW }} />
            <span ref={left} className="absolute bottom-0 left-[-10%] h-[70%] w-[70%] origin-bottom" style={{ background: GLOW }} />
            <span ref={mid} className="absolute bottom-0 left-[20%] h-1/2 w-[60%] origin-bottom" style={{ background: CORE }} />
            <span ref={right} className="absolute bottom-0 right-[-10%] h-[70%] w-[70%] origin-bottom" style={{ background: GLOW }} />
            <span className="absolute inset-0" style={{ background: RIM }} />
            <span className="absolute inset-0 opacity-[.07] mix-blend-overlay" style={{ backgroundImage: GRAIN }} />
          </div>
          <div className="relative mx-auto flex w-full max-w-[500px] flex-1 flex-col justify-center gap-4 px-6">
            <div className="flex justify-end" style={appear(t >= AT.ask, still)}>
              <p className={SENT}>Run this on Daytona</p>
            </div>
            <p className={`w-fit ${BOT_BUBBLE}`} style={appear(t >= AT.reply, still)}>
              I'm building a plugin for it.
            </p>
            <div className="mt-2 flex items-center gap-3 rounded-[12px] bg-[#2E2E2E] px-3.5 py-3 text-[15px] leading-5 light:bg-white" style={appear(t >= AT.task, still)}>
              <BotFace still seed={TASK} className="block size-5 shrink-0" />
              <span className="flex-1 text-[#EDEDED] light:text-[#18181B]">{TASK}</span>
              <span className="flex items-center gap-1.5 text-[14px] text-[#7C7C7C] light:text-[#71717A]">
                Running on
                <DaytonaMark className="size-4 text-[#EDEDED] light:text-[#18181B]" />
                <span className="text-[#EDEDED] light:text-[#18181B]">Daytona</span>
              </span>
            </div>
          </div>
          <h3 className={`relative px-6 pb-6 ${NAME}`}>Ask Dray to build missing sandbox plugin.</h3>
        </div>
      </div>
    </Page>
  );
}
