import { useState, type ReactNode } from "react";

import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, ChevronDown, Crosshair, Download, ExternalLink, Laptop, Server, ShieldCheck, Trash2, VolumeX, X, Zap } from "lucide-react";

import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { CardRow, IconTile, Note, Notes, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { KindIcon, LaptopIcon } from "@/components/settings/ServerIcons";
import { CheckIcon, MicrophoneIcon, MuteIcon, WaveformIcon } from "@/components/DrayIcons";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { tooOld, type MachineStatus, type TranscriptionSettingsState } from "@/hooks/useTranscription";
import { MACHINE } from "@/lib/platform";
import { serverName } from "@/lib/servers";
import { LOCAL, type ServerId } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { TranscriptionModel } from "@/types/events";

/// Sizes here are hundreds of megabytes, so the unit is GB past 1000MB — "1187
/// MB" is a number the reader has to convert themselves before it means
/// anything about their disk.
function formatSize(bytes: number): string {
  const mb = bytes / 1e6;

  return mb >= 1000 ? `${(mb / 1000).toFixed(1)} GB` : `${Math.round(mb)} MB`;
}

/// The system default is a real choice, not the absence of one, so it is an
/// entry in the menu rather than the state of having picked nothing.
const SYSTEM_DEFAULT = "__default__";


/// One of the two model scores, as a bar behind a mark.
///
/// A bar rather than the number, because a number invites a precision that is
/// not there: these are Handy's relative catalog scores, not a measured word
/// error rate or a real-time factor. A bar answers the question the reader
/// actually has, which is which of two models to pick.
function ScoreBar({ label, icon, value }: { label: string; icon: ReactNode; value: number }) {
  return (
    <span className="flex items-center gap-1.5 text-muted-foreground [&>svg]:size-3" title={`${label} ${value} of 100`}>
      {icon}
      <span
        role="meter"
        aria-label={label}
        aria-valuenow={value}
        aria-valuemin={0}
        aria-valuemax={100}
        // A share of the foreground, which separates from the card in both
        // modes by construction; `--muted` left the empty part invisible.
        className="h-1 w-10 overflow-hidden rounded-full bg-foreground/20"
      >
        <span className="block h-full rounded-full bg-foreground/80" style={{ width: `${value}%` }} />
      </span>
    </span>
  );
}

/// One model: what it is, how big, and the one action available on it.
///
/// Downloaded models are selectable and deletable; the rest offer a download.
/// The three states are exclusive by construction — a model cannot be
/// downloading and installed — which is what keeps the row to a single button.
export function ModelRow({
  model,
  installed,
  selected,
  recommended,
  progress,
  confirming,
  onSelect,
  onDownload,
  onCancelDownload,
  onAskDelete,
  onDelete,
  onKeepIt,
}: {
  model: TranscriptionModel;
  installed: boolean;
  selected: boolean;
  recommended: boolean;
  progress?: { received: number; total: number; error?: string };
  /// The bin has been pressed and the row is waiting to be told twice.
  confirming: boolean;
  onSelect: () => void;
  onDownload: () => void;
  onCancelDownload: () => void;
  onAskDelete: () => void;
  onDelete: () => void;
  onKeepIt: () => void;
}) {
  const downloading = progress !== undefined && !progress.error;
  const percent = progress ? Math.round((progress.received / progress.total) * 100) : 0;

  // Only a downloaded model can be picked, so only then is the row a control.
  // Downloading several hundred megabytes is too big a thing to trigger by
  // clicking a row — that keeps its own button.
  const pickable = installed && !selected;

  // The catalog writes the phrase two ways on purpose — named where they fit,
  // counted where they don't — and only the counted one leaves a question open.
  const counted = /^\d+ languages$/.test(model.languages);

  return (
    <div
      role={installed ? "radio" : undefined}
      aria-checked={installed ? selected : undefined}
      tabIndex={pickable ? 0 : undefined}
      onClick={pickable ? onSelect : undefined}
      onKeyDown={
        pickable
          ? (e) => {
              // A key pressed on a button in the row is that button's.
              if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
              e.preventDefault();
              onSelect();
            }
          : undefined
      }
      className={cn(
        "flex min-h-12 items-center gap-3 p-2 outline-none first:rounded-t-xl last:rounded-b-xl",
        "focus-visible:ring-2 focus-visible:ring-ring",
        pickable && "cursor-pointer hover:bg-(--veil-raised)",
      )}
    >
      {/* The picked model's tile carries the check in place of the wave, so
          which one is in use reads off the column of tiles. */}
      <IconTile dim={!installed && !downloading}>
        {selected ? <CheckIcon className="text-accent-add" aria-hidden /> : <WaveformIcon aria-hidden />}
      </IconTile>
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex min-w-0 items-center gap-2">
          <span className={cn("truncate text-ui font-medium", !installed && !downloading && "text-muted-foreground")}>
            {model.name}
          </span>
          {recommended && (
            <span className="shrink-0 rounded-md bg-accent-add/15 px-1.5 py-0.5 text-[11px] leading-none text-accent-add">
              Recommended
            </span>
          )}
        </div>
        {downloading ? (
          // Driven by the same numbers as the percentage beside it, so the
          // two cannot disagree.
          <div className="h-1 overflow-hidden rounded-full bg-foreground/20">
            <div className="h-full bg-accent-add transition-[width] duration-300" style={{ width: `${percent}%` }} />
          </div>
        ) : (
          <p className="flex flex-wrap items-center gap-x-1 text-xs text-muted-foreground">
            {/* Languages first: it decides whether the model is usable at all,
                where the size only decides what it costs. A count raises the
                question a name already answers, so only a count links out. */}
            {counted ? (
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  void openUrl(`https://huggingface.co/${model.repo}`);
                }}
                className="inline-flex cursor-pointer items-center gap-1 underline decoration-dotted underline-offset-2 hover:text-foreground"
              >
                {model.languages}
                <ExternalLink className="size-3" aria-hidden />
              </button>
            ) : (
              <span>{model.languages}</span>
            )}
            <span aria-hidden>·</span>
            <span>{formatSize(model.sizeBytes)}</span>
          </p>
        )}
        {progress?.error && <p className="text-xs break-words text-destructive">{progress.error}</p>}
      </div>

      {/* Every button here sits inside the row's own click target, so the
          group stops the event — otherwise deleting a model would select it
          on the way down. */}
      <div className="flex shrink-0 items-center gap-3" onClick={(e) => e.stopPropagation()}>
        {downloading ? (
          <span className="text-xs tabular-nums text-muted-foreground">{percent}%</span>
        ) : (
          !(installed && confirming) && (
            <>
              <ScoreBar label="Speed" icon={<Zap />} value={model.speed} />
              <ScoreBar label="Accuracy" icon={<Crosshair />} value={model.accuracy} />
            </>
          )
        )}
        {downloading ? (
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            onClick={onCancelDownload}
            aria-label={`Cancel downloading ${model.name}`}
            className="text-muted-foreground hover:text-foreground"
          >
            <X />
          </Button>
        ) : installed && confirming ? (
          // Asked in the row rather than in a dialog, which would take the
          // whole window over a file Download gets back.
          <ConfirmOrKeep
            size="sm"
            confirmLabel={`Delete ${model.name}`}
            keepLabel={`Keep ${model.name}`}
            onConfirm={onDelete}
            onKeep={onKeepIt}
          />
        ) : installed ? (
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            onClick={onAskDelete}
            aria-label={`Delete ${model.name}`}
            className="text-muted-foreground hover:text-foreground"
          >
            <Trash2 />
          </Button>
        ) : (
          <Button
            type="button"
            size="icon-sm"
            variant="ghost"
            onClick={onDownload}
            aria-label={`Download ${model.name}`}
            className="text-muted-foreground hover:text-foreground"
          >
            <Download />
          </Button>
        )}
      </div>
    </div>
  );
}
/// What a machine's row says under its name in "Transcribe on", and whether
/// it can be picked at all.
function machineLine(state: MachineStatus, name: string): { detail: string; able: boolean } {
  if (!state) return { detail: "Reading…", able: true };
  // An older Dray answers a phone's upload but cannot list its models: still a
  // place to send words, only not one this page can manage.
  if ("error" in state) {
    return tooOld(state.error)
      ? { detail: `Update Dray on ${name} to manage its models here`, able: true }
      : { detail: state.error, able: false };
  }
  const { status } = state;
  if (status.unsupported) return { detail: status.unsupported, able: false };
  if (!status.ready) {
    return { detail: status.installed.length ? "No model picked" : "No model downloaded", able: true };
  }
  const model = status.models.find((m) => m.id === status.selectedModel);
  return { detail: model?.name ?? "Ready", able: true };
}

