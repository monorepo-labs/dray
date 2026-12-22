// A task with no project (#1853). The composer's pick is a stand-in path per
// machine, path-shaped so `serverOfPath` reads its machine; at send the server
// makes the task a scratch folder of its own, and from then on the task is
// known by where it runs. Nothing on the index marks one.

import { basename } from "@/lib/format";
import { displayPath, LOCAL, qualify, type ServerId } from "@/lib/transport";

/// No folder can be named this, since it starts with a colon after the root.
const PICK = "/:no-project";

/// What the sidebar's No project heading and the picker's row label it.
export const NO_PROJECT_LABEL = "No project";

/// The composer's No project pick on `server`.
export const noProjectPick = (server: ServerId = LOCAL): string => qualify(PICK, server);

export const isNoProjectPick = (path: string | null | undefined): boolean =>
  !!path && displayPath(path) === PICK;

/// `scratch/<YYYY-MM-DD>-…-<6 hex>`, the same rule as `is_scratch_path` in
/// dray-proto, which the server's `scratch.rs` names folders by.
const SCRATCH = /[\\/]scratch[\\/]\d{4}-\d{2}-\d{2}-(?:[^\\/]*-)?[0-9a-f]{6}[\\/]?$/;

/// Whether a task runs in a scratch folder, so belongs to no project.
export const isScratchPath = (path: string | null | undefined): boolean =>
  !!path && SCRATCH.test(displayPath(path));

/// A task's or a pick's path that stands for no project, on any machine.
export const isProjectless = (path: string | null | undefined): boolean =>
  isNoProjectPick(path) || isScratchPath(path);

/// The one key every machine's projectless tasks group under.
export const NO_PROJECT_KEY = PICK;

/// A task's project as a title names it: its folder, or No project.
export const projectTitle = (path: string): string =>
  isProjectless(path) ? NO_PROJECT_LABEL : basename(path);
