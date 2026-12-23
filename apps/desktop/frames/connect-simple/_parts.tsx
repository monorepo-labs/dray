import { Copy, MoreHorizontal, Plus } from "lucide-react";
import type { ReactNode } from "react";

import { LaptopIcon, LinuxIcon } from "@/components/DrayIcons";
import OrgBadge from "@/components/settings/OrgBadge";
import { QrIcon, RemoteIcon } from "@/components/settings/ServerIcons";
import { CardRow, IconTile, SettingsCard, SettingsSection, ToggleChip } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { TooltipProvider } from "@/components/ui/tooltip";

export const EMAIL = "maya@okafor.dev";

/// CommandChip's box with the address in the app's own type, not mono.
export function Address({ url }: { url: string }) {
  return (
    <div className="flex h-8 w-full min-w-0 items-center gap-2 rounded-md border border-border pr-1 pl-3 dark:border-input">
      <span className="min-w-0 flex-1 truncate text-ui">{url}</span>
      <Button variant="ghost" size="icon-xs" aria-label="Copy address">
        <Copy />
      </Button>
    </div>
  );
}

const org = { id: "org_k3Lm8a", name: "Okafor Labs", slug: "okafor-labs" };

function Controls({ name, children }: { name: string; children?: ReactNode }) {
  return (
    <>
      <ToggleChip on icon={<RemoteIcon />} label="Remote" onPress={() => {}} />
      <Button variant="secondary" size="icon-sm" aria-label="Connect a device">
        <QrIcon className="size-3.5" />
      </Button>
      <Button variant="ghost" size="icon-sm" aria-label={`${name} options`}>
        <MoreHorizontal className="size-3.5" />
      </Button>
      {children}
    </>
  );
}

/// Settings, Servers, as it stands, with what the frame adds under it.
export function ServersPage({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      <main className="min-h-screen bg-background text-foreground">
        <div className="mx-auto flex w-full max-w-160 flex-col gap-4 px-6 py-10">
          <div className="flex items-center justify-between">
            <h1 className="text-lg font-semibold">Servers</h1>
            <Button variant="secondary" size="sm">
              <Plus />
              Add server
            </Button>
          </div>
          <SettingsSection icon={<OrgBadge org={org} />} title={org.name}>
            <SettingsCard>
              <CardRow
                icon={
                  <IconTile status="connected">
                    <LaptopIcon />
                  </IconTile>
                }
                title="This Mac"
              >
                <Controls name="This Mac" />
              </CardRow>
              <CardRow
                icon={
                  <IconTile status="connected">
                    <LinuxIcon />
                  </IconTile>
                }
                title="build-box"
                detail="Dray relay"
              >
                <Controls name="build-box">
                  <Switch aria-label="Connect to build-box" checked />
                </Controls>
              </CardRow>
            </SettingsCard>
          </SettingsSection>
          {children}
        </div>
      </main>
    </TooltipProvider>
  );
}
