import { SiteShell } from "./_shell";
import { Said } from "./_parts";

export const frame = { id: "Onh1M", title: "Not connected, after Cancel", width: 1440, height: 900, status: "final" };

export default function NotConnected() {
  return (
    <SiteShell>
      <Said title="Claude Code isn't connected">You can close this page.</Said>
    </SiteShell>
  );
}
