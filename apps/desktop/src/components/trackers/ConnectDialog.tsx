import { useEffect, useId, useRef, useState } from "react";

import { openUrl } from "@tauri-apps/plugin-opener";
import { ExternalLink } from "lucide-react";

import { IconTile } from "@/components/settings/SettingsCard";
import TrackerIcon from "@/components/TrackerIcon";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import Spinner from "@/components/ui/spinner";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type { Integrations } from "@/hooks/useIntegrations";
import { installListing } from "@/lib/pluginMarket";
import { keepCaret } from "@/lib/secretKeys";
import { pluginMaker, type TrackerOffer } from "@/lib/trackerOffers";
import { fieldUrl, trackerPlugin, useTrackerPlugins } from "@/lib/trackerPlugins";
import { LOCAL } from "@/lib/transport";
import type { PluginListing, PluginMaker, TrackerField } from "@/types/events";

/// Linear's sign-in in a plugin's shape, so one form serves both.
const LINEAR: TrackerField[] = [
  { id: "key", label: "API key", secret: true, optional: false, url: "https://linear.app/settings/account/security" },
];

const CLIS = {
  github: { login: "gh auth login", docs: "https://cli.github.com" },
  gitlab: { login: "glab auth login", docs: "https://gitlab.com/gitlab-org/cli#installation" },
};
type Cli = keyof typeof CLIS;
const isCli = (id: string): id is Cli => id in CLIS;

/// The one place a tracker is signed in to, raised over whichever page asked.
/// A plugin says who made it, and one not here yet is added before it asks for
/// anything.
export default function ConnectDialog({
  offer,
  integrations,
  onClose,
  onConnected,
}: {
  offer: Pick<TrackerOffer, "id" | "name" | "listing"> | null;
  integrations: Integrations;
  onClose: () => void;
  onConnected?: () => void;
}) {
  useTrackerPlugins();
  const [adding, setAdding] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const plugin = offer && trackerPlugin(offer.id);
  const fields = !offer ? null : offer.id === "linear" ? LINEAR : (plugin?.fields ?? null);
  const busy = adding || integrations.busy;
  // The plugin's fields arrive while the dialog is already open. A field that
  // kept focus through a check keeps it.
  const step = !offer ? null : isCli(offer.id) ? "cli" : fields ? "form" : "add";
  useEffect(() => {
    if (!busy && !body.current?.querySelector("[data-slot=input]:focus")) focusEmpty(body.current);
  }, [step, busy]);
  if (!offer) return null;

  const done = () => {
    onConnected?.();
    onClose();
  };
  const add = async (listing: PluginListing) => {
    setAdding(true);
    setFailed(null);
    try {
      await installListing(listing, LOCAL);
      await integrations.read();
    } catch (e) {
      setFailed(String(e));
    } finally {
      setAdding(false);
    }
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent
        ref={body}
        aria-describedby={undefined}
        showClose={!busy}
        dismissible={!busy}
        onOpenAutoFocus={(e) => {
          e.preventDefault();
          focusEmpty(e.currentTarget as HTMLElement);
        }}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <IconTile>
              <TrackerIcon tracker={offer.id} listed={offer.listing?.icon} />
            </IconTile>
            <span className="flex flex-col">
              Connect {offer.name}
              {(plugin || offer.listing) && <Maker name={offer.name} maker={pluginMaker(plugin, offer.listing)} />}
            </span>
          </DialogTitle>
        </DialogHeader>
        {step === "add" ? (
          <>
            {failed && <p className="text-ui text-destructive">{failed}</p>}
            <div className="flex justify-end gap-2">
              <Button variant="ghost" onClick={onClose} disabled={busy}>
                Cancel
              </Button>
              <Button data-main onClick={() => offer.listing && void add(offer.listing)} disabled={busy || !offer.listing}>
                {adding && <Spinner />}
                {adding ? "Adding…" : "Add and continue"}
              </Button>
            </div>
          </>
        ) : isCli(offer.id) ? (
          <CliSignIn id={offer.id} integrations={integrations} onCancel={onClose} onDone={done} />
        ) : (
          <SignInForm fields={fields ?? []} busy={busy} onCancel={onClose} onDone={done} onConnect={(given) => integrations.connect(offer.id, given)} />
        )}
      </DialogContent>
    </Dialog>
  );
}

/// Focuses the first field still empty, so a paste lands where it is wanted,
/// the last where a refusal left them all filled, and a step with none's own
/// button, so Enter goes on.
function focusEmpty(dialog: HTMLElement | null) {
  const inputs = [...(dialog?.querySelectorAll<HTMLInputElement>("[data-slot=input]:enabled") ?? [])];
  (inputs.find((f) => !f.value) ?? inputs.at(-1) ?? dialog?.querySelector<HTMLElement>("[data-main]") ?? dialog)?.focus();
}

