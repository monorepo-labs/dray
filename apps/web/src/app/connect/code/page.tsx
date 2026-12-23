import type { Metadata } from "next";
import { headers } from "next/headers";
import { notFound } from "next/navigation";

import { AssistantApprove } from "@/components/account/AssistantApprove";
import { EnterCode, NoServers } from "@/components/account/ConnectParts";
import { ConnectShell } from "@/components/account/ConnectShell";
import { openCode, offeredServers } from "@/lib/assistants";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";
import { requireSession } from "@/lib/session";

export const metadata: Metadata = MCP_ORIGIN ? { title: "Connect an assistant - Dray" } : {};

/// Where the link an agent shows its user lands, or where its code is typed. The code is in the link and
/// shown again here, to be matched against the agent's own: that is the only
/// defence a sign-in by link has against one sent by somebody else.
export default async function CodePage({ searchParams }: { searchParams: Promise<{ user_code?: string }> }) {
  if (!MCP_ORIGIN) notFound();
  const { user_code: typed = "" } = await searchParams;
  const session = await requireSession(`/connect/code?user_code=${encodeURIComponent(typed)}`);
  const offered = await offeredServers(session.user.id);
  const none = typed !== "" && offered.servers.length === 0;
  const asked = typed && !none ? await openCode(typed, await headers()) : null;
  return (
    <ConnectShell>
      {none ? (
        <NoServers email={session.user.email} />
      ) : asked ? (
        <AssistantApprove
          client={asked.client}
          email={session.user.email}
          {...offered}
          offersFull
          code={asked.code}
        />
      ) : (
        <EnterCode expired={typed !== ""} />
      )}
    </ConnectShell>
  );
}
