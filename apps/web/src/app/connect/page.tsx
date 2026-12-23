import type { Metadata } from "next";
import { headers } from "next/headers";
import { notFound, redirect } from "next/navigation";

import { AssistantApprove } from "@/components/account/AssistantApprove";
import { ConnectExpired } from "@/components/account/ConnectParts";
import { ConnectShell } from "@/components/account/ConnectShell";
import { clientNamed, offeredServers } from "@/lib/assistants";
import { auth } from "@/lib/auth";
import { FULL, MCP_ORIGIN } from "@/lib/mcp-oauth";

export const metadata: Metadata = MCP_ORIGIN ? { title: "Connect an assistant - Dray", referrer: "no-referrer" } : {};

/// Where an assistant's sign-in asks its reader to allow it. The address is
/// the request itself, signed by the plugin, which checks it on the answer.
export default async function ConnectPage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  if (!MCP_ORIGIN) notFound();
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries(await searchParams))
    for (const v of [value ?? []].flat()) query.append(key, v);
  const session = await auth.api.getSession({ headers: await headers() });
  if (!session) redirect(`/connect/login?${query}`);

  const client = await clientNamed(query.get("client_id") ?? "");
  const back = URL.parse(query.get("redirect_uri") ?? "");
  if (!client || !back || !query.get("sig")) return <ConnectShell><ConnectExpired /></ConnectShell>;
  return (
    <ConnectShell>
      <AssistantApprove
        client={client.name}
        email={session.user.email}
        {...(await offeredServers(session.user.id, query.get("client_id")))}
        offersFull={(query.get("scope") ?? "").split(" ").includes(FULL)}
        query={query.toString()}
        returnsTo={returnsTo(back)}
      />
    </ConnectShell>
  );
}

/// A loopback address is an app on the reader's own machine, and its port
/// means nothing to them.
function returnsTo(back: URL): string {
  if (/^(localhost|127(\.\d+){3}|\[::1\])$/.test(back.hostname)) return "This computer";
  return back.protocol.startsWith("http") ? back.host : `${back.protocol}//${back.host}`;
}
