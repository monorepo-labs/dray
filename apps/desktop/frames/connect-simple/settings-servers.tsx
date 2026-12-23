import { Assistants } from "./_assistants";
import { ServersPage } from "./_parts";

export const frame = { id: "K9RgT", title: "Settings · One assistant's servers", width: 1100, height: 640, of: "connect-simple/settings" };

export default function SettingsServers() {
  return (
    <ServersPage>
      <Assistants open="Claude Code" />
    </ServersPage>
  );
}
