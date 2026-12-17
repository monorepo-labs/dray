import { openUrl } from "@tauri-apps/plugin-opener";
import { Check, Copy, Info } from "lucide-react";
import { useState, type ReactNode } from "react";

import CommandChip from "@/components/settings/CommandChip";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import Spinner from "@/components/ui/spinner";
import { useCopied } from "@/hooks/useCopied";
import { DEVICE } from "@/lib/platform";
import { agentPrompt, GUIDE, needLine, TAILSCALE_DNS_PAGE, TAILSCALE_DOWNLOAD } from "@/lib/tailscale";
import { invoke } from "@/lib/transport";
import { cn } from "@/lib/utils";
import type { TailscaleNeed } from "@/types/events";

/// What Tailscale still wants on this machine before it can serve here: one
/// line, the guide, and the button that does it where Dray can, else a page
/// or a command. The server looks again every few
/// seconds, so there is no Check again.
export default function TailscaleSetup({ need, server }: { need: TailscaleNeed; server: string }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fix = () => {
    setBusy(true);
    setError(null);
    invoke<string | null>("remote_access_fix", {}, server)
      .then((page) => (page ? openUrl(page) : undefined))
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  const open = (url: string) => () => void openUrl(url).catch(console.error);

  let action = null;
  let command: string | null = null;
  switch (need.kind) {
    case "install":
      action = need.fix ? (
        <Button variant="secondary" size="sm" disabled={busy} onClick={fix}>
          {busy && <Spinner className="size-3.5" />}
          {busy ? "Installing…" : "Install Tailscale"}
        </Button>
      ) : (
        <Button variant="secondary" size="sm" onClick={open(TAILSCALE_DOWNLOAD)}>
          Download
        </Button>
      );
      break;
    case "start":
      if (need.fix)
        action = (
          <Button variant="secondary" size="sm" disabled={busy} onClick={fix}>
            {busy && <Spinner className="size-3.5" />}
            Start Tailscale
          </Button>
        );
      break;
    case "sign_in":
      action = need.url ? (
        <Button variant="secondary" size="sm" onClick={open(need.url)}>
          Sign in
        </Button>
      ) : need.fix ? (
        <Button variant="secondary" size="sm" disabled={busy} onClick={fix}>
          {busy && <Spinner className="size-3.5" />}
          Sign in
        </Button>
      ) : null;
      if (!action) command = "sudo tailscale set --operator=$USER && sudo tailscale up";
      break;
    case "https":
      action = (
        <Button variant="secondary" size="sm" onClick={open(need.url ?? TAILSCALE_DNS_PAGE)}>
          Turn on
        </Button>
      );
      break;
    case "operator":
      command = `sudo tailscale set --operator=${need.user || "$USER"}`;
      break;
    case "taken":
      command = "tailscale serve --https=443 off";
      break;
  }
  return (
    <div className="flex flex-col gap-2">
      <div className="flex min-h-8 items-center gap-2">
        <span className={cn("min-w-0 flex-1", error && "text-destructive")}>{error ?? needLine(need)}</span>
        <TailscaleGuideButton />
        {action}
      </div>
      {command && <CommandChip command={command} />}
    </div>
  );
}

/// Tailscale's setup as numbered steps, with each platform's download: the
/// server and every device that connects must share one tailnet. The prompt
/// is for a reader who would rather have their agent do it.
export function TailscaleGuideDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const [copied, copy] = useCopied();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-96 grid-cols-[minmax(0,1fr)]">
        <DialogHeader>
          <DialogTitle>Set up Tailscale</DialogTitle>
        </DialogHeader>
        <ol className="flex flex-col gap-3">
          {GUIDE.map((step, i) => (
            <li key={step.text} className="flex gap-3 text-ui">
              <span className="flex size-5 shrink-0 items-center justify-center rounded-full bg-(--veil-raised) text-xs font-medium">
                {i + 1}
              </span>
              <span className="flex min-w-0 flex-col gap-1">
                {step.text}
                {step.links && (
                  <span className="flex flex-wrap gap-x-3 gap-y-1 text-xs">
                    {step.links.map((link) => (
                      <button
                        key={link.label}
                        type="button"
                        onClick={() => void openUrl(link.url).catch(console.error)}
                        className="cursor-pointer text-muted-foreground underline-offset-2 hover:text-foreground hover:underline"
                      >
                        {link.label}
                      </button>
                    ))}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ol>
        <Button variant="secondary" size="sm" className="justify-self-start" onClick={() => void copy(agentPrompt(DEVICE))}>
          {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
          Copy agent prompt
        </Button>
      </DialogContent>
    </Dialog>
  );
}

/// A small icon button with its name in a real tooltip. Outline glyphs both,
/// so the guide's and the prompt's sit as a pair inside the Tailscale choice.
function IconAction({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="icon-xs" aria-label={label} onClick={onClick} className="text-muted-foreground">
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

/// The info button that opens the guide, wherever Tailscale is offered.
export function TailscaleGuideButton() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconAction label="Tailscale guide" onClick={() => setOpen(true)}>
        <Info />
      </IconAction>
      <TailscaleGuideDialog open={open} onOpenChange={setOpen} />
    </>
  );
}

/// Copies a prompt for the reader's own agent: an icon with its name in a
/// tooltip, or with `labelled` a ghost button showing the name.
export function CopyPromptButton({
  prompt = agentPrompt(DEVICE),
  label = "Copy agent prompt",
  labelled = false,
}: {
  prompt?: string;
  label?: string;
  labelled?: boolean;
}) {
  const [copied, copy] = useCopied();
  const icon = copied ? <Check /> : <Copy />;
  if (labelled)
    return (
      <Button variant="ghost" size="sm" onClick={() => void copy(prompt)}>
        {icon}
        {label}
      </Button>
    );
  return (
    <IconAction label={label} onClick={() => void copy(prompt)}>
      {icon}
    </IconAction>
  );
}

/// The Tailscale choice when turning Remote on: one outlined control whose
/// body picks it, with the guide and the agent prompt riding inside, since
/// both are about setting up the way being picked. Three buttons side by
/// side, not nested: a button inside a button is not one a keyboard reaches.
export function TailscaleChoice({ icon, onPick }: { icon: ReactNode; onPick: () => void }) {
  return (
    <span className="inline-flex h-7 items-center rounded-[min(var(--radius-md),12px)] border border-border bg-card pr-0.5 dark:border-input dark:bg-input/30">
      <Button variant="ghost" size="sm" className="h-full pl-2 hover:bg-transparent dark:hover:bg-transparent" onClick={onPick}>
        {icon}
        Tailscale
      </Button>
      <TailscaleGuideButton />
      <CopyPromptButton />
    </span>
  );
}

/// The page's own way to the guide, whatever Remote is doing.
export function TailscaleGuideNote() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="cursor-pointer underline-offset-2 hover:text-foreground hover:underline"
      >
        Tailscale setup guide
      </button>
      <TailscaleGuideDialog open={open} onOpenChange={setOpen} />
    </>
  );
}
