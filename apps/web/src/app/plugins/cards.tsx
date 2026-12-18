"use client";

import { useState } from "react";

import { installs, kindLabel, sourceUrl, type PluginListing } from "@/lib/plugins";

import { LINK } from "../download/styles";

/// The download page's filled button: white in dark, black in light.
const BUTTON =
  "flex h-10 w-full shrink-0 cursor-pointer items-center justify-center gap-2 rounded-[6px] bg-white px-3.5 text-[14px] whitespace-nowrap leading-5 font-medium text-[#0B0B0F] shadow-[inset_0_-1px_0_#4D4C4C,0_1px_2px_#00000040,0_10px_28px_-10px_#00000099] transition-opacity hover:opacity-90 light:bg-[#0A0A0A] light:text-white light:shadow-[inset_0_-1px_0_#000,0_1px_2px_#00000040]";

/// One plugin, laid out as a download card: its mark on the stripes, name,
/// kind, one line, who made it, and its command to copy.
export function PluginCard({ plugin: p }: { plugin: PluginListing }) {
  const command = `dray plugin add ${p.name}`;
  const [copied, setCopied] = useState(false);
  return (
    <section id={p.name} className="flex scroll-mt-6 flex-col bg-white/10 light:bg-white">
      <div className="flex h-[180px] shrink-0 items-center justify-center bg-[repeating-linear-gradient(90deg,#FFFFFF0F_0_2px,transparent_2px_6px)] light:bg-[repeating-linear-gradient(90deg,#0000000A_0_2px,transparent_2px_6px)]">
        {p.icon ? (
          // Remote and unsized, so next/image would want config for nothing.
          // eslint-disable-next-line @next/next/no-img-element
          <img src={p.icon} alt="" className="size-12 object-contain" />
        ) : (
          <span aria-hidden className="flex size-12 items-center justify-center rounded-[12px] bg-white text-[24px] font-medium text-[#0B0B0F] light:bg-[#0A0A0A] light:text-white">
            {p.title.slice(0, 1).toUpperCase()}
          </span>
        )}
      </div>
      <div className="flex flex-1 flex-col justify-between gap-6 p-6">
        <div className="flex flex-col gap-1">
          <h2 className="flex items-center gap-2.5 text-[20px] leading-[26px] tracking-[-0.02em] text-white light:text-[#0A0A0A]">
            {p.title}
            <span className="inline-flex h-5 items-center rounded-[4px] bg-white/10 px-1.5 text-[12px] leading-none text-[#A1A1A1] light:bg-black/[0.06] light:text-[#6B6B6B]">
              {kindLabel(p.kind)}
            </span>
          </h2>
          <p className="text-[15px] leading-[22px] text-[#8A8A8A] light:text-[#6B6B6B]">{p.description}</p>
          <p className="mt-2 flex flex-wrap items-center gap-x-1.5 text-[13px] leading-5 text-[#8A8A8A] light:text-[#6B6B6B]">
            <a href={`https://github.com/${p.author}`} className={`inline-flex items-center gap-1.5 ${LINK}`}>
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img src={`https://github.com/${p.author}.png?size=40`} alt="" width={16} height={16} className="size-4 rounded-full" />
              {p.author}
            </a>
            <span aria-hidden>·</span>
            <a href={sourceUrl(p)} className={LINK}>
              Source
            </a>
            {p.version && (
              <>
                <span aria-hidden>·</span>
                {p.version}
              </>
            )}
            {installs(p.installs) && (
              <>
                <span aria-hidden>·</span>
                <span className="inline-flex items-center gap-1" aria-label={`${p.installs} ${p.installs === 1 ? "install" : "installs"}`}>
                  <svg viewBox="0 0 16 16" aria-hidden className="size-3.5" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round">
                    <path d="M8 2.5v8M4.5 7 8 10.5 11.5 7M3 13.5h10" />
                  </svg>
                  {installs(p.installs)}
                </span>
              </>
            )}
          </p>
        </div>
        <button
          type="button"
          aria-label={`Copy ${command}`}
          onClick={() =>
            void navigator.clipboard.writeText(command).then(() => {
              setCopied(true);
              setTimeout(() => setCopied(false), 1500);
            })
          }
          className={BUTTON}
        >
          <svg viewBox="0 0 16 16" aria-hidden className="size-3.5 shrink-0" fill="none" stroke="currentColor" strokeWidth="1.4">
            {copied ? <path d="m3.5 8.5 3 3 6-7" /> : <path d="M5 5h8v8H5zM3 10.5V3h7.5" />}
          </svg>
          <span aria-live="polite" className="truncate">{copied ? "Copied" : command}</span>
        </button>
      </div>
    </section>
  );
}
