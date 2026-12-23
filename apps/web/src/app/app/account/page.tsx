import type { Metadata } from "next";
import { redirect } from "next/navigation";

import { AccountForm } from "@/components/account/AccountForm";
import { AppShell } from "@/components/account/AppShell";
import { type Assistant, AssistantList } from "@/components/account/AssistantList";
import { type Device, DeviceList } from "@/components/account/DeviceList";
import { TITLE } from "@/components/account/styles";
import { assistantsOf, serversFor } from "@/lib/assistants";
import { pool } from "@/lib/db";
import { APP_TOKEN_LIVE, type AppKind } from "@/lib/link";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";
import { listOrgs, requireSession } from "@/lib/session";

export const metadata: Metadata = { title: "Account - Dray" };

const APP_NAMES: Record<AppKind, string> = { desktop: "Desktop", ios: "iOS", android: "Android", cli: "CLI" };

/// The reader's own settings, apart from any org's.
export default async function AccountPage() {
  const { user, session } = await requireSession("/app/account");
  const orgs = await listOrgs();
  const org = orgs.find((o) => o.id === session.activeOrganizationId) ?? orgs[0];
  // The bar needs an org to show; `/app` makes one for an account left with none.
  if (!org) redirect("/app");

  return (
    <AppShell org={org} orgs={orgs} user={user}>
      <h1 className={TITLE}>Account</h1>
      <AccountForm user={{ name: user.name, email: user.email, username: user.username ?? "" }} />
      {MCP_ORIGIN && <AssistantList {...(await assistants(user.id))} />}
      <DeviceList devices={await devices(user.id)} />
    </AppShell>
  );
}

async function assistants(userId: string) {
  const [signedIn, reachable] = await Promise.all([assistantsOf(userId), serversFor(userId)]);
  const now = Date.now();
  return {
    assistants: signedIn.map((a): Assistant => {
      const used = `Used ${ago(a.usedAt, now).toLowerCase()}`;
      return {
        id: a.id,
        name: a.name,
        used: a.access === "read" ? `Read only · ${used}` : used,
        // One ticked in an org the reader is out of for now isn't theirs to see.
        servers: a.servers === "any" ? "any" : a.servers.filter((id) => reachable.some((s) => s.id === id)),
      };
    }),
    servers: reachable.map(({ id, name, org }) => ({ id, name, org })),
  };
}

/// The apps signed in to the account, most recently used first. Credentials
/// past their life are refused anyway, so they are dropped here rather than
/// listed.
async function devices(userId: string): Promise<Device[]> {
  await pool.query(`delete from app_session a where a."userId" = $1 and not (${APP_TOKEN_LIVE})`, [userId]);
  const { rows } = await pool.query<{
    id: string;
    name: string;
    app: AppKind;
    createdAt: Date;
    lastUsedAt: Date | null;
    ip: string | null;
    location: string | null;
  }>(
    `select id, name, app, "createdAt", "lastUsedAt", ip, location from app_session
      where "userId" = $1 order by coalesce("lastUsedAt", "createdAt") desc`,
    [userId],
  );
  const now = Date.now();
  return rows.map((r) => ({
    id: r.id,
    name: r.name,
    app: APP_NAMES[r.app] ?? r.app,
    signedIn: day(r.createdAt),
    lastUsed: r.lastUsedAt ? ago(r.lastUsedAt, now) : "—",
    location: r.location ?? r.ip ?? "—",
  }));
}

function day(at: Date): string {
  return at.toLocaleDateString("en-US", { dateStyle: "medium", timeZone: "UTC" });
}

/// Last used is only moved once an hour, so nothing finer than that is claimed.
function ago(at: Date, now: number): string {
  const hours = Math.floor((now - at.getTime()) / 3_600_000);
  if (hours < 1) return "This hour";
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(hours / 24);
  return days < 7 ? `${days}d ago` : day(at);
}
