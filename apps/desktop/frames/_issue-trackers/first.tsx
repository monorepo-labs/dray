import { useState } from "react";

import { Button } from "@/components/ui/button";

import { ConnectDialog, MakeYourOwn, TrackerCard } from "./connect";
import { BUILT_IN, PLUGINS, type Tracker } from "./data";
import Mark from "./marks";
import { IssuesWindow } from "./shell";

function Heading() {
  return (
    <div className="flex flex-col gap-1.5">
      <h1 className="text-lg font-medium tracking-[-0.01em]">Pick your issue tracker</h1>
      <p className="text-ui text-muted-foreground">Its issues show here, and you can start a task on any of them. You can add more later in Settings.</p>
    </div>
  );
}

/// Issues before any tracker has been picked.
export function FirstTime({ connecting = null, tiles = false }: { connecting?: Tracker | null; tiles?: boolean }) {
  const [at, setAt] = useState<Tracker | null>(connecting);
  const [all, setAll] = useState(false);
  const plugins = all ? PLUGINS : PLUGINS.slice(0, 3);
  return (
    <IssuesWindow>
      <div className="flex min-h-0 flex-1 flex-col items-center overflow-y-auto px-6 py-6">
        <div className={`my-auto flex w-full flex-col gap-5 ${tiles ? "max-w-xl" : "max-w-md"}`}>
          <Heading />
          {tiles ? (
            <div className="grid grid-cols-3 gap-2">
              {[...BUILT_IN, ...PLUGINS].map((t) => (
                <Button key={t.id} variant="outline" onClick={() => setAt(t)} className="h-28 flex-col gap-2 rounded-xl">
                  <Mark id={t.id} className="size-6" />
                  <span className="flex flex-col items-center gap-0.5">
                    <span className="text-ui">{t.name}</span>
                    <span className="text-xs font-normal text-muted-foreground">
                      {t.by ? "Plugin" : t.id === "linear" ? "API key" : "Signed in"}
                    </span>
                  </span>
                </Button>
              ))}
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              <TrackerCard trackers={[...BUILT_IN, ...plugins]} ready={["github", "gitlab"]} onConnect={setAt} />
              {!all && (
                <Button variant="ghost" size="sm" className="-ml-2.5 self-start text-muted-foreground" onClick={() => setAll(true)}>
                  Show {PLUGINS.length - 3} more
                </Button>
              )}
            </div>
          )}
          <MakeYourOwn />
        </div>
      </div>
      <ConnectDialog key={at?.id} tracker={at} step={at?.by ? "add" : "sign-in"} onClose={() => setAt(null)} />
    </IssuesWindow>
  );
}