/// One machine dictation can run on. The whole row is the control, as in the
/// model list below it.
function MachineRow({
  local,
  name,
  detail,
  able,
  selected,
  onPick,
}: {
  local: boolean;
  name: string;
  detail: string;
  able: boolean;
  selected: boolean;
  onPick: () => void;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      disabled={!able}
      onClick={onPick}
      className={cn(
        "flex min-h-12 w-full items-center gap-3 p-2 text-left outline-none first:rounded-t-xl last:rounded-b-xl",
        "focus-visible:ring-2 focus-visible:ring-ring",
        able && !selected && "cursor-pointer hover:bg-(--veil-raised)",
      )}
    >
      <IconTile dim={!able}>{local ? <LaptopIcon aria-hidden /> : <KindIcon kind="server" aria-hidden />}</IconTile>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className={cn("truncate text-ui font-medium", !able && "text-muted-foreground")}>{name}</span>
        <span className="truncate text-xs text-muted-foreground">{detail}</span>
      </span>
      {selected && <Check className="mr-1 size-4 shrink-0 text-accent-add" aria-hidden />}
    </button>
  );
}

/// A machine's icon, name and state, for the "Transcribe on" menu and its trigger.
function MachineLabel({ id, detail }: { id: ServerId; detail: string }) {
  const Icon = id === LOCAL ? Laptop : Server;
  return (
    <span className="flex min-w-0 flex-1 items-center gap-3">
      <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden />
      <span className="flex min-w-0 flex-col">
        <span className="truncate text-ui font-medium">{serverName(id)}</span>
        <span className="truncate text-xs text-muted-foreground">{detail}</span>
      </span>
    </span>
  );
}

