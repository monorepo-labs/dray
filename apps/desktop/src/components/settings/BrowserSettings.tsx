import { useId, useState } from "react";
import { ChevronDown, Copy, Pencil, Plus, Trash2 } from "lucide-react";

import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { IconTile, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import SettingRow from "@/components/settings/SettingRow";
import { SpaceNameField } from "@/components/settings/SpacesSettings";
import { GlobeIcon } from "@/components/DrayIcons";
import ProfileAvatar from "@/components/browser/ProfileAvatar";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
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
  // What a new profile starts from: `""` empty, else a profile's id to copy.
  const [copyFrom, setCopyFrom] = useState("");
  // A copy takes a moment; the field stays up, its answer held.
  const [creating, setCreating] = useState(false);

  if (!state) return null;

  const commit = (id: string, value: string) => {
    const name = value.trim();
    const previous = state.profiles.find((p) => p.id === id)?.name;
    if (!name || name === previous) {
      setNaming(null);
      return;
    }
    if (creating) return;
    setCreating(true);
    // Held open on a refusal (a taken name), so the typing is not lost.
    (id ? renameProfile(id, name) : createProfile(name, copyFrom || null))
      .then(() => {
        setNaming(null);
        setError(null);
      })
      .catch((e: unknown) => setError(String(e)))
      .finally(() => setCreating(false));
  };

  const source = state.profiles.find((p) => p.id === copyFrom);
  const copyPicker = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          aria-label="Copy from"
          className="max-w-44 shrink-0 gap-1 px-2 text-ui text-muted-foreground"
        >
          {source ? <ProfileAvatar id={source.id} size={14} className="size-3.5" /> : <Copy className="size-3.5 shrink-0" />}
          <span className="truncate">{source ? `Copy of ${source.name}` : "Empty"}</span>
          <ChevronDown className="size-3 shrink-0 opacity-60" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto min-w-40 max-w-64">
        <DropdownMenuLabel className="text-xs text-muted-foreground">Copy from</DropdownMenuLabel>
        <DropdownMenuRadioGroup value={source ? copyFrom : ""} onValueChange={setCopyFrom}>
          <DropdownMenuRadioItem value="" className="text-ui">
            Empty
          </DropdownMenuRadioItem>
          {state.profiles.map((p) => (
            <DropdownMenuRadioItem key={p.id} value={p.id} className="text-ui">
              <ProfileAvatar id={p.id} size={14} className="size-3.5" />
              <span className="truncate">{p.name}</span>
            </DropdownMenuRadioItem>
          ))}
        </DropdownMenuRadioGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );

  const field = (id: string, initial: string) => (
    <div className="flex min-w-0 flex-1 flex-col gap-1">
      <SpaceNameField
        label={id ? `Rename ${initial}` : "New profile"}
        initial={initial}
        placeholder="Profile name"
        action={id ? "Save" : creating ? "Copying…" : "Create"}
        beside={id ? undefined : copyPicker}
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
        <SettingRow id={perTaskId} icon={<GlobeIcon />} label="New fresh profile per task">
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
              setCopyFrom("");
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
                <IconTile>
                  {/* Wrapped: the tile sizes a bare svg child to an icon's 16px. */}
                  <span className="flex"><ProfileAvatar id={profile.id} size={20} /></span>
                </IconTile>
                {field(profile.id, profile.name)}
              </div>
            ) : (
              <div key={profile.id} className="flex min-h-12 items-center gap-2 p-2">
                <IconTile>
                  {/* Wrapped: the tile sizes a bare svg child to an icon's 16px. */}
                  <span className="flex"><ProfileAvatar id={profile.id} size={20} /></span>
                </IconTile>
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
