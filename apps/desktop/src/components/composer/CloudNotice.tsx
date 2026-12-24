import { X } from "lucide-react";

import Orb from "@/components/Orb";
import { Button } from "@/components/ui/button";
import type { PlaceStep } from "@/lib/cloud";

const SAID: Record<PlaceStep, (machine: string) => [string, string]> = {
  starting: (machine) => [`Starting a ${machine}`, "This can take a minute. The task goes when it's up."],
  cloning: (machine) => [`Cloning onto its ${machine}`, "The task goes once the clone lands."],
};

/// A new task getting its own cloud machine, or one on the reader's own
/// sandbox account, named by its provider. Sits where `BoatNotice` does, in
/// the same shape.
export function CloudNotice({ step, provider = null }: { step: PlaceStep; provider?: string | null }) {
  const [title, detail] = SAID[step](provider ? `${provider} machine` : "cloud machine");
  return (
    <div className="mb-2 flex min-h-7 items-center gap-2 px-1">
      <span className="flex size-5 shrink-0 items-center justify-center text-muted-foreground">
        <Orb state="searching" variant="lighthouse" speed={3} label={title} />
      </span>
      <p className="min-w-0 flex-1 truncate text-ui text-foreground">
        {title}
        <span className="text-muted-foreground">
          {" · "}
          {detail}
        </span>
      </p>
    </div>
  );
}

/// A cloud step that failed — no machine started, a clone or a resume that
/// didn't land — said in full, with Retry sending the composer's text again.
export function CloudFailedNotice({
  message,
  onRetry,
  onDismiss,
}: {
  message: string;
  onRetry: () => void;
  onDismiss: () => void;
}) {
  return (
    <div className="mb-2 flex min-h-7 items-start gap-2 px-1">
      <p className="min-w-0 flex-1 py-1 text-ui break-words text-destructive">{message}</p>
      <Button type="button" variant="secondary" size="sm" onClick={onRetry}>
        Retry
      </Button>
      <button
        type="button"
        onClick={onDismiss}
        aria-label="Dismiss"
        className="mt-1.5 shrink-0 rounded p-0.5 text-destructive opacity-70 transition-opacity hover:opacity-100"
      >
        <X className="size-3.5" strokeWidth={2} />
      </button>
    </div>
  );
}

/// A new Cloud task in a project whose base isn't built: it can start anyway,
/// on a bare machine, or the reader sets the project up first (P5).
export function CloudSetupNotice({
  project,
  onStartAnyway,
  onSetUp,
}: {
  project: string;
  onStartAnyway: () => void;
  onSetUp: () => void;
}) {
  return (
    <div className="mb-2 flex min-h-7 items-center gap-2 px-1">
      <span className="flex size-5 shrink-0 items-center justify-center text-muted-foreground">
        <svg viewBox="0 0 24 24" aria-hidden className="size-3.5" fill="none" stroke="currentColor" strokeWidth="2">
          <rect x="3" y="4" width="18" height="16" rx="3" />
          <path d="M3 9h18" />
          <circle cx="12" cy="14.5" r="1.4" fill="currentColor" stroke="none" />
        </svg>
      </span>
      <p className="min-w-0 flex-1 truncate text-ui text-foreground">
        {project}
        <span className="text-muted-foreground"> · not set up for Cloud</span>
      </p>
      <Button type="button" variant="ghost" size="sm" onClick={onStartAnyway}>
        Start anyway
      </Button>
      <Button type="button" size="sm" onClick={onSetUp}>
        Set up
      </Button>
    </div>
  );
}
