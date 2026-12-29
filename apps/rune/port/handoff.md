# handoff

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** A row of canned-prompt buttons hidden behind the composer's top edge, and its Settings section. `baseFix`, `fixConflicts` and `useFixAsks` are prompt helpers for other parts (sandbox base, PR panel, stalled tasks).
**Commands and events.** `work_status {cwd}`; `repo_changed` agent event; button presses send through `send_msg`.
**Needs.** composer (position, send); pulls (`hasPr` from marks); settings (card, row reorder, confirm); sidebar/bot (`sendToTask`); kit.
**Cases to match.**
- Closed: a 4px sliver over the composer. Reserve is fixed 4px, so nothing moves on hover.
- Open on hover or keyboard focus: height 4 to 32px, 150ms delay both ways, 200ms ease-out.
- The hover zone (32px high, only as wide as the buttons) stays put; buttons move inside it, so no flicker loop.
- Buttons take no clicks until open.
- Buttons small, opaque secondary fill, 14px icon, label cut at 192px, never squeezed; 4px gap, 12px left inset.
- Too many buttons scroll sideways with no scrollbar.
- No actions: no row and no reserve.
- Disabled (no session, or Send held): drawn, do nothing.
- Commit: dirty tree on a branch. Prompt "commit your changes".
- Create PR: not the default branch, a default exists, no open PR, and dirty or ahead of base (unknown counts as ahead). Uses `aheadOfBase`, not `ahead`. Prompt "create a PR".
- Run server: any session. Prompt "start the dev server in the background".
- Custom button: any session, non-empty prompt; empty label = first three words.
- No row for bots and other no-repo work.
- `work_status` is read on arriving at a session, on the busy-to-idle edge and on `repo_changed`; cached per folder; late answers dropped.
- Icons: commit, pull request (same as sidebar), play, message for custom.
- Settings opens with an inert picture of the composer, raised row and cursor, built from the reader's config.
- One list, drag or arrow keys on the grip to reorder; built-ins are switches only; custom rows have label and growing multiline prompt (max 128px).
- Bin appears on hover or focus, asks in place; "Add button" focuses the new label.
- Stored as `ade.handoff`; bad data reads as defaults, bad entries dropped, missing built-ins appended on.
- Three notes under the list.
- Fix asks keep the first time per problem (cap 200) and clear when the PR moves on.
**Snapshots.**
- Row closed, row open with three.
- Row open with many custom buttons overflowing.
- Disabled row.
- Settings tab with a custom row and a remove confirm.
**Hard in a native toolkit.** Clip-and-grow hover animation with keyboard focus; drag reorder.
