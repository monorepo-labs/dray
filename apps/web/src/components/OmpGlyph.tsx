import type { CSSProperties } from "react";

// The π's outline as a mask, so its gradient needs no SVG defs and no ids to keep unique.
const PI = `url("data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 746 696"><path d="M0 0h746v150H0zM149 150h149v364H149zM448 150h149v546H448z"/></svg>')}")`;

const STYLE: CSSProperties = {
  background: "linear-gradient(135deg, #F84FC8 0%, #9361F2 50%, #4FC8EA 100%)",
  maskImage: PI,
  WebkitMaskImage: PI,
  maskSize: "contain",
  WebkitMaskSize: "contain",
  maskRepeat: "no-repeat",
  WebkitMaskRepeat: "no-repeat",
  maskPosition: "center",
  WebkitMaskPosition: "center",
};

/// omp's mark from its brand art: a π in its pink-to-cyan gradient.
export function OmpGlyph({ className = "" }: { className?: string }) {
  return <span aria-hidden className={`inline-block shrink-0 ${className}`} style={STYLE} />;
}
