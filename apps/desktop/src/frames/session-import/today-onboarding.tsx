import { BotFlow } from "@/components/onboarding/Onboarding";

export const frame = { id: "ivWOm", title: "Today · Onboarding import", width: 1280, height: 800 };

// Frames take no fixtures file, so this one hands Mirror's Tauri stand-in its answers.
const IMPORTS = [
  { path: "/Users/maya/code/pennant", name: "pennant", attached: true, agents: [{ harness: "claude_code", count: 20 }, { harness: "codex", count: 6 }] },
  { path: "/Users/maya/code/ledger-api", name: "ledger-api", attached: false, agents: [{ harness: "claude_code", count: 12 }, { harness: "pi", count: 3 }] },
  { path: "/Users/maya/code/invoice-pdf", name: "invoice-pdf", attached: false, agents: [{ harness: "codex", count: 2 }] },
  { path: "/Users/maya/code/site", name: "site", attached: true, agents: [{ harness: "claude_code", count: 8 }] },
  { path: "/Users/maya/code/dunning", name: "dunning", attached: false, agents: [{ harness: "pi", count: 1 }, { harness: "codex", count: 4 }] },
];
const w = window as unknown as { __mirrorFixture?: Record<string, unknown> };
w.__mirrorFixture = {
  ...w.__mirrorFixture,
  invoke: {
    import_scan: IMPORTS,
    list_bots: [{ id: "b1", name: "Dray Bot", path: "/b1", created: "2026-12-18T00:00:00Z", avatar: { shape: "round", hue: 250, colour: "white" }, welcome: "x" }],
  },
};

export default function TodayOnboarding() {
  return (
    <div className="relative flex h-200 w-full flex-col overflow-hidden">
      <BotFlow start="import" onStart={() => {}} />
    </div>
  );
}
