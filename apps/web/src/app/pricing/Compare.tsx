import Link from "next/link";

import { Tick } from "@/components/site/CheckList";
import { BODY_LARGE, CARD_TITLE, PRIMARY, SECONDARY, SMALL, SURFACE } from "@/components/site/ui";
import {
  CREDIT_AMOUNTS,
  DEFAULT_MACHINE,
  dollars,
  FREE_ITEMS,
  machineLimit,
  type Plan,
  PLANS,
  TRIAL_TASKS,
} from "@/lib/plans";

/// A cell: `true` draws a tick, `false` a dash, a string itself.
type Cell = boolean | string;
type Row = { label: string; href?: string; cell: (plan: Plan) => Cell };

const free = (p: Plan) => p.price === 0;

/// Every row reads `lib/plans.ts`, so a changed number moves here with the cards.
const GROUPS: { title: string; rows: Row[] }[] = [
  {
    title: "Cloud",
    rows: [
      { label: "Cloud each month", cell: (p) => !free(p) && dollars(p.cloud) },
      {
        label: "Default machine hours, about",
        cell: (p) => !free(p) && Math.round(p.cloud / DEFAULT_MACHINE.perHour).toLocaleString("en-US"),
      },
      {
        label: "Max concurrent cloud tasks",
        cell: (p) => (free(p) ? `${TRIAL_TASKS} on the trial` : String(p.tasksAwake)),
      },
      { label: "Largest machine", cell: (p) => !free(p) && machineLimit(p) },
      { label: "Machine rates", href: "#rates", cell: () => "Same rates" },
      { label: "Credit top-ups", cell: () => `From ${dollars(Math.min(...CREDIT_AMOUNTS))}` },
    ],
  },
  {
    title: "Dray",
    rows: [...FREE_ITEMS, "Bots and routines", "iPhone and Android apps"].map((label) => ({ label, cell: () => true })),
  },
  {
    title: "Team",
    rows: [
      { label: "Members", cell: (p) => (p.unlimitedMembers ? "Unlimited" : "1") },
      { label: "Billing", cell: (p) => !free(p) && "Per org, no seats" },
    ],
  },
];

const LABEL_COL = "w-60 shrink-0 pl-6 lg:w-72";
const PLAN_COL = "flex flex-1 shrink-0 items-center justify-center px-2 text-center";

/// Every plan side by side, row by row. The plan heads stay pinned while the
/// rows scroll under them on a wide screen; a phone scrolls the table sideways.
export function Compare() {
  return (
    <div className="-mx-5 max-lg:overflow-x-auto max-lg:px-5 sm:mx-0 sm:max-lg:px-0">
      <div role="table" className="flex min-w-[640px] flex-col">
        <div role="row" className="flex items-end border-b border-site-line bg-site-page py-6 lg:sticky lg:top-0 lg:z-10">
          <span className={LABEL_COL} />
          {PLANS.map((p) => (
            <div role="columnheader" key={p.id} className={`${PLAN_COL} flex-col gap-4`}>
              <div className="flex flex-col items-center gap-0.5">
                <span className={BODY_LARGE}>{p.name}</span>
                <span className={`text-site-muted ${SMALL}`}>{free(p) ? "$0" : `${dollars(p.price)} / month`}</span>
              </div>
              {free(p) ? (
                <a href="/download" className={`${SECONDARY} w-32`}>
                  Start for free
                </a>
              ) : (
                <Link href={`/plan?plan=${p.id}`} className={`${PRIMARY} w-32`}>
                  Get {p.name}
                </Link>
              )}
            </div>
          ))}
        </div>
        {GROUPS.map((g) => (
          <div key={g.title} role="rowgroup" className="flex flex-col gap-0.5">
            <div role="row" className="flex h-18 items-end pb-4 pl-6">
              <span role="columnheader" className={CARD_TITLE}>
                {g.title}
              </span>
            </div>
            {g.rows.map((r) => (
              <div role="row" key={r.label} className={`flex h-12 items-center ${SURFACE} ${SMALL}`}>
                <span role="rowheader" className={`${LABEL_COL} text-site-soft`}>
                  {r.href ? (
                    <a href={r.href} className="underline decoration-current/30 underline-offset-4 transition hover:decoration-current">
                      {r.label}
                    </a>
                  ) : (
                    r.label
                  )}
                </span>
                {PLANS.map((p) => (
                  <span role="cell" key={p.id} className={PLAN_COL}>
                    <Value cell={r.cell(p)} />
                  </span>
                ))}
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

function Value({ cell }: { cell: Cell }) {
  if (cell === true)
    return (
      <span role="img" aria-label="Included">
        <Tick />
      </span>
    );
  if (cell === false) return <span aria-label="Not included" className="text-site-text/30">—</span>;
  return <span>{cell}</span>;
}
