import { Cloud, CloudLightning, Cloudy, Laptop, type LucideProps } from "lucide-react";

import type { PlanId } from "@/lib/plans";

// Set B, "Cloud", from Paper's plan icons: a laptop for your own machines, then
// more weather as the plan grows.
const ICONS = { free: Laptop, starter: Cloud, pro: CloudLightning, max: Cloudy };

/// A plan's mark. 24px with a 2px stroke unless told otherwise.
export function PlanIcon({ plan, ...props }: { plan: PlanId } & LucideProps) {
  const Icon = ICONS[plan];
  return <Icon aria-hidden size={24} strokeWidth={2} {...props} />;
}
