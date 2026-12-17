import type { Metadata } from "next";
import { notFound } from "next/navigation";
import type { ReactNode } from "react";

import { Closing } from "@/components/home/Closing";
import { SiteNav } from "@/components/home/SiteNav";
import { DifferenceArt } from "@/components/vs/Art";
import { Faq } from "@/components/vs/Faq";
import { VsHeadline } from "@/components/vs/Marks";
import { Table } from "@/components/vs/Table";
import { faqSchema } from "@/lib/faq";
import { breadcrumbSchema, COMPETITORS, competitor, DRAY, type Pricing } from "@/lib/vs";

export const dynamicParams = false;

export function generateStaticParams() {
  return COMPETITORS.map((c) => ({ slug: c.slug }));
}

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  const other = competitor((await params).slug);
  if (!other) return {};
  // The year is the build's, so a deploy in January rolls it over.
  const title = `Dray vs ${other.name} - Full Comparison Table ${new Date().getFullYear()}`;
  const description = other.tagline;
  return {
    title,
    description,
    alternates: { canonical: `/vs/${other.slug}` },
    openGraph: { title, description, type: "website", siteName: "Dray", url: `/vs/${other.slug}` },
    twitter: { card: "summary_large_image", title, description },
  };
}

// Paper's compare page. Titles sit at the column's edge, not inset like the homepage's.
const H2_TYPE = "font-inter text-[26px] leading-8 font-light tracking-[-0.03em] text-balance sm:text-4xl sm:leading-10";
const H2 = `${H2_TYPE} text-white light:text-[#0A0A0A]`;
const CARD = "bg-[#FFFFFF1A] light:bg-[#EFEFF1]";
const INK = "text-white light:text-[#0A0A0A]";
const SOFT = "text-white/60 light:text-black/60";
const LINE = "text-[15px] leading-[22px]";

/// One "Dray vs X" page, every word from `src/lib/vs/<slug>.json`: the table
/// first, then where Dray differs, when X suits better, pricing and questions.
export default async function VsPage({ params }: { params: Promise<{ slug: string }> }) {
  const other = competitor((await params).slug);
  if (!other) notFound();

  return (
    <div data-home className="min-h-screen overflow-x-clip bg-black font-inter text-white antialiased light:bg-white light:text-[#0A0A0A]">
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: faqSchema(other.faq) }} />
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: breadcrumbSchema(other) }} />
      <Band className="max-sm:px-0">
        <div className="max-sm:px-5">
          <SiteNav bare />
        </div>
      </Band>
      <main>
        <Band className="pb-24 lg:pb-[140px]">
          <h1 className="pt-10 font-inter text-[28px] leading-[32px] font-normal tracking-[-0.03em] text-balance sm:pt-[72px] sm:text-[36px] sm:leading-[40px]">
            <VsHeadline slug={other.slug} name={other.name} brand={other.brand} />
          </h1>
          <p className={`pt-3 pb-6 text-base leading-[22px] tracking-[-0.01em] sm:pb-8 sm:text-[17px] sm:leading-6 ${SOFT}`}>
            <span className="sm:hidden">{other.blurb}</span>
            <span className="max-sm:hidden">{other.tagline}</span>
          </p>
          <Table other={other} />
        </Band>

        {other.differences.length > 0 && (
        <Band className="pb-24 lg:pb-30">
          <h2 className={H2}>Where Dray is different.</h2>
          <div className="mt-6 flex flex-col gap-[2px] sm:mt-8 lg:flex-row">
            {other.differences.map((d) => (
              <div key={d.title} className={`flex flex-col lg:grow lg:basis-0 ${CARD}`}>
                {/* Machines stand on the card's floor; chat slices sit in its middle. */}
                <div
                  aria-hidden
                  className={`flex h-46 justify-center overflow-clip px-4 lg:h-50 lg:px-6 ${d.art === "devices" || d.art === "machines" ? "items-end" : "items-center"}`}
                >
                  <DifferenceArt art={d.art} />
                </div>
                <p className={`px-4 pt-5 pb-6 text-[17px] leading-6 tracking-[-0.01em] text-pretty lg:px-6 ${INK}`}>{d.title}</p>
              </div>
            ))}
          </div>
        </Band>
        )}

        {other.strengths.length > 0 && (
        <Band className="pb-24 lg:pb-40">
          <Split title={`When ${other.name} might suit you better.`} line="An honest take. Pick the tool that fits how you work.">
            <ol className="flex min-w-0 flex-col gap-[2px] lg:w-[576px] lg:shrink-0">
              {other.strengths.map((s, i) => (
                <li key={s.title} className={`flex flex-col gap-2 px-4 pt-5 pb-6 lg:flex-row lg:gap-5 lg:p-6 ${CARD}`}>
                  <span className="w-6 shrink-0 text-[13px] leading-[18px] text-white/50 lg:leading-[26px] light:text-black/50">{String(i + 1).padStart(2, "0")}</span>
                  <span className="flex flex-col gap-2">
                    <span className={`text-xl leading-[26px] tracking-[-0.02em] ${INK}`}>{s.title}</span>
                    <span className={`${LINE} text-pretty ${SOFT}`}>{s.line}</span>
                  </span>
                </li>
              ))}
            </ol>
          </Split>
        </Band>
        )}

        <Band className="pb-24 lg:pb-40">
          <h2 className={`${H2_TYPE} text-[#7C7C7C] light:text-[#8A8A8A]`}>
            <span className={INK}>Pricing.</span> {other.pricing.title}
          </h2>
          <div className="mt-6 flex flex-col gap-[2px] sm:mt-12 sm:flex-row">
            <PriceCard name="Dray" pricing={DRAY.pricing} lead />
            <PriceCard name={other.name} pricing={other.pricing} />
          </div>
        </Band>

        <Band className="pb-24 lg:pb-30">
          <Split title="FAQs">
            <Faq items={other.faq} page={`vs/${other.slug}`} />
          </Split>
        </Band>
      </main>
      <Closing plain />
    </div>
  );
}

