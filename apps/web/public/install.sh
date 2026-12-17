#!/bin/sh
# Installs the `dray` CLI and its Claude Code skill. The archive also carries
# `dray-serve`, and a first install ends in `dray setup`, which makes the
# machine a Dray server — except on a Mac with the Dray app, which is its server.
#
# Deliberately POSIX sh, not bash: this is piped into whatever /bin/sh is, and
# on a minimal linux image that is dash rather than bash.
#
#   curl -fsSL https://www.drayhq.com/install.sh | sh
#
# Honours:
#   DRAY_INSTALL_DIR      where the binary lands (default ~/.local/bin)
#   DRAY_VERSION          a specific release tag (default: the newest on the channel)
#   DRAY_CHANNEL          stable (default) or beta, which also takes stable releases
#   DRAY_CURRENT_VERSION  the tag already installed; stop unless the newest is newer
#   DRAY_UPDATING         set by `dray update`: no setup questions afterwards

set -eu

REPO="monorepo-labs/dray"
INSTALL_DIR="${DRAY_INSTALL_DIR:-$HOME/.local/bin}"
CHANNEL="${DRAY_CHANNEL:-stable}"

say() { printf '%s\n' "$*"; }
die() { printf 'install: %s\n' "$*" >&2; exit 1; }

# Rust's target triples, which is what the release artifacts are named after.
detect_target() {
  os=$(uname -s)
  arch=$(uname -m)

  case "$os" in
    Darwin) os_part="apple-darwin" ;;
    Linux)  os_part="unknown-linux-gnu" ;;
    *) die "unsupported OS: $os. dray builds for macOS and Linux." ;;
  esac

  case "$arch" in
    # `arm64` is what macOS reports, `aarch64` what Linux does. Same target.
    arm64|aarch64) arch_part="aarch64" ;;
    x86_64|amd64)  arch_part="x86_64" ;;
    *) die "unsupported architecture: $arch" ;;
  esac

  printf '%s-%s' "$arch_part" "$os_part"
}

need() {
  command -v "$1" >/dev/null 2>&1 || die "$1 is required but not installed."
}

need uname
need tar

# `shasum` on macOS, `sha256sum` on most linux. Required, not optional: an
# archive this script is about to make executable and run has to be the one the
# release published.
if command -v sha256sum >/dev/null 2>&1; then
  sha256() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
  sha256() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  die "sha256sum or shasum is required to verify the download."
fi
if command -v curl >/dev/null 2>&1; then
  fetch() { curl -fsSL "$1" -o "$2"; }
  fetch_stdout() { curl -fsSL "$1"; }
elif command -v wget >/dev/null 2>&1; then
  fetch() { wget -qO "$2" "$1"; }
  fetch_stdout() { wget -qO- "$1"; }
else
  die "curl or wget is required."
fi

# The tag a channel's manifest names, or nothing. release-cli.yml writes
# cli-stable.json and cli-beta.json beside the app's manifests on the `updates`
# branch, which GitHub Pages serves with no rate limit; the app's update check
# reads the same files, so what it offers is what this installs.
#
# `/releases/latest/download/` cannot serve here: the app and the CLI publish
# into the same repo, so that URL belongs to whichever went out most recently,
# and an app release there carries no `dray-*.tar.gz` at all.
manifest_tag() {
  fetch_stdout "https://monorepo-labs.github.io/dray/cli-$1.json" 2>/dev/null \
    | tr ',{}' '\n\n\n' \
    | sed -n 's/.*"tag"[[:space:]]*:[[:space:]]*"\(cli-v[^"]*\)".*/\1/p' \
    | head -n 1
}

# GH_TOKEN, GITHUB_TOKEN or gh's login, for the API fallback below: 5000 reads
# an hour a user rather than 60 an address.
github_token() {
  if [ -n "${GH_TOKEN:-}" ]; then
    printf '%s' "$GH_TOKEN"
  elif [ -n "${GITHUB_TOKEN:-}" ]; then
    printf '%s' "$GITHUB_TOKEN"
  elif command -v gh >/dev/null 2>&1; then
    gh auth token 2>/dev/null || :
  fi
}

