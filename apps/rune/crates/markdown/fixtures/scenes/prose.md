# What changed in the queue

The queue now keeps **every prompt** until the agent has it, and *says so* when one is lost. See [the design note](https://example.com/notes/queue) or https://example.com/a/very/long/address/that/has/to/break/somewhere/because/it/runs/past/the/column/of/the/chat?with=a&query=too for the ~~old~~ reasons.

## How it works

1. A prompt lands in `queued/<session>.json` before anything else.
2. The child takes it at the next idle send.
   - One line per prompt, so a crash costs one line.
   - The rest is read back at launch, which is a sentence long enough to wrap onto a second line and show where that starts.
3. Done.

### Still to do

- [x] Save on write
- [ ] Strand what is left
- A plain item with `inline code` in it

> A quote, in the muted colour, with **strong words** and `code`.
>
> A second paragraph of it.

Press <kbd>Ctrl</kbd>+<kbd>C</kbd>, H<sub>2</sub>O and x<sup>2</sup>.

---

#### A small heading

<details>
<summary>What the reviewer sees</summary>

Hidden until opened.

</details>

The last line has a note[^1].

[^1]: Which is explained down here.
