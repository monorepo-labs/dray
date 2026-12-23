import TrackerOffers from "@/components/trackers/TrackerOffers";
import type { Integrations } from "@/hooks/useIntegrations";

/// The Issues page before any tracker is on it.
export default function FirstTracker({ integrations, onConnected }: { integrations: Integrations; onConnected: (id: string) => void }) {
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-6 py-6">
      <div className="my-auto flex w-full max-w-md flex-col gap-5">
        <h1 className="text-lg font-medium tracking-[-0.01em]">Pick your issue tracker</h1>
        <TrackerOffers integrations={integrations} onConnected={onConnected} />
      </div>
    </div>
  );
}
