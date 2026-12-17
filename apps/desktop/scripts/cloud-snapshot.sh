#!/usr/bin/env bash
# Builds the `dray-cloud` saved snapshot every Dray Cloud machine is created
# from on boat (#857): a boat sandbox that ran cloud-image.sh, the
# provider-neutral image build, then sealed and saved. Everything that is not
# boat's lives in cloud-image.sh.
#
# `dray-cloud` in Dray's own account is shared publicly: every Bring your own
# Boat machine starts from it by share code (#1861), and the code follows a
# re-save. Whatever this saves, every reader gets. Never save it unsealed.
#
# Run it on a machine where `boat login` is done, with the Dray Cloud org:
#
#   BOAT_ORG=<org> apps/desktop/scripts/cloud-snapshot.sh
#
# Honours:
#   BOAT_ORG             the org the snapshot is saved in; the control plane's
#                        key must be in the same one (default: the active org)
#   DRAY_VERSION         a cli-v* release to install (default: the newest)
#   DRAY_CLOUD_SNAPSHOT  the snapshot's name (default dray-cloud, the one the
#                        control plane creates from); another name is a dry run
#   BOAT_TYPE            the build sandbox's size (default: boat's default)
#   KEEP=1               leave the build sandbox afterwards, for a look inside
#
# Each step follows docs.boat.dev: `boat new --json` prints JSON Lines ending
# in a `ready` event; `boat ssh ID -- bash -s` runs a script with no tty;
# `boat snapshot ID NAME` saves the disk and polls until the save is ready;
# saving the same name again replaces it, and machines already made keep theirs.

set -euo pipefail

NAME="${DRAY_CLOUD_SNAPSHOT:-dray-cloud}"
IMAGE="$(dirname "$0")/cloud-image.sh"

die() { printf 'cloud-snapshot: %s\n' "$*" >&2; exit 1; }
say() { printf '\033[36m●\033[0m  %s\n' "$*"; }

command -v boat >/dev/null || die "the boat CLI is not installed"
command -v jq >/dev/null || die "jq is not installed"
[ -f "$IMAGE" ] || die "cloud-image.sh is not beside this script"

b() { boat ${BOAT_ORG:+--org "$BOAT_ORG"} "$@"; }

say "Creating the build sandbox"
# No env, as every Dray Cloud create is: nothing of the account's lands on the
# disk the snapshot keeps.
id=$(b new --json --no-env --ttl 7200 --name "dray-cloud build" ${BOAT_TYPE:+--type "$BOAT_TYPE"} \
  | jq -r 'select(.event == "ready") | .id' | tail -n1)
[ -n "$id" ] && [ "$id" != null ] || die "boat new reported no ready sandbox"
say "Build sandbox $id"

cleanup() {
  if [ "${KEEP:-}" = 1 ]; then
    say "Kept $id. Delete it with: boat delete $id --yes"
  else
    b delete "$id" --yes >/dev/null || printf 'could not delete %s; delete it by hand\n' "$id" >&2
  fi
}
trap cleanup EXIT

say "Building the image"
b ssh "$id" -- env DRAY_VERSION="${DRAY_VERSION:-}" bash -s < "$IMAGE"

# Boat's sandbox runs systemd, so the server must be a lingering user service;
# a snapshot without one comes up with no server on it.
b ssh "$id" -- 'systemctl --user is-enabled --quiet dray && [ "$(loginctl show-user "$(id -un)" --property=Linger --value)" = yes ]' \
  || die "the server is not enabled to start at boot"

say "Sealing"
# The control plane writes serve-token and cloud.json into every create. A
# snapshot still holding a token keeps it over that one, and every machine
# refuses the app (#1003).
#
# First, what boat made for this sandbox alone: its tokens in .bashrc and
# ~/.ascii/host-token, the key `boat ssh` puts in authorized_keys, and the key
# Sunshine (its desktop stream) makes at first boot. Every create writes its own; kept, these would
# be the build sandbox's on every machine. One session, since each `boat ssh`
# writes authorized_keys again.
b ssh "$id" -- 'sed -i "/^export ASCII_TOKEN=/d" ~/.bashrc
  rm -f ~/.ascii/host-token ~/.ssh/authorized_keys ~/.config/sunshine/sunshine.key ~/.config/sunshine/sunshine.cert \
    ~/.config/sunshine/sunshine_state.json
  "$HOME/.local/bin/dray-cloud" seal'

say "Saving the disk as $NAME"
b snapshot "$id" "$NAME"
say "Saved. New Dray Cloud machines start from it; machines already made keep theirs."
