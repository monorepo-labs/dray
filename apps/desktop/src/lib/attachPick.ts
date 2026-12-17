// A machine picked for a project it does not hold yet. The composer's pick is a
// stand-in path on that machine, path-shaped like No project's so `serverOfPath`
// reads where it goes; at send the machine clones the repo through its own `gh`
// and the task runs in the clone. Only GitHub projects, the one forge whose
// access a machine can be asked about before cloning.

import { isNoProjectPick } from "@/lib/scratch";
import { displayPath, qualify, type ServerId } from "@/lib/transport";

/// No folder can be named this, since it starts with a colon after the root.
const PICK = "/:attach/";

/// The pick for the project keyed `remote` (`github.com/owner/name`) on `server`.
export const attachPick = (remote: string, server: ServerId): string => qualify(`${PICK}${remote}`, server);

export const isAttachPick = (path: string | null | undefined): boolean =>
  !!path && displayPath(path).startsWith(PICK);

/// The project key an attach pick names, or `null` for any other path.
export const attachRemote = (path: string | null | undefined): string | null =>
  path && isAttachPick(path) ? displayPath(path).slice(PICK.length) : null;

/// A pick that names no folder yet, so nothing may be read from it.
export const isStandInPick = (path: string | null | undefined): boolean =>
  isAttachPick(path) || isNoProjectPick(path);
