import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { invoke, LOCAL } from "@/lib/transport";

type Teams = {
  site: string;
  teams: { id: string; name: string; slug: string; role: string; members: number }[];
  invites: { id: string; role: string; orgName: string; inviterName: string | null }[];
};

/// Under the account row: invites waiting for this account, each opened on
/// drayhq.com to accept, and the teams it is in (#1742). A team of one — the
/// org every account starts with — is not drawn, since it shares nothing.
export default function TeamsCard() {
  const [teams, setTeams] = useState<Teams | null>(null);
  useEffect(() => {
    let live = true;
    const read = () =>
      void invoke<Teams>("account_teams", {}, LOCAL)
        .then((t) => live && setTeams(t))
        .catch(() => {});
    read();
    // Accepting happens in the browser; coming back to the window reads again.
    window.addEventListener("focus", read);
    return () => {
      live = false;
      window.removeEventListener("focus", read);
    };
  }, []);
  if (!teams) return null;
  const shared = teams.teams.filter((t) => t.members > 1);
  if (shared.length === 0 && teams.invites.length === 0) return null;
  return (
    <div className="mb-3 flex flex-col gap-1.5 px-1.5">
      {teams.invites.map((invite) => (
        <div key={invite.id} className="flex items-center gap-2 rounded-lg bg-muted/50 px-2 py-1.5 text-ui">
          <span className="min-w-0 flex-1">
            {invite.inviterName ?? "Someone"} invited you to <span className="font-medium">{invite.orgName}</span>
          </span>
          <Button size="sm" onClick={() => void openUrl(`${teams.site}/invite/${invite.id}`).catch(console.error)}>
            Accept…
          </Button>
        </div>
      ))}
      {shared.map((team) => (
        <button
          key={team.id}
          type="button"
          onClick={() => void openUrl(`${teams.site}/app/${team.slug}/members`).catch(console.error)}
          className="flex cursor-pointer items-center gap-2 text-left text-ui text-muted-foreground hover:text-foreground"
        >
          <span className="min-w-0 flex-1 truncate">
            {team.name} · {team.members} people · {team.role.split(",")[0]}
          </span>
        </button>
      ))}
    </div>
  );
}
