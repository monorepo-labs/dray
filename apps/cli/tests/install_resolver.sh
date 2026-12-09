#!/bin/sh
# Pulls the channel resolver out of install.sh and runs it against fixed tag
# lists. Run by installer.rs, so
# release-cli's test job runs it under Ubuntu's dash as well as macOS's sh.
set -eu
src="$1"
eval "$(sed -n '/^newer() {/,/^}/p;/^newest_of() {/,/^}/p;/^resolve_version() {/,/^}/p' "$src")"
# No manifest here, so every tag list below goes through the API's path.
manifest_tag() { :; }
check() { # channel tags expected
  CHANNEL=$1; TAGS=$2
  cli_tags() { printf '%s\n' $TAGS; }
  got=$(resolve_version)
  [ "$got" = "$3" ] && echo "ok   $1: $got" || { echo "FAIL $1: got '$got' want '$3' from: $2"; exit 1; }
}
check stable "cli-v0.12.0-beta.2 cli-v0.12.0-beta.1 cli-v0.11.0" cli-v0.11.0
check beta   "cli-v0.12.0-beta.2 cli-v0.12.0-beta.1 cli-v0.11.0" cli-v0.12.0-beta.2
# stable hotfix cut after a newer beta: beta stays put
check beta   "cli-v0.11.1 cli-v0.12.0-beta.2 cli-v0.11.0" cli-v0.12.0-beta.2
# the release a beta led up to replaces it
check beta   "cli-v0.12.0 cli-v0.12.0-beta.2 cli-v0.11.0" cli-v0.12.0
# numeric, not lexical: 0.10 > 0.9
check beta   "cli-v0.9.5 cli-v0.10.0-beta.1" cli-v0.10.0-beta.1
check beta   "cli-v0.11.0" cli-v0.11.0
check beta   "cli-v0.12.0-beta.1" cli-v0.12.0-beta.1
check stable "cli-v0.12.0-beta.1" ""
# The API's order is not release order: app and CLI tags share a commit and a
# created_at, and it listed cli-v0.14.9 above cli-v0.14.10 (#1202).
check stable "cli-v0.14.9 cli-v0.14.10 cli-v0.14.8" cli-v0.14.10
check beta   "cli-v0.14.9 cli-v0.14.10 cli-v0.14.8" cli-v0.14.10
check stable "cli-v0.11.0 cli-v0.12.0-beta.1 cli-v0.12.0 cli-v0.11.1" cli-v0.12.0
check beta   "cli-v0.12.0-beta.1 cli-v0.11.0 cli-v0.12.0-beta.10 cli-v0.12.0-beta.9" cli-v0.12.0-beta.10
check beta   "cli-v0.11.1 cli-v0.12.0-beta.1 cli-v0.12.0 cli-v0.12.0-beta.2" cli-v0.12.0

# A manifest answers before the API is asked, which here would fail.
manifest() { # channel stable-manifest beta-manifest expected
  CHANNEL=$1; STABLE=$2; BETA=$3
  manifest_tag() { if [ "$1" = stable ]; then printf '%s' "$STABLE"; else printf '%s' "$BETA"; fi; }
  cli_tags() { echo "FAIL the API was asked" >&2; return 1; }
  got=$(resolve_version)
  [ "$got" = "$4" ] && echo "ok   manifest $1: $got" || { echo "FAIL manifest $1: got '$got' want '$4'"; exit 1; }
}
manifest stable cli-v0.27.0 cli-v0.28.0-beta.1 cli-v0.27.0
manifest beta   cli-v0.27.0 cli-v0.28.0-beta.1 cli-v0.28.0-beta.1
manifest beta   cli-v0.28.0 cli-v0.28.0-beta.1 cli-v0.28.0
manifest beta   cli-v0.27.0 ""                 cli-v0.27.0
manifest_tag() { :; }

# Whether an update installs the resolved tag over the one running: the
# installer stops unless it is newer, so leaving beta never downgrades.
installs() { # resolved current yes|no
  if newer "$1" "$2"; then got=yes; else got=no; fi
  [ "$got" = "$3" ] && echo "ok   $1 over $2: $got" || { echo "FAIL $1 over $2: got $got want $3"; exit 1; }
}
installs cli-v0.11.0         cli-v0.12.0-beta.2 no
installs cli-v0.12.0         cli-v0.12.0-beta.2 yes
installs cli-v0.12.0         cli-v0.12.0        no
installs cli-v0.12.0-beta.2  cli-v0.12.0-beta.1 yes
installs cli-v0.12.0-beta.10 cli-v0.12.0-beta.9 yes
installs cli-v0.12.0-beta.1  cli-v0.12.0        no
installs cli-v0.12.1         cli-v0.12.0        yes
installs cli-v0.10.0         cli-v0.9.5         yes
