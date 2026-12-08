import { type Cell, type Competitor, DRAY, GROUPS, longDate } from "@/lib/vs";
import { StickyHead } from "./StickyHead";
import { BrandTile, DRAY_BRAND, DrayMark, LogoMark, type Verdict, VERDICT_TEXT, VerdictMark } from "./Marks";

// Paper's compare page: a label column that grows and two 290px answer
// columns on wide screens; below `lg` each row stacks, label over the two answers.
const COL = "flex min-w-0 items-center gap-2 lg:w-[290px] lg:shrink-0 lg:gap-2.5 lg:px-6";
const SMALL = "text-[13px] leading-[18px] text-white/50 light:text-black/50";
const INK = "text-white light:text-[#0A0A0A]";
const VERDICTS = ["yes", "partial", "no"];
// The headline's logo tile, at the header's size.
const HEADER_TILE = "flex size-6 shrink-0";

/// The comparison itself: every row from parameters.md, grouped, Dray first.
export function Table({ other }: { other: Competitor }) {
  return (
    <div>
      <div role="table" aria-label={`Dray compared with ${other.name}`} className="flex flex-col gap-[2px]">
        <StickyHead className="sticky top-0 z-10 grid grid-cols-2 border-b border-transparent bg-black px-4 pt-3 pb-3 lg:flex lg:h-12 lg:pt-0 lg:items-end lg:px-0 light:bg-white data-stuck:border-white/20 light:data-stuck:border-black/15">
          <span role="columnheader" className={`${SMALL} font-medium max-lg:sr-only lg:grow lg:basis-0 lg:pl-6 lg:leading-6`}>
            Feature
          </span>
          <span role="columnheader" className={`${COL} text-[13px] leading-[18px] font-medium ${INK}`}>
            <BrandTile brand={DRAY_BRAND} className={HEADER_TILE}>
              <DrayMark className="h-3 w-auto" />
            </BrandTile>
            Dray
          </span>
          <span role="columnheader" className={`${COL} text-[13px] leading-[18px] font-medium ${INK}`}>
            <BrandTile brand={other.brand} className={HEADER_TILE}>
              <LogoMark slug={other.slug} className="size-3.5" />
            </BrandTile>
            {other.name}
          </span>
        </StickyHead>

        {GROUPS.map((group) => (
          <div key={group.title} role="rowgroup" className="flex flex-col gap-[2px]">
            <p className={`${SMALL} px-4 pt-5 pb-2 font-medium lg:px-6 lg:pt-6 lg:pb-2.5`}>{group.title}</p>
            {group.rows.map(([key, label]) => (
              <div
                key={key}
                role="row"
                className="flex flex-col gap-2 bg-[#FFFFFF1A] px-4 py-3 lg:min-h-13 lg:flex-row lg:items-center lg:gap-0 lg:p-0 light:bg-[#EFEFF1]"
              >
                <span role="rowheader" className={`text-[15px] leading-[22px] lg:grow lg:basis-0 lg:px-6 lg:py-3.5 lg:text-base lg:leading-6 ${INK}`}>
                  {label}
                </span>
                <div className="grid grid-cols-2 lg:contents">
                  <Answer cell={DRAY.rows[key]} />
                  <Answer cell={other.rows[key]} />
                </div>
              </div>
            ))}
          </div>
        ))}
      </div>

      <div className="flex flex-col gap-2.5 px-4 pt-4 lg:flex-row lg:items-center lg:gap-6 lg:px-6 lg:pt-5">
        <ul aria-label="Key" className="flex flex-wrap gap-x-6 gap-y-2">
          {(["yes", "partial", "no", "unknown"] as Verdict[]).map((v) => (
            <li key={v} className={`flex items-center gap-2 ${SMALL}`}>
              <VerdictMark verdict={v} className="size-3.5" />
              {VERDICT_TEXT[v]}
            </li>
          ))}
        </ul>
        <p className={`${SMALL} lg:ml-auto`}>Checked against public docs on {longDate(other.checked_on)}</p>
      </div>
    </div>
  );
}

/// One product's answer: a mark with its few words, or the text itself.
function Answer({ cell }: { cell: Cell | undefined }) {
  const value = cell?.value ?? null;
  if (value !== null && !VERDICTS.includes(value)) {
    return (
      <span role="cell" className={`${COL} pr-2 text-[14px] leading-5 lg:py-3.5 lg:text-[15px] ${INK}`}>
        {value}
      </span>
    );
  }
  const verdict: Verdict = value === null ? "unknown" : (value as Verdict);
  const words = value === null ? VERDICT_TEXT.unknown : cell?.label;
  return (
    <span role="cell" className={`${COL} lg:py-3.5`}>
      <VerdictMark verdict={verdict} className="size-4 lg:size-[18px]" />
      {verdict !== "unknown" && (
        <span className="sr-only">
          {VERDICT_TEXT[verdict]}
          {words ? ":" : ""}
        </span>
      )}
      {words && (
        <span
          className={`text-[14px] leading-5 lg:text-[15px] ${verdict === "unknown" ? "text-white/45 light:text-black/45" : "text-white/60 light:text-black/60"}`}
        >
          {words}
        </span>
      )}
    </span>
  );
}
