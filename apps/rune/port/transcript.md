# transcript

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The chat scroller: turns, user bubbles, assistant rows, folds, the live streaming footer, queued prompts, waiting indicators and the skeleton. It also owns the pure model (`lib/transcript.ts`) that cuts the event log into turns, tool groups and subagent runs.

**Commands and events.**
- Invoked directly: `react_to_message` (bot chat only).
- Via the store: `get_session_by_id` (`turns: 8`; `lite` for remote sessions, `bot` for bot chats), `get_session_page` (16 turns, or 64 when hunting a reply), `get_session_calls`, `cancel_queued` (Esc), `interrupt_session` ("Now").
- Events: `agent_event` (store). Queue rows also follow a queue-changed event from the store (name not checked).
- No `(app)` commands.

**Needs.**
- store: events, streaming block, `working`, `apiRetry`, `compacting`, queued messages, older-page load and drop.
- markdown: assistant text, bubble inline marks, file links.
- tools: tool rows, groups, streaming row, subagent row.
- media: `ImageRow`, `MediaRow`, picture-root scroll shifting.
- bot-chat: `BotTranscript`, `Replyable`/`ReplyQuote`, reactions, merge and issue cards, `PartyChip`.
- cards and secrets: permission, question, secret and vault cards drawn under the turns.
- faces: `Orb`, `SessionAvatar`, `BotAvatar`.
- kit: button, tooltip, `ShortcutKeys`.
- base: hotkeys, `format`.

