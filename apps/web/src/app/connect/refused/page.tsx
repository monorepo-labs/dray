import type { Metadata } from "next";
import { notFound } from "next/navigation";

import { Said } from "@/components/account/ConnectParts";
import { ConnectShell } from "@/components/account/ConnectShell";
import { MCP_ORIGIN } from "@/lib/mcp-oauth";

export const metadata: Metadata = MCP_ORIGIN ? { title: "Connect an assistant - Dray" } : {};

/// Where an assistant lands whose request Dray can't even ask about, such as
/// one that registered before and was forgotten since.
export default function RefusedPage() {
  if (!MCP_ORIGIN) notFound();
  return (
    <ConnectShell>
      <Said title="Dray can't connect this assistant">Remove the connector and add it again.</Said>
    </ConnectShell>
  );
}
