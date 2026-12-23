import React from "react";
import ReactDOM from "react-dom/client";

import { PluginMarket } from "@/components/settings/PluginMarket";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import type { PluginListing } from "@/types/events";
import "../App.css";

/// The marketplace row and the dialog Install opens, with the listing faked.
/// Install itself fails here on purpose, which shows the dialog's error line.
const listing = (name: string, title: string, description: string): PluginListing => ({
  name,
  title,
  description,
  kind: "issues",
  author: "monorepo-labs",
  repo: "monorepo-labs/dray-plugins",
  commit: "0000000000000000000000000000000000000000",
  path: name,
  version: "1.0.0",
  icon: null,
  archive: "",
  sha256: "",
  installs: 42,
});

const LISTINGS = [
  listing("jira", "Jira", "Read and file Jira issues."),
  listing("trello", "Trello", "Read and file Trello cards."),
];

function answer(cmd: string): unknown {
  if (cmd === "plugin_listings") return LISTINGS;
  if (cmd === "plugin_add") throw "Couldn't download the plugin. Check your connection and try again.";
  return [];
}

(window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {
  invoke: async (cmd: string, args: { cmd?: string }) => answer(cmd === "server_invoke" ? args.cmd! : cmd),
  transformCallback: () => 0,
};

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <TooltipProvider>
      <div className="flex min-h-screen flex-col gap-8 bg-background p-10 text-foreground">
        <DemoThemeBar />
        <div className="w-[640px]">
          <PluginMarket kind="issues" onConnect={() => {}} />
        </div>
      </div>
    </TooltipProvider>
  </React.StrictMode>,
);
