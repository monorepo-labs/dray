# What to look for in a review

Mistakes we have made here, or that [AGENTS.md](AGENTS.md) forbids. Each one can be seen in a diff. Report one only where the diff shows it.

Rune's API is new. Look a call up at the commit `Cargo.toml` pins before saying it is wrong. Once built, that source is in `~/.cargo/git/checkouts/rune-*/`. Our own fixes to it are in [patches](patches/).

## Drawing too often

1. **A `rune::memo` whose version misses something its closure reads or its handlers capture**: the row stays stale. The palette (`look.version()`) and highlighted code (`ui_code::version()`) count; `laid_width` does not, as Rune tracks it. A handler captures a row's id, never its index.
2. **`on_layout` on something that scrolls**: it fires on every frame of the scroll, and each one runs the whole view, unless the handler says `tx.live_only()`.
3. **A size kept from `on_layout` that decides what is drawn**: it is a frame late. Read `ui_base::laid_width` while drawing. In a list's rows read it only where it counts, as each row that appears then draws the window again.
4. **A mark that moves for as long as an agent works, drawn with `.live_scale`, a looping mask, a turning `Sequence` or a changing number of shapes**: each frame walks the whole window. Use `canvas_with_live` with a fixed number of pieces, or a `Pixels` of a fixed size.
5. **`Part::frame` answering true, or asking `wake_after(Duration::ZERO)`, when nothing on screen moves**: the window never rests. It has to stop once the motion ends, and while `app.out_of_sight()`.
6. **Work or a redraw for each `agent_event` of a chat the app doesn't hold**: background tasks send hundreds a second. A new kind that only an open chat draws belongs in `App::of_a_chat`.
7. **`backdrop_blur` under a solid fill**: nothing shows through, and the blur is still worked out where Rune draws without a GPU. Blur only a see-through surface.

## Holding up the window

8. **`draw`, or anything it calls, that reads a file, asks a server or changes what the app remembers**: it runs on every redraw. Do it in a handler, an event or `Part::frame`.
9. **Files, processes, `block_on`, sleeps, decoding or long parsing in a handler, `event` or `frame`**: they run on the window's thread too. Use `app.call`, `Effect::Aside`, or a thread that comes back through the app's handle.
10. **A picture decoded or kept at its full size**: one photo is megabytes. Go through `ui_pictures`, which decodes near the size drawn and lets go of what is off screen.

## Rune's calls

11. **A long list not in `virtual_rows`, or with `.scroll(…)` on that same element and not on a parent**: every row is built on every redraw. Without `.growth(…)` on it, or with other children beside the rows, it panics.
12. **Two siblings with one key, or a child that comes and goes among others without keys**: Rune tells siblings apart by key, else by place, so focus, scroll and hover move to the wrong one.
13. **`app.float`, or a menu that calls it, from inside a `virtual_rows` row**: rows are built after the window has gathered what floats, so it never shows. Float it from outside the list.
14. **`.animated_changes()` or `.transition(…)` on something nobody asked to animate**: the window lands every change in one frame on purpose, and going to another place must take one.
15. **`on_quit` or `on_window_pointer` set in `Part::window`**: Rune keeps one of each, so one set there takes another's away, or is never called. Use `Part::quit` and `Part::pointer`.
16. **Opening something from `on_hover_change` alone**: it also fires when a page appears under a pointer that lies still. Wait for `on_pointer_move`, as the kit's tooltip does.
17. **`scroll_to…` used to hold the reader's place while content changes**: it stops a scroll under way. `tx.keep_on_screen(key)` doesn't.

## Losing what the reader had

18. **A key that changes while the thing stays, such as a streamed reply's row as it lands**: its scroll, focus and text selection go with the old key.
19. **A reply to `app.call` applied as if the reader were still there**: they may have changed task, typed or closed it. Check it is still what was asked for. Words that failed to send go back to the chat they came from.
20. **A read tried once and left failed when its server was away**: run it again from `Part::connected`, or on `servers_changed` for another machine.
21. **`Part::key` or `key_first` answering true for a key it did nothing with**: the field that has focus never gets it. A field that takes Escape asks `app.tip_escaped` first, and hands on what it has no use for with `app.last_key`.
22. **A merged task settled, or its worktree deleted, by any way but `App::settle_merged`**: that is the one that asks before unsaved work is lost.
23. **A change to the store made on `app.store` and not through `App::chats`**: the calls that change asks for wait until something else changes it.

## Ours to keep

24. **One of the `rune` or OpenCode `rev`s moved alone, or as part of other work**: all of them move together, in a PR of their own, or Rune is built twice and the two don't fit.
25. **A colour written as a literal where the theme has a token**: it is wrong in the other palettes. Take it from `app.look()`.
