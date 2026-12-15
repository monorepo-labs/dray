import { Check, ChevronDown } from "lucide-react";
import { useEffect, useState } from "react";

import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { inputClassName } from "@/components/ui/input";
import { harnessOfSignIn, type SignInAgent } from "@/lib/cloudBots";
import { invoke, LOCAL } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { AuthOption, Harness, SignInChoices } from "@/types/events";

/// A sign-in form field: label above the control where the form is narrow (a
/// dialog), beside it where there is room (the Agents page).
export const FIELD = "flex flex-col gap-1.5 @md:flex-row @md:gap-3";
export const FIELD_LABEL = "text-ui text-muted-foreground @md:w-20 @md:shrink-0";

/// A labelled dropdown over a fixed list.
export function Picker({
  label,
  value,
  placeholder,
  items,
  onPick,
}: {
  label: string;
  value: string | null;
  placeholder: string;
  items: { id: string; label: string }[];
  onPick: (id: string) => void;
}) {
  const current = items.find((item) => item.id === value);

  return (
    <label className={cn(FIELD, "@md:items-center")}>
      <span className={FIELD_LABEL}>{label}</span>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button variant="secondary" size="sm" className="min-w-0 flex-1 justify-between">
            <span className={cn("truncate", !current && "text-muted-foreground")}>{current?.label ?? placeholder}</span>
            <ChevronDown className="size-3.5 shrink-0" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="z-[1030] max-h-64 overflow-y-auto">
          {items.map((item) => (
            <DropdownMenuItem key={item.id} onSelect={() => onPick(item.id)}>
              {item.id === value && <Check className="size-3.5" />}
              {item.label}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </label>
  );
}

/// How to sign in: one radio per way in. A radiogroup rather than a dropdown,
/// since the hints under each are the point on the Agents page — one of them is
/// about how the reader gets billed. Drawn only where there is more than one.
export function MethodChoice({
  options,
  value,
  onPick,
  currentAuth = null,
  hints = true,
}: {
  options: AuthOption[];
  value: string | null;
  onPick: (id: string) => void;
  /// The method already in use, marked on its row.
  currentAuth?: string | null;
  hints?: boolean;
}) {
  if (options.length < 2) return null;
  return (
    <div className={FIELD}>
      <span className={cn(FIELD_LABEL, "@md:pt-1.5")}>Method</span>
      <div role="radiogroup" aria-label="Sign-in method" className="flex min-w-0 flex-1 flex-col gap-1">
        {options.map((option) => (
          <button
            key={option.id}
            type="button"
            role="radio"
            aria-checked={option.id === value}
            onClick={() => onPick(option.id)}
            className={cn(
              "flex items-start gap-2 rounded-lg px-2 py-1.5 text-left",
              option.id === value ? "bg-muted" : "hover:bg-muted/50",
            )}
          >
            <span
              aria-hidden
              className={cn(
                "mt-1 size-3 shrink-0 rounded-full border",
                option.id === value ? "border-[4px] border-foreground" : "border-border",
              )}
            />
            <span className="min-w-0">
              <span className="block text-ui text-foreground">
                {option.label}
                {/* A preselected dot says "this is picked", not "this is what
                    you have". */}
                {option.id === currentAuth && <span className="text-muted-foreground"> · in use</span>}
              </span>
              {hints && option.hint && <span className="block text-ui text-muted-foreground">{option.hint}</span>}
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

/// The key, masked, with autofill off: a password manager filling or keeping
/// it is the one thing these forms promise not to do.
export function KeyField({
  value,
  onChange,
  placeholder = "API key",
  autoFocus = false,
}: {
  value: string;
  onChange: (key: string) => void;
  placeholder?: string;
  autoFocus?: boolean;
}) {
  return (
    <label className={cn(FIELD, "@md:items-center")}>
      <span className={FIELD_LABEL}>Key</span>
      <input
        type="password"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        aria-label="API key"
        className={cn(inputClassName, "min-w-0 flex-1")}
        autoComplete="off"
        spellCheck={false}
        autoFocus={autoFocus}
      />
    </label>
  );
}

const EMPTY: SignInChoices = { options: [], providers: [] };
const cache = new Map<Harness, SignInChoices>();

/// The ways in a sign-in offers for `harness`: its own login first, then any
/// key route. Asked of this app's own server, which is this build: the list
/// is the same on every machine. None where the ask fails.
export async function signInChoices(harness: Harness): Promise<SignInChoices> {
  const known = cache.get(harness);
  if (known) return known;
  const next = await invoke<SignInChoices>("agent_sign_in_choices", { harness }, LOCAL).catch(() => EMPTY);
  if (next !== EMPTY) cache.set(harness, next);
  return next;
}

/// [signInChoices] for a sign-in's agent, gh's being none.
export function useSignInChoices(agent: SignInAgent | Harness | null): SignInChoices {
  const harness = agent ? (agent === "claude" || agent === "gh" ? harnessOfSignIn(agent) : (agent as Harness)) : null;
  const [choices, setChoices] = useState<SignInChoices>(() => (harness && cache.get(harness)) || EMPTY);
  useEffect(() => {
    if (!harness) return setChoices(EMPTY);
    let live = true;
    setChoices(cache.get(harness) ?? EMPTY);
    void signInChoices(harness).then((next) => live && setChoices(next));
    return () => {
      live = false;
    };
  }, [harness]);
  return choices;
}

/// One sign-in's pick between the agent's own login and an API key, with the
/// provider and key the second asks for. `method` null is the login.
export type KeyPick = { method: AuthOption | null; provider: string | null; key: string };

/// The Agents page's method choice, for a dialog that signs an agent in:
/// labels only, the login first, then the key with its provider where the
/// agent asks for one. Draws nothing where the login is the only way in.
export function SignInChoice({
  choices,
  pick,
  onPick,
}: {
  choices: SignInChoices;
  pick: KeyPick;
  onPick: (next: KeyPick) => void;
}) {
  if (choices.options.length < 2) return null;
  const value = pick.method?.id ?? choices.options[0].id;
  return (
    <div className="@container flex flex-col gap-3">
      <MethodChoice
        options={choices.options}
        value={value}
        hints={false}
        onPick={(id) => {
          const option = choices.options.find((o) => o.id === id);
          onPick({ ...pick, method: option?.needsKey ? option : null });
        }}
      />
      {pick.method && choices.providers.length > 0 && (
        <Picker
          label="Provider"
          value={pick.provider}
          placeholder="Pick a provider"
          items={choices.providers}
          onPick={(provider) => onPick({ ...pick, provider })}
        />
      )}
      {pick.method && <KeyField value={pick.key} onChange={(key) => onPick({ ...pick, key })} autoFocus />}
    </div>
  );
}

export const NO_KEY: KeyPick = { method: null, provider: null, key: "" };

/// Whether `pick` has what saving its key needs.
export const keyReady = (choices: SignInChoices, pick: KeyPick) =>
  !!pick.method && pick.key.trim().length > 0 && (choices.providers.length === 0 || !!pick.provider);
