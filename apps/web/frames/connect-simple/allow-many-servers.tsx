import { SiteShell } from "./_shell";
import { Allow } from "./_parts";

export const frame = { id: "fu2wN", title: "Allow · Many servers", width: 1440, of: "connect-simple/allow" };

const NAMES = ["Maya's MacBook Pro", "build-box", "Office Mac mini", "ci-runner-1", "ci-runner-2", "gpu-box", "staging"];

export default function AllowManyServers() {
  return (
    <SiteShell>
      <Allow only servers={NAMES} />
    </SiteShell>
  );
}
