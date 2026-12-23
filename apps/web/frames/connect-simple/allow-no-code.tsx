import { SiteShell } from "./_shell";
import { Allow } from "./_parts";

export const frame = { id: "8iF5s", title: "Allow · From Claude, ChatGPT or Grok (no code)", width: 1440, of: "connect-simple/allow" };

export default function AllowNoCode() {
  return (
    <SiteShell>
      <Allow client="Claude" back="claude.ai" />
    </SiteShell>
  );
}
