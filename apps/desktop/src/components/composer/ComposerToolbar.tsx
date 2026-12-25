import { Plus } from "lucide-react";

import BranchSelector from "@/components/composer/BranchSelector";
import WorktreeBranchSelector from "@/components/composer/WorktreeBranchSelector";
import BranchSwitchDialog from "@/components/composer/BranchSwitchDialog";
import ContextMeter from "@/components/composer/ContextMeter";
import MachineSelector from "@/components/composer/MachineSelector";
import ModelSelector from "@/components/composer/ModelSelector";
import PermissionSelector, {
  offersPermissionModes,
} from "@/components/composer/PermissionSelector";
import ProjectSelector from "@/components/composer/ProjectSelector";
import TaskStatus from "@/components/composer/TaskStatus";
import type { TaskCounts } from "@/components/TasksPanel";
import WorktreeToggle from "@/components/composer/WorktreeToggle";
import { Button } from "@/components/ui/button";
import type { ServerId } from "@/lib/transport";
import ShortcutKeys from "@/components/ShortcutKeys";
import { onBoat, useBoatPicks, useSandboxAccounts } from "@/lib/byoBoat";
import { onCloud, useCloud } from "@/lib/cloud";
import { lockedMidTurn } from "@/lib/liveControls";
import { isAttachPick } from "@/lib/attachPick";
import { isNoProjectPick } from "@/lib/scratch";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import type {
  ApprovalPolicy,
  Bot,
  BranchList,
  Effort,
  Harness,
  Model,
  ModelId,
  Project,
} from "@/types/events";

type ComposerToolbarProps = {
  /// The server sends go to — the session's, else the picked project's.
  server: ServerId;
  /// Creation-time only, like project and branch: it decides which child runs.
  harness: Harness;
  onHarnessChange: (harness: Harness) => void;

  models: Model[];
  /// What to call the model while `models` has yet to list it.
  modelName?: string;
  modelId: ModelId;
  effort: Effort | null;
  /// Whether the session runs at its agent's faster tier. Sits beside the model
  /// rather than in a control of its own: it is per *model* on both agents that
  /// have one, so the picker that names the model is where it belongs.
  fast: boolean;
  onFastChange: (fast: boolean) => void;
  /// What the harness said about fast mode last turn, if it said anything.
  fastNote: string | null;
  onModelChange: (modelId: ModelId, effort: Effort | null) => void;
  onRefreshModels: () => void;
  onReloadModels: () => void;
  onSeedProvider: (provider: string) => void;
  loadingModels: boolean;

  permissionMode: ApprovalPolicy;
  onPermissionModeChange: (mode: ApprovalPolicy) => void;

  projects: Project[];
  projectPath: string | null;
  onSelectProject: (path: string) => void;
  onAttachProject: (server: ServerId, list: Project[]) => void;

  branches: BranchList | null;
  branch: string | null;
  onSelectBranch: (branch: string) => void;

  /// Set while a switch waits on the uncommitted-changes prompt.
  pendingBranch: string | null;
  onConfirmBranchSwitch: (stash: boolean) => void;
  onCancelBranchSwitch: () => void;

  useWorktree: boolean;
  onToggleWorktree: () => void;
  /// The branch a worktree starts on; null is the default branch.
  worktreeBranch: string | null;
  onSelectWorktreeBranch: (branch: string | null) => void;
  onOpenWorktreeBranches: () => void;

  /// Opens the file picker. The attachments themselves are held in a
  /// module-level store keyed by session, not passed through here — this row is
  /// handed to `ChatInput` as an opaque node, so the two cannot share props.
  onAttach: () => void;

  /// How full the model's context is, or `null` before any turn has reported
  /// it. Sits at the far end of the row rather than among the pickers: it
  /// reports rather than sets, and nothing here changes it.
  contextUsage: { used: number; max: number } | null;
  /// A bot chat's tasks, drawn where the context ring sits elsewhere.
  tasks?: { counts: TaskCounts; onOpen: () => void };

  /// Where the session runs is fixed at creation, so the last three controls
  /// only exist before one starts.
  isNewSession: boolean;
  /// A bot's chat, which can move to another agent mid-conversation: the next
  /// send starts a new session there with the conversation handed over.
  agentSwitch?: boolean;
  /// A bot's first chat, which draws no project pickers: it runs in its own
  /// folder rather than in a repo, and the header already names the bot.
  bot?: Bot;

  /// Whether this session's turn is in flight. Only the fx provider switch
  /// reads it — it is the one control here that moves the child on the click
  /// rather than at the next send.
  busy: boolean;
};

