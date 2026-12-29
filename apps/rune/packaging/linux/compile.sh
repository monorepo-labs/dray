#!/usr/bin/env bash
# Compiles what the Linux packages hold, for this machine's arch, into <out>.
# On Ubuntu 22.04, with Dockerfile's packages: build.sh runs it in there, and a
# 22.04 runner can run it as it is.
#
#   compile.sh <out>
set -euo pipefail
. "$(dirname "$0")/../env.sh"
mkdir -p "$1"
out=$(cd "$1" && pwd)
target=$(rustc -vV | sed -n 's/^host: //p')
target_flags "$target"
say_missing_keys

# The names are the shipped app's: a .deb puts them on every PATH, where `dray`
# is the CLI's.
cargo build --release --locked --manifest-path "$rune/Cargo.toml" -p dray-rune
cargo build --release --locked --manifest-path "$repo/apps/cli/Cargo.toml"
cargo build --release --locked --manifest-path "$repo/apps/island-linux/Cargo.toml"

built() { echo "${CARGO_TARGET_DIR:-$1/target}/release/$2"; }
install -m755 "$(built "$rune" dray-rune)" "$out/dray-app"
install -m755 "$(built "$repo/apps/cli" dray)" "$out/dray-cli"
install -m755 "$(built "$repo/apps/island-linux" dray-island)" "$out/dray-island"
