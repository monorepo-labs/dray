import Link from "next/link";
import { GitHubGlyph } from "@/components/GitHubGlyph";
import { Wordmark } from "@/components/Wordmark";
import { fetchStars, formatStars } from "@/lib/github";
import { REPO, SPONSOR } from "@/lib/links";
import { SchemeToggle } from "./SchemeToggle";

export const NAV_CELL =
  "h-full shrink-0 items-center justify-center gap-1.5 border-l border-white/20 font-mono text-[11px] leading-[14px] tracking-[0.06em] text-white uppercase transition-colors hover:bg-white/10 aria-[current=page]:bg-white/10 light:border-black/15 light:text-[#0A0A0A] light:hover:bg-black/5 light:aria-[current=page]:bg-black/5";

/// The site's bar of cells: wordmark left, scheme, links, stars and Download
/// right. Download opens the list of every platform rather than starting the
/// dmg. A server component so the star count arrives in the HTML. The
/// wordmark's fill masks the homepage's tiles; `bare` drops it on a page
/// with nothing behind the nav. `current` fills the cell of the page you are on.
export async function SiteNav({ bare = false, current }: { bare?: boolean; current?: "download" | "pricing" } = {}) {
  const stars = await fetchStars();
  const here = (page: typeof current) => (current === page ? ("page" as const) : undefined);

  return (
    <SiteBar bare={bare}>
      <SchemeToggle className={`${NAV_CELL} flex w-10 cursor-pointer`} />
      {/* A plain anchor: /docs is another deployment behind a rewrite, so
          client-side routing has nothing to route to. */}
      <a href="/docs" className={`${NAV_CELL} hidden w-[72px] sm:flex`}>
        Docs
      </a>
      <Link href="/pricing" aria-current={here("pricing")} className={`${NAV_CELL} hidden w-[88px] sm:flex`}>
        Pricing
      </Link>
      <a href={SPONSOR} className={`${NAV_CELL} hidden w-24 sm:flex`}>
        Support
      </a>
      <a
        href={REPO}
        target="_blank"
        rel="noopener noreferrer"
        aria-label={`Dray on GitHub, ${formatStars(stars)} stars`}
        className={`${NAV_CELL} flex w-20 max-[359px]:hidden`}
      >
        <GitHubGlyph className="size-3" />
        {formatStars(stars)}
      </a>
      <a href="/download" aria-current={here("download")} className={`${NAV_CELL} flex w-[115px]`}>
        Download
      </a>
    </SiteBar>
  );
}

/// The bar itself: the wordmark, and a box of cells on the right. The box
/// draws its right and bottom edges; every cell draws its own left, so hiding
/// one on a phone leaves no doubled line.
export function SiteBar({ bare = false, children }: { bare?: boolean; children: React.ReactNode }) {
  return (
    <nav aria-label="Main" className="flex h-10 items-start justify-between">
      <Link href="/" aria-label="Dray home" className={`flex h-10 w-[120px] items-center pl-4 ${bare ? "" : "bg-black light:bg-white"}`}>
        <Wordmark className="h-[11px] w-auto text-white light:text-[#0A0A0A]" />
      </Link>
      <div className="flex h-10 border-r border-b border-white/20 light:border-black/15">{children}</div>
    </nav>
  );
}
