import type { Metadata } from "next";

import { Said } from "@/components/account/ConnectParts";
import { ConnectShell } from "@/components/account/ConnectShell";

export const metadata: Metadata = { title: "Connect an assistant - Dray" };

/// Where an assistant lands whose request Dray can't even ask about, such as
/// one that registered before and was forgotten since.
export default function RefusedPage() {
  return (
    <ConnectShell>
      <Said title="Dray can't connect this assistant">Remove the connector and add it again.</Said>
    </ConnectShell>
  );
}
