import { Check, Copy } from "lucide-react";
import React, { useEffect, useRef, useState } from "react";
import ReactDOM from "react-dom/client";

import { DRAY_ICONS, ICON_CATEGORIES } from "@/components/DrayIcons";
import AppShell from "@/components/layout/AppShell";
import { SettingsCard, SettingsSection } from "@/components/settings/SettingsCard";
import TabButton from "@/components/TabButton";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import { cn } from "@/lib/utils";
import "../App.css";

type Entry = (typeof DRAY_ICONS)[number];

const component = (name: string) => name.replace(/(^|-)(\w)/g, (_, __, c: string) => c.toUpperCase()) + "Icon";
const SIZES = [14, 16, 20, 24, 32];

/// Copies `text` and says so for a moment, keyed so only what was copied flips.
function useCopy() {
  const [copied, setCopied] = useState<string | null>(null);
  const timer = useRef<number>(undefined);
  const copy = (text: string) => {
    // The session browser has no clipboard; still show what was picked.
    navigator.clipboard?.writeText(text).catch(() => {});
    setCopied(text);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(null), 1600);
  };
  return { copied, copy };
}

function Tile({ entry, selected, onPick }: { entry: Entry; selected: boolean; onPick: () => void }) {
  const { name, Icon } = entry;
  return (
    <button
      type="button"
      onClick={onPick}
      aria-pressed={selected}
      className={cn(
        "flex h-24 cursor-pointer flex-col items-center justify-center gap-3 rounded-lg outline-none transition-colors focus-visible:ring-3 focus-visible:ring-ring/50",
        selected ? "bg-foreground/10 text-foreground" : "text-foreground/85 hover:bg-foreground/5 hover:text-foreground",
      )}
    >
      <Icon className="size-6" />
      <span className={cn("max-w-full truncate px-2 text-xs", selected ? "text-foreground" : "text-muted-foreground")}>
        {name}
      </span>
    </button>
  );
}

function Detail({ entry, copied, copy }: { entry: Entry; copied: string | null; copy: (t: string) => void }) {
  const { name, category, Icon } = entry;
  const jsx = `<${component(name)} />`;
  const CopyRow = ({ label, text }: { label: string; text: string }) => (
    <Button variant="ghost" size="sm" onClick={() => copy(text)} className="w-full justify-between font-mono text-xs">
      <span className="truncate">{label}</span>
      {copied === text ? <Check className="text-accent-add" /> : <Copy className="text-muted-foreground" />}
    </Button>
  );
  return (
    <aside className="flex w-72 flex-col gap-4 overflow-y-auto p-4">
      <div className="flex aspect-square items-center justify-center rounded-xl bg-card">
        <Icon className="size-24" />
      </div>
      <div className="flex flex-col gap-1 px-1">
        <h2 className="text-lg font-medium tracking-[-0.01em]">{name}</h2>
        <span className="text-xs text-muted-foreground">{category}</span>
      </div>
      <SettingsSection title="Sizes">
        <SettingsCard className="flex-row divide-y-0 justify-between px-4 py-4">
          {SIZES.map((s) => (
            <div key={s} className="flex flex-col items-center justify-end gap-2">
              <Icon style={{ width: s, height: s }} />
              <span className="text-xs text-muted-foreground">{s}</span>
            </div>
          ))}
        </SettingsCard>
      </SettingsSection>
      <SettingsSection title="Copy">
        <SettingsCard className="p-1">
          <CopyRow label={name} text={name} />
          <CopyRow label={jsx} text={jsx} />
        </SettingsCard>
      </SettingsSection>
    </aside>
  );
}

/// Dray's own icon set as a page of the app: categories down the sidebar the
/// way Settings lists its groups, the set on the sheet, the picked icon beside
/// it. Internal: a dev server page, never in the build.
function Demo() {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string | null>(null);
  const [picked, setPicked] = useState<Entry>(DRAY_ICONS[0]);
  const { copied, copy } = useCopy();

  // `/` to search from anywhere, as in a docs site.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "/" || document.activeElement?.tagName === "INPUT") return;
      e.preventDefault();
      document.getElementById("icon-search")?.focus();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  const q = query.trim().toLowerCase();
  const matches = DRAY_ICONS.filter((i) => !q || i.name.includes(q) || component(i.name).toLowerCase().includes(q));
  const groups = ICON_CATEGORIES.filter((c) => !category || c === category)
    .map((c) => [c, matches.filter((i) => i.category === c)] as const)
    .filter(([, icons]) => icons.length);
  const count = (c: string | null) => matches.filter((i) => !c || i.category === c).length;

  const sidebar = (
    <aside className="flex min-h-0 w-60 shrink-0 flex-col gap-3 overflow-y-auto px-2">
      <Input
        id="icon-search"
        autoFocus
        placeholder="Search icons"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      <div role="tablist" aria-label="Categories" aria-orientation="vertical" className="flex flex-col gap-px">
        {[null, ...ICON_CATEGORIES].map((c) => {
          const Lead = (c ? DRAY_ICONS.find((i) => i.category === c)! : DRAY_ICONS.find((i) => i.name === "integrations")!).Icon;
          return (
            <TabButton
              key={c ?? "all"}
              role="tab"
              aria-selected={category === c}
              active={category === c}
              onClick={() => setCategory(c)}
              className="flex h-7 cursor-pointer items-center gap-1.5 px-1.5 text-left"
            >
              <Lead className="size-3.5 shrink-0" />
              <span className="flex-1">{c ?? "All icons"}</span>
              <span className="text-xs text-muted-foreground tabular-nums">{count(c)}</span>
            </TabButton>
          );
        })}
      </div>
    </aside>
  );

  return (
    <TooltipProvider>
      <AppShell tall sidebar={sidebar} footer={null} panel={<Detail entry={picked} copied={copied} copy={copy} />} panelOpen>
        <div className="min-h-0 flex-1 overflow-y-auto">
          <div className="mx-auto flex w-full max-w-200 flex-col gap-6 px-8 pt-2 pb-16">
            <div className="flex h-8 items-center gap-2">
              <h1 className="text-lg font-medium tracking-[-0.01em]">{category ?? "Icons"}</h1>
              <span className="ml-auto text-xs text-muted-foreground tabular-nums">{count(category)}</span>
            </div>
            {groups.map(([c, icons]) => (
              <SettingsSection key={c} title={category ? `${icons.length} icons` : c}>
                <SettingsCard className="grid grid-cols-[repeat(auto-fill,minmax(96px,1fr))] gap-1 divide-y-0 p-1">
                  {icons.map((entry) => (
                    <Tile
                      key={entry.name}
                      entry={entry}
                      selected={picked.name === entry.name}
                      onPick={() => {
                        setPicked(entry);
                        copy(entry.name);
                      }}
                    />
                  ))}
                </SettingsCard>
              </SettingsSection>
            ))}
            {!groups.length && <p className="px-1 text-ui text-muted-foreground">No icons match “{query}”.</p>}
          </div>
        </div>
      </AppShell>
      {copied && (
        <div className="pointer-events-none fixed bottom-6 left-1/2 z-50 -translate-x-1/2 rounded-lg border border-border bg-popover px-3 py-2 text-ui shadow-card">
          Copied <span className="font-mono">{copied}</span>
        </div>
      )}
      <DemoThemeBar />
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
