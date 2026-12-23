import { useState } from "react";

import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import TrackerIcon from "@/components/TrackerIcon";
import TrackerOffers, { PluginMenu } from "@/components/trackers/TrackerOffers";
import { Button } from "@/components/ui/button";
import type { Integrations } from "@/hooks/useIntegrations";
import { accountLine, type OnIssues } from "@/lib/issueTracker";
import { usePluginMarket } from "@/lib/pluginMarket";
import { trackerName, trackerPlugin } from "@/lib/trackerPlugins";

/// Settings › Integrations: what is listed first is what the Issues page offers.
export default function TrackerSettings({ integrations }: { integrations: Integrations }) {
  const { onIssues } = integrations;
  return (
    <>
      {onIssues.length > 0 && (
        <SettingsSection title="On the Issues page">
          <SettingsCard>
            {onIssues.map((row) => (
              <OnRow key={row.id} row={row} integrations={integrations} />
            ))}
          </SettingsCard>
        </SettingsSection>
      )}
      {integrations.integrations && (
        <SettingsSection title="Add a tracker">
          <TrackerOffers integrations={integrations} />
        </SettingsSection>
      )}
    </>
  );
}

function OnRow({ row: { id, account, reading }, integrations }: { row: OnIssues; integrations: Integrations }) {
  const [asking, setAsking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const listing = usePluginMarket().listings?.find((l) => l.kind === "issues" && l.name === id);
  const plugin = trackerPlugin(id);
  return (
    <CardRow
      icon={
        <IconTile>
          <TrackerIcon tracker={id} />
        </IconTile>
      }
      title={trackerName(id)}
      detail={account ? accountLine(account) : !reading && <span className="text-destructive">Signed out</span>}
      below={error && <span className="text-destructive">{error}</span>}
    >
      {asking ? (
        <CancelOrConfirm
          verb="Disconnect"
          busy={integrations.busy}
          onCancel={() => setAsking(false)}
          onConfirm={async () => {
            setError(await integrations.disconnect(id));
            setAsking(false);
          }}
        />
      ) : (
        <>
          {plugin && <PluginMenu plugin={plugin} listing={listing} onError={setError} signOut={() => integrations.disconnect(id)} />}
          <Button variant="outline" size="sm" onClick={() => setAsking(true)}>
            Disconnect
          </Button>
        </>
      )}
    </CardRow>
  );
}
