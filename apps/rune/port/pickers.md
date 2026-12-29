# pickers

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The composer's model, agent, effort, fast mode and permission controls, the shortlist dialog and the agent update line.
**Commands and events.** `list_models`, `refresh_models`, `set_fx_provider`, `switch_agent`, `agent_availability`, `recheck_agent`, `check_agent_updates`, `update_agent`, `update_agent_in_terminal` (app), `set_auto_update_agents`, `set_dray_beta`, `acp_agents`, `acp_agent_adopt`; events `live_state`, `acp_agents_changed`. The list commands are called from `useSessions`.
**Needs.** kit (menu, submenu, switch, dialog, segmented control, tooltip); composer (toolbar host); settings (enabled agents); terminal (run update there).
**Cases to match.**
- Trigger: 14px brand icon, model label (or "Select Model"; unknown id shows last path segment), effort and "Fast" muted at 60%. Tooltip "Switch model" plus chord.
- Locked mid-turn: aria-disabled at 50%, "Model can't be changed mid-turn", an open menu closes. What locks: Codex everything; Claude effort; grok and pi stance; ACP everything; fx nothing of model, effort, stance, fast.
- Menu min 232px; only the agent track sets its width; rows truncate.
- Agent segmented control: 24px thumb slides 150ms, others at 55% opacity. Missing agent: 6px red dot, still pickable. Disabled while busy.
- fx: a provider row ("Vercel AI Gateway", "Codex subscription", "Grok subscription"); busy: 45%, "Provider can't be changed mid-stream". Switches run in order, only the latest reloads; thumb moves optimistically; "Loading models…" only past 200ms.
- Model with efforts is a submenu: hover opens, click picks the model keeping effort and closes. Selected row shows a check instead of the chevron.
- Effort labels: Low, Medium, High, Extra High, Ultra, Max. Ladder is per model. The cycle chord skips Low and wraps. Submenu header shows the chord or "Can't change mid-turn".
- Effort choice: remembered for that model, else model default, else app default, else top rung, else none.
- Provider headings only with more than one provider.
- Empty states: "Loading models…", "No models available", "No models shortlisted yet".
- Fast row only where offered: switch, menu stays open, chord shown, note under it only while on. Never for pi, omp, OpenCode, Antigravity. Retired model says "Fast mode is retired on {label}. Opus 5.5 has it."
- Fast is one preference across models. Refusal notice comes from the log (`fast_mode_notice` since the last `turn_started`).
- Last row "Shortlist models"; closing the dialog reopens the menu.
- Dialog: 480px, max 70vh, "Models" / "Turn on the ones you work with. Only those show in the picker.", search autofocused, spinning refresh, whole row toggles.
- Dialog empties: "Reading the model list…", "No models reported. Log in and refresh.", "Nothing matches “q”."
- Shortlist is per harness in local storage: starred plus the current model, in list order. New top-level models are starred once; fx has fixed seeds; pi/omp/OpenCode/ACP start empty.
- An open task keeps its own model. A missing remembered model falls to the harness default, never the list head. The unset id "" is never drawn.
- Harness order: Claude Code, Codex, pi, omp, fx, Grok, OpenCode, Antigravity; next wraps; disabled agents hidden; the last built-in cannot be disabled.
- Permission menu top to bottom: Bypass permissions (red text and hover), Ask every time (yellow), Plan, Auto. Radio. Trigger takes the same hover tint.
- Permission offers only what the harness honours; hidden when fewer than two (pi). Unsupported picks fall back per harness (for example Codex plan to Ask every time).
- Locked permission tooltip: "Permission can't be changed mid-turn".
- Availability unknown marks nothing. Recheck on focus and menu open, at most every 15s.
- Update line states: "✓ Updated" 4s; "{label} update failed: …" plus "Run in Terminal"; "Updating {label}…" spinner (auto); "{label} update available" plus "Update" and chord (manual); waiting on a running turn (pi/omp/fx/OpenCode) with tooltip.
- Same version after an update is a failure "the version did not change".
- Update check at 30s then every 6h; auto-update on by default, one at a time, once per version. pi/fx update in progress holds Send.
- A landed update refreshes model lists.
**Snapshots.**
- Model menu open with effort submenu, Fast on.
- fx menu with provider row and headings.
- Missing agent dot and "No models available".
- Shortlist dialog with a search miss.
- Permission menu open.
- Locked controls mid-turn.
- Update line in its four states.
**Hard in a native toolkit.** Nested hover submenus that keep keyboard focus right, sliding thumb.
