import { SiteShell } from "./_shell";
import { EnterCode } from "./_parts";

export const frame = { id: "neWhU", title: "Code · Expired", width: 1440, height: 900, of: "connect-simple/code" };

export default function CodeExpired() {
  return (
    <SiteShell>
      <EnterCode expired />
    </SiteShell>
  );
}
