import { useState } from "react";
import { ChevronDown, Ellipsis } from "lucide-react";

import { DocumentIcon, GlobeIcon } from "@/components/DrayIcons";
import { CancelOrConfirm } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";

import { ConnectDialog, MakeYourOwn, TrackerCard } from "./connect";
import { TRACKERS, type Tracker } from "./data";
import Mark from "./marks";
import { SettingsWindow } from "./shell";

function Connected({ tracker, onDrop }: { tracker: Tracker; onDrop: () => void }) {
  const [asking, setAsking] = useState(false);
  // GitHub and GitLab are signed in through their own tools, which Dray leaves alone.
  const own = tracker.id === "github" || tracker.id === "gitlab";
  return (
    <CardRow
      icon={
        <IconTile>
          <Mark id={tracker.id} />
        </IconTile>
      }
      title={tracker.name}
      detail={
        asking
          ? own
            ? `Takes ${tracker.name} off the Issues page. You stay signed in.`
            : "Dray will forget this sign-in. Sessions keep their issues."
          : tracker.account
      }
    >
      {asking ? (
        <CancelOrConfirm verb="Disconnect" onCancel={() => setAsking(false)} onConfirm={onDrop} />
      ) : (
        <>
          {tracker.by && (
            <Button variant="ghost" size="icon-sm" aria-label={`Update or remove the ${tracker.name} plugin`} className="text-muted-foreground">
              <Ellipsis />
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={() => setAsking(true)}>
            Disconnect
          </Button>
        </>
      )}
    </CardRow>
  );
}

/// Settings › Integrations: what is connected is what the Issues page offers.
export function TrackerSettings({ connecting = null, start }: { connecting?: Tracker | null; start?: Record<string, string> }) {
  const [on, setOn] = useState(connecting ? ["github", "linear"] : ["github", "linear", "jira"]);
  const [at, setAt] = useState<Tracker | null>(connecting);
  const rest = ["gitlab", "jira", "trello", "asana", "clickup"].filter((id) => !on.includes(id)).map((id) => TRACKERS[id]);
  return (
    <SettingsWindow>
      <SettingsCard>
        <CardRow icon={<IconTile><DocumentIcon /></IconTile>} title="Open files in">
          <Button variant="outline" size="sm">
            VS Code
            <ChevronDown className="text-muted-foreground" />
          </Button>
        </CardRow>
        <CardRow icon={<IconTile><GlobeIcon /></IconTile>} title="Open links in">
          <Button variant="outline" size="sm">
            Dray's browser
            <ChevronDown className="text-muted-foreground" />
          </Button>
        </CardRow>
      </SettingsCard>
      <SettingsSection title="On the Issues page">
        <SettingsCard>
          {on.map((id) => (
            <Connected key={id} tracker={TRACKERS[id]} onDrop={() => setOn((all) => all.filter((x) => x !== id))} />
          ))}
        </SettingsCard>
      </SettingsSection>
      <SettingsSection title="Add a tracker">
        <TrackerCard trackers={rest} ready={["gitlab"]} onConnect={(t) => (t.id === "gitlab" ? setOn((all) => [...all, t.id]) : setAt(t))} />
        <Button variant="ghost" size="sm" className="mt-1 -ml-1.5 self-start text-muted-foreground">
          Show 2 more
        </Button>
        <div className="px-1 pt-2">
          <MakeYourOwn />
        </div>
      </SettingsSection>
      <ConnectDialog key={at?.id} tracker={at} step={connecting ? "sign-in" : "add"} start={start} onClose={() => setAt(null)} />
    </SettingsWindow>
  );
}
