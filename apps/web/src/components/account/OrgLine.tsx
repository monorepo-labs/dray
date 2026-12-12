import { OrgMark } from "@/components/site/Avatar";
import { PlanIcon } from "@/components/site/PlanIcon";
import { planById, type PlanId } from "@/lib/plans";

/// One org as a switcher draws it: its mark, its address and its plan.
export function OrgLine({ org }: { org: { id: string; slug: string; plan: PlanId } }) {
  const plan = planById(org.plan);
  return (
    <>
      <OrgMark org={org} />
      <span className="flex min-w-0 flex-1 flex-col text-left">
        <span className="truncate text-sm leading-5 font-medium text-site-text">{org.slug}</span>
        {plan && (
          <span className="flex items-center gap-1 text-[13px] leading-4 text-site-muted">
            <PlanIcon plan={plan.id} size={12} />
            {plan.name}
          </span>
        )}
      </span>
    </>
  );
}
