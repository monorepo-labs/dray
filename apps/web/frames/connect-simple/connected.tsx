import { SiteShell } from "./_shell";
import { Said } from "./_parts";

export const frame = { id: "gUzjo", title: "Connected", width: 1440, height: 900, status: "final" };

export default function Connected() {
  return (
    <SiteShell>
      <Said ok title="Claude Code is connected">
        You can close this page.
      </Said>
    </SiteShell>
  );
}
