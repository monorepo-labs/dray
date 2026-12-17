"use client";

import { useEffect } from "react";

import { reportRenderError } from "@/lib/clientErrors";

/// What an error boundary draws: two labels and a way on, never the error's
/// text, which can carry what a server read or what the visitor typed.
export function ErrorScreen({ boundary, error, retry }: { boundary: "route" | "global"; error: unknown; retry: () => void }) {
  useEffect(() => reportRenderError(boundary, error), [boundary, error]);
  return (
    <main
      data-home
      className="flex min-h-screen flex-col items-center justify-center gap-6 bg-black px-5 font-sans text-white antialiased light:bg-white light:text-[#0A0A0A]"
    >
      <p className="font-mono text-[11px] leading-[14px] tracking-[0.06em] text-[#FF6467] uppercase light:text-[#E5484D]">
        Something went wrong
      </p>
      <div className="flex gap-2 text-sm">
        <button
          type="button"
          onClick={retry}
          className="rounded-md bg-white px-3 py-1.5 text-black hover:bg-white/90 light:bg-[#0A0A0A] light:text-white"
        >
          Try again
        </button>
        {/* A plain anchor, not `Link`: the router may be what broke. */}
        <a href="/" className="rounded-md px-3 py-1.5 text-white/70 hover:text-white light:text-black/60 light:hover:text-black">
          Home
        </a>
      </div>
    </main>
  );
}
