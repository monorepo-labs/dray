import { useEffect, useId, useRef, useState } from "react";
import { ArrowUp, Info, MousePointer2, Plus, Trash2 } from "lucide-react";

import { CommitIcon, PlayIcon, PromptIcon, PullRequestIcon } from "@/components/DrayIcons";
import { handoffIcon } from "@/components/composer/handoffIcons";
import { ConfirmOrKeep } from "@/components/settings/InRowConfirm";
import { Grip, useRowReorder } from "@/components/settings/rowReorder";
import { IconTile, Note, Notes, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import { Button } from "@/components/ui/button";
import { Input, inputClassName } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { setHandoffConfig, useHandoffConfig } from "@/hooks/useHandoffConfig";
import { builtinHandoff, labelFromPrompt } from "@/lib/handoff";
import type { BuiltinHandoffId, CustomHandoffButton, HandoffConfig, HandoffEntry } from "@/lib/handoff";
import { cn } from "@/lib/utils";

/// The buttons parked behind the composer's top edge: a picture of where they
/// are, then one list of built-ins and the reader's own, dragged into the order
/// the row draws them in.
export default function HandoffSettings() {
  const config = useHandoffConfig();
  // The row just added, whose label field takes focus once it is drawn.
  const [added, setAdded] = useState<string | null>(null);
  // One id, so one press leaves one question on screen.
  const [confirming, setConfirming] = useState<string | null>(null);

  const drag = useRowReorder(
    config,
    (entry) => entry.id,
    (entry, _delta, to) => {
      const next = config.filter((e) => e.id !== entry.id);
      next.splice(to, 0, entry);
      setHandoffConfig(next);
    },
  );

  const update = (id: string, patch: Partial<HandoffEntry>) =>
    setHandoffConfig(config.map((e) => (e.id === id ? ({ ...e, ...patch } as HandoffEntry) : e)));

  return (
    <>
      <SettingsCard className="p-4">
        <RowPicture config={config} />
      </SettingsCard>

      <SettingsSection title="Buttons">
        <SettingsCard>
        <div ref={drag.list} className="flex flex-col divide-y divide-background">
          {drag.shown.map((entry, i) =>
            entry.kind === "builtin" ? (
              <div key={entry.id} {...drag.row(i, "min-h-12 gap-2 p-2")}>
                <BuiltinRow
                  id={entry.id}
                  on={entry.on}
                  onChange={(on) => update(entry.id, { on })}
                  onGripKey={(e) => drag.onGripKey(e, i)}
                />
              </div>
            ) : (
              <div key={entry.id} {...drag.row(i, "group min-h-12 gap-2 p-2")}>
                <CustomRow
                  button={entry}
                  focus={entry.id === added}
                  confirming={confirming === entry.id}
                  onAskRemove={() => setConfirming(entry.id)}
                  onKeep={() => setConfirming(null)}
                  onChange={(patch) => update(entry.id, patch)}
                  onRemove={() => {
                    setConfirming(null);
                    setHandoffConfig(config.filter((e) => e.id !== entry.id));
                  }}
                  onGripKey={(e) => drag.onGripKey(e, i)}
                />
              </div>
            ),
          )}
        </div>
          <button
            type="button"
            onClick={() => {
              const id = `custom-${crypto.randomUUID()}`;
              setHandoffConfig([...config, { kind: "custom", id, label: "", prompt: "" }]);
              setAdded(id);
              setConfirming(null);
            }}
            className="flex min-h-12 w-full cursor-pointer items-center gap-2 rounded-b-xl p-2 text-left text-ui text-muted-foreground outline-none hover:bg-(--veil-raised) hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <span className="w-4 shrink-0" />
            <span className="flex size-8 shrink-0 items-center justify-center">
              <Plus className="size-4" />
            </span>
            <span className="pl-1">Add button</span>
          </button>
        </SettingsCard>
      </SettingsSection>

      <Notes>
        <Note icon={<MousePointer2 />}>They rise out of the composer's top edge on hover</Note>
        <Note icon={<ArrowUp />}>Each sends its prompt as if you had typed it</Note>
        <Note icon={<Info />}>
          Commit shows with uncommitted changes, Create PR with work and no pull request, Run server in any open session
        </Note>
      </Notes>
    </>
  );
}

/// The composer with its row risen out of the top edge and a cursor on it,
/// since "the composer's top edge" says little until it is seen — the Island
/// tab's pictures for the same reason. Drawn with the row's own buttons and the
/// composer's own surface, from the reader's config, so a switch, a new button
/// or a move shows up here as it is made.
function RowPicture({ config }: { config: HandoffConfig }) {
  const buttons = config.flatMap((entry) => {
    if (entry.kind === "builtin") {
      return entry.on
        ? [{ key: entry.id, label: builtinHandoff(entry.id).label, Icon: handoffIcon(entry.id) }]
        : [];
    }
    const label = entry.label.trim() || labelFromPrompt(entry.prompt);
    return label ? [{ key: entry.id, label, Icon: handoffIcon(null) }] : [];
  });

  return (
    // Inert: a picture of buttons, not buttons.
    <div aria-hidden inert className="pointer-events-none flex flex-col gap-1">
      {/* `px-3` and `gap-1` are the real row's: aligned with the card's inner
          edge, and clearing its top by the reserve. */}
      <div className="relative flex h-7 gap-1 overflow-hidden px-3">
        {buttons.map(({ key, label, Icon }) => (
          <Button key={key} type="button" size="sm" variant="secondary" tabIndex={-1} className="max-w-48">
            <Icon className="size-3.5" strokeWidth={1.5} />
            <span className="truncate">{label}</span>
          </Button>
        ))}
        {buttons.length > 0 && (
          <MousePointer2
            className="absolute top-4 left-16 size-4 fill-foreground text-background"
            strokeWidth={1.5}
          />
        )}
      </div>
      {/* The composer as it sits with one line in it: send on the same line. */}
      <div className="flex h-11 items-center justify-between rounded-2xl border border-input bg-composer pr-2 pl-4 shadow-(--shadow-surface)">
        <span className="text-ui text-muted-foreground">Ask anything</span>
        <span className="flex size-7 items-center justify-center rounded-full bg-primary text-primary-foreground">
          <ArrowUp className="size-4" strokeWidth={2} />
        </span>
      </div>
    </div>
  );
}

/// The filled twins of the composer's handoff glyphs, for the rows' tiles; the
/// preview above keeps the composer's own line ones.
const TILE_ICONS: Record<BuiltinHandoffId, typeof PromptIcon> = {
  commit: CommitIcon,
  pr: PullRequestIcon,
  runServer: PlayIcon,
};

function BuiltinRow({
  id,
  on,
  onChange,
  onGripKey,
}: {
  id: BuiltinHandoffId;
  on: boolean;
  onChange: (on: boolean) => void;
  onGripKey: (e: React.KeyboardEvent) => void;
}) {
  const switchId = useId();
  const { label } = builtinHandoff(id);
  const Icon = TILE_ICONS[id];
  return (
    <>
      <Grip label={`Reorder ${label}`} onKeyDown={onGripKey} />
      <IconTile dim={!on}>
        <Icon />
      </IconTile>
      <label htmlFor={switchId} className={cn("min-w-0 flex-1 truncate pl-1 text-ui font-medium", !on && "text-muted-foreground")}>
        {label}
      </label>
      <Switch id={switchId} checked={on} onCheckedChange={onChange} />
    </>
  );
}

function CustomRow({
  button,
  focus,
  confirming,
  onAskRemove,
  onKeep,
  onChange,
  onRemove,
  onGripKey,
}: {
  button: CustomHandoffButton;
  focus: boolean;
  confirming: boolean;
  onAskRemove: () => void;
  onKeep: () => void;
  onChange: (patch: Partial<CustomHandoffButton>) => void;
  onRemove: () => void;
  onGripKey: (e: React.KeyboardEvent) => void;
}) {
  const label = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (focus) label.current?.focus();
  }, [focus]);

  const fallback = labelFromPrompt(button.prompt);
  const name = button.label.trim() || fallback || "button";

  const Icon = PromptIcon;
  return (
    <>
      <Grip label={`Reorder ${name}`} onKeyDown={onGripKey} />
      <IconTile>
        <Icon />
      </IconTile>
      {/* Named for a screen reader; the placeholders say which is which. */}
      <Input
        ref={label}
        aria-label="Label"
        // Empty falls back to the prompt's first words, so the placeholder
        // is what the button will be called.
        placeholder={fallback || "Commit and push"}
        value={button.label}
        onChange={(e) => onChange({ label: e.target.value })}
        className="ml-1 w-40 shrink-0 text-ui md:text-ui"
      />
      <div className="flex min-w-0 flex-1 items-center gap-1">
        {/* A textarea, since a pasted checklist or code block must keep its
            line breaks — an `<input>` strips them and sends different
            instructions. It grows with its text, capped so one long prompt
            cannot push the list off the page. */}
        <textarea
          aria-label="Prompt"
          rows={1}
          placeholder="commit your changes and push them"
          value={button.prompt}
          onChange={(e) => onChange({ prompt: e.target.value })}
          className={cn(
            inputClassName,
            "field-sizing-content h-auto max-h-32 min-h-8 flex-1 resize-none py-1.5 text-ui md:text-ui",
          )}
        />
        {/* After the prompt in the DOM and drawn up on its label line, so Tab
            goes label → prompt → remove rather than stopping on the bin
            between the two fields. */}
        <div className="shrink-0">
          {confirming ? (
            <ConfirmOrKeep
              confirmLabel={`Remove ${name}`}
              keepLabel={`Keep ${name}`}
              onConfirm={onRemove}
              onKeep={onKeep}
            />
          ) : (
            // Out of the way until the row is pointed at or tabbed into: a bin
            // on every row reads as the thing each row is for.
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Remove ${name}`}
              onClick={onAskRemove}
              className="text-muted-foreground hover:text-foreground"
            >
              <Trash2 className="size-3.5" />
            </Button>
          )}
        </div>
      </div>
    </>
  );
}
