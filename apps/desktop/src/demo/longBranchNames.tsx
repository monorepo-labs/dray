import React, { useState } from "react";
import ReactDOM from "react-dom/client";

import WorktreeBranchSelector from "@/components/composer/WorktreeBranchSelector";
import BranchButton from "@/components/layout/BranchButton";
import { TooltipProvider } from "@/components/ui/tooltip";
import DemoThemeBar from "@/demo/ThemeBar";
import type { BranchList } from "@/types/events";
import "../App.css";

/// Long branch and worktree names cut short, and shown whole on hover only
/// where they are (#2080): the new-task branch picker, whose rows wrap to two
/// lines first, and the titlebar's branch button with a long name and a
/// short one.

const BRANCHES: BranchList = {
  current: "main",
  branches: ["main", "fix"],
  remoteBranches: [
    "feat/gpu-pipeline-shader-cache-warmup-on-first-frame",
    "fix/compositor-drops-frames-when-the-window-moves-between-displays-with-different-scale-factors",
    "chore/composer-toolbar-spacing-and-focus-ring-cleanup",
    "docs/system-prompt-background-bash-must-end",
    "fix/renderer-edge-case-on-hidpi-displays",
    "fix/scripting-panel-race-on-reload",
    "fix/vaapi-codec-probe-fallback-to-software",
    "execute-plan/stage-two",
    "feat/p0-pipeline-metrics",
  ],
  defaultBase: "origin/main",
  dirty: 0,
};

const SHORT: BranchList = {
  current: "main",
  branches: ["main", "fix", "docs"],
  remoteBranches: [],
  defaultBase: "origin/main",
  dirty: 0,
};

const TREE = "/home/me/proj/.claude/worktrees/";
const LONG = "ivory-plum-glacier-with-a-very-long-name";

function Demo() {
  const [pick, setPick] = useState<string | null>(null);
  const [shortPick, setShortPick] = useState<string | null>(null);
  return (
    <TooltipProvider>
      <div className="flex min-h-screen flex-col gap-10 bg-background p-10 text-ui text-foreground">
        <section className="flex flex-col gap-2">
          <h2 className="font-medium">New task branch picker</h2>
          <div id="long-list">
            <WorktreeBranchSelector branches={BRANCHES} value={pick} onSelect={setPick} />
          </div>
          <div id="short-list">
            <WorktreeBranchSelector branches={SHORT} value={shortPick} onSelect={setShortPick} />
          </div>
        </section>
        <section className="flex flex-col gap-3">
          <h2 className="font-medium">Titlebar branch button</h2>
          <div id="long" className="flex w-56 rounded-md border border-border p-2">
            <BranchButton branch={`worktree-${LONG}`} cwd={`${TREE}${LONG}`} />
          </div>
          <div id="short" className="flex w-96 rounded-md border border-border p-2">
            <BranchButton branch="worktree-short-one" cwd={`${TREE}short-one`} />
          </div>
        </section>
      </div>
      <DemoThemeBar />
    </TooltipProvider>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Demo />
  </React.StrictMode>,
);
