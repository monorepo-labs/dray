import React, { useState } from "react";
import ReactDOM from "react-dom/client";

import { DRAY_ICONS, ICON_CATEGORIES } from "@/components/DrayIcons";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import "../App.css";

/// Dray's own icon set, searchable and filtered by category. Internal: a dev
/// server page, never in the build.
function Demo() {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string | null>(null);
  const q = query.trim().toLowerCase();
  const shown = DRAY_ICONS.filter(
    (i) => (!category || i.category === category) && (!q || i.name.includes(q) || i.category.toLowerCase().includes(q)),
  );
  return (
    <TooltipProvider>
      <div className="min-h-screen p-8">
        <DemoThemeBar />
        <div className="mx-auto max-w-5xl">
          <div className="mb-6 flex flex-wrap items-center gap-2">
            <Input
              autoFocus
              placeholder="Search icons"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              className="w-56"
            />
            {[null, ...ICON_CATEGORIES].map((c) => (
              <Button
                key={c ?? "all"}
                size="sm"
                variant={category === c ? "secondary" : "ghost"}
                onClick={() => setCategory(c)}
              >
                {c ?? "All"}
              </Button>
            ))}
            <span className="ml-auto text-ui text-muted-foreground">{shown.length}</span>
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(112px,1fr))] gap-2">
            {shown.map(({ name, Icon }) => (
              <div key={name} className="flex flex-col items-center gap-3 rounded-[8px] px-2 pt-5 pb-3 hover:bg-(--fill-soft)">
                <Icon className="size-6 text-foreground" />
                <span className="text-[12px] text-muted-foreground">{name}</span>
              </div>
            ))}
          </div>
          {!shown.length && <p className="text-ui text-muted-foreground">No icons match.</p>}
        </div>
      </div>
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