# Every `cli-v*` tag from the releases API, where no manifest answered. The
# token goes to curl on stdin, off the process list; wget asks without one.
#
# In no useful order: the app and CLI releases share a commit and a
# `created_at`, so the API listed cli-v0.14.9 above cli-v0.14.10 and taking the
# first match installed the older one. `resolve_version` compares them all.
# `tr` splits a compact response into lines the `sed` can match one at a time.
#
# `per_page=100` caps how far back this looks. If the app ever ships 100
# releases between two `cli-v*` ones the resolver finds nothing, and the refusal
# below is the escape hatch.
cli_tags() {
  url="https://api.github.com/repos/$REPO/releases?per_page=100"
  token=$(github_token)
  if [ -n "$token" ] && command -v curl >/dev/null 2>&1; then
    printf 'header = "Authorization: Bearer %s"\n' "$token" | curl -fsSL -K - "$url"
  else
    fetch_stdout "$url"
  fi | tr ',' '\n' \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\(cli-v[^"]*\)".*/\1/p'
}

# Whether tag $1 is newer than tag $2. A beta sorts below the release of its
# own version, the semver rule the app's channels use: so the release a beta
# led up to replaces it, and a stable hotfix cut after a newer beta never moves
# a beta install backwards. POSIX `sort -k…n` rather than `sort -V`, which is
# not portable; the fourth field is a beta's number (`0.12.0-beta.2`).
newer() {
  a=${1#cli-v}; b=${2#cli-v}
  [ "$a" != "$b" ] || return 1
  if [ "${a%%-*}" = "${b%%-*}" ]; then
    [ "$a" = "${a%%-*}" ] && return 0
    [ "$b" = "${b%%-*}" ] && return 1
  fi
  top=$(printf '%s\n%s\n' "$a" "$b" | sort -t. -k1,1n -k2,2n -k3,3n -k4,4n | tail -n 1)
  [ "$top" = "$a" ]
}

# The newer of two tags, either possibly empty.
newest_of() {
  [ -n "$1" ] || { printf '%s' "$2"; return; }
  [ -n "$2" ] || { printf '%s' "$1"; return; }
  if newer "$1" "$2"; then printf '%s' "$1"; else printf '%s' "$2"; fi
}

# The newest tag on the channel: its manifest, else `newer` over every tag the
# API lists. A beta tag carries a `-` after the version (`cli-v0.12.0-beta.1`);
# stable skips those, beta takes both.
resolve_version() {
  best=$(manifest_tag stable)
  [ "$CHANNEL" != beta ] || best=$(newest_of "$best" "$(manifest_tag beta)")
  if [ -n "$best" ]; then
    printf '%s' "$best"
    return
  fi
  tags=$(cli_tags) || return 1
  [ "$CHANNEL" = beta ] || tags=$(printf '%s\n' "$tags" | grep -v '^cli-v[^-]*-' || :)
  best=
  for tag in $tags; do best=$(newest_of "$best" "$tag"); done
  printf '%s' "$best"
}

# From the binary itself rather than downloaded separately, so the skill can
# never describe a version of the CLI other than the one installed.
#
# Called on the up-to-date path too: `dray update` re-running this script is the
# only thing that rewrites the skill on disk, so stopping early must not be the
# one route that leaves a deleted or stale one in place.
install_skill() {
  if "$INSTALL_DIR/dray" skill install; then
    :
  else
    say "Note: the skill could not be installed. Run 'dray skill install' by hand."
  fi
}

# Puts INSTALL_DIR on PATH in the reader's shell startup files, once. Answers
# non-zero where it is not this function's to do, which leaves the note.
#
# Linux alone, where this usually runs from the app over `ssh host cmd`: that
# PATH already carries ~/.local/bin (ssh.rs puts it there) and nobody reads
# the output, so a test on PATH passes and the note goes nowhere. Root's
# default .profile on Ubuntu adds no ~/.local/bin, so the console opened later
# answered `gh: command not found`. So the files are asked rather than PATH,
# and one naming the directory in any spelling is left alone — which is also
# what heals a server on `dray update`. The line is guarded, so a shell reading
# two of these files adds the directory once.
#
# A directory outside home is the reader's own choice and keeps the note.
add_to_path() {
  [ "$(uname -s)" = Linux ] || return 1
  case "$INSTALL_DIR" in "$HOME"/*) ;; *) return 1 ;; esac
  sub=${INSTALL_DIR#"$HOME"/}
  # Written inside double quotes, where these would expand or end the string.
  case "$sub" in *[\"\$\`\\]*) return 1 ;; esac
  case "${SHELL:-}" in
    # A login bash reads the first of these that exists.
    */bash) files=".bashrc .profile"
      if [ -f "$HOME/.bash_profile" ]; then files=".bashrc .bash_profile"
      elif [ -f "$HOME/.bash_login" ]; then files=".bashrc .bash_login"; fi ;;
    */zsh) files=".zshrc" ;;
    */fish)
      say "Run 'fish_add_path \$HOME/$sub' to put dray on your PATH."
      return 0 ;;
    *) files=".profile" ;;
  esac
  # Each file on its own: a login shell and an interactive one read different
  # files, and either may be the one already naming the directory.
  added=
  for f in $files; do
    grep -Fqs -e "\$HOME/$sub" -e "~/$sub" -e "$INSTALL_DIR" "$HOME/$f" && continue
    printf '\n# Added by the Dray installer.\ncase ":$PATH:" in *":$HOME/%s:"*) ;; *) export PATH="$HOME/%s:$PATH" ;; esac\n' \
      "$sub" "$sub" >> "$HOME/$f"
    added="$added ~/$f"
  done
  if [ -n "$added" ]; then
    say "Added $INSTALL_DIR to PATH in$added. New shells will find dray and the tools beside it."
  fi
}

