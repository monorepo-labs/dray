import type { ReactNode } from "react";

/// The table's four marks, from Paper's compare page: a filled check, a
/// half-filled circle, a struck circle and a dashed one for a cell nobody
/// could verify.
export type Verdict = "yes" | "partial" | "no" | "unknown";

export const VERDICT_TEXT: Record<Verdict, string> = { yes: "Yes", partial: "Partly", no: "No", unknown: "Not documented" };

const INK = "fill-white light:fill-[#0A0A0A]";
const LINE = "stroke-white light:stroke-[#0A0A0A]";
const FAINT = "stroke-white/30 light:stroke-black/25";

export function VerdictMark({ verdict, className }: { verdict: Verdict; className: string }) {
  return (
    <svg viewBox="0 0 18 18" aria-hidden className={`shrink-0 ${className}`}>
      {verdict === "yes" && (
        <>
          <circle cx="9" cy="9" r="9" fill="#238636" />
          <path d="M5.5 9.2l2.3 2.3 4.7-4.9" fill="none" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" stroke="#FFFFFF" />
        </>
      )}
      {verdict === "partial" && (
        <>
          <circle cx="9" cy="9" r="8.25" fill="none" strokeWidth="1.5" className={LINE} />
          <path d="M9 3.5a5.5 5.5 0 0 0 0 11z" className={INK} />
        </>
      )}
      {verdict === "no" && (
        <>
          <circle cx="9" cy="9" r="8.25" fill="none" strokeWidth="1.5" className={FAINT} />
          <path d="M6 9h6" strokeWidth="1.5" strokeLinecap="round" className="stroke-white/45 light:stroke-black/40" />
        </>
      )}
      {verdict === "unknown" && <circle cx="9" cy="9" r="8.25" fill="none" strokeWidth="1.5" strokeDasharray="2.5 2.5" className={FAINT} />}
    </svg>
  );
}

/// Another product's own mark, from its site or repo, kept in
/// `public/vs/logos/<slug>.svg` as white on transparent. It is drawn as a
/// luminance mask over the text colour, so every mark reads as one ink in
/// either scheme and Capy keeps its eyes, which are black cut-outs.
export function LogoMark({ slug, className }: { slug: string; className?: string }) {
  const mask = `url(/vs/logos/${slug}.svg) center / contain no-repeat`;
  return (
    <span
      aria-hidden
      className={`inline-block shrink-0 bg-current ${className}`}
      style={{ mask, WebkitMask: mask, maskMode: "luminance" }}
    />
  );
}

/// "Dray vs X" with each product's mark before its name, sized to the
/// surrounding type so one component serves the headline and the hub cards.
export function VsName({ slug, name }: { slug: string; name: string }) {
  return (
    <span>
      <DrayMark className="mr-[0.28em] inline-block h-[0.7em] w-auto align-[-0.02em]" />
      Dray vs <LogoMark slug={slug} className="mr-[0.25em] ml-[0.06em] size-[0.82em] align-[-0.1em]" />
      {name}
    </span>
  );
}

/// A product's tile and mark colours, read off its own app icon.
export type Brand = { tile: string; mark: string };

export const DRAY_BRAND: Brand = { tile: "#1612F8", mark: "#FFFFFF" };

/// A logo square in its product's colours. The inset hairline keeps a black
/// tile visible on the black page and a white one on the light scheme's cards.
export function BrandTile({ brand, className, children }: { brand: Brand; className: string; children: ReactNode }) {
  return (
    <span
      aria-hidden
      className={`items-center justify-center shadow-[inset_0_0_0_1px_#FFFFFF1F] light:shadow-[inset_0_0_0_1px_#0000001A] ${className}`}
      style={{ backgroundColor: brand.tile, color: brand.mark }}
    >
      {children}
    </span>
  );
}

// The hub card's logo square, sized to the page headline.
const TILE =
  "mr-2 inline-flex size-7 align-middle sm:mr-3 sm:size-9 [&:not(:first-child)]:ml-2 sm:[&:not(:first-child)]:ml-3";

/// The page headline: "Dray vs X" with each product's mark in a tile before its name.
export function VsHeadline({ slug, name, brand }: { slug: string; name: string; brand: Brand }) {
  return (
    <>
      <BrandTile brand={DRAY_BRAND} className={TILE}>
        <DrayMark className="h-3 w-auto sm:h-[15px]" />
      </BrandTile>
      Dray vs
      <BrandTile brand={brand} className={TILE}>
        <LogoMark slug={slug} className="size-4 sm:size-5" />
      </BrandTile>
      {name}
    </>
  );
}

/// Dray's mark: the wordmark's D, alone.
export function DrayMark({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 76 96" aria-hidden className={`shrink-0 ${className}`}>
      <path
        d="M48.279 0C49.999 0 51.393 1.405 51.393 3.137V8.784C51.393 17.448 58.366 24.471 66.967 24.471H72.885C74.606 24.471 76 25.875 76 27.608V68.392C76 70.125 74.606 71.529 72.885 71.529H66.967C58.366 71.529 51.393 78.552 51.393 87.216V92.863C51.393 94.595 49.999 96 48.279 96H0.156C0.07 96 0 95.93 0 95.843V64.784C0 64.698 0.07 64.627 0.156 64.627H29.279C37.88 64.627 44.852 57.605 44.852 48.941V47.059C44.852 38.395 37.88 31.373 29.279 31.373H0.156C0.07 31.373 0 31.302 0 31.216V0.157C0 0.07 0.07 0 0.156 0H48.279Z"
        fill="currentColor"
      />
    </svg>
  );
}
