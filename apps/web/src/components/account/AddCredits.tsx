"use client";

import { Plus } from "lucide-react";
import { useState, useTransition } from "react";

import { addCredits } from "@/app/app/[slug]/cloud/actions";
import { Dropdown } from "@/components/site/Dropdown";
import { ERROR, LABEL, PRIMARY, SECONDARY, SMALL } from "@/components/site/ui";
import { CREDIT_AMOUNTS, dollars } from "@/lib/plans";

/// Add on the Credits card: an amount from a row of tiles, then Continue to
/// checkout.
export function AddCredits({ slug }: { slug: string }) {
  const [amount, setAmount] = useState(CREDIT_AMOUNTS[1]);
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();

  return (
    <Dropdown
      label="Add credits"
      align="right"
      keepOpen
      className={SECONDARY}
      panelClassName="w-80 max-w-[calc(100vw-40px)] gap-3! p-4!"
      trigger={
        <>
          <Plus aria-hidden size={16} />
          Add
        </>
      }
    >
      <form
        className="flex flex-col gap-3"
        action={() => start(async () => setError((await addCredits(slug, amount)) || null))}
      >
        <fieldset className="flex flex-col gap-2">
          <legend className={`mb-2 ${LABEL}`}>Amount</legend>
          <div className="grid grid-cols-4 gap-0.5">
            {CREDIT_AMOUNTS.map((n) => (
              <label
                key={n}
                className={`flex h-12 cursor-pointer items-center justify-center transition-colors has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-site-text ${SMALL} ${
                  n === amount ? "bg-site-blue text-white" : "bg-site-surface hover:bg-site-raised"
                }`}
              >
                <input type="radio" name="amount" value={n} checked={n === amount} onChange={() => setAmount(n)} className="sr-only" />
                {dollars(n)}
              </label>
            ))}
          </div>
        </fieldset>
        {error && <p className={ERROR}>{error}</p>}
        <button type="submit" disabled={pending} className={`${PRIMARY} w-full`}>
          Continue with {dollars(amount)}
        </button>
      </form>
    </Dropdown>
  );
}
