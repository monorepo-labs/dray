#!/bin/bash
# Readies a Boat base machine's disk to be saved, for Dray (#1861): every task
# machine starts as a copy of it. The reader's agent and GitHub logins stay,
# since carrying them is what a base is for. What belongs to this machine
# alone goes, so each copy starts as itself: the server's token, sessions and
# tunnel key, and what Boat made for this sandbox (its token, SSH keys, the
# desktop stream's key). A create writes fresh ones of each.
# The process is ended and waited for, not `dray server stop`: with systemd
# that uninstalls, taking the unit out of every copy (Instabox, 2026-12-11),
# and without a serve-port it answers success and leaves the server running
# into the saved disk (E2B).
systemctl --user stop dray 2>/dev/null; pkill -x dray-serve
for _ in $(seq 20); do pgrep -x dray-serve >/dev/null || break; sleep 0.5; done
pkill -f 'dray-login/login[.]sh' 2>/dev/null
rm -rf "$HOME/.dray/sessions" "$HOME/.dray/serve-token" "$HOME/.dray/cloud.json" "$HOME/.dray/cloud-machine" "$HOME/.dray/task-machine.json" \
  "$HOME/.dray/serve-port" "$HOME/.dray/dray.sock" "$HOME/.dray/tunnel-url" "$HOME"/.dray/*.log \
  "$HOME/.dray/relay" "$HOME/.dray/share-links" "$HOME/.dray/slack" "$HOME/.dray/bin" "$HOME/.dray/secrets" "$HOME/.dray/credentials.json" \
  "$HOME/.dray/servers.json" "$HOME/.cache/dray-login" "$HOME/.cache/dray-base" "$HOME"/.*_history "$HOME/.lesshst"
sed -i '/^export ASCII_TOKEN=/d' "$HOME/.bashrc"
rm -f "$HOME/.ascii/host-token" "$HOME/.ssh/authorized_keys" "$HOME/.config/sunshine/sunshine.key" \
  "$HOME/.config/sunshine/sunshine.cert" "$HOME/.config/sunshine/sunshine_state.json"
sync
echo sealed
