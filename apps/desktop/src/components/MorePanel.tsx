import { useState } from "react";

import AttachmentList from "@/components/AttachmentsPanel";
import LibrarySection, { LibraryDoc, type LibraryProps } from "@/components/LibrarySection";
import RoutinesSection, { RoutineDetails } from "@/components/RoutinesSection";
import SubagentPanel from "@/components/SubagentPanel";
import TodoList from "@/components/chat/TodoList";
import { libraryEntries } from "@/lib/library";
import type { HeldLog } from "@/lib/olderMedia";
import type { Todo } from "@/lib/todos";
import { cn } from "@/lib/utils";

/// The catch-all tab: a task list at the top, the session's running background
/// tasks under it. Sections rather than tabs of their own, because the tab row cannot grow
/// one per answer the reader merely *checks* — and neither of these is
/// something they work in.
///
/// Subagents keep the whole body where a task list takes only the height it
/// needs: a run list is browsed and a checklist is read at a glance.
export default function MorePanel({
  todos,
  live,
  attachments,
  subagents,
  routines,
  library,
  shown,
}: {
  /// Whether the tab is on screen: the attachment list draws its thumbnails
  /// then alone.
  shown: boolean;
  todos: Todo[] | null;
  /// The logs the attachment list reads, newest first — see `AttachmentList`.
  /// `null` where none holds a picture or recording.
  attachments: HeldLog[] | null;
  /// Whether the session is mid-turn. The checklist's running item shimmers on
  /// this alone — a list is **kept** after the turn ends, so an item left at
  /// `in_progress` by a session that stopped would otherwise animate a claim
  /// about now over a list that is only history.
  live: boolean;
  subagents: React.ComponentProps<typeof SubagentPanel>;
  /// A bot chat's Library; absent outside one.
  library?: Omit<LibraryProps, "onOpenDoc">;
  /// A bot chat's routines; absent outside one.
  routines?: Omit<React.ComponentProps<typeof RoutinesSection>, "onOpen"> &
    Pick<React.ComponentProps<typeof RoutineDetails>, "onSave"> & { onClearError: () => void };
}) {
  const [openRoutineId, setOpenRoutineId] = useState<string | null>(null);
  // Keyed by chat too: the pane stays mounted across a switch to another bot.
  const [openDocKey, setOpenDocKey] = useState<string | null>(null);
  // Read off the live list, so a routine deleted, or another bot's chat
  // opened, falls back to the sections.
  const openRoutine = routines?.routines.find((r) => r.id === openRoutineId);
  // By key off the live list, for the routine's reason: a doc the bot deleted
  // falls back to the sections.
  const entries = library ? libraryEntries(library.library) : [];
  const openDoc = entries.find((e) => `${library?.sessionId}:${e.key}` === openDocKey);
  if (routines && openRoutine) {
    return (
      <RoutineDetails
        key={openRoutine.id}
        routine={openRoutine}
        now={routines.now}
        onSave={routines.onSave}
        error={routines.error}
        onBack={() => {
          routines.onClearError();
          setOpenRoutineId(null);
        }}
        onDiscard={routines.onClearError}
      />
    );
  }

  return (
    <>
      {library && openDoc && (
        <LibraryDoc
          key={`${library.sessionId}:${openDoc.key}`}
          entry={openDoc}
          sessionId={library.sessionId}
          onBack={() => setOpenDocKey(null)}
        />
      )}
      {/* One scroller for the tab, not one per section. With the checklist
          uncapped a section of its own would take whatever it needed and leave
          the runs a sliver to scroll inside — so the pane scrolls and both lists
          sit at their natural height. Hidden, not unmounted, under an open doc,
          so Back finds the Library's search and filter as they were. */}
      <div className={cn("flex min-h-0 flex-1 flex-col overflow-y-auto pb-(--panel-foot)", openDoc && "hidden")}>
        {todos && <TodoSection todos={todos} live={live} />}

        {/* A section with no rows is drawn as nothing at all, not as an empty
            state: this tab is a catch-all, so its sections come and go, and a
            heading over the words "no subagents" is two lines spent saying the
            reader has nothing to read here. */}
        {/* Titles its own two sections, Background tasks and Subagents. */}
        {subagents.runs.length > 0 && <SubagentPanel {...subagents} />}

        {library && entries.length > 0 && (
          <LibrarySection {...library} onOpenDoc={(e) => setOpenDocKey(`${library.sessionId}:${e.key}`)} />
        )}

        {attachments && <AttachmentList logs={attachments} shown={shown && !openDoc} />}

        {/* Under the attachments, so Load more pushes it down; kept below on purpose. */}
        {routines && routines.routines.length > 0 && (
          <RoutinesSection
            {...routines}
            onOpen={(id) => {
              // Why the last switch failed is not this routine's news.
              routines.onClearError();
              setOpenRoutineId(id);
            }}
          />
        )}
      </div>
    </>
  );
}

/// The list itself, with no caret on it. A section the reader opened the tab to
/// read is not one to make them open again — and the panel opens itself here on
/// a new list, which a collapsed section would answer with a heading.
function TodoSection({ todos, live }: { todos: Todo[]; live: boolean }) {
  return (
    // No rule under it — the next section's own heading is what says one
    // ended, the same reading the sidebar's runs take.
    <div className="shrink-0">
      {/* No cap and no scroller of its own: a list cut off at a fixed height
          hides the very items the reader opened the tab for, and the pane
          already scrolls. A long plan pushes the runs down instead, which is
          the honest order — the list is what is happening now. */}
      {/* `pt-4` here rather than on the heading: the section has to carry its
          own break above it whether or not it is titled, or dropping the title
          leaves the first item flush against the tab row. */}
      <div className="px-3 pt-3 pb-3">
        <TodoList todos={todos} live={live} />
      </div>
    </div>
  );
}
