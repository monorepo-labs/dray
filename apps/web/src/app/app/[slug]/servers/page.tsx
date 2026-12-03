import type { Metadata } from "next";

import { LinkServer } from "@/components/account/LinkServer";
import { PageHeader } from "@/components/account/PageHeader";
import { ServerRow } from "@/components/account/ServerRow";
import { LABEL, SURFACE } from "@/components/site/ui";
import { pool } from "@/lib/db";
import { SERVER_LINK_LIVE } from "@/lib/link";
import { loadOrg } from "@/lib/session";

export async function generateMetadata({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> {
  return { title: `Servers - ${(await params).slug} - Dray` };
}

// A server checks in at least every six hours (`org_link::keep_alive`), and
// the check-in time moves at most hourly, so seven hours is the widest gap
// a running server can leave.
const ONLINE_MS = 7 * 3_600_000;

/// The org's linked servers, renamed and unlinked here by owners and admins.
/// A lapsed link is hidden, not deleted: its row stays until that server
/// checks in and is told why (`dropLapsedServer`).
export default async function ServersPage({ params }: { params: Promise<{ slug: string }> }) {
  const { org, canManage } = await loadOrg((await params).slug);
  const { rows } = await pool.query<{
    id: string;
    name: string;
    linkedAt: Date;
    lastUsedAt: Date;
    linkedBy: string | null;
  }>(
    `select s.id, s.name, s."linkedAt", s."lastUsedAt", u.name as "linkedBy"
       from server s left join "user" u on u.id = s."linkedBy"
      where s."organizationId" = $1 and ${SERVER_LINK_LIVE}
      order by s."lastUsedAt" desc`,
    [org.id],
  );
  const now = Date.now();

  return (
    <>
      <PageHeader title="Servers">
        <LinkServer />
      </PageHeader>
      {rows.length === 0 ? (
        <div className={`flex h-18 items-center px-6 ${SURFACE} ${LABEL}`}>No servers</div>
      ) : (
        <ul className="flex flex-col gap-0.5">
          {rows.map((s) => (
            <ServerRow
              key={s.id}
              server={{
                id: s.id,
                name: s.name,
                linked: [s.linkedBy && `Linked by ${firstName(s.linkedBy)}`, day(s.linkedAt)].filter(Boolean).join(" · "),
                online: now - s.lastUsedAt.getTime() < ONLINE_MS,
                seen: seen(s.lastUsedAt, now),
              }}
              canManage={canManage}
            />
          ))}
        </ul>
      )}
    </>
  );
}

const firstName = (name: string) => name.trim().split(/\s+/)[0];

function day(at: Date): string {
  return at.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
}

/// Check-ins move at most hourly, so nothing finer than the hour is claimed.
function seen(at: Date, now: number): string {
  const hours = Math.floor((now - at.getTime()) / 3_600_000);
  if (hours < 1) return "Seen this hour";
  if (hours < 24) return `Seen ${hours} ${hours === 1 ? "hour" : "hours"} ago`;
  const days = Math.floor(hours / 24);
  return `Seen ${days} ${days === 1 ? "day" : "days"} ago`;
}