**Cases to match.**
- Column max 768px (`max-w-3xl`), centred, padding 24px, 16px between turns, 12px between rows inside a turn.
- A turn runs from a non-queued main-thread `user_message` to `turn_completed`. A queued prompt stays inside the running turn. Events before any prompt form a head turn. `agent_switched` draws nothing and splits nothing.
- Order by `seq`, but prepend pages in log order. Subagent `seq` restarts at 0.
- A finished turn with 3 or more hidden rows (`COLLAPSE_MIN`) folds to "N tool calls · M messages", or "N steps". Then comes the final answer. Fewer rows draw flat. Zero-count parts are omitted and words are singular for 1.
- The fold toggle is muted text with a 12px chevron. The chevron shows only on hover, or rotated 90° while open. No card.
- Each queued prompt cuts the turn into segments with their own folds. A closed stretch stays unfolded while a call in it is still pending.
- A collapsed segment draws its pictures and recordings under the summary (`segmentMedia`). Do not repeat a recording the final answer names.
- A running turn shows only its newest 5 rows (`LIVE_ROWS`) under a fold line. Height and translate ease 300ms, only when a new row arrives. The top 48px of the window fades out.
- A row in the live window changing height must not push the visible rows. A row the reader expanded stays open when the turn finishes.
- `finalText` replaces the last assistant message in the folded view. Never show it twice. A turn with no `finalText` (interrupt) falls back to its last message once closed.
- Failed turn: one red wrapping line, the harness's sentence or "Turn failed". No icon. Never show `stopReason`. Drop a trailing assistant block equal to that sentence. Aborted turns draw no red line and keep the block.
- Reasoning: empty or encrypted draws nothing and takes no row. Settled reads "Thought" with a chevron, closed, then italic muted text. Streaming reads "Thinking" with an orb, clamped at 280 chars, expandable, never splitting an emoji.
- Other rows: `error` red pre-wrap; `notice` muted and wrapping; rate limit ("Usage limit reached. Resets …", muted "billed as usage" for overage, an org-overage sentence); permission denied shows the first line only, prefixed "Permission denied." unless "denied" is in the first 40 chars; "Compacted · Saved 12k tokens" (aborted draws nothing).
- Secret answer lines and merge or issue cards are never hidden by a fold. Cards sit before the first queued prompt typed after them.
- User bubble: right aligned, max 85%, radius 12, padding 12×8, card fill, shadow in light. Long unbroken strings break anywhere. Images sit above and outside the bubble.
- Bubble clamps at 3 lines (1 for relayed agent messages, 3 for routines). "Show more"/"Show less" sits inside the bubble at UI size, 70% opacity, and appears only when the text is really clipped. Focusing a clipped link opens it.
- Bubble colours commands, mentions, paths, issues, sessions, bots and URLs. It draws bold, italic, strike, code and links without delimiters. Mentions and paths show `@filename` with the full path on the tooltip; copy gives the original text.
- A Greptile-family command fills the bubble with `#28e99f` and dark ink.
- Relayed message: a button above with a 16px avatar, title, and "on <machine>"; click opens the sender. The sender prefix line is stripped. `kickoff` prompts draw nothing.
- A send still uploading is at 55% opacity with "Uploading N%". A missing image shows an icon and "image".
- Queued prompts: the same bubble at 55% opacity, below the transcript. Only under the newest, muted: "Esc to cancel", plus "Now <chord> ·" on fx and OpenCode in the focused pane only. A queued mention dims its directory.
- Working indicator: orb plus a shimmering word, one of Working, Cooking, Brewing, Thinking, picked once per wait, with "N tokens" when above 0.
- It shows only when busy, the last turn is open, and there is no compaction, retry, card or streaming block. On fx it also shows under the preview.
- Retry line: "Retrying — attempt 2 of 10 (529 overloaded)"; no "of" when max is 0; fx's `message` is used verbatim. Compaction line: "Compacting context".
- Background tasks row: spiral orb and "N Background Task(s)"; click opens the panel.
- The preview lives inside the last turn's stack, so the committed row swaps in with no jump. Settled markdown blocks are not redrawn. Deltas repaint at most once a frame and only the preview row.
- Stick to bottom within 40px. Only an upward wheel over this scroller (not a nested one with its own scroll) or a real position change unpins. A scroll event left by our own pin must not unpin.
- A send re-pins even if the reader had scrolled up. Each session remembers its scroll spot (top row plus offset) across switches and hidden tabs.
- "Scroll to bottom": 28px round secondary button, 16px above the bottom, centred, tooltip with ⌘↓ (`chat.bottom`). Smooth when idle, instant when busy. The chord works only in the active pane.
- Window: 24 turns while following, +16 when within one screen of the top, then read a page. Keep the anchor row still when a page lands. At the bottom, let older pages go. A card older than the window still shows.
- Permission and question cards linger 500ms after the last one empties, and never leak into another session.
- A call with no result is pending only while the session is live or its background task is held. Otherwise it reads "No result — the session ended before this call finished." A non-queued prompt abandons open main-thread calls, never a live subagent's.
- Skeleton: two fake turns, bottom aligned, faded top 45%, pulsing as one; still when the server is down. Held messages draw under it with no Esc hint.
- Double-click on inline code selects the whole run. Copying a chip yields its full text.
- A jumped-to message scrolls to centre and lights for 1000ms.

**Snapshots.**
- `turns-folded`: three finished turns, one opened.
- `live-turn`: 9 rows running, fold line, faded window, working indicator.
- `queued`: a running turn with a queued prompt mid-work and two held ones below, fx hint.
- `bubbles`: long clamped, mention/URL/code marks, relayed, Greptile brand, image only, uploading.
- `failures`: red turn, rate limit, denial, compacted, retry.
- `streaming`: thinking preview, then text preview.
- `skeleton`: still and pulsing.

**Hard in a native toolkit.**
- A variable-height virtual scroller with bottom pinning, anchor restore and smooth glides.
- Selection and copy across many rows, with chip substitution.
- Line-clamp with real overflow measurement.
- The mask fade and translate animation of the live window.
- Shimmer text (a moving gradient clipped to glyphs, 2s).
- Much of the DOM-specific care (pixel snapping, WebKit restyle parking, `holdsScroll`) need not be ported; the visible behaviour must.
