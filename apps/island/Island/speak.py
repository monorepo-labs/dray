"""Dray Island's voice: Caramel-2 or Phonon behind a pipe, so the model loads once.

Run with the caramel-2 checkout's venv, the checkout as cwd; or with
`--phonon <model dir>` under Phonon's own venv. Reads one JSON line per command
on stdin: {"say": text, "id": n, "voice": v} queues a reply behind any others,
in Caramel's male voice unless v is "female", or Phonon's voice named v;
{"cancel": n} drops one, {"stop": true} drops them all. Writes frames on
stdout, each an int32 id and an int32 count (little-endian) then that many
float32 samples at 48 kHz mono. A count of 0 ends a reply, a negative count
opens a chunk of that many characters with no samples after it, and id -1
count 0 says the model is loaded.

`python speak.py --check` runs the text cleaning's self-check alone.
"""

import json
import os
import queue
import re
import struct
import sys
import threading

VOICE = "caramel-2-male"


def speakable(md: str) -> str:
    """A reply as it should sound: no code blocks, tables, URLs or markup."""
    text = re.sub(r"(?ms)^\s*(```|~~~).*?^\s*\1[^\n]*$", " ", md)
    # An unclosed fence at the end is still code.
    text = re.sub(r"(?s)(```|~~~).*$", " ", text)
    text = "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("|"))
    text = re.sub(r"!\[[^\]]*\]\([^)]*\)", " ", text)
    # A link says its label, never its address.
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"<https?://[^>]*>|https?://\S+", " ", text)
    text = re.sub(r"<[^>]+>", " ", text)
    text = re.sub(r"`([^`]*)`", r"\1", text)
    text = re.sub(r"(?m)^\s{0,3}(#{1,6}|>|[-*+]|\d+[.)])\s+", "", text)
    text = re.sub(r"(\*\*|__|\*|~~)", "", text)
    text = re.sub(r"(?m)^\s*([-*_]\s*){3,}$", " ", text)
    return re.sub(r"\s+", " ", text).strip()


def chunks(text: str, most: int = 220) -> list:
    """Sentences gathered up to `most` characters: long text is where the model slips.
    The first clause goes alone, so the voice starts on it while the rest is made."""
    out, cur = [], ""
    head = re.match(r"^(.{12,60}?[,;:.!?…])\s+(?=\S)", text)
    if head:
        out.append(head.group(1))
        text = text[head.end():]
    for s in re.split(r"(?<=[.!?…])\s+", text):
        if cur and len(cur) + len(s) + 1 > most:
            out.append(cur)
            cur = s
        else:
            cur = f"{cur} {s}".strip()
    if cur:
        out.append(cur)
    return out


def check():
    md = (
        "Done. I opened [PR #12](https://github.com/x/y/pull/12) for it.\n\n"
        "```bash\nrm -rf /\n```\n\n"
        "| a | b |\n|---|---|\n| 1 | 2 |\n\n"
        "- **Tests** pass, see https://example.com/log\n"
        "Run `pnpm test` next."
    )
    got = speakable(md)
    assert got == "Done. I opened PR #12 for it. Tests pass, see Run pnpm test next.", got
    assert speakable("Before\n```\nunclosed code") == "Before"
    assert chunks("One. Two. Three.", most=9) == ["One. Two.", "Three."]
    assert chunks("The sea keeps time, rising slowly. It rests.") == ["The sea keeps time,", "rising slowly. It rests."]
    print("ok")


def caramel():
    """Caramel-2's stream of 48 kHz chunks for one text."""
    sys.path.insert(0, os.getcwd())
    from caramel import CaramelEngine

    engine = CaramelEngine()

    def stream(text, voice):
        # `engine.stream` with each 160ms patch sent as it is made, not two at
        # a time: the first sound is out ~0.2s sooner.
        state = {}
        voice = "caramel-2-female" if voice == "female" else VOICE
        for patch in engine._patches(text, voice, 697, 7, "normal", "cosine125_180"):
            yield engine.vocoder.decode(patch, state)

    return stream


def phonon(model):
    """Phonon 31m's stream, its 24 kHz doubled to the 48 kHz the island plays."""
    import numpy as np
    import ptts

    # Its default of a thread per core is slower for one stream.
    ptts.set_num_threads(4)
    tts = ptts.TTS(model, lang="en", quant="q8")
    assert tts.sample_rate * 2 == 48000, tts.sample_rate

    def stream(text, voice):
        last = np.zeros(1, np.float32)
        with tts.stream(text, voice=voice if voice in tts.voices else "default") as audio:
            for x in audio:
                if not len(x):
                    continue
                # Each new sample after the midpoint between it and the one before, the chunk's first carried over.
                xp = np.concatenate([last, x])
                y = np.empty(2 * len(x), np.float32)
                y[0::2] = (xp[:-1] + xp[1:]) / 2
                y[1::2] = x
                last = x[-1:]
                yield y

    return stream


def main():
    out = sys.stdout.buffer
    lock = threading.Lock()

    def frame(id_, samples=None):
        n = 0 if samples is None else len(samples)
        with lock:
            out.write(struct.pack("<ii", id_, n))
            if n:
                out.write(samples.astype("<f4").tobytes())
            out.flush()

    stream = phonon(sys.argv[sys.argv.index("--phonon") + 1]) if "--phonon" in sys.argv else caramel()
    # The first stream compiles the model's steps; done now, the first reply starts fast.
    for _ in stream("Hi.", None):
        pass
    frame(-1)

    jobs = queue.Queue()
    dropped = set()
    floor = [0]

    def gone(id_):
        return id_ in dropped or id_ < floor[0]

    def read():
        for line in sys.stdin:
            try:
                cmd = json.loads(line)
            except ValueError:
                continue
            if "say" in cmd:
                jobs.put((cmd["id"], cmd["say"], cmd.get("voice")))
            elif "cancel" in cmd:
                dropped.add(cmd["cancel"])
            elif cmd.get("stop"):
                # Ids only grow, so everything said so far is below the next one.
                floor[0] = cmd.get("next", floor[0])
        jobs.put(None)

    threading.Thread(target=read, daemon=True).start()
    while (job := jobs.get()) is not None:
        id_, md, voice = job
        for part in chunks(speakable(md)):
            if gone(id_):
                break
            with lock:
                out.write(struct.pack("<ii", id_, -len(part)))
                out.flush()
            for samples in stream(part, voice):
                if gone(id_):
                    break
                frame(id_, samples)
        if not gone(id_):
            frame(id_)


if __name__ == "__main__":
    check() if "--check" in sys.argv else main()
