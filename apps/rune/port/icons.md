# icons

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Every glyph the app draws: agent, tracker, machine and provider marks, file-type icons, PR/issue state marks, Dray's own set, and the lucide/heroicons subsets.

**Commands and events.** None. `AppIcon` shows the image the server/app sends in `ExternalApp.icon` (`list_open_apps` (app), called by files).

**Needs.** kit (cn, Tooltip for MachineMark) — theme (`useTheme` for IssueStateIcon) — issues (`lib/issueColor`, tracker plugin list) — pickers (`lib/acpAgents`) — wire (server list for MachineIcon) — sandboxes (provider labels, plugin market icons) — mentions (`lib/slash` for pluginBrand).

**Cases to match.**
- Ship the used subsets: about 130 lucide names and 30 heroicons 16/solid names (grep the imports; neither is in the file list, and other parts need them).
- File icons: `vscode-material-icons` mapping of file and directory paths to about 910 SVGs, full colour, 16px default.
- DrayIcons: 47 filled 24x24 glyphs where holes are real cut-outs (row colour shows through), not background paint.
- Sidebar strip icons on a 16 grid: New task, Issues, Pulls, New bot, with cut-outs; PanelLeft/Right (mirrored), GitBranch (1.5 stroke), GlobeFilled, ServerFilled.
- AgentIcon: claude, codex (OpenAI), pi, omp, fx, grok, opencode, antigravity; default Claude. Monochrome unless `brand`: Claude #d97757, omp plug #f97316, Antigravity 4-stop gradient.
- evenodd holes on fx, pi, omp, grok, opencode marks (nonzero draws a blob); OpenCode's inner block at 45% opacity; fx keeps its own viewBox.
- Added ACP agent: registry SVG used as a mask in text colour; else first letter on a 15% tile.
- fx provider marks: codex → OpenAI, grok → Grok, else Vercel triangle.
- PR glyphs: open green, draft muted, merged purple, closed red; failing checks turn open/draft red, never merged/closed; label adds ", checks failing". 14px.
- Checks running: dashed circle, yellow, 3s spin.
- Issue state (14px): triage ¼ wedge, started ½, unstarted empty ring, backlog dashed, completed check, canceled cross; tracker colour adjusted for light mode, else Linear defaults.
- Priority (16px): none = 3 faint dashes, low/medium/high = 1–3 lit bars (rest 25%), urgent = filled red square with bang that stays red on a focused menu row.
- Subtask spinner: 6-arm asterisk, 16px, graded opacity (floor 0.2), steps a sixth per frame over 0.9s; still under reduced motion.
- Tracker: linear, github, gitlab built in; plugin image; else first letter.
- MachineIcon: laptop for this machine, boat for sandbox, rack otherwise; by name, "Mac"/"this machine" mean local. MachineMark: 12px server glyph, tooltip "Runs on X", nothing for this Mac.
- KindIcon by server kind: mac, linux, windows, boat, cloud, server.
- Sandbox: boat, instabox cube, agent37 terminal, e2b brackets, plugin image else letter tile.
- AppIcon: fallback window glyph when the app has no icon.
- Handoff: commit, pull request, play; custom = message square.
- pluginBrand: `greptile:*`, `greploop`, `cli-review`, `check-pr` → #28e99f; `/valueOf` must give nothing.
- Icons take current text colour and never shrink in a flex row.

**Snapshots.**
- `marks`: all agent, tracker, machine, sandbox marks, both modes.
- `dray-set`: the 47 glyphs, on a hovered row too.
- `pr-issue`: every PR, check, state and priority combination.
- `file-icons`: a dozen paths and folders.

**Hard in a native toolkit.** SVG masks, gradients and `<image>`/`<text>` inside SVG; `currentColor` tinting; loading ~900 SVG assets cheaply.