case "$CHANNEL" in
  stable|beta) ;;
  *) die "DRAY_CHANNEL must be stable or beta, not '$CHANNEL'." ;;
esac

TARGET=$(detect_target)

# `latest` is spelled as a request to resolve, not as a tag: it used to build a
# `/releases/latest/download/` URL, which is the trap above.
VERSION="${DRAY_VERSION:-}"
if [ -z "$VERSION" ] || [ "$VERSION" = "latest" ]; then
  say "Finding the latest dray release ($CHANNEL)…"
  VERSION=$(resolve_version) || VERSION=""
  # No falling back to an older pin: a rate-limited or unreachable API quietly
  # installing something ancient is the failure mode this replaced.
  [ -n "$VERSION" ] || die "could not find a dray release.
    Set DRAY_VERSION to a tag from https://github.com/$REPO/releases and re-run."
  say "Latest is $VERSION."

  # Inside the resolve branch alone, so an explicit DRAY_VERSION stays what it
  # has always been: a forced install of exactly that tag, reinstall and
  # downgrade included.
  #
  # The caller supplies the tag rather than this script reading it off the
  # binary, because the caller is the binary — `dray update` knows its own
  # version and nothing here can ask for it without guessing which `dray` on
  # disk is the one that ran.
  #
  # "Not newer" rather than "the same", so leaving beta never downgrades: a
  # beta install on the stable channel stays until a stable release passes it,
  # the way the app's own updater behaves.
  if [ -n "${DRAY_CURRENT_VERSION:-}" ] && ! newer "$VERSION" "$DRAY_CURRENT_VERSION"; then
    if [ "$VERSION" = "$DRAY_CURRENT_VERSION" ]; then
      say "dray $VERSION is already installed."
    else
      say "dray $DRAY_CURRENT_VERSION is newer than $VERSION; keeping it."
    fi
    # Guarded here rather than inside the function: on the install path the
    # binary was just written, so a failure there is worth the note it prints.
    if [ -x "$INSTALL_DIR/dray" ]; then
      install_skill
    fi
    add_to_path || :
    exit 0
  fi
fi

