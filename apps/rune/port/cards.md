# cards

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The permission card and the AskUserQuestion card that block an agent's turn, plus number-key routing between several live cards and the open-questions store.

**Commands and events.** Commands: `respond_permission` `{sessionId, requestId, optionId}`, `answer_questions` `{sessionId, requestId, answers}`, `open_questions`, `dismiss_question`. Events: `agent_event` (`permission_requested`, `permission_decided`, `questions_asked`), `live_state` (open cards, `questions`), `questions_changed`.

**Needs.**
- transcript: `Chat.tsx` draws the cards from `buildTranscript`'s `pendingAsks`, with a 500ms linger on exit.
- right-panel: `Crew.tsx` draws the same cards for children.
- store and wire: `useSessions` answer path, `heldAnswers` (server down).
- markdown: plan description. tools: `toolArgument`, `plan.ts`. kit: Button. base: `isTextField`.

**Cases to match.**
- Permission card: rounded-2xl, 16px padding, `--permission-card` fill (white in default light), edge and raised-card shadow. Not a muted wash.
- Command or path in an outlined mono 12px box that scrolls sideways; none when null.
- Description is one line of prose; only a plan approval renders markdown, shows outline "View plan" and hides the argument.
- Buttons sorted: allow once, always rule, always directory, switch mode, deny. Only once is filled; deny is destructive; the rest outline.
- One wrapping row. A long rule label wraps inside its button (min 28px), never truncated, never overflows.
- Every button disables after the first click.
- Card with no tool input on Claude Code (MCP confirm) is max 384px, left aligned.
- When a card owns the keys, buttons show small digits 1 to 9 and the pick is ringed; default pick is allow once.
- Number moves the pick; Return answers. Return on a focused button presses that button (never forwards to the pick).
- Keys are ignored in any text field, form, dialog, menu or listbox, with modifiers, on repeat or IME composing.
- One owner among visible cards: own chat (rank 2) over crew (rank 1), first among equals, a clicked card overrides. Owner gets a 2px ring only when another card is up.
- Only the focused split pane's cards take keys or autofocus.
- A permission card is never persisted. It closes on `permission_decided`, including an automatic cancel, and at once when its server is down (answer held and sent later).
- Question card: no frame, max 448px. Title 14px-class medium with newlines kept. `header` is not drawn.
- Options: bordered rows, radio or checkbox by `multiSelect`, label, muted description, optional mono preview, number badge whose space is reserved from the first frame.
- Free-text box "Something else…" only when `freeText`; grows 40px to 160px; Enter submits, Shift+Enter newline.
- Single select: typing unchecks the choice. Multi select keeps both.
- Progress only with 2 or more questions. Previous and Skip, then Next or "Send"; Skip to forward width is 1:4; 32px high.
- Keys (from `@shadcn/react/questionnaire`): digits pick, up/down move choices, left/right step questions (right only once answered or skipped), Return on a chosen option advances, Cmd/Ctrl+Return advances from anywhere.
- Answers are keyed by the question's verbatim text; multi select is one comma-joined string; a skipped question is absent. Nothing is required.
- Mount focuses the first choice (or the text box when there are none) once, on the active question only, so composer typing does not edit a prompt behind a blocked agent.
- Picks, text and current question survive switching sessions (keyed by request id) and are dropped on `permission_decided`.
- Open questions list: newest first; a harness question (`requestId`) is hidden while its card is up. Each server answer replaces, never merges. Dismiss is optimistic. Old servers mean none.

**Snapshots.**
- `permission-basic`: command, once/always/deny, owned keys.
- `permission-long-rule`: wrapping label at narrow width.
- `permission-plan`: markdown plus View plan.
- `question-single`: descriptions and a preview, text box.
- `question-multi-3`: progress, Previous and Next.
- `two-cards`: ring and digits on the owner only.

**Hard in a native toolkit.**
- The questionnaire primitive is a third-party headless form; its focus and key rules must be rewritten.
- Auto-growing textarea; markdown inside a card; app-wide key capture with focus checks.
