"use client";

import { useState, useTransition } from "react";

import { openBilling, startTrial } from "@/app/app/[slug]/cloud/actions";
import { ERROR, PRIMARY, SECONDARY } from "@/components/site/ui";

const ACTIONS = { billing: openBilling, trial: startTrial };

/// A Cloud page button that leaves for Dodo: its portal, or the trial's card
/// check. The action redirects; what comes back is why it couldn't.
export function BillingButton({
  slug,
  action,
  primary = false,
  children,
}: {
  slug: string;
  action: keyof typeof ACTIONS;
  primary?: boolean;
  children: React.ReactNode;
}) {
  const [error, setError] = useState<string | null>(null);
  const [pending, start] = useTransition();
  return (
    <div className="flex flex-col items-end gap-2">
      <button
        type="button"
        disabled={pending}
        onClick={() => start(async () => setError((await ACTIONS[action](slug)) || null))}
        className={primary ? PRIMARY : SECONDARY}
      >
        {children}
      </button>
      {error && <p className={ERROR}>{error}</p>}
    </div>
  );
}
