# composer

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The message box under a chat and on the new-task page: rich text editor with chips, attachments, toolbar, Send/Stop and the archived-task bar. Much of its wiring (send, Stop, save draft, notice choice) lives in `App.tsx`.
**Commands and events.** `read_attachments`, `paste_attachments` (app), `pick_paths` (app, Linux; elsewhere the Tauri file dialog), `upload_attachment` (app), event `upload_progress`; `prompt_suggestions`, `set_prompt_suggestions`, events `prompt_suggestion`, `prompt_suggestions_changed`, `session_status`, `live_state`; Tauri window `onDragDropEvent` (native drop). Send and Stop go out through `useSessions` (`send_msg`, interrupt).
**Needs.** kit (buttons, tooltips, lightbox); mentions (menus, triggers); pickers (toolbar); new-task (toolbar pickers); handoff (row above card); notices (`notice`/`pending` slot); dictation (control and beam); bot-chat (ReplyStrip); media (image lightbox); crew/sidebar (TaskStatus opens Tasks).
**Cases to match.**
- Column `max-w-3xl`, `px-4 pb-4`. Card `rounded-2xl`, `bg-composer`, blur, surface edge; light theme has shadow and no edge, dark has edge and no shadow.
- New task: card has no fill, border or side padding. Toolbar sits above it (`-ml-2.5 pb-1.5`). No Send button.
- New task order: wordmark, notice or pending, error, toolbar, card, hint.
- Wordmark is 120x40, the logo SVG used as a mask in foreground at 10%.
- New-task hint: "Press ⏎ to send" plus "· {draft hint}" at 60% muted, or a held/machine line; agent update line at the right. The row hides while a picker menu is open.
- Draft hint: "⌘S to save as draft" ("Ctrl+S" off Mac); for an open draft "Changes auto-saved", flashing foreground 2500ms on ⌘S.
- Existing session: toolbar below the card (`pt-1.5`); handoff row touches the card's top with no gap.
- Editor grows to 10 rows (20 on new task), then scrolls. Editor row `py-3 px-3`, text `px-1 py-1`.
- One line: controls sit beside the text. On a newline or wrap they drop to their own row. They return only when the text fits beside them (box width - controls - 16px). One swap per draft value, or it oscillates.
- Dictate sits left of Send. Send is hidden while dictating.
- Send is round. While busy with nothing sendable it is Stop. Tooltips: "Stop", "Send — queued onto this turn", "Send", or the held reason.
- Send blocked by: empty (no trimmed text and no files), a `notice`, held (agent updating), machine blocked, or a remote file over 100MB. Attachment-only send works. `pending` does not block.
- Send records used slash commands, clears text and attachments, caret to 0. Sends to one session go out one at a time in typed order; a failed start tells every waiting one.
- Enter sends only with no ⌘/Ctrl/Alt and no IME composition. Shift+Enter inserts "\n" and continues a markdown list. ⌘Enter is left to the queue's global binding.
- Menu open: ↑/↓ wrap, Enter/Tab pick (see mentions).
- Esc order: dictation, then close picker (reopens after caret leaves the token), then take back the newest queued prompt, appended to the draft with "\n", its files restored. Ignores already-handled or modified Esc.
- Printable keys or ⌘V/Ctrl+V pressed elsewhere focus the composer at the end. Not from text fields, dialogs, menus, listboxes, other forms, or when hidden. Space excluded.
- Session switch focuses the composer (a question card still wins), caret at end.
- Placeholder: "Describe a task." or "Follow-up.", then "@files." or "@bots.", "/skills.", "&tasks." (only if another task exists), "#issues and PRs." / "#issues.". One line with ellipsis. In split view it is the target session's title.
- Suggested prompt shows muted as ghost text with a Tab key cap when the draft is empty. Tab or → accepts. A running turn retires it.
- Error above toolbar/card: destructive, pre-wrap, breaks long words, X at right ("Dismiss error"). It reports only the reader's own last action and clears on session change or new task.
- Archived task: a bar replaces the composer: "Unsettle this task to send a follow-up.", optional ghost "Delete worktree", "Unsettle". Extra bottom padding (3.125rem) keeps the transcript still.
- Drop of files anywhere in the window (not when archived): overlay on the card "Drop to attach", paperclip, 2px border, 70% background, no pointer events.
- Attachments: images 56px thumbnails (click opens lightbox, ← →, focus returns to editor); files are 56px-high chips, max 224px, icon plus truncated name. Remove X at the corner on hover or keyboard focus. Deduped by path.
- Text-only model with an image: full-width warning "This model takes text only — the image will be sent, and the provider may refuse it."
- Remote server: files upload at once for an existing session; on new task only after 1000ms on that server. Tile shows %. Over 100MB: red border and "name: Over 100MB, the most a remote server takes."
- Paste is plain text; clipboard files become attachments first.
- Chips: file mention = file name only, session/bot = title without uuid, issue = "#title" cut at 29 or identifier; names elide at 40 code points with "…". Commands are coloured, not chipped. A chip opens back into text when the caret is strictly inside it.
- The editor value is the exact plain string. Copying a chip copies its underlying text. Own undo stack (max 200, typed words collapse), one per session. ⌘Z never reaches the browser.
- Toolbar: + ("Attach files" tooltip with chord), model, then (new, non-bot) project, machine, worktree toggle and branch; permission; at right the context ring or task status. All ghost small, muted.
- Context ring 14px, from 12 o'clock, red at 80%+, focusable, tooltip "{used} / {max} · N% used". Hidden for bots.
- Task status (bot chat): working orb, ready PR, checks spinner, "+other" counts; nothing when all zero; click opens Tasks.
- AttachLine (project not on the machine): "Adding X to M…", "Sending adds X to M", or blocked with "Install GitHub CLI" / "Sign in to GitHub".
- Drafts are per session key, kept across switches, not across restarts. Appended text joins with one space.
**Snapshots.**
- Empty new-task composer with wordmark, toolbar above and hint.
- Follow-up, one line, controls beside text, context ring at 85%.
- Multiline draft with file, issue and task chips; controls on their own row.
- Busy turn, empty draft: Stop button.
- Attachments: two images, one file, one over-100MB error.
- Drop overlay.
- Archived task bar.
- Error plus missing-agent notice above the card.
**Hard in a native toolkit.** A contenteditable with inline chips, caret-aware chip opening, IME, undo and clipboard formats: this needs a real custom text editor. Also wrap detection for the two layouts, backdrop blur, mask-image wordmark.
