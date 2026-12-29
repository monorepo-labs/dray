// What the posts show: Pennant, a made-up invoicing app, drawn in code in its
// own colours, since these stand for screenshots.
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";

import { cn } from "@/lib/utils";

/// A page laid out at `w` wide, scaled to whatever holds it. `ratio` is height
/// over width; the picture is cropped from the top left, as a screenshot is.
function Shot({ ratio, w = 960, className, children }: { ratio: number; w?: number; className?: string; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(0.5);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const fit = () => setScale(el.offsetWidth / w);
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, [w]);
  return (
    <div ref={box} className="relative w-full overflow-hidden text-left" style={{ aspectRatio: `1 / ${ratio}` }}>
      <div
        className={cn("absolute top-0 left-0 bg-white text-[#17181c]", className)}
        style={{ width: w, height: w * ratio, transform: `scale(${scale})`, transformOrigin: "0 0" }}
      >
        {children}
      </div>
    </div>
  );
}

const Flag = ({ className }: { className?: string }) => (
  <span className={cn("inline-block bg-[#3451f2] [clip-path:polygon(0_0,100%_22%,0_60%,0_100%)]", className)} />
);

const INVOICES = [
  ["INV-1042", "Northwind Studio", "24 Dec", "$1,840.00", "Paid"],
  ["INV-1041", "Atlas Coffee", "22 Dec", "$320.50", "Paid"],
  ["INV-1040", "Juniper & Co", "19 Dec", "$2,100.00", "Due"],
  ["INV-1039", "Bright Dental", "18 Dec", "$745.00", "Paid"],
  ["INV-1038", "Ferrow Labs", "16 Dec", "$5,260.00", "Late"],
  ["INV-1037", "Marlow Books", "15 Dec", "$98.00", "Paid"],
  ["INV-1036", "Kite & Sons", "12 Dec", "$1,120.00", "Paid"],
];
const TONE: Record<string, string> = { Paid: "text-[#1f9d57]", Late: "text-[#d5402b]", Due: "text-[#a06a00]" };

/// The invoice list just after an export.
export function CsvShot({ ratio = 0.58 }: { ratio?: number }) {
  return (
    <Shot ratio={ratio}>
      <div className="flex items-center px-10 pt-9 pb-6">
        <p className="text-[32px] font-semibold tracking-tight">Invoices</p>
        <span className="ml-5 rounded-full bg-[#eef0f4] px-4 py-1.5 text-[17px]">December</span>
        <span className="ml-2 rounded-full bg-[#eef0f4] px-4 py-1.5 text-[17px]">All customers</span>
        <span className="ml-auto rounded-xl bg-[#3451f2] px-5 py-2.5 text-[18px] font-medium text-white">Export CSV</span>
      </div>
      <div className="px-10">
        {INVOICES.map(([n, who, when, total, state]) => (
          <div key={n} className="grid h-16 grid-cols-[150px_1fr_120px_150px_90px] items-center border-t border-[#eceef2] text-[19px]">
            <span className="text-[#7b808c] tabular-nums">{n}</span>
            <span className="font-medium">{who}</span>
            <span className="text-[#7b808c]">{when}</span>
            <span className="text-right tabular-nums">{total}</span>
            <span className={cn("text-right", TONE[state])}>{state}</span>
          </div>
        ))}
      </div>
      <div className="absolute right-10 bottom-8 flex items-center gap-4 rounded-2xl bg-[#17181c] px-6 py-4 text-[19px] text-white shadow-xl">
        invoices-december.csv
        <span className="text-[#a9adb8]">1,240 rows</span>
      </div>
    </Shot>
  );
}

/// The launch post as its page shows it.
export function LaunchShot({ ratio = 0.62 }: { ratio?: number }) {
  return (
    <Shot ratio={ratio}>
      <div className="flex h-18 items-center px-12 text-[21px] font-semibold tracking-tight">
        <Flag className="mr-2.5 size-5" />
        Pennant
        <span className="ml-auto flex gap-8 text-[17px] font-normal text-[#5c616c]">
          <span>Product</span>
          <span>Pricing</span>
          <span className="text-[#17181c]">Blog</span>
        </span>
      </div>
      <div className="mx-12 flex h-[300px] items-center justify-center gap-7 overflow-hidden rounded-3xl bg-[#3451f2]">
        {[
          ["Monthly", "$29", "a month"],
          ["Yearly", "$24", "a month"],
        ].map(([name, price, per], i) => (
          <div key={name} className={cn("w-60 rounded-2xl px-6 py-5", i ? "bg-white shadow-2xl" : "bg-white/15 text-white")}>
            <p className="text-[18px]">{name}</p>
            <p className="mt-1 text-[56px] leading-none font-semibold tracking-tight">{price}</p>
            <p className={cn("mt-2 text-[17px]", i ? "text-[#1f9d57]" : "opacity-70")}>{i ? "Two months free" : per}</p>
          </div>
        ))}
      </div>
      <div className="px-12 pt-9">
        <p className="text-[46px] leading-[1.1] font-semibold tracking-tight">Pay once a year, keep two months</p>
        <p className="mt-4 max-w-[720px] text-[21px] leading-relaxed text-[#5c616c]">
          You asked for one invoice instead of twelve. Yearly plans are here, on every plan, from today.
        </p>
      </div>
    </Shot>
  );
}

/// The customer's own page, light or dark. The video fades from one to the other.
export function PortalShot({ dark, ratio = 0.625 }: { dark?: boolean; ratio?: number }) {
  const line = dark ? "border-[#2a2d35]" : "border-[#e9ebf0]";
  const soft = dark ? "text-[#9197a5]" : "text-[#7b808c]";
  return (
    <Shot ratio={ratio} className={dark ? "bg-[#131519] text-[#f2f3f5]" : "bg-[#f7f8fa]"}>
      <div className={cn("flex h-18 items-center border-b px-12 text-[21px] font-semibold tracking-tight", line, dark ? "bg-[#191c21]" : "bg-white")}>
        <Flag className="mr-2.5 size-5" />
        Northwind Studio
        <span className={cn("ml-auto text-[17px] font-normal", soft)}>ana@atlascoffee.com</span>
      </div>
      <div className="px-12 pt-9">
        <p className="text-[34px] font-semibold tracking-tight">Your invoices</p>
        <div className={cn("mt-6 flex items-center rounded-2xl border px-7 py-6", line, dark ? "bg-[#1d2026]" : "bg-white")}>
          <span>
            <span className={cn("block text-[17px]", soft)}>Due 4 January</span>
            <span className="mt-1 block text-[40px] leading-none font-semibold tracking-tight tabular-nums">$320.50</span>
          </span>
          <span className="ml-auto rounded-xl bg-[#3f5bf5] px-7 py-3 text-[19px] font-medium text-white">Pay now</span>
        </div>
        <div className={cn("mt-5 rounded-2xl border px-7", line, dark ? "bg-[#1d2026]" : "bg-white")}>
          {[
            ["INV-0988", "24 November", "$320.50"],
            ["INV-0931", "24 October", "$320.50"],
            ["INV-0876", "24 September", "$298.00"],
          ].map(([n, when, total], i) => (
            <div key={n} className={cn("flex h-17 items-center text-[19px]", i && "border-t", line)}>
              <span className="w-36 tabular-nums">{n}</span>
              <span className={soft}>{when}</span>
              <span className="ml-auto tabular-nums">{total}</span>
              <span className={cn("ml-7 w-12 text-right", dark ? "text-[#58c98a]" : "text-[#1f9d57]")}>Paid</span>
            </div>
          ))}
        </div>
      </div>
    </Shot>
  );
}
