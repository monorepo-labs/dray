import { SiteShell } from "./_shell";
import { Said } from "./_parts";

export const frame = { id: "78ket", title: "Refused", width: 1440, height: 900, status: "final" };

export default function Refused() {
  return (
    <SiteShell>
      <Said title="Dray can't connect this assistant">Remove the connector and add it again.</Said>
    </SiteShell>
  );
}
