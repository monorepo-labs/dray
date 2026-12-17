"use client";

import { type ReactNode, useEffect, useRef } from "react";

/// The table's header row, pinned to the window's top while the table scrolls
/// under it. `data-stuck` is set only while pinned, which is what draws its border.
export function StickyHead({ className, children }: { className: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let frame = 0;
    const check = () => {
      frame = 0;
      el.toggleAttribute("data-stuck", el.getBoundingClientRect().top <= 0);
    };
    const queue = () => {
      if (!frame) frame = requestAnimationFrame(check);
    };
    check();
    window.addEventListener("scroll", queue, { passive: true });
    window.addEventListener("resize", queue);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("scroll", queue);
      window.removeEventListener("resize", queue);
    };
  }, []);

  return (
    <div ref={ref} role="row" className={className}>
      {children}
    </div>
  );
}