function Maker({ name, maker }: { name: string; maker: PluginMaker | null }) {
  const source = maker?.source;
  return (
    <span className="flex h-4 items-center gap-0.5 text-xs font-normal text-muted-foreground">
      {maker ? `by ${maker.author}` : "Plugin from a folder"}
      {source && (
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label={`Open the source of the ${name} plugin`}
              className="-my-1 text-muted-foreground"
              onClick={() => void openUrl(source)}
            >
              <ExternalLink />
            </Button>
          </TooltipTrigger>
          <TooltipContent>View source</TooltipContent>
        </Tooltip>
      )}
    </span>
  );
}

/// GitHub and GitLab are read through their own CLI, so there is nothing to
/// fill in here: the reader signs that in, and this looks again.
function CliSignIn({ id, integrations, onCancel, onDone }: { id: Cli; integrations: Integrations; onCancel: () => void; onDone: () => void }) {
  const [error, setError] = useState<string | null>(null);
  const { login, docs } = CLIS[id];
  const [command] = login.split(" ");
  return (
    <div className="flex flex-col gap-4">
      <p className="text-ui">
        Run <code>{login}</code> in a terminal.{" "}
        <button type="button" className="cursor-pointer text-muted-foreground underline underline-offset-2 hover:text-foreground" onClick={() => void openUrl(docs)}>
          Get {command}
        </button>
      </p>
      {error && <p className="text-ui text-destructive">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel} disabled={integrations.busy}>
          Cancel
        </Button>
        <Button
          data-main
          disabled={integrations.busy}
          onClick={async () => {
            const missing = await integrations.recheck(id);
            setError(missing);
            if (missing === null) onDone();
          }}
        >
          {integrations.busy && <Spinner />}
          {integrations.busy ? "Checking…" : "Check again"}
        </Button>
      </div>
    </div>
  );
}

/// What a tracker asks for, one field each, with a link to the page it is found on.
export function SignInForm({
  fields,
  busy,
  onConnect,
  onCancel,
  onDone,
}: {
  fields: TrackerField[];
  busy: boolean;
  /// Answers why the tracker refused, or `null` once connected.
  onConnect: (given: Record<string, string>) => Promise<string | null>;
  onCancel: () => void;
  onDone: () => void;
}) {
  const [given, setGiven] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const missing = fields.some((f) => !f.optional && !given[f.id]?.trim());

  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={async (e) => {
        e.preventDefault();
        if (busy || missing) return;
        keepCaret(e.currentTarget);
        setError(null);
        const refused = await onConnect(given);
        setError(refused);
        if (refused === null) onDone();
      }}
    >
      {fields.map((field) => (
        <Field
          key={field.id}
          field={field}
          // Its page is built from another field, so that one comes first.
          waits={fields.some((f) => field.url?.includes(`{${f.id}}`) && !given[f.id]?.trim())}
          given={given}
          busy={busy}
          onChange={(value) => setGiven((g) => ({ ...g, [field.id]: value }))}
        />
      ))}
      {error && <p className="text-ui text-destructive">{error}</p>}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" onClick={onCancel} disabled={busy}>
          Cancel
        </Button>
        <Button type="submit" disabled={missing || busy}>
          {busy && <Spinner />}
          {busy ? "Checking…" : "Connect"}
        </Button>
      </div>
    </form>
  );
}

function Field({
  field,
  waits,
  given,
  busy,
  onChange,
}: {
  field: TrackerField;
  waits: boolean;
  given: Record<string, string>;
  busy: boolean;
  onChange: (value: string) => void;
}) {
  const id = useId();
  const url = fieldUrl(field, given);
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex h-5 items-center justify-between gap-3 text-ui">
        <label htmlFor={id}>
          {field.label}
          {field.optional && <span className="text-muted-foreground"> (optional)</span>}
        </label>
        {field.url && (
          <Button type="button" variant="ghost" size="xs" disabled={!url} className="-mr-2 text-ui text-muted-foreground" onClick={() => url && void openUrl(url)}>
            Get it
            <ExternalLink />
          </Button>
        )}
      </div>
      <Input
        id={id}
        value={given[field.id] ?? ""}
        type={field.secret ? "password" : "text"}
        autoComplete="off"
        autoCapitalize="off"
        spellCheck={false}
        disabled={waits}
        busy={busy}
        onChange={(e) => onChange(e.currentTarget.value)}
      />
    </div>
  );
}
