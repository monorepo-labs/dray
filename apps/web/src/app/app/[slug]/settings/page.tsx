import type { Metadata } from "next";

import { OrgSettings } from "@/components/account/OrgSettings";
import { PageHeader } from "@/components/account/PageHeader";
import { listOrgs, loadOrg } from "@/lib/session";

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  return { title: `Settings - ${(await params).slug} - Dray` };
}

/// Rename the org or move its address, leave it, or delete it.
export default async function SettingsPage({ params }: { params: Promise<{ slug: string }> }) {
  const { org, isOwner, canManage } = await loadOrg((await params).slug);
  const orgs = await listOrgs();

  return (
    <>
      <PageHeader title="Settings" />
      <OrgSettings
        org={{ id: org.id, name: org.name, slug: org.slug }}
        isOwner={isOwner}
        canManage={canManage}
        onlyOrg={orgs.length <= 1}
      />
    </>
  );
}
