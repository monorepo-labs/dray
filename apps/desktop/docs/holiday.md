# Holiday mode

**A Christmas scene behind the new task page, on the holiday days alone** (#2428). Pines, snowmen, two lit trees, falling snow, snow on the wordmark and frost in the corner that the cursor melts. The design is three Mirror frames in [frames/christmas](../frames/christmas), which draw the app's own scene rather than a copy.

**The days are two values**, `FIRST_DAY` and `LAST_DAY` in [holiday.ts](../src/lib/holiday.ts): both included, in local time, and running over new year where the last falls before the first. `useHolidayDays` looks again at local midnight, on focus and on becoming visible, so an app left open picks the day up.

**To see it on any other day**: `VITE_DRAY_HOLIDAY=1 pnpm tauri dev`, or `localStorage["dray.pretendHoliday"] = "true"` in the inspector and a reload. `moves` or `still` in place of `1` forces how the scene is drawn. All of it sits behind `import.meta.env.DEV`, which Vite folds to false, so a release holds none of it.

**Nothing loads outside those days.** [Holiday.tsx](../src/components/Holiday.tsx) is the only way in and every part behind it is `lazy`; a static import of anything in `components/holiday/` puts it in the main chunk. With holiday mode off, only the button's chunk loads. Only the picture for the mode on screen is fetched.

**It costs nothing it need not.** [clock.ts](../src/components/holiday/clock.ts) schedules no timer while the page, its card or the window is out of sight. Snow falls at 20 frames a second, and the frost runs at 40 only while the cursor plays with it. Flakes and lamps are stamped from small sprites, each layer wipes only what it drew last, and the frost redraws only the box that changed. The ice tile and the settled snow are worked out once, in slices, so typing never waits on them.

**It holds still on a machine that draws with no GPU**, as it does for reduced motion ([useStillness.ts](../src/components/holiday/useStillness.ts)). There every frame of anything repaints the window on the CPU: measured on a sandbox, moving snow took 490% of a core however little was drawn. Linux is asked through `draws_in_software` (no `/dev/dri/renderD*`), since WebKit names no renderer; Windows through a WebGL context that refuses software. A dev build forces either way with `VITE_DRAY_HOLIDAY=moves` or `still`, or `localStorage["dray.holidayMoves"]` set to `"true"` or `"false"`.

**A still scene is one canvas, painted flat** (`data-sheet`, [flat.ts](../src/components/holiday/flat.ts)). Four, or one on a layer of its own, made each letter typed and each blink of the caret two to four times dearer. WebKitGTK also blanks a canvas layer nobody redraws once its page has been hidden, which is what opening Settings does, so the picture and the snow on the logo are flat in the moving scene too.

**It sits behind the page and takes no click.** `AppShell`'s `backdrop` goes last in the card with a negative `z-index`, which is why the card is `isolate` while there is one. Where a tall draft comes down over it, the picture, the snow and the frost all thin behind the words. The snowflake has only the room the composer leaves, and goes when a draft fills the page.

**The pictures are rendered**, `winter-dark.webp` and `winter-light.webp`, by [winter-scene.py](../frames/_fixtures/christmas/winter-scene.py) in Blender, with the lamps' places in `winter-lights.json`.

## The living scene

**The picked design, `dzCOQ`, seen only in Mirror until it is built into the app.** The frame [christmas-alive.tsx](../frames/christmas/christmas-alive.tsx) sets `data-holiday="alive"` on `<html>`, which [Holiday.tsx](../src/components/Holiday.tsx) reads in a dev build alone. To ship it, let `Scene` import `HolidayAlive` outright and drop the switch.

**It plays for 20 seconds, then asks for no frame at all.** [HolidayAlive.tsx](../src/components/holiday/HolidayAlive.tsx) holds the loop, [world.ts](../src/components/holiday/world.ts) says what moves and when it is still, [stage.ts](../src/components/holiday/stage.ts) draws it in one WebGL canvas. `data-awake` on the scene's root says whether it is running. Anything new that moves must report itself still, or the page never rests; `world.test.ts` holds it to that.

**Only moving the cursor does anything; nothing wants a click.** It listens on the window and takes no event, so the composer keeps every click. Coming onto the page sets off the lights and one greeting. What stands near slides against the cursor and what is far slides with it. A tree brushed shakes and drops its snow, the ground keeps a furrow that fills in, a snowman passed over waves or lifts its hat, and fine powder drifts after the cursor across the sky. The frost melts in its own corner alone: across the sky it left two hard lines.

**Sending a task blows the scene away.** The new chat takes the page at once, so the canvas moves behind it for under a second and is then removed.

**With no WebGL2, no GPU or reduced motion it is `HolidayScene`'s still picture.**

**Its pictures are the same scene in parts**: `winter-scene.py layers=<dir>` renders each tree, limb and head turn alone for each mode, and [winter-atlas.py](../frames/_fixtures/christmas/winter-atlas.py) packs them into `atlas-dark.webp`, `atlas-light.webp` and the one `atlas.json` both share.
