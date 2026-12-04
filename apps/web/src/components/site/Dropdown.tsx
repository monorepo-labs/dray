"use client";

import { type ReactNode, useEffect, useRef, useState } from "react";

/// A button that opens a panel beside it. Closes on a click outside, on
/// Escape, and on a click inside unless `keepOpen`, since most items navigate
/// or act. `up` opens it above the button, for a trigger at the foot of the page.
export function Dropdown({
  label,
  trigger,
  className,
  panelClassName = "",
  up = false,
  align = "left",
  keepOpen = false,
  children,
}: {
  label: string;
  trigger: ReactNode;
  className: string;
  panelClassName?: string;
  up?: boolean;
  align?: "left" | "right";
  keepOpen?: boolean;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!root.current?.contains(e.target as Node)) setOpen(false);
    };
    const escape = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("pointerdown", away);
    document.addEventListener("keydown", escape);
    return () => {
      document.removeEventListener("pointerdown", away);
      document.removeEventListener("keydown", escape);
    };
  }, [open]);

  return (
    <div ref={root} className="relative">
      <button
        type="button"
        aria-label={label}
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
        className={`cursor-pointer ${className}`}
      >
        {trigger}
      </button>
      {open && (
        <div
          onClick={keepOpen ? undefined : () => setOpen(false)}
          className={`absolute z-20 flex flex-col gap-0.5 rounded-lg border border-site-line bg-site-menu p-1.5 shadow-[0_12px_32px_#000000CC] light:shadow-[0_12px_32px_#0000001f] ${
            up ? "bottom-full mb-1" : "top-full mt-1"
          } ${align === "right" ? "right-0" : "left-0"} ${panelClassName}`}
        >
          {children}
        </div>
      )}
    </div>
  );
}

export const MENU_ITEM =
  "flex h-10 w-full shrink-0 cursor-pointer items-center gap-2.5 rounded-md px-2.5 text-left text-sm leading-5 font-medium text-site-soft transition-colors hover:bg-site-surface disabled:cursor-not-allowed disabled:opacity-50";

export const MENU_RULE = "my-1 h-px shrink-0 bg-site-surface";
