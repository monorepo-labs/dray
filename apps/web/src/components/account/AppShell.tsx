import { orgPlans } from "@/lib/billing";

import { PAGE } from "./styles";
import { Sidebar } from "./Sidebar";

type Org = { id: string; name: string; slug: string };

/// The frame of every signed-in page: the sidebar, then the page in an 880
/// column beside it. On a phone the sidebar sits above the page instead.
export async function AppShell({
  org,
  orgs,
  user,
  children,
}: {
  org: Org;
  orgs: Org[];
  user: { name: string; email: string; image?: string | null };
  children: React.ReactNode;
}) {
  const plans = await orgPlans(orgs.map((o) => o.id));
  const pick = (o: Org) => ({ id: o.id, slug: o.slug, plan: plans[o.id] ?? "free" });

  return (
    <div data-home className={`${PAGE} md:flex`}>
      <Sidebar
        org={pick(org)}
        orgs={orgs.map(pick)}
        user={{ name: user.name, email: user.email, image: user.image ?? null }}
      />
      <main className="min-w-0 flex-1 px-5 py-8 sm:px-8 md:px-16 md:py-12">
        <div className="flex w-full max-w-[880px] flex-col gap-12">{children}</div>
      </main>
    </div>
  );
}
