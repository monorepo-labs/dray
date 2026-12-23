import { SiteShell } from "./_shell";
import { EnterCode } from "./_parts";

export const frame = { id: "YMUka", title: "Code", width: 1440, height: 900, status: "final" };

export default function Code() {
  return (
    <SiteShell>
      <EnterCode />
    </SiteShell>
  );
}
