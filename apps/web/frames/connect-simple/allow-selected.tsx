import { SiteShell } from "./_shell";
import { Allow } from "./_parts";

export const frame = { id: "b6XA8", title: "Allow · Only selected servers", width: 1440, of: "connect-simple/allow" };

export default function AllowSelected() {
  return (
    <SiteShell>
      <Allow only />
    </SiteShell>
  );
}
