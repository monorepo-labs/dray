# TinyASR, copied

`src`, `include` and `LICENSE` are [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) at `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`, with one change, marked "Changed by Dray" where it is: `cap` in `text.rs` takes the language, so a Turkish or Azerbaijani sentence starting with `i` gets `İ`. `Cargo.toml`, `.gitignore` and this file are ours.

Copied, not a Cargo git dependency: that repository carries every model and its history, about 2 GB for each clean build to fetch. Not crates.io either: the 0.1.0 there was published while the project was GPL-3.0. It has been Apache-2.0 since commit `ded454fb` (2026-12-29), so **never copy from before that one**.

Check that nothing else here has moved:

```bash
at=$(mktemp -d)
git clone -q --filter=blob:none --no-checkout https://github.com/dkaraush/tinyasr "$at/git"
git -C "$at/git" archive c2e03f26 src include LICENSE | tar -x -C crates/tinyasr
git diff -R crates/tinyasr   # shows that change alone
git checkout crates/tinyasr   # puts it back
```

To update: copy the same three from a newer commit, make the change again unless it is there, read its LICENSE again, and change the commit above and in `THIRD-PARTY-LICENSES.md`. The models are pinned apart, in `transcription/packs.rs`.
