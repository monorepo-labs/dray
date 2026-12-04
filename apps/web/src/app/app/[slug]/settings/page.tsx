import type { Metadata } from "next";

import { OrgSettings } from "@/components/account/OrgSettings";
import { PageHeader } from "@/components/account/PageHeader";
import { pool } from "@/lib/db";
import { appConfigured, installationView } from "@/lib/cloud/github-app";
import { listOrgs, loadOrg } from "@/lib/session";

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  return { title: `Settings - ${(await params).slug} - Dray` };
}

/// Rename the org or move its address, see the GitHub owners it holds, and
/// leave or delete it.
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
        github={await githubOwners(org.id, canManage)}
      />
    </>
  );
}

/// The GitHub users and orgs this org holds (`org_github_account`, linked
/// from Dray's Settings › Cloud), each with GitHub's own page for its install
/// of the Dray app, asked of GitHub only for a reader who may manage it.
/// Either read failing costs the row, never the page and its Leave and Delete.
async function githubOwners(orgId: string, canManage: boolean) {
  const rows = await pool
    .query<{ login: string; installationId: string | null }>(
      `select o.login, i."installationId" from org_github_account o
         left join github_installation i on i."githubAccountId" = o."githubAccountId"
        where o."organizationId" = $1 order by o."createdAt"`,
      [orgId],
    )
    .then((r) => r.rows)
    .catch((e) => {
      console.error("settings github", e);
      return [];
    });
  return Promise.all(
    rows.map(async (r) => ({
      login: r.login,
      installed: r.installationId !== null,
      manageUrl:
        canManage && r.installationId !== null && appConfigured()
          ? ((await installationView(Number(r.installationId)).catch(() => null))?.url ?? null)
          : null,
    })),
  );
}
