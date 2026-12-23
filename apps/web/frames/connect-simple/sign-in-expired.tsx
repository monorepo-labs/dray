import { SiteShell } from "./_shell";
import { Said } from "./_parts";

export const frame = { id: "Zx1OO", title: "Sign-in expired", width: 1440, height: 900, status: "final" };

export default function SignInExpired() {
  return (
    <SiteShell>
      <Said title="This sign-in has expired">Start again from your assistant.</Said>
    </SiteShell>
  );
}
