import { ServerIcon } from "@/components/account/SignInParts";

import { SiteShell } from "./_shell";
import { Said, ServerDocs } from "./_parts";

export const frame = { id: "MAfF1", title: "Allow · No servers yet", width: 1440, height: 900, of: "connect-simple/allow" };

export default function AllowNoServers() {
  return (
    <SiteShell>
      <Said account icon={<ServerIcon />} title="You have no servers yet">
        <ServerDocs>How to add a server</ServerDocs>
      </Said>
    </SiteShell>
  );
}
