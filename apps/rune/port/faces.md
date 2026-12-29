# faces

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** The drawn marks for actors: animated bot faces, people avatars, the thinking orb and the switcher dot track.

**Commands and events.** None. `useAvatar`/`Avatar` fetch avatars.githubusercontent.com and gravatar.com over HTTPS. The `bot.avatar` value (`shape`, `hue`, `colour`) comes from the server.

**Needs.** kit (cn only) — theme (light/dark mode, theme change to re-ink the orb). External: `@yogesharc/thinking-orbs` 0.1.x (its `orb-core.js`, `shapes.js`, `renders.js`, about 1000 lines of built JS, plus the patch in `pnpm-workspace.yaml`) must be ported; I did not read it.

**Cases to match.**
- 10 shapes: round, boxy, capsule, nub, cloud, hexagon, triangle, clover, ghost, brain; paths and per-shape eye width/height/gap/centre from `lib/botShapes.ts`, 100-unit box.
- Retired `organic` → round, `sun` → nub, unknown → round.
- 12 colours with exact fills from `lib/botAvatar.ts`; a hue with no name maps to one of the 8 old colours, else `oklch(0.68 0.15 hue)`.
- `seededAvatar(seed)`: 31-multiply hash then mix; must give the same face as iOS and web (tests pin it).
- Gradient finish (ships): radial at 32%/24%, stops 0 / 55% / 100% (34% white, base, 22% black); inner rim stroke 9 units, blur 3, opacity 0.53; eyes white gradient .95→.72.
- Gradient eyes: light (white gradient) in the light theme, #1d2440 in the dark theme; white and yellow faces keep #1d2440 in both. White body has its own three tints, deepened in dark mode.
- Flat finish (dev switch): eyes #202020, but white 92% in the light theme except on yellow; white body gets a 14% black hairline, and in light mode is drawn #1f1f1f.
- Unpicked avatar draws from the seed. Faces overflow their box when breathing (not clipped).
- States: idle = fully still (no repaints); alive = breathe, glance left then right, blink; working = same at half reach with eyes replaced by 3 typing dots (0.3s crossfade; dots 1.2s, 0.15s apart).
- Pace 0..1: breath cycle 10s→2.5s, blink 4s→1s, reach 0.6→1.4; `rareBlink` doubles the blink period.
- Motion `subtle` (reach x0.4) when drawn ≤20px, else full; `still` faces never move or follow.
- Faces side by side are out of phase (delay from seed mod 5s); a face taking over never starts mid-blink.
- Pointer over a moving face: eyes turn on a sphere (radius 36, ±32 degrees, tilt 0.6), face grows 6%, critically damped spring 48 rad/s; CSS motion pauses; returns on leave; off under reduced motion.
- Reduced motion stops all face animation.
- `faceOf`: busy → working; asking → alive 0.5; unread → alive 0; else idle.
- Subtask spinner: 6-arm asterisk, 16px, graded opacity (floor 0.2), steps a sixth per frame over 0.9s; still under reduced motion.
- SessionAvatar: a still 16px seeded face from the session id.
- Person avatar: 16px circle, initial underneath, image covers it when loaded, stays initial on error.
- Email → GitHub noreply id first, else Gravatar SHA-256 of trimmed lowercase with `d=404`, size 48; cached per process.
- Orb: foreground ink (not the surrounding muted colour), sizes 20 (rows) and 16 (tabs), 20 frames a second (50ms), nothing drawn while off screen, sleeps between blinks, re-inks on theme change.
- Orb state/variant pairs used in the app: working, working/gyro, idle/blink, searching, searching/lighthouse, background/spiral, waiting, retrying, reasoning, compacting. Dot radius floor 0.45px.
- DotTrack: 4px dots, 4px gap, 5 visible slots (36px), active always centred, row slides 200ms, ends faded from 30%/70%, fixed 6px height, nothing for 1 entry.
- BotFacesArt: three faces (Developer working, Designer, CTO) on white, 16:9, sized relative to width.

**Snapshots.**
- `shape-colour-grid`: 10 shapes by 12 colours, light and dark.
- `states`: idle, alive frame, working dots at 20, 32 and 96px.
- `follow`: pointer at a corner.
- `orbs`: every state/variant at 16 and 20.
- `avatars` and `dot-track` (2, 5, 12 entries).

**Hard in a native toolkit.** SVG radial gradients, clipped Gaussian rim and per-element transforms at many instances; keyframe timing must be cheap (only moving faces repaint); the orb library rewrite; `color-mix in oklab`.
