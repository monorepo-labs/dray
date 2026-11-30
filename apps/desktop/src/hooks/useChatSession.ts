import { createContext, useContext } from "react";

import { qualify, serverOfSession, type ServerId } from "@/lib/transport";

/// Which session the transcript on screen belongs to, and where it runs.
///
/// A context rather than props, because both consumers are leaves — a
/// `@mention` and a file link, four components below `Chat`, with three in
/// between that would carry values they never read. It is the same bargain
/// `WorkerPoolContext` makes: ambient, session-scoped, and wanted at the bottom.
///
/// `cwd` is what a path relative to the session resolves against. `sessionId` is
/// which session a doc opened from here belongs to — the docs store keys by it,
/// and reading it from the transcript that drew the link is the only way a leaf
/// can know without being told twice.
///
/// Both `null` is the resting state, not an error. A message can be drawn with
/// no session behind it, and a mention there stays inert rather than resolving
/// against wherever the app happens to be running.
export const ChatSessionContext = createContext<{
  cwd: string | null;
  sessionId: string | null;
  /// Where a file link opens instead of `openPath`'s usual split — a markdown
  /// file read in the Files view keeps its links there, Markdown included.
  open?: (path: string, line?: number) => void;
  /// The machine the paths name, where `sessionId` cannot say: a Files pick's
  /// store key is no session, and its file says which server it is on itself.
  server?: ServerId;
  /// Who wrote this chat's prompts (#1742), one entry per person, `""` for
  /// an author-less prompt (the server's owner). Faces show only past one.
  authors?: string[];
}>({ cwd: null, sessionId: null });

/// The server a path drawn here belongs to.
export function pathServer({ server, sessionId }: { server?: ServerId; sessionId: string | null }): ServerId {
  return server ?? serverOfSession(sessionId);
}

export function useChatSession() {
  return useContext(ChatSessionContext);
}

/// A path an agent or its harness wrote, keyed on the server this transcript's
/// session runs on — an attachment, a recording, a file it named. Agents name
/// their own machine's paths.
export function useSessionPath(): (path: string) => string {
  const session = useChatSession();
  return (path) => qualify(path, pathServer(session));
}
