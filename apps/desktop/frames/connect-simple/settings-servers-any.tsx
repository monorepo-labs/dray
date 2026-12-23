import { Assistants } from "./_assistants";
import { ServersPage } from "./_parts";

export const frame = { id: "CZZK2", title: "Settings · An assistant on any server", width: 1100, height: 640, of: "connect-simple/settings" };

export default function SettingsServersAny() {
  return (
    <ServersPage>
      <Assistants open="Claude" />
    </ServersPage>
  );
}
