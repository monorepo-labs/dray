import { Assistants } from "./_assistants";
import { ServersPage } from "./_parts";

export const frame = { id: "VuWCW", title: "Settings · Assistants", width: 1100, height: 640, status: "final" };

export default function SettingsAssistants() {
  return (
    <ServersPage>
      <Assistants />
    </ServersPage>
  );
}