/// Models, where they run, and the microphone: what transcription needs before
/// it works.
///
/// Nothing ships downloaded. The list is the whole first-run experience: the
/// mic button in the composer sends the reader here rather than pulling
/// hundreds of megabytes on a press meant to start talking.
export default function TranscriptionSettings({ t }: { t: TranscriptionSettingsState }) {
  // One id, not a flag per row: two rows asking the question at once would be
  // two red buttons where only one press was ever made.
  const [confirming, setConfirming] = useState<string | null>(null);
  /// Whose models the list shows, where the reader switched it by hand. Left
  /// alone, it follows "Transcribe on", since those are the models in use.
  const [viewing, setViewing] = useState<ServerId | null>(null);

  const local = t.machines[LOCAL];
  if (!local) {
    return <p className="px-1 text-ui text-muted-foreground">Reading transcription settings…</p>;
  }
  if ("error" in local) {
    return <p className="px-1 text-ui text-muted-foreground">Could not read transcription settings: {local.error}</p>;
  }
  const here = local.status;

  // A pick naming a server not listed here reads as this machine, as the
  // recorder's `picked_server` does. Clicks compare against the saved pick, so
  // picking this machine still clears an offline server's.
  const picked = here.transcribeOn ?? LOCAL;
  const machines = [LOCAL, ...t.servers.map((s) => s.id)];
  const transcribeOn = machines.includes(picked) ? picked : LOCAL;
  const shown = viewing && machines.includes(viewing) ? viewing : transcribeOn;
  const shownState = t.machines[shown];
  const shownName = serverName(shown);
  const downloads = t.downloads[shown] ?? {};

  const selectedDevice =
    here.devices.find((d) => d.name === here.selectedDevice)?.name ?? SYSTEM_DEFAULT;
  const deviceLabel = selectedDevice === SYSTEM_DEFAULT ? "System default" : selectedDevice;
  const pick = (id: ServerId) => {
    setConfirming(null);
    setViewing(null);
    if (picked !== id) void t.setTranscribeOn(id);
  };

  return (
    <>
      {/* Only once there is somewhere else to send it: a choice of one asks
          nothing, and most readers have no server at all. */}
      {t.servers.length > 0 && (
        <SettingsSection title="Transcribe on">
          {/* Rows while they fit; past three servers they push the models
              below the fold, so one menu holds them. */}
          {t.servers.length > 3 ? (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button type="button" variant="outline" className="h-auto w-full justify-between p-3 text-left">
                  <MachineLabel
                    id={transcribeOn}
                    detail={machineLine(t.machines[transcribeOn] ?? null, serverName(transcribeOn)).detail}
                  />
                  <ChevronDown className="size-4 shrink-0 opacity-60" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start" className="w-(--radix-dropdown-menu-trigger-width)">
                <DropdownMenuRadioGroup value={transcribeOn} onValueChange={pick}>
                  {machines.map((id) => {
                    const line = machineLine(t.machines[id] ?? null, serverName(id));
                    return (
                      <DropdownMenuRadioItem key={id} value={id} disabled={!line.able}>
                        <MachineLabel id={id} detail={line.detail} />
                      </DropdownMenuRadioItem>
                    );
                  })}
                </DropdownMenuRadioGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          ) : (
            <SettingsCard>
              <div role="radiogroup" aria-label="Transcribe on" className="flex flex-col divide-y divide-background">
                {machines.map((id) => {
                  const line = machineLine(t.machines[id] ?? null, serverName(id));
                  return (
                    <MachineRow
                      key={id}
                      local={id === LOCAL}
                      name={serverName(id)}
                      detail={line.detail}
                      able={line.able}
                      selected={transcribeOn === id}
                      onPick={() => pick(id)}
                    />
                  );
                })}
              </div>
            </SettingsCard>
          )}
        </SettingsSection>
      )}

      <SettingsSection
        title={shown === LOCAL && machines.length === 1 ? "Model" : "Models"}
        // Every machine's models are a click away, whichever one is in use: a
        // server's are downloaded from here too.
        action={
          machines.length > 1 && (
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button type="button" size="sm" variant="outline" className="-my-1 max-w-56 pr-2">
                  <span className="truncate">{shownName}</span>
                  <ChevronDown className="text-muted-foreground" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuRadioGroup
                  value={shown}
                  onValueChange={(id) => {
                    setConfirming(null);
                    setViewing(id);
                  }}
                >
                  {machines.map((id) => (
                    <DropdownMenuRadioItem key={id} value={id}>
                      {serverName(id)}
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          )
        }
      >
        {!shownState ? (
          <p className="px-1 text-ui text-muted-foreground">Reading {shownName}'s models…</p>
        ) : "error" in shownState ? (
          <p className="px-1 text-ui text-muted-foreground">
            {tooOld(shownState.error)
              ? `${shownName} runs an older Dray, which cannot list its models here. Update it, or manage them on that machine.`
              : `Could not read ${shownName}'s models: ${shownState.error}`}
          </p>
        ) : shownState.status.unsupported ? (
          <p className="px-1 text-ui text-muted-foreground">{shownState.status.unsupported}</p>
        ) : (
          <SettingsCard>
            {/* A single choice, so it says so — that is also what makes arrow
                keys move between rows rather than tab. */}
            <div role="radiogroup" aria-label="Transcription model" className="flex flex-col divide-y divide-background">
              {shownState.status.models.map((model) => (
                <ModelRow
                  key={model.id}
                  model={model}
                  installed={shownState.status.installed.includes(model.id)}
                  selected={shownState.status.selectedModel === model.id}
                  recommended={shownState.status.recommended === model.id}
                  progress={downloads[model.id]}
                  confirming={confirming === model.id}
                  // Picking a row closes any question open on another, so the red
                  // button never outlives the reader's attention on it.
                  onSelect={() => {
                    setConfirming(null);
                    void t.selectModel(shown, model.id);
                  }}
                  onDownload={() => void t.download(shown, model.id)}
                  onCancelDownload={() => void t.cancelDownload(shown, model.id)}
                  // Asks first. The file is hundreds of megabytes, the bin sits
                  // a few pixels from the row that *selects* the model, and
                  // there is no undo.
                  onAskDelete={() => setConfirming(model.id)}
                  onDelete={() => {
                    setConfirming(null);
                    void t.remove(shown, model.id);
                  }}
                  onKeepIt={() => setConfirming(null)}
                />
              ))}
            </div>
          </SettingsCard>
        )}
      </SettingsSection>

      <SettingsSection title="Input">
        <SettingsCard>
          <CardRow
            icon={<IconTile><MicrophoneIcon /></IconTile>}
            title={<span id="transcription-device">Microphone</span>}
            detail={here.devices.length === 0 && "No microphone was found."}
          >
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button type="button" size="sm" variant="outline" aria-labelledby="transcription-device" className="max-w-56 pr-2">
                  <span className="truncate">{deviceLabel}</span>
                  <ChevronDown className="text-muted-foreground" />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                <DropdownMenuRadioGroup
                  value={selectedDevice}
                  onValueChange={(next) => void t.selectDevice(next === SYSTEM_DEFAULT ? null : next)}
                >
                  <DropdownMenuRadioItem value={SYSTEM_DEFAULT}>System default</DropdownMenuRadioItem>
                  {here.devices.map((device) => (
                    <DropdownMenuRadioItem key={device.name} value={device.name}>
                      {device.name}
                    </DropdownMenuRadioItem>
                  ))}
                </DropdownMenuRadioGroup>
              </DropdownMenuContent>
            </DropdownMenu>
          </CardRow>
          <CardRow
            icon={<IconTile><MuteIcon /></IconTile>}
            title={<label htmlFor="transcription-mute">Mute while recording</label>}
          >
            <Switch
              id="transcription-mute"
              checked={here.muteWhileRecording}
              onCheckedChange={(mute) => void t.setMute(mute)}
            />
          </CardRow>
        </SettingsCard>
      </SettingsSection>

      <Notes>
        {/* The reason the download is worth its size: nothing is sent anywhere
            it was not asked to go. */}
        <Note icon={<ShieldCheck />}>
          {shown === LOCAL
            ? transcribeOn === LOCAL
              ? "Transcription runs on this computer. Audio never leaves it"
              : `Transcription runs on ${serverName(transcribeOn)}`
            : `Models download to ${shownName}. Dictation sent there, from here or a phone, uses the one picked`}
        </Note>
        {t.servers.length > 0 && (
          <Note icon={<Server />}>The microphone is always this {MACHINE}'s. A server turns the recording into text and deletes it</Note>
        )}
        {/* Why it is on by default, and that the machine is not left silent. */}
        <Note icon={<VolumeX />}>Muting keeps what's playing out of the transcript, and unmutes when recording stops</Note>
      </Notes>
    </>
  );
}
