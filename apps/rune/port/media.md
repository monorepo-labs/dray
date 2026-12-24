# media

What the React app does here. Paths are under `apps/desktop/src` unless they say otherwise, sizes are CSS px, "cmd" is the platform's modifier. Where this and the code disagree, the code is right.

**What it is.** Pictures and recordings in the chat: thumbnails, galleries, the full-window viewer, the inline video player, and a memory budget that draws only what is near the view.

**Commands and events.**
- `read_file` `(app)`: listed in `APP_COMMANDS`, and also answered by the server (`serve.rs`) for remote sessions. Used as the fallback for pictures and to grant video paths.
- `read_attachments` is used by bubbles and queue rows (not by these files).
- `fileSrc`: Tauri asset protocol locally, `drayserver://` or `/file` remotely. Native code must fetch bytes itself.

**Needs.**
- wire: `fileSrc`, `qualify`, `invoke`.
- kit: button, kbd, dialog.
- store: `carriedPreview` (`lib/provisional.ts`).
- base: local storage, `format`, `useFirstFrame` (listed under kit).
- transcript: the scroller must offer `canShift` and `shift`.

**Cases to match.**
- Sent images: 80×80 cropped tiles, 0.5px border, right aligned, wrapping, 6px gap. Max 3, then an 80px "+N" tile that opens at the 4th.
- Returned images: uncropped, max height 320, bordered, left aligned; overflow is a "+N more images" text button.
- In a bot chat sent pictures show whole at their own shape (see `[data-bot-chat]`; I did not read its picture rules).
- Collapsed-segment media: one item draws as itself; two or more are 80px tiles, 3 then "+N". Video tiles show the first frame with a play badge.
- Gallery pictures in text: max height 288, max width min(100%, 576), 8px radius, contain.
- A single proof image: max height 288, 12px radius border, 6px top margin, zoom cursor.
- Viewer: black 80% overlay, image max 80% of its area; Esc cap and close button top right; click on empty backdrop closes, clicks on the picture do not.
- With 2 or more: side arrows at the screen edges, ← and → wrap, filmstrip of 48px thumbs (ring and full opacity on the current, others 50%), "Arrow keys ← → to switch" below.
- Filmstrip shows at most 10; beyond that it scrolls, keeps the current one centred, and fades both ends.
- Arrows are ignored while the video slider has focus. Stepping away from a video stops it. Closing keeps the last picture during the fade and returns focus to the opener.
- One assistant message's pictures and videos form one viewer set, in page order, including ones loading late.
- An unloaded item shows a pulsing box; a broken one stops pulsing.
- Video player: max height 384, 12px radius, own controls (not native): 48px centre play, bar with play or pause, seek, "0:05 / 1:30", full screen. Bar hides while playing until hover.
- Paint a first frame near 0.1s without showing "Pause". Never preload more than metadata. A file that is not a video draws nothing.
- Full screen in a message with 2 or more items opens the viewer instead.
- Recordings (`…/browser(-dev)/recordings/x/y.mp4`) play at once; other video paths are granted through `read_file` first. A refusal is not cached.
- Extensions: png, jpg, jpeg, gif, webp; mp4, m4v, mov, webm. A bare ".png" is not a file.
- Missing image: proof images draw the fallback text or nothing; row images with no path or URL are dropped and the bubble says "image".
- A file read through `read_file` is re-read when it comes near again, since agents rewrite `/tmp/shot.png`; unchanged bytes swap nothing.
- Budget: 128MB of decoded pixels (w×h×4; unknown = 2880×1800). On screen always draws. Near means 2 screen heights. Then left-behind chats. Kept 2 minutes after leaving a chat so switching back paints in the first frame.
- Viewer keeps only current ±1 loaded.
- Sizes are remembered across launches (3000 entries) and learned from the header at idle, one at a time, nearest first, so placeholders take the true size.
- A picture above the view changing height shifts the scroll so the reader does not move; not while following the bottom, gliding or hidden. A gallery row shifts by its tallest only.
- Refused paths are remembered (1000).

**Snapshots.**
- `sent-row`: five images with "+2".
- `returned`: wide and tall screenshot.
- `media-tiles`: images plus a video.
- `viewer`: 12 items, on the 7th.
- `viewer-video`.
- `player`: paused and playing.
- `missing`: broken file, unknown size placeholder.

**Hard in a native toolkit.**
- Video playback, seeking and full screen (the big one; needs a codec stack such as GStreamer or ffmpeg).
- Animated GIF and WebP.
- Blur behind controls.
- The budget logic is shaped by the webview. Native code owns its textures, so port the outcomes (bounded memory, no layout jumps, instant switch back), not `blob:` URLs and observers. `demo/chat-pictures.html` and `demo/video-thumbs.html` show the behaviour.
