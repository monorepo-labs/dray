import { useState } from "react";

import BotAvatar from "@/components/BotAvatar";
import SettingRow from "@/components/settings/SettingRow";
import { SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Switch } from "@/components/ui/switch";
import { inOrder, setAutoMerge, useBots } from "@/lib/bots";
import type { Bot } from "@/types/events";

/// Each bot's Auto merge switch, the same one its chat's merge cards carry.
/// Only bots whose agent takes the permission are listed.
export default function BotAutoMerge() {
  const bots = inOrder(useBots()).filter((b) => b.autoMerge !== undefined);
  if (bots.length === 0) return null;
  return (
    <SettingsSection title="Auto merge">
      <SettingsCard>
        {bots.map((bot) => (
          <BotRow key={bot.id} bot={bot} />
        ))}
      </SettingsCard>
    </SettingsSection>
  );
}

function BotRow({ bot }: { bot: Bot }) {
  const [error, setError] = useState<string | null>(null);
  const id = `auto-merge-${bot.id}`;
  return (
    <SettingRow
      id={id}
      icon={<BotAvatar seed={bot.id} avatar={bot.avatar} className="block size-4 scale-[1.18]" still />}
      label={bot.name}
      description={error ?? undefined}
    >
      <Switch
        id={id}
        checked={bot.autoMerge === true}
        onCheckedChange={(on) => {
          setError(null);
          setAutoMerge(bot, on).catch((e) => setError(String(e)));
        }}
      />
    </SettingRow>
  );
}
