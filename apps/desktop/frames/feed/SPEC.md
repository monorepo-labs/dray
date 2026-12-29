# Feed: spec for the builder

The final design is **A4**. It will be built in `apps/rune`. Sizes are px, colours are the app's tokens (`App.css`, which Rune reads as `look.c.<token>`).

Three kinds of statement here. Plain text is **decided**. [Drawn, never discussed](#drawn-never-discussed) is what the frames show because something had to be drawn. [Open](#open) is what nobody has decided: ask before building it.

## Frames

Open them with the Mirror app or `mirror check feed/<name> -o out.png` from `apps/desktop`.

| Frame | ID | Shows |
|---|---|---|
| `timeline-4` | KrBtR | **The Feed, whole.** The one to match, bar the order: its posts are placed to fit every kind on one screen |
| `kinds-4` | Vn4Kd | Every kind of post |
| `questions-4` | Qs4Rt | Questions: at rest, typed, picked, long options |
| `reply-4` | Rp4Wc | Reply: at rest, open, writing, sent, on work and on a prompt |
| `acted-4` | Ac4Ym | After a like, a reply, an answer, a skip, an allow, a deny |
| `leaving-4` | Lv4Hb | A post halfway through leaving |
| `empty-4` | Em4Pz | The empty Feed |
| `reach-row-4` | Rw4Jx | The sidebar row, wide and folded |
| `question-card-one-4` | Cq4Un | The question card in a chat, one answer |
| `question-card-several-4` | Cq4Sv | The question card in a chat, several answers |
| `icons-4` | Ic4Nz | The icons that were compared. Picked: the filled arrow and the open book |

Their parts are in `frames/_feed6`: `size.ts` has the sizes, `post.tsx` the post, `questions.tsx` the rows, `card.tsx` the card in a chat, `read.tsx` Mark as read, `glyphs.tsx` the icons. Older frames without a `-4`, and `sizes-4` and `read-4`, are earlier rounds. Don't build from them.

## What it is

An inbox drawn like a social feed. When something needs the reader, it is a post.

- It ships as an experiment: Settings › Labs has a Feed switch, off until the reader turns it on.
- While it is on, the app always opens on the Feed, empty or not. Off, nothing of the Feed is in the app, and it opens where it did before.
- Posts come from bots and from the reader's own tasks in the sidebar. There are no other people.
- It never shows progress, and nothing shows how long a post has left.

### A post appears for

1. A question with options.
2. A permission prompt.
3. Work that is done.
4. Work to review.

One post per update, newest first. A finished post is the chat's unread last message.

### A post leaves

- 15 seconds after a response: a like, a reply, an answer, a skip, an allow or a deny. Until then it stays, so the reader can like it and still write.
- Opening the reply input stops that post's timer, before anything is typed. Sending the reply starts 15 seconds again, and so does closing the input without sending. Words left in it then go to the chat's own box as the post leaves.
- At once after Mark as read.
- When the reader reads the chat of a finished post.
- When a question or prompt is answered in the chat instead.
- A question card or prompt stays until it is answered, in the Feed or in the chat. A reply never answers a card. A question asked in a message has no Skip: a reply is its answer, and Mark as read puts it away.
- Any other post stays.

## What each button does

| Button | Where | Does |
|---|---|---|
| Like | Work done, work to review | Sends a 👍: a reaction on a bot's message, a message to one of the reader's own tasks. The heart turns red, the label stays "Like", nothing moves |
| Reply | Beside Like | Opens the input in its own place. Like folds to its heart |
| Mark as read | After Reply, on every message | Clears the post at once, marks that chat read and closes the questions asked in that message, which leave the "Waiting on you" card too. Sends nothing to the bot or task. Stays after a like, or a reply to finished work. If a question can't be closed, the post comes back and says why |
| Reply icon | Right after Deny | Opens and closes the input under the buttons |
| Send, or Return | The input | Sends a message to that bot or task. Shows as "You: …" and closes the input |
| Allow once, Always allow, Deny | Permission prompt | Answers it. The buttons go, the command stays, "You: Allow once" shows |
| An option | Question, one answer | Answers at once |
| An option | Question, several answers | Ticks or unticks |
| Something else… | Last in every question | Typing here is an answer, not a reply |
| Answer | Several answers | Sends what is ticked and typed. Off until there is something to send |
| Answer, small | Inside "Something else…", one answer | Sends what is typed. There once something is typed |
| Skip | Every question | Skips it |

- A like is the same 👍 as in the chat, with all it means there: to a bot with Auto merge on, it is the go-ahead to merge.
- A question or prompt has no Like, before or after its answer. A question card has no Reply; a question in a message has Reply and Mark as read.
- Once answered, only the answer shows: no Like, no Reply. A prompt keeps its command.
- Question cards and permission prompts have no Mark as read: they are answered or skipped.
- Work ready to merge has no merge button and no line about merging.
- `react_to_message` refuses a task, so a like on one goes as an ordinary message.
- There is no dislike. The reader says it in a reply.

## Sizes

**Post.** 600 wide at most, centred. The face is 40, 14 from the left and 2 from the top. Everything else starts at 66 and is 520 wide.

| | |
|---|---|
| Between posts | 48. No line between them |
| Above the first, under the last | 12, 40 |
| Name line to words | 2 |
| Between words, rows, picture, buttons, input, "You:" | 10 |
| Between a question's rows | 6 |
| Between buttons | 6 |
| Between two "You:" lines | 8 |

**Parts.** Heights include the 1px border every button and row has, drawn or not.

| | Height | Corners | Inside |
|---|---|---|---|
| Allow once, Always allow, Deny, Answer | 34 | lg (10) | 12 each side. Answer is at least 80 wide |
| Reply icon | 34 × 34 | lg | Icon 16 |
| Like, Reply, Mark as read | 34 | lg | 9 left, 12 right, icon 16, gap 6 |
| Skip | 34 | lg | 14 each side, so its word lines up with the rows' words |
| Option rows, command box | 36 | lg | 14 each side, 7 above and below. Rows grow when words wrap |
| Reply input | 36 | lg | 14 left, 3 right |
| Mic, Send | 28 × 28 | Full: circles, as in the chat composer | Icon 16, 4 apart, 4 from the edge all round. The frames draw them square, and this wins |
| Answer, small | 24 | md (8) | 8 each side |
| Tick box | 16 | 5 | Check 12. Gap 10 to the words |
| Picture, video | 520 wide | 2xl (18) | Hairline drawn over its edge |

- **Like hangs out 10 to the left**, so its heart lines up with the words. The hover fill starts left of them.
- **With the input open, the heart is 36 × 36** and stays where it was. The input starts 6 after it.
- **The prompt's buttons stay on one row.** Always allow gives way: its text ends in "…" and the whole of it is in a tooltip, only when cut. A long command scrolls sideways.
- Rune's `Button` has 32, 28 and 24 today, so 34 is a new size there.

**Icons.** All filled, 16 × 16.

| | Icon |
|---|---|
| Like | Lucide's `heart`, filled as well as stroked |
| Reply, and the icon after Deny | The app's reply arrow, filled. Drawn for this: `ReplyFilled` in [`_feed6/glyphs.tsx`](../_feed6/glyphs.tsx) |
| Mark as read | Heroicons 16 solid `BookOpenIcon`, from the filled set the app already uses |

Rune has neither the arrow nor the book yet. Its `scripts/icons.mjs` draws `crates/icons/src/generated.rs` from what the React app imports.

**Question card in a chat.** Same rows, buttons and gaps. 448 wide at most. Each row ends in its number, a 20 × 20 keycap.

## Text

| | Size / line | Weight | Colour |
|---|---|---|---|
| Name | 14 / 20 (`SM`) | 400 | `foreground` |
| Task, or project | 14 / 20 | 400 | `muted-foreground` |
| Age | 14 / 20, even digits | 400 | `muted-foreground` at 70% |
| Words, "You: …" | 16 / 24 (`BASE`) | 400 | `foreground`. "You:" is `muted-foreground` |
| Buttons | 14 / 20 | 500 | By variant, below |
| Skip | 14 / 20 | 400 | `muted-foreground` |
| Option | 14 / 20 | 500 | `foreground` |
| Its description, "Something else…" | 14 / 20 | 400 | `muted-foreground` |
| Command | 13 / 20, mono | 400 | `foreground` |
| Reply input | 14 / 20 | 400 | `foreground`, "Reply to CEO" in `muted-foreground` |
| Pull request number | 13 (`UI`) | 400 | `muted-foreground` |
| Added, removed | 13 (`UI`), mono | 400 | `accent-add`, `destructive` |
| Question in the chat card | 15 / 24.75 (`CHAT`) | 500 | `foreground` |

## Colours

No literal colours anywhere. That is what makes every palette work.

| Part | Token |
|---|---|
| Allow once, Answer | The app's `Default` button: `button-primary`, shadow `--shadow-button` |
| Always allow | `Outline` |
| Deny | `Destructive` |
| Like, Reply, Mark as read, Reply icon, Skip | `Ghost`: no fill, no border until hovered. The Reply icon keeps its fill while the input is open |
| Heart, arrow, book | `muted-foreground`. A liked heart: `destructive` |
| Rows, command box | `muted` at 50%, no shadow |
| Row hovered, picked, or being typed in | `muted` |
| Tick box | Border `foreground` at 25%. Ticked: `primary`, check `primary-foreground` |
| Reply input | `composer`, border `edge-surface`, shadow `--shadow-composer`, or `--shadow-surface` where that has none |
| Send | `primary`. With nothing typed: `muted`, arrow `muted-foreground` |
| Picture's edge | `hairline-strong` |
| Number keycap | `background` at 60%, `muted-foreground` |
| Open pull request | `accent-add` |
| Count and dot on the sidebar row | `accent-command` |

**Light mode** has the same sizes and tokens. In the Default palette, Allow once and Answer are near black while Send and a ticked box are blue, since those two use `primary`. That is right. Checked in Default, dark and light, and in Gruvbox dark.

## Keyboard

- **In the Feed, numbers do nothing** and are not shown.
- **In the chat card, numbers pick.** With one answer, a number sends it at once. With several, it ticks or unticks. The last number goes to "Something else…".
- **Reply input:** opening it puts the caret in it.
- **"Something else…":** Return answers, Shift+Return is a new line.
- Focus rings are the button's own.

## Drawn, never discussed

Nobody asked for these and nobody objected. Keep them unless told otherwise, and say so in the PR.

- **Leaving:** fades out in 180ms. Its room closes in 300ms, starting 120ms in, on `cubic-bezier(.3, .7, .2, 1)`.
- **A like:** the heart grows in from half its size in 300ms.
- **Closing the input:** Escape, or leaving it empty. The window losing focus does not close it.
- **Mark as read** is hidden while the input is open.
- **A skip** shows as "You: Skipped".
- **Return in the chat card** sends a question with several answers.
- **Name line:** a bot's post has the bot, then the task. A task with no bot has its own title and face, then the project. Name, task and pull request number underline when hovered.
- **Faces:** a post that asks moves at pace 0.5, any other at 0, as the app does for a chat waiting on the reader and an unread one.
- **Empty Feed:** the reader's bots' faces, "Nothing needs you", "Your bots and tasks post here when they do."
- **Sidebar row:** first in the strip, with its own icon. The count is posts still waiting on the reader. It takes the place of the keys. Folded, it is a dot.

## Open

**Like**

1. Settled: a like can't be taken back. A second click does nothing, and the heart stays red.

**Posts**

2. When is a finished post work to review? The only difference drawn is the pull request number.
3. Do the 15 seconds survive a restart? Are posts the same on the phone and on another computer?
4. What do the name, the task and the pull request number open?
5. What shows when a server is offline, or an answer fails to send?
6. What happens to a half-written reply when its prompt is answered? The frames drop it.

**Questions and prompts**

7. One request can hold several questions. The app's card steps through them with Previous and Next. Neither the Feed nor the new card has been drawn with more than one.
8. Options with a preview, prompts with more than three choices, a plan to approve, and a prompt with no command are not drawn.

**The rest**

9. ⌘J for the Feed is drawn on the row but was never agreed. Nor were keys to move between posts, like, reply or mark as read.
10. Does the reply take pictures, @bots, /skills or more than one line? It is drawn as one line of text with a mic.
11. How it looks in a window narrower than 600, or beside an open panel.
12. How several pictures, or a very tall one, are shown in one post.
