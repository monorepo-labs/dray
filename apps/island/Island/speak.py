"""Dray Island's voice: Caramel-2 behind a pipe, so the model loads once.

Run with the caramel-2 checkout's venv, the checkout as cwd. Reads one JSON
line per command on stdin, {"say": text, "id": n} or {"stop": true}; writes
frames on stdout, each an int32 id and an int32 sample count (little-endian)
then that many float32 samples at 48 kHz mono. A count of 0 ends an utterance,
and id -1 count 0 says the model is loaded.

`python speak.py --check` runs the text cleaning's self-check alone.
"""

import json
import os
import queue
import re
import struct
import sys
import threading

VOICE = "caramel-2-female"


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
    """Sentences gathered up to `most` characters: long text is where the model slips."""
    out, cur = [], ""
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
    print("ok")


def main():
    sys.path.insert(0, os.getcwd())
    from caramel import CaramelEngine

    out = sys.stdout.buffer
    lock = threading.Lock()

    def frame(id_, samples=None):
        n = 0 if samples is None else len(samples)
        with lock:
            out.write(struct.pack("<ii", id_, n))
            if n:
                out.write(samples.astype("<f4").tobytes())
            out.flush()

    engine = CaramelEngine()
    # The first stream compiles the model's steps; done now, the first reply starts fast.
    for _ in engine.stream("Hi.", VOICE):
        pass
    frame(-1)

    jobs = queue.Queue()
    current = [None]

    def read():
        for line in sys.stdin:
            try:
                cmd = json.loads(line)
            except ValueError:
                continue
            # A newer say replaces whatever is speaking, as a stop does.
            current[0] = cmd.get("id")
            if "say" in cmd:
                jobs.put((cmd["id"], cmd["say"]))
        jobs.put(None)

    threading.Thread(target=read, daemon=True).start()
    while (job := jobs.get()) is not None:
        id_, md = job
        for part in chunks(speakable(md)):
            if current[0] != id_:
                break
            for samples in engine.stream(part, VOICE):
                if current[0] != id_:
                    break
                frame(id_, samples)
        frame(id_)


if __name__ == "__main__":
    check() if "--check" in sys.argv else main()
