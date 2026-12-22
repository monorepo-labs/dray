import { useId, useState } from "react";

import { openUrl } from "@tauri-apps/plugin-opener";

import TrackerIcon from "@/components/TrackerIcon";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { fieldUrl, trackerName, trackerPlugin } from "@/lib/trackerPlugins";
import type { IssueTracker, TrackerField } from "@/types/events";

/// The issues page's pane for a tracker plugin nobody has signed in to: a field
/// for each thing the plugin asks for, each with a link straight to the page
/// it is found on. Linear's pane, for a tracker that needs more than one key.
export default function TrackerConnect({
  tracker,
  onConnect,
  busy,
}: {
  tracker: IssueTracker;
  /// Answers why the tracker refused, or `null` once connected.
  onConnect: (id: string, fields: Record<string, string>) => Promise<string | null>;
  busy: boolean;
}) {
  const [given, setGiven] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const plugin = trackerPlugin(tracker);
  if (!plugin) return null;

  const missing = plugin.fields.some((f) => !f.optional && !given[f.id]?.trim());

  return (
    <div className="flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-6 py-6">
      <form
        className="my-auto flex w-full max-w-sm flex-col gap-4"
        onSubmit={async (e) => {
          e.preventDefault();
          setError(null);
          setError(await onConnect(plugin.id, given));
        }}
      >
        <p className="flex items-center gap-2 text-ui font-medium">
          <TrackerIcon tracker={tracker} />
          Connect {trackerName(tracker)}
        </p>
        {plugin.fields.map((field) => (
          <Field
            key={field.id}
            field={field}
            fields={plugin.fields}
            given={given}
            onChange={(value) => setGiven((g) => ({ ...g, [field.id]: value }))}
          />
        ))}
        {error && <p className="text-ui text-destructive">{error}</p>}
        <Button type="submit" className="h-9 self-start" disabled={busy || missing}>
          {busy ? "Connecting…" : "Connect"}
        </Button>
      </form>
    </div>
  );
}

function Field({
  field,
  fields,
  given,
  onChange,
}: {
  field: TrackerField;
  fields: TrackerField[];
  given: Record<string, string>;
  onChange: (value: string) => void;
}) {
  const id = useId();
  const url = fieldUrl(field, given);
  // Its page is built from another field, so it says which one comes first.
  const first = fields.find((f) => field.url?.includes(`{${f.id}}`) && !given[f.id]?.trim());

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-baseline justify-between gap-3">
        <label htmlFor={id} className="text-ui">
          {field.label}
          {field.optional && <span className="text-muted-foreground"> (optional)</span>}
        </label>
        {url ? (
          <button
            type="button"
            className="shrink-0 text-ui text-muted-foreground underline underline-offset-2 hover:text-foreground"
            onClick={() => void openUrl(url)}
          >
            Get it
          </button>
        ) : (
          first && <span className="shrink-0 text-ui text-muted-foreground">Fill in {first.label} first</span>
        )}
      </div>
      <Input
        id={id}
        value={given[field.id] ?? ""}
        type={field.secret ? "password" : "text"}
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        placeholder={field.placeholder ?? undefined}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
      {field.help && <p className="text-ui text-muted-foreground">{field.help}</p>}
    </div>
  );
}
