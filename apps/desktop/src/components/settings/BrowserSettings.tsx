import { useId, useState } from "react";
import { Pencil, Plus, Trash2 } from "lucide-react";

import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import SettingRow from "@/components/settings/SettingRow";
import { SpaceNameField } from "@/components/settings/SpacesSettings";
import { GlobeIcon, UserIcon } from "@/components/DrayIcons";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  createProfile,
  deleteProfile,
  renameProfile,
  setPerTaskProfiles,
  SHARED_PROFILE,
  useBrowserProfiles,
} from "@/lib/browser";

/// The in-app browser's profiles (#1987): whether each task gets a profile of
/// its own, and the named profiles any task's browser can switch to. A task's
/// own profile is never listed here; it lives and goes with the task.
///
/// Draws nothing in a build without the browser, where the read fails.
export default function BrowserSettings() {
  const state = useBrowserProfiles();
  const perTaskId = useId();
  // The profile being named: `""` for a new one, an id for a rename. One at a
  // time, as on the Spaces tab.
  const [naming, setNaming] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  if (!state) return null;

  const commit = (id: string, value: string) => {
    const name = value.trim();
    const previous = state.profiles.find((p) => p.id === id)?.name;
    if (!name || name === previous) {
      setNaming(null);
      return;
    }
    // Held open on a refusal (a taken name), so the typing is not lost.
    (id ? renameProfile(id, name) : createProfile(name))
      .then(() => {
        setNaming(null);
        setError(null);
      })
      .catch((e: unknown) => setError(String(e)));
  };

  const field = (id: string, initial: string) => (
    <div className="flex min-w-0 flex-1 flex-col gap-1">
      <SpaceNameField
        label={id ? `Rename ${initial}` : "New profile"}
        initial={initial}
        placeholder="Profile name"
        action={id ? "Save" : "Create"}
        onCommit={(value) => commit(id, value)}
        onCancel={() => {
          setNaming(null);
          setError(null);
        }}
      />
      {error && <p className="px-1 text-xs text-destructive">{error}</p>}
    </div>
  );

  return (
    <>
      <SettingsCard>
        <SettingRow id={perTaskId} icon={<GlobeIcon />} label="One profile per task">
          <Switch
            id={perTaskId}
            checked={state.perTask}
            onCheckedChange={(on) => void setPerTaskProfiles(on).catch(console.error)}
          />
        </SettingRow>
      </SettingsCard>

      <SettingsSection
        title="Profiles"
        action={
          <Button
            variant="ghost"
            size="sm"
            onClick={() => {
              setConfirming(null);
              setError(null);
              setNaming("");
            }}
            className="-my-1 pl-2 text-muted-foreground"
          >
            <Plus />
            New profile
          </Button>
        }
      >
        <SettingsCard>
          {naming === "" && <div className="p-2">{field("", "")}</div>}
          {state.profiles.map((profile) =>
            naming === profile.id ? (
              <div key={profile.id} className="flex items-center gap-2 p-2">
                <IconTile><UserIcon /></IconTile>
                {field(profile.id, profile.name)}
              </div>
            ) : (
              <div key={profile.id} className="flex min-h-12 items-center gap-2 p-2">
                <IconTile><UserIcon /></IconTile>
                <span className="min-w-0 flex-1 truncate pl-1 text-ui font-medium">{profile.name}</span>
                {confirming === profile.id ? (
                  <ConfirmOrKeep
                    confirmLabel={`Delete ${profile.name}`}
                    keepLabel={`Keep ${profile.name}`}
                    onConfirm={() => {
                      setConfirming(null);
                      void deleteProfile(profile.id).catch(console.error);
                    }}
                    onKeep={() => setConfirming(null)}
                  />
                ) : (
                  <div className="flex shrink-0 items-center gap-0.5">
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      aria-label={`Rename ${profile.name}`}
                      onClick={() => {
                        setConfirming(null);
                        setError(null);
                        setNaming(profile.id);
                      }}
                      className="text-muted-foreground hover:text-foreground"
                    >
                      <Pencil className="size-3.5" />
                    </Button>
                    {/* The shared profile is every task's fallback, so it stays. */}
                    {profile.id !== SHARED_PROFILE && (
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`Delete ${profile.name}`}
                        onClick={() => setConfirming(profile.id)}
                        className="text-muted-foreground hover:text-foreground"
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    )}
                  </div>
                )}
              </div>
            ),
          )}
        </SettingsCard>
      </SettingsSection>
    </>
  );
}
