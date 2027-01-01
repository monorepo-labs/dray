# What a Mac's player can't play

AVFoundation opens no WebM, Matroska or AVI, no VP9 or AV1 in an MP4, and no HEVC marked `hev1`. This crate does, with FFmpeg, for `ui-pictures`, which asks it only for a file the system's player came to nothing with (`another` in `crates/pictures/src/sound.rs`). Windows' and Linux' players take decoders a reader can add, so their apps have none of this.

| | Read |
|---|---|
| Files | WebM, Matroska, AVI, MP4 and MOV |
| Pictures | H.264, HEVC, VP8, VP9, AV1, MPEG-4 (Xvid, DivX), Motion JPEG |
| Sound | AAC, MP3, Opus, Vorbis, FLAC, PCM |

Nothing else is built in: each reader is one more a stranger's file can go at. Left out on purpose: AC-3 and DTS, WMV, and ProRes and ALAC, which AVFoundation has.

## How it goes

- **`program/dray-media.c`** reads, decodes and turns sound to 48 kHz. One runs for each player, and it touches nothing but its two pipes: it asks the app for the bytes of the file, so a file on another machine is no different from one here. The app says how many frames and samples it may send. An avi never says when a picture is due, only how they are decoded, so the program works that out. VideoToolbox decodes on the chip where the Mac has it for that format, software where not, and in a virtual Mac, whose chip may never answer.
- **`src/wire.rs`** is what the two say to each other, and checks all of it. What is too much there ends the player, so the program keeps to the same limits: 1 MB of the file at once, and no side of a picture over 8192.
- **`src/tape.rs`** is the player's state, with no clock and no threads of its own. The sound is the clock.
- **`src/player.rs`** has the calls of Rune's `Player` that Dray makes, over a `NativeSurface`.

**A video may come from anyone.** So on a Mac the program shuts itself in a sandbox before it reads the first byte: no file, no network, no other program, only what decoding on the chip asks of the system. The app gives it no environment and takes its word for nothing. One that breaks, or says nothing for 20 seconds with work to do, fails its player, and the file reads as one that can't be played.

## The libraries

FFmpeg and dav1d as [`libs/SOURCES`](libs/SOURCES) pins them, unmodified, cut down by [`libs/build.sh`](libs/build.sh) and under the LGPL 2.1: nothing of the GPL, nothing nonfree, which the script checks. They are separate libraries, for both chips, in `Contents/Frameworks`. Their licences are in `libs/licences`, which `packaging/licences.mjs` puts in the Mac app's.

**A release never compiles them.** [media-libs.yml](../../../../.github/workflows/media-libs.yml) did, once, on a GitHub Mac, and [`libs/PIN`](libs/PIN) names what it made by its sum. `packaging/bundle/build.sh --beside` takes that with `libs/fetch.sh` and compiles the program against it, in a second.

To change them, for a security fix in FFmpeg above all:

1. Edit `libs/SOURCES` or `libs/build.sh`. Check FFmpeg's signature on the archive yourself: the sum only keeps it what you checked.
2. Push to a branch. The workflow builds them, plays a file of each kind on both CPUs, and prints the new `PIN`.
3. Commit that as `libs/PIN`, with the versions in `libs/licences/LICENSE-FFmpeg`. Where a library's number went up, `packaging/bundle/tauri.conf.json` names the files.
4. On `main` the workflow puts them, and the sources, on downloads.drayhq.com. Merge within 90 days: until then only its run has them.

## Working on it

On a Mac, `libs/fetch.sh /tmp/libs`, then `program/build.sh /tmp/libs/media-libs built` and `cp -R /tmp/libs/media-libs/lib built/lib`. A debug build looks in `built` here. With no program there, the app plays what it did before.

On Linux, `libs/build.sh /tmp/libs` makes the libraries for this machine, and a debug build takes the program from `DRAY_MEDIA_PROGRAM`. It then plays every video with it, so the whole path but VideoToolbox and the sandbox can be worked on there.

`cargo test -p ui-decoder` wants no program. [`tests/program.rs`](tests/program.rs) plays real files with the real one.