/// The composer's control row. Model and permission change a running session in
/// place; project, branch, and worktree decide where it starts and disappear
/// once it has — a control that can never be used is noise, and the session
/// header already shows the project and branch. Its own spacing from the card is
/// the caller's, since only the caller knows which side of it the row sits on.
export default function ComposerToolbar({
  server,
  harness,
  onHarnessChange,
  models,
  modelName,
  modelId,
  effort,
  fast,
  fastNote,
  onFastChange,
  onModelChange,
  onRefreshModels,
  onReloadModels,
  onSeedProvider,
  loadingModels,
  permissionMode,
  onPermissionModeChange,
  projects,
  projectPath,
  onSelectProject,
  onAttachProject,
  branches,
  branch,
  onSelectBranch,
  pendingBranch,
  onConfirmBranchSwitch,
  onCancelBranchSwitch,
  useWorktree,
  worktreeBranch,
  onSelectWorktreeBranch,
  onOpenWorktreeBranches,
  onToggleWorktree,
  onAttach,
  contextUsage,
  tasks,
  isNewSession,
  agentSwitch = false,
  bot,
  busy,
}: ComposerToolbarProps) {
  useCloud();
  // Placement picks the checkout, so a branch checked out here would be one
  // the task never runs on.
  useSandboxAccounts();
  useBoatPicks();
  const cloud = onCloud(projects, projectPath) || onBoat(projects, projectPath);
  return (
    <div className="flex min-w-0 items-center gap-0.5 px-1">
      {/* No radius override: `icon-sm` already carries the app's rounded-square,
          and a circle here would be the one round control in a row of them. */}
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            onClick={onAttach}
            aria-label="Attach files"
            className="text-muted-foreground"
          >
            <Plus />
          </Button>
        </TooltipTrigger>
        <TooltipContent side="top">
          Attach files
          <ShortcutKeys ids={["attach"]} />
        </TooltipContent>
      </Tooltip>

      <ModelSelector
        server={server}
        harness={harness}
        onHarnessChange={onHarnessChange}
        models={models}
        modelName={modelName}
        modelId={modelId}
        effort={effort}
        fast={fast}
        fastNote={fastNote}
        onFastChange={onFastChange}
        isNewSession={isNewSession}
        busy={busy}
        onChange={onModelChange}
        onRefreshModels={onRefreshModels}
        onReloadModels={onReloadModels}
        onSeedProvider={onSeedProvider}
        loadingModels={loadingModels}
      />

      {isNewSession && !bot && (
        <>
          <ProjectSelector
            projects={projects}
            value={projectPath}
            onSelect={onSelectProject}
            onAttached={onAttachProject}
            noProject
          />
          <MachineSelector projects={projects} value={projectPath} onSelect={onSelectProject} />

          {/* Both describe a repo, so neither means anything until one is
              picked — and a worktree has nothing to fork from. */}
          {projectPath && !isNoProjectPick(projectPath) && (
            <>
              {/* A cloud task always runs in a worktree, so there is nothing to toggle. */}
              {!cloud && <WorktreeToggle on={useWorktree} onToggle={onToggleWorktree} />}

              {/* A cloud machine clones the repo fresh, so a branch only this
                  checkout holds means nothing there: it states the real base. */}
              {isAttachPick(projectPath) ? null : cloud ? (
                branches?.defaultBase && (
                  <span className="truncate px-1.5 text-ui text-muted-foreground/60">
                    from {branches.defaultBase}
                  </span>
                )
              ) : useWorktree ? (
                <WorktreeBranchSelector
                  branches={branches}
                  value={worktreeBranch}
                  onSelect={onSelectWorktreeBranch}
                  onOpen={onOpenWorktreeBranches}
                />
              ) : (
                // Relative, so the switch popover anchors to the picker rather
                // than to the window.
                <div className="relative flex min-w-0 items-center">
                  <BranchSelector
                    branches={branches}
                    value={branch}
                    onSelect={onSelectBranch}
                    disabled={pendingBranch !== null}
                  />
                  <BranchSwitchDialog
                    target={pendingBranch}
                    dirty={branches?.dirty ?? 0}
                    onConfirm={onConfirmBranchSwitch}
                    onCancel={onCancelBranchSwitch}
                  />
                </div>
              )}
            </>
          )}
        </>
      )}

      {/* Last of the pickers: it is the one control here most sessions set once
          and never touch, so it sits furthest from where the eye lands. A bot's
          stance is set in New bot and Edit bot alone, so its chat draws none. */}
      {offersPermissionModes(harness) && !(bot || agentSwitch) && (
        <PermissionSelector
          harness={harness}
          value={permissionMode}
          onChange={onPermissionModeChange}
          locked={lockedMidTurn(harness, "stance", busy)}
          server={server}
        />
      )}

      {/* `ml-auto` rather than a spacer, so a long branch name still gets the
          whole middle of the row and this stays pinned to the right edge. */}
      {contextUsage && !(bot || agentSwitch) && (
        <div className="ml-auto">
          <ContextMeter used={contextUsage.used} max={contextUsage.max} />
        </div>
      )}
      {tasks && (
        <div className="ml-auto">
          <TaskStatus counts={tasks.counts} onOpen={tasks.onOpen} />
        </div>
      )}
    </div>
  );
}
