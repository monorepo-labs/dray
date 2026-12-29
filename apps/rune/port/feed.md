# The Feed

Not ported: the React app has none. [SPEC.md](../../desktop/frames/feed/SPEC.md) says how it looks and what each press does. This is what it leaves open, and what was picked.

- **It is an experiment**, off until Settings › Labs turns it on. Off, the app is the one from before it: no row, no page, ⌘J free, opening on the first bot. Turned off while it is up, that is where the reader lands, behind Settings.
- **⌘J stays the reader's** where they bound it to something else while the Feed was off. The Feed's row in Shortcuts then has none.
- **An older turn nobody read** shows only while the app has been open since it ended. After a restart a chat has one post, its last message.
- **A failed turn** with nothing said makes no post. The sidebar still marks it.
- **A bot's own tasks** post their permission prompts and questions, each once. What they report is the bot's to pass on, and so is a question they leave in a message.
- **A stalled task's need** and **a secret or a sign-in to give** are on the "Waiting on you" card and in the chat alone.
- **The space that is up** filters the posts, as it does notifications.
- **A message is cut** after a few lines (`words.rs`). A plan and a question are shown whole.
- **Mark as read on a question asked in a message** closes it as the "Waiting on you" card's X does (`dismiss_question`): the agent is told nothing. Only question cards and prompts go without the button.
- **A post leaves 15 seconds after a response**, counted from the last one.
- **A post with its reply box open never leaves.** Those above it wait too, but only while the caret is in the box.
- **What is half written under a prompt** goes to its chat's own box once the prompt is answered. The frames drop it.
- **Escape shuts the box and keeps the words** for when it opens again. They go to the chat's own box when the post leaves. An empty box shuts by itself once the caret leaves it.
- **A pull request's lines** show while it is open. A merged one's are not read.
- **The number of the pull request** opens it in the browser for a bot's task, and in the task's panel for one of the reader's own.
- **Going offline** takes a machine's posts away until it is back. What was half written in one is kept as long as the app runs.