URL="https://github.com/$REPO/releases/download/$VERSION/dray-$TARGET.tar.gz"

TMP=$(mktemp -d)
# Runs on failure too, so a half-finished install leaves nothing behind.
trap 'rm -rf "$TMP"' EXIT INT TERM

say "Downloading dray ($TARGET)…"
fetch "$URL" "$TMP/dray.tar.gz" || die "could not download $URL"
fetch "$URL.sha256" "$TMP/dray.tar.gz.sha256" || die "could not download the checksum for $URL"

# Before unpacking, not after: everything past this point treats the archive as
# trusted, and the last step runs a binary out of it.
#
# The checksum is published alongside the archive rather than derived from it,
# so this catches a truncated download or a tampered mirror. It is not a
# signature and does not pretend to be — an attacker who can replace the release
# asset can replace this file too. Signing is the next step up and wants a key
# with somewhere safe to live.
EXPECTED=$(cut -d' ' -f1 < "$TMP/dray.tar.gz.sha256")
ACTUAL=$(sha256 "$TMP/dray.tar.gz")

[ -n "$EXPECTED" ] || die "the published checksum was empty; refusing to install."

if [ "$EXPECTED" != "$ACTUAL" ]; then
  die "checksum mismatch — refusing to install.
    expected $EXPECTED
    got      $ACTUAL"
fi

say "Checksum verified."

tar -xzf "$TMP/dray.tar.gz" -C "$TMP" || die "could not unpack the download"
[ -f "$TMP/dray" ] || die "the archive did not contain a dray binary"

mkdir -p "$INSTALL_DIR"
# Whether *this* archive is a server release: one older than `dray setup`
# carries no `dray-serve`, and a copy left on disk says nothing about the
# `dray` just installed.
SERVER=
[ -f "$TMP/dray-serve" ] && SERVER=1
# Whatever the archive holds: `dray`, and `dray-serve` beside it.
for bin in dray dray-serve; do
  [ -f "$TMP/$bin" ] || continue
  chmod +x "$TMP/$bin"
  # `mv` within one filesystem is atomic, so an upgrade never leaves a truncated
  # binary where a working one was. Falls back to cp across filesystems.
  mv "$TMP/$bin" "$INSTALL_DIR/$bin" 2>/dev/null || {
    cp "$TMP/$bin" "$INSTALL_DIR/$bin"
    chmod +x "$INSTALL_DIR/$bin"
  }
  say "Installed $INSTALL_DIR/$bin"
done

install_skill

# `case` rather than grep, so a directory whose name contains another's does not
# read as already present.
add_to_path || case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    say ""
    say "$INSTALL_DIR is not on your PATH. Add this to your shell profile:"
    say ""
    say "    export PATH=\"$INSTALL_DIR:\$PATH\""
    ;;
esac

# The Dray app's login agent or bundle on a Mac, the AppImage the app recorded
# on Linux: `app_ships_this_cli` in apps/cli/src/setup.rs. A `DRAY_HOME` of its
# own is a server apart from the app, as `app_updates_this_cli` reads it.
app_on_this_machine() {
  [ -z "${DRAY_HOME:-}" ] || return 1
  if [ "$(uname -s)" = Darwin ]; then
    [ -e "$HOME/Library/LaunchAgents/com.yogesh.dray.server.plist" ] \
      || [ -e /Applications/Dray.app ] || [ -e "$HOME/Applications/Dray.app" ]
  else
    record="$HOME/.local/share/dray/appimage"
    [ -s "$record" ] && [ -f "$(cat "$record")" ]
  fi
}

# Away from the app `dray` is only useful as a server, so a first install goes
# on to set one up. stdin is the rest of this script under `curl | sh`, so
# setup gets none and asks its questions on /dev/tty.
if [ -n "$SERVER" ] && [ -z "${DRAY_UPDATING:-}" ] && ! app_on_this_machine; then
  say ""
  "$INSTALL_DIR/dray" setup </dev/null
  exit
fi

say ""
say "Done. Run 'dray --help' to get started, with the Dray app running."