/// The page's 960 column with the site's gutters.
function Band({ className = "", children }: { className?: string; children: ReactNode }) {
  return (
    <section className={`px-5 sm:px-8 ${className}`}>
      <div className="mx-auto w-full max-w-[960px]">{children}</div>
    </section>
  );
}

/// A title on the left, the cards on the right, stacked on narrower screens.
function Split({ title, line, children }: { title: string; line?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-6 lg:flex-row lg:justify-between">
      <div className="flex flex-col gap-3 lg:w-[340px] lg:shrink-0 lg:gap-4">
        <h2 className={H2}>{title}</h2>
        {line && <p className={`${LINE} ${SOFT}`}>{line}</p>}
      </div>
      {children}
    </div>
  );
}

/// One side's price. On a phone the figure moves up beside the name and the
/// two facts run as one line.
function PriceCard({ name, pricing, lead = false }: { name: string; pricing: Pricing; lead?: boolean }) {
  return (
    <div className={`flex flex-col gap-3 px-4 pt-5 pb-6 sm:w-1/2 sm:gap-0 sm:px-6 sm:pt-6 sm:pb-7 ${CARD}`}>
      <div className="flex items-end justify-between sm:flex-col sm:items-start sm:gap-14">
        <p className={`text-[13px] leading-[18px] font-medium ${lead ? INK : SOFT}`}>{name}</p>
        <p className={`text-[56px] leading-14 font-light tracking-[-0.04em] sm:text-[80px] sm:leading-20 ${lead ? INK : "text-[#A1A1A1] light:text-[#71717A]"}`}>
          {pricing.amount}
        </p>
      </div>
      <p className={`${LINE} sm:pt-3 sm:pb-6 ${INK}`}>{pricing.line}</p>
      <p className={`text-sm leading-5 sm:hidden ${SOFT}`}>{pricing.notes.map((n) => `${n}.`).join(" ")}</p>
      <ul className="flex flex-col gap-2 border-t border-white/10 pt-6 max-sm:hidden light:border-black/10">
        {pricing.notes.map((n) => (
          <li key={n} className={`${LINE} ${SOFT}`}>
            {n}
          </li>
        ))}
      </ul>
    </div>
  );
}
