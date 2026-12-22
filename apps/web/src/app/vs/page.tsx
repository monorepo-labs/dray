import type { Metadata } from "next";
import Link from "next/link";

import { Closing } from "@/components/home/Closing";
import { SiteNav } from "@/components/home/SiteNav";
import { BrandTile, DRAY_BRAND, DrayMark, LogoMark, VsName } from "@/components/vs/Marks";
import { breadcrumbSchema, COMPETITORS, hubSchema } from "@/lib/vs";

const title = "Dray compared: T3 Code, Conductor, Orca, Herdr and Capy";
const description = "How Dray stacks up against other apps for running coding agents, row by row: bots, worktrees, machines, pull requests, agents and price.";

export const metadata: Metadata = {
  title,
  description,
  alternates: { canonical: "/vs" },
  openGraph: { title, description, type: "website", siteName: "Dray", url: "/vs" },
  twitter: { card: "summary_large_image", title, description },
};

/// The compare hub: one card per "Dray vs X" page, three to a row and the
/// rest stretched to fill the last, as Paper's card grid has them.
export default function VsHub() {
  return (
    <div data-home className="min-h-screen overflow-x-clip bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: breadcrumbSchema() }} />
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: hubSchema() }} />
      <main className="px-5 pb-24 sm:px-8 lg:pb-40">
        <div className="mx-auto w-full max-w-[960px]">
          <SiteNav bare />
          <div className="flex flex-col gap-4 pt-16 lg:ml-[102px] lg:max-w-[754px] lg:pt-30">
            <p className="text-sm leading-5 tracking-[-0.01em] text-white/30 light:text-black/40">Compare</p>
            <h1 className="font-inter text-[28px] leading-[32px] font-normal tracking-[-0.03em] text-balance text-[#7C7C7C] sm:text-[36px] sm:leading-[40px] light:text-[#8A8A8A]">
              <span className="text-white light:text-[#0A0A0A]">Dray compared.</span> How it stacks up against other apps for running coding agents.
            </h1>
          </div>

          <ul className="mt-12 flex flex-wrap gap-[2px] lg:mt-16">
            {COMPETITORS.map((c) => (
              <li key={c.slug} className="grow basis-[300px]">
                <Link
                  href={`/vs/${c.slug}`}
                  className="group flex h-60 flex-col justify-between bg-[#FFFFFF1A] p-6 transition-colors hover:bg-[#FFFFFF24] light:bg-[#EFEFF1] light:hover:bg-[#E7E7E9]"
                >
                  <span aria-hidden className="flex items-center gap-2.5">
                    <BrandTile brand={DRAY_BRAND} className="flex size-9">
                      <DrayMark className="h-[15px] w-3" />
                    </BrandTile>
                    <span className="text-[13px] leading-[18px] text-white/50 light:text-black/50">vs</span>
                    <BrandTile brand={c.brand} className="flex size-9">
                      <LogoMark slug={c.slug} className="size-5" />
                    </BrandTile>
                  </span>
                  <span className="flex flex-col gap-2">
                    <span className="flex items-center justify-between gap-4 text-xl leading-[26px] tracking-[-0.02em] text-white light:text-[#0A0A0A]">
                      <VsName slug={c.slug} name={c.name} />
                      <svg viewBox="0 0 14 14" aria-hidden className="size-3.5 shrink-0 transition-transform group-hover:translate-x-0.5">
                        <path d="M2 7h10M8 3l4 4-4 4" fill="none" strokeWidth="1.3" strokeLinecap="round" strokeLinejoin="round" className="stroke-white/60 light:stroke-black/50" />
                      </svg>
                    </span>
                    <span className="min-h-11 text-[15px] leading-[22px] text-white/60 light:text-black/60">{c.blurb}</span>
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        </div>
      </main>
      <Closing plain />
    </div>
  );
}
