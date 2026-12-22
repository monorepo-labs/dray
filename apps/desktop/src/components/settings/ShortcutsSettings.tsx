import { useRef, useState } from "react";
import { RectangleHorizontal, RotateCcw, Search } from "lucide-react";

import SettingsHeaderAction from "@/components/settings/headerAction";
import { Note, Notes, SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import ShortcutKeys, { DigitKeys } from "@/components/ShortcutKeys";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import {
  chordFor,
  clearChord,
  holderOf,
  resetAllChords,
  resetChord,
  setChord,
  useShortcutOverrides,
} from "@/hooks/useShortcuts";
import {
  chordFromKey,
  isReserved,
  offered,
  SHORTCUT_GROUPS,
  SHORTCUTS,
  type ShortcutId,
  shortcutLabel,
} from "@/lib/shortcuts";
import {
  anyMods,
  DIGIT_CHORDS,
  type DigitChordId,
  digitSlot,
  heldMods,
  type Mods,
  modsAfterUp,
  modsFor,
  registryHolder,
  resetAllMods,
  sameMods,
  setMods,
  usableMods,
  useAnyModsOverride,
  useMods,
} from "@/lib/digitChords";
import { HAS_ISLAND, IS_MAC } from "@/lib/platform";
import { cn } from "@/lib/utils";

/// Who already answers `mods` plus one of the first `slots` digits: another
/// digit row, or the ordinary shortcut `registryHolder` would hand the key to.
function digitClash(mods: Mods, slots: number, except?: DigitChordId): string | null {
  const row = DIGIT_CHORDS.find((c) => c.id !== except && sameMods(modsFor(c.id), mods));
  if (row) return row.label;
  const by = Array.from({ length: slots }, (_, slot) => registryHolder(mods, slot)).find(
    (id) => id !== null,
  );
  return by ? shortcutLabel(by) : null;
}

/// The digit row an ordinary chord would land on. A recorded chord's `meta`
/// is ⌘ or ⌃ alike, and `useHotkey` answers both, so the keys actually
/// pressed are checked beside the accelerator they are stored as.
function digitRowFor(e: KeyboardEvent, chord: { meta: boolean; alt: boolean; shift: boolean }) {
  const slot = digitSlot(e.code);
  if (slot === null) return null;
  const stored = { meta: IS_MAC && chord.meta, ctrl: !IS_MAC && chord.meta, alt: chord.alt, shift: chord.shift };
  return (
    DIGIT_CHORDS.find(
      (c) =>
        slot < c.slots &&
        (sameMods(modsFor(c.id), stored) || sameMods(modsFor(c.id), heldMods(e))),
    ) ?? null
  );
}

/// One row for a modifier set bound over a run of digits.
///
/// Records modifiers alone: everything held is collected, and the set is taken
/// the moment the last key comes up, since with no digit to press there is no
/// other keystroke that could say "done".
function DigitRow({ id, label, slots }: { id: DigitChordId; label: string; slots: number }) {
  const mods = useMods(id);
  const [recording, setRecording] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const peak = useRef<Mods | null>(null);
  const fallback = DIGIT_CHORDS.find((c) => c.id === id)!.mods;
  const stop = () => {
    peak.current = null;
    setRecording(false);
  };
  return (
    <div className="flex flex-col gap-1 py-1 pr-2 pl-3">
      <div className="flex min-h-7 items-center justify-between gap-4">
        <span className="text-ui">{label}</span>
        <span className="flex items-center gap-0.5">
          {!sameMods(mods, fallback) && (
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label="Reset to default"
                  onClick={() => {
                    const by = digitClash(fallback, slots, id);
                    if (by) return setRefused(`Default is used by ${by}.`);
                    setMods(id, null);
                    setRefused(null);
                  }}
                >
                  <RotateCcw />
                </Button>
              </TooltipTrigger>
              <TooltipContent side="left">Reset to default</TooltipContent>
            </Tooltip>
          )}
          <button
            type="button"
            aria-label={recording ? `Press modifiers for ${label}` : `Change shortcut for ${label}`}
            className={cn(
              "flex h-6 cursor-pointer items-center rounded-md px-1 outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
              recording && "bg-muted",
            )}
            onClick={(e) => {
              e.currentTarget.focus();
              setRecording(true);
              setRefused(null);
            }}
            onBlur={stop}
            onKeyDown={(e) => {
              if (!recording) return;
              e.preventDefault();
              e.stopPropagation();
              if (e.key === "Escape") return stop();
              const held = heldMods(e.nativeEvent);
              const p = peak.current;
              peak.current = p
                ? { meta: p.meta || held.meta, ctrl: p.ctrl || held.ctrl, alt: p.alt || held.alt, shift: p.shift || held.shift }
                : held;
            }}
            onKeyUp={(e) => {
              const next = peak.current;
              if (!recording || !next || anyMods(modsAfterUp(e.nativeEvent))) return;
              e.preventDefault();
              e.stopPropagation();
              peak.current = null;
              // Off a Mac the OS owns Win or Super plus a digit, so those go unsuggested.
              if (!usableMods(next)) return setRefused(IS_MAC ? "Hold ⌘, ⌃ or ⌥." : "Hold Ctrl or Alt.");
              const by = digitClash(next, slots, id);
              if (by) return setRefused(`Already used by ${by}.`);
              setMods(id, next);
              setRefused(null);
              setRecording(false);
            }}
          >
            {recording ? (
              <span className="text-ui text-muted-foreground">Hold modifiers, then let go…</span>
            ) : (
              <DigitKeys id={id} />
            )}
          </button>
        </span>
      </div>
      {refused && <p className="text-xs text-destructive">{refused}</p>}
      {/* ⌘⇧3/4/5 never reach the app. */}
      {IS_MAC && mods.meta && mods.shift && !mods.ctrl && !mods.alt && slots >= 3 && (
        <p className="text-xs text-muted-foreground">macOS keeps ⌘ Shift 3, 4 and 5 for screenshots.</p>
      )}
    </div>
  );
}

/// Every shortcut, grouped, each rebindable in place.
///
/// Click the caps and the next chord pressed is the binding; Esc backs out. A
/// chord another action already holds is refused with that action's name
/// rather than taken — two handlers firing on one press is the collision this
/// tab exists to stop, and silently unbinding the other is worse than a
/// refusal. Overlaps the app itself gates by context are one id, so they never
/// trip it.
///
/// The recorder is a button, and it stops the keystroke at itself: every
/// `useHotkey` listens on `document`, so without that the chord being recorded
/// would also fire whatever it currently means.
///
/// Remove is Backspace inside the recorder, where Reset is a button, because
/// they mean opposite things: removing leaves the action with no chord at all,
/// where resetting puts back what this build ships. Removing that quietly
/// restored the default would hand the key back to whatever the reader was
/// clearing it for — the clash is usually with something outside Dray, and the
/// default is what clashes. A cross per row was the first shape and read as
/// noise down a column of keycaps; the recorder already owns "what is this
/// key", so emptying it lives there, named in its own prompt.
export default function ShortcutsSettings({ onOpenIsland }: { onOpenIsland: () => void }) {
  const overrides = useShortcutOverrides();
  const [recording, setRecording] = useState<ShortcutId | null>(null);
  const [refused, setRefused] = useState<{ id: ShortcutId; reason: string } | null>(null);
  const digitsMoved = useAnyModsOverride();
  const anyOverride = Object.keys(overrides).length > 0 || digitsMoved;
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const matches = (label: string, group: string) =>
    !q || label.toLowerCase().includes(q) || group.toLowerCase().includes(q);
  const shown = SHORTCUT_GROUPS.map((group) => ({
    group,
    rows: SHORTCUTS.filter((s) => s.group === group && matches(s.label, group) && offered(s.id)),
    digits: DIGIT_CHORDS.filter((c) => c.group === group && matches(c.label, group)),
  })).filter((g) => g.rows.length + g.digits.length > 0);
  const islandShown = HAS_ISLAND && matches("Open Dray Island", "Dray Island");

  return (
    <>
      {anyOverride && (
        <SettingsHeaderAction>
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto pl-2 text-muted-foreground"
            onClick={() => {
              resetAllChords();
              resetAllMods();
            }}
          >
            <RotateCcw />
            Reset all to defaults
          </Button>
        </SettingsHeaderAction>
      )}
      <div className="relative">
      <Search aria-hidden className="pointer-events-none absolute top-1/2 left-3 size-3.5 -translate-y-1/2 text-muted-foreground" />
      <Input
        className="pl-8"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        // Escape empties the field first; the page's own Escape listener
        // honours `defaultPrevented`, so leaving takes a second press.
        onKeyDown={(e) => {
          if (e.key === "Escape" && query) {
            e.preventDefault();
            setQuery("");
          }
        }}
        placeholder="Search shortcuts"
        aria-label="Search shortcuts"
        spellCheck={false}
      />
      </div>
      {shown.length === 0 && !islandShown && <p className="px-1 text-ui text-muted-foreground">No shortcut matches.</p>}
      {shown.map(({ group, rows, digits }) => (
        <SettingsSection key={group} title={group}>
          <SettingsCard>
          {rows.map(({ id, label }) => (
            // The hovered row takes the sidebar's hover fill, so the eye can
            // follow one label across to its keys. Dimming the rest was tried
            // and flickered as the pointer crossed the gaps between rows.
            <div key={id} className="flex flex-col gap-1 py-1 pr-2 pl-3">
              <div className="flex min-h-7 items-center justify-between gap-4">
                <span className="text-ui">{label}</span>
                <span className="flex items-center gap-0.5">
                  {id in overrides && (
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <Button
                          variant="ghost"
                          size="icon-xs"
                          aria-label="Reset to default"
                          onClick={() => {
                            const by = resetChord(id);
                            setRefused(
                              by ? { id, reason: `Default is used by ${shortcutLabel(by)}.` } : null,
                            );
                          }}
                        >
                          <RotateCcw />
                        </Button>
                      </TooltipTrigger>
                      <TooltipContent side="left">Reset to default</TooltipContent>
                    </Tooltip>
                  )}
                  <button
                    type="button"
                    aria-label={
                      recording === id ? `Press keys for ${label}` : `Change shortcut for ${label}`
                    }
                    className={cn(
                      // Sized to its caps, not a minimum width: centred in a
                      // fixed box, a short chord left a wider gap to the reset
                      // button beside it than a long one did.
                      "flex h-6 cursor-pointer items-center rounded-md px-1 outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
                      recording === id && "bg-muted",
                    )}
                    // Focused by hand: WebKit does not focus a button on click,
                    // so without this the keydown below never arrives and the
                    // row sits at "Press keys…" hearing nothing.
                    onClick={(e) => {
                      e.currentTarget.focus();
                      setRecording(id);
                      setRefused(null);
                    }}
                    onBlur={() => setRecording((r) => (r === id ? null : r))}
                    onKeyDown={(e) => {
                      if (recording !== id) return;
                      e.preventDefault();
                      e.stopPropagation();
                      if (e.key === "Escape") {
                        setRefused(null);
                        return setRecording(null);
                      }
                      // Bare Backspace is never a chord (`chordFromKey` refuses
                      // it), so it is free to mean "no chord at all".
                      if (
                        (e.key === "Backspace" || e.key === "Delete") &&
                        !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey
                      ) {
                        clearChord(id);
                        setRefused(null);
                        return setRecording(null);
                      }
                      const chord = chordFromKey(e);
                      if (!chord) return;
                      if (isReserved(chord))
                        return setRefused({ id, reason: "Reserved for a system shortcut." });
                      const by = holderOf(chord, id);
                      if (by) return setRefused({ id, reason: `Already used by ${shortcutLabel(by)}.` });
                      const row = digitRowFor(e.nativeEvent, chord);
                      if (row) return setRefused({ id, reason: `Already used by ${row.label}.` });
                      setChord(id, chord);
                      // Or the last refusal stays drawn under the chord that
                      // was just accepted.
                      setRefused(null);
                      setRecording(null);
                    }}
                  >
                    {recording === id ? (
                      <span className="text-ui text-muted-foreground">
                        {chordFor(id) === null ? "Press keys…" : `Press keys, ${IS_MAC ? "⌫" : "Backspace"} to remove`}
                      </span>
                    ) : chordFor(id) === null ? (
                      // `ShortcutKeys` draws nothing for an unbound id, which
                      // leaves the recorder an empty box nothing invites a click
                      // on — and no way back to a binding.
                      <span className="text-ui text-muted-foreground">Not set</span>
                    ) : (
                      <ShortcutKeys ids={[id]} />
                    )}
                  </button>
                </span>
              </div>
              {refused?.id === id && (
                <p className="text-xs text-destructive">{refused.reason}</p>
              )}
            </div>
          ))}
          {digits.map((c) => (
            <DigitRow key={c.id} id={c.id} label={c.label} slots={c.slots} />
          ))}
          </SettingsCard>
        </SettingsSection>
      ))}
      {islandShown && (
        <Notes>
          <Note icon={<RectangleHorizontal />}>
            {/* Off a Mac the screenshot key is fixed, so only the open key is a pick. */}
            {IS_MAC ? "Dray Island's open and screenshot keys are under" : "Dray Island's open key is under"}{" "}
            <button
              type="button"
              onClick={onOpenIsland}
              className="cursor-pointer text-foreground underline-offset-4 hover:underline"
            >
              Island
            </button>
          </Note>
        </Notes>
      )}
    </>
  );
}
