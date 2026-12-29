# holiday

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** From Dec 24 to Jan 3 an animated winter scene, frost and snow on the wordmark behind the new-task page.
**Commands and events.** `draws_in_software` (app), event `window_covered` (Linux).
**Needs.** base (backdrop slot, theme); composer (wordmark, text areas kept clear); kit (tooltip).
**Cases to match.**
- Dates are local and inclusive; rechecked on focus, visibility and page open.
- On/off in `dray.holidayMode` (default on). Dev override `VITE_DRAY_HOLIDAY` or `dray.pretendHoliday`. Assets load lazily.
- Scene sits behind the new-task page, takes no pointer events, fades 900ms; on turn-off it stays 1000ms to thaw.
- Foot snowflake toggle in the composer column, hidden under 44px of room; tooltip at right "Turn off/on holiday mode".
- Scene is 2600x320 px, halves pinned left and right with a 48px seam; it scales by at most 0.84 of width/1080 (±7% to miss trees), whole-scene above 0.84x2600.
- Opening lasts 20s: snow 12.5s, lights from 1.4s every 0.17s, gusts at 2.6, 8.4, 13.6s, snowman waves at 5.2, 7.4, 12.2, 14.4s. Then fully still with zero frames drawn.
- Cursor only, no clicks: entering pulses lights and a greeting (9s apart at least); parallax 29px front, -17px back.
- Trees shake and drop snow; the cursor cuts a furrow that fills in 7s; snowmen wave, lift hats and look at it. At most 640 particles.
- Frost only bottom-left (340x260), melts round the cursor (radius 46), regrows over 5.5s; grows 1.8s, thaws 0.9s.
- Snow thins to about 16% behind composer and lists (46px ramp); frost keeps clear of composer and button.
- 60fps cap; sleeps when unseen, hidden, covered or nothing moves; a step is capped at 0.25s.
- Still version under reduced motion, software rendering or lost GPU: baked picture, seeded flakes, lamp glows.
- Wordmark snow: 132x52 over the 120x40 logo, settles over 16s, same pattern every time.
- Light and dark have separate art.
- Software check: Linux asks `draws_in_software`, Windows refuses a WebGL context with a performance caveat, Mac is never asked.
- Covered window on Linux (`window_covered`) stops drawing; after a gap it redraws.
**Snapshots.**
- Still scene, dark, wide window.
- Still scene, light, narrow window.
- Opening at 6s with lights half lit.
- At rest after 20s.
- Frost corner with a melted patch.
- Logo snow settled.
- Toggle with tooltip, mode off.
**Hard in a native toolkit.** Four WebGL2 shader programs (sprites, blended snowman heads, trodden-snow texture, points), procedural frost, canvas compositing. Needs a custom GPU surface.
