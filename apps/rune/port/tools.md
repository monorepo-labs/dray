# tools

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The rows for tool calls, grouped runs, streaming calls and subagents, plus the todo checklist, and the label, summary and todo logic behind them.

**Commands and events.**
- `get_session_calls`, through `completeCall`, for a row whose body was cut.
- No events of its own; data comes from the transcript.
- File targets open through `FileLink`.

**Needs.**
- transcript: `ToolGroup`, `SubagentRun`, `resultByCallId`, `EventRow` inside groups.
- code: `DiffView`, `CodeView`, `FileEdits`, `countChanges`.
- media: `ImageRow` for result images.
- markdown: `FileLink`.
- faces: `Orb`.
- store: `isCut` (`lib/thin.ts`, listed under theme), `completeCall`.
- right-panel: draws `TodoList`, the plan and subagent runs; opened from `SubagentRow`.

**Cases to match.**
- A collapsed row is plain text: label, mono summary, `+N -M`, chevron, "exit N" pushed right. No card, one line, summary truncates.
- Chevron shows on hover or open (rotated 90°). It is invisible but keeps its space when there is nothing to open.
- Pending: the label shimmers and reads present tense ("Reading"); settled reads "Read". No spinner dot.
- Verb table: port `TOOL_VERBS` and `GROUP_VERBS` whole (every harness's tool names). Unknown tools show their wire name.
- MCP calls read "MCP <Method>" with a dim server name before it; full id on the tooltip. `server__tool` summaries split the same way.
- Summary precedence: skill name; pattern; path (last two segments); `request.task`; then per type (command, query, url, description).
- File rows show the basename as a file link, full path on the tooltip; relative paths are plain text.
- Failed rows are red only if not routine: worktree refusal, missing file, glob miss, command not found, `Blocked:` stay neutral. The body reads "Error: …" either way, unboxed at chat size.
- Body omits fields already in the header (per list: summary, edit, read, skill, todo). Output is truncated at 4000 chars and max 384px tall. Boxes use the raised surface, mono 13px.
- A shell row opens to the whole command in its own box above the output.
- A whole-file read cannot be opened unless it failed. `web_fetch` success hides output. Successful edit, skill, delegation, todo and plan-mode results are hidden.
- `AskUserQuestion`: no arguments; the answer sentence in sans chat text.
- A skill with `args` opens to that prose.
- Images returned by a call always draw under the row without opening, and such calls are never grouped.
- A delegated run (fx) puts the whole brief in the row: one clamped line, wrapping when opened, with model and effort words ("gpt 5.6 luna high"), orb while pending.
- Two or more consecutive same-name calls group (`GROUP_MIN` 2). Invisible events do not break a run. Subagent spawns never group.
- Group label: "Read 4 files", "Ran 6 commands"; counts distinct targets and adds "N calls" when higher; one target shows its name ("Edited src/lib.ts"). Shimmer while any call is pending. Sum `+N -M`. Not red for a failing member.
- Expanded group: indented with a 1px left rule and 12px padding; member rows drop the label, keep it when there is no summary.
- A call started twice (Codex web search) is one row, keeping the first id so it stays open.
- A cut call shows no counts and opens onto nothing until fetched; it fetches on open, or at once for edits. A group fetches all its cut edits.
- Streaming row: same header, never expands. Label "Writing a file" until a target arrives, then "Writing". Target only once its string is complete. `+N` climbs for `Write`/`NotebookEdit` only. No layout shift on swap.
- Streaming reader works on a JSON prefix: pattern before path, command before description, handle cut escapes; never read `content` inside TodoWrite.
- Subagent row: gyro orb and shimmer only while running and not background; text is live status, then description, label, "Subagent". Chevron on hover; disabled while an fx run cannot open yet.
- Todo list: always visible, 16px rounded-6 marks (grey; half-filled in progress; green with tick), 6px gaps, done items muted without strike, shimmer only when `live`.
- Todo data: `TodoWrite`, `todo_write`, `todowrite`, omp `todo` (from the result's phases). A merge update folds by id. Subagent lists are ignored. A new list means no shared item text.
- Plan text comes only from the permission ask of `exit_plan_mode`/`ExitPlanMode`, held in memory per session.

**Snapshots.**
- `rows-states`: pending, done, routine fail, real fail with exit 1.
- `rows-open`: shell, edit diff, ranged read, MCP with JSON.
- `group`: closed and open edit run with counts.
- `streaming-write`: before target, with `+120`.
- `subagents`: running, background, done, locked.
- `todos`: all three states, live.

**Hard in a native toolkit.** Nothing special beyond shimmer text and inline links inside a clickable row.
