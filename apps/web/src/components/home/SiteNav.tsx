import Link from "next/link";
import { GitHubGlyph } from "@/components/GitHubGlyph";
import { Wordmark } from "@/components/Wordmark";
import { fetchStars, formatStars } from "@/lib/github";
import { REPO } from "@/lib/links";
import { SchemeToggle } from "./SchemeToggle";

const NAV_CELL =
  "h-full shrink-0 items-center justify-center gap-1.5 border-l border-white/20 font-mono text-[11px] leading-[14px] tracking-[0.06em] text-white uppercase transition-colors hover:bg-white/10 light:border-black/15 light:text-[#0A0A0A] light:hover:bg-black/5 aria-[current=page]:bg-white/10 light:aria-[current=page]:bg-black/5";

/// The site's bar of cells: wordmark left, scheme, links, stars and Download
/// right. Download opens the list of every platform rather than starting the
/// dmg. A server component so the star count arrives in the HTML. The
/// wordmark's fill masks the homepage's tiles; `bare` drops it on a page
/// with nothing behind the nav. `current` fills the cell of the page you are on.
export async function SiteNav({ bare = false, current }: { bare?: boolean; current?: "download" | "plugins" } = {}) {
  const stars = await fetchStars();

  return (
    <nav aria-label="Main" className="flex h-10 items-start justify-between">
      <Link href="/" aria-label="Dray home" className={`flex h-10 w-[120px] items-center pl-4 ${bare ? "" : "bg-black light:bg-white"}`}>
        <Wordmark className="h-[11px] w-auto text-white light:text-[#0A0A0A]" />
      </Link>
      {/* The box draws its right and bottom edges; every cell draws its own
          left, so hiding Docs and Plugins on a phone, and the stars on the
          narrowest, leaves no doubled line. */}
      <div className="flex h-10 border-r border-b border-white/20 light:border-black/15">
        <SchemeToggle className={`${NAV_CELL} flex w-10 cursor-pointer`} />
        {/* A plain anchor: /docs is another deployment behind a rewrite, so
            client-side routing has nothing to route to. */}
        <a href="/docs" className={`${NAV_CELL} hidden w-[72px] sm:flex`}>
          Docs
        </a>
        <a href="/plugins" aria-current={current === "plugins" ? "page" : undefined} className={`${NAV_CELL} hidden w-24 sm:flex`}>
          Plugins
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
        <a href="/download" aria-current={current === "download" ? "page" : undefined} className={`${NAV_CELL} flex w-[115px]`}>
          Download
        </a>
      </div>
    </nav>
  );
}
