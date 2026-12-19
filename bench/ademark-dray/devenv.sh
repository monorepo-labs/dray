#!/bin/zsh
# Prints the exports that point run.ts at a dev build started with `tauri dev --release`:
#   eval "$(zsh devenv.sh)"
# A dev app started from inside a Dray session names that session's server as responsible, and so do its WebKit
# processes, so they are found by sharing the app's responsible pid.
src=${0:A:h}/../../apps/desktop/src-tauri/target/release
src=${src:A}
N=/tmp/ademark-src/repo/bench/native/bin/ademark-native
$N procs | bun -e '
const procs = JSON.parse(await Bun.stdin.text());
const app = procs.find((p) => p.path === process.argv[1] + "/dray" && p.ppid !== 1 && !procs.some((q) => q.pid === p.ppid && q.path === p.path));
if (!app) { console.error("no dev app running from " + process.argv[1]); process.exit(1); }
const roots = procs.filter((p) => p.responsible_pid === app.responsible_pid && p.path.includes("com.apple.WebKit") && p.pid > app.pid).map((p) => p.pid);
console.log(`export DRAY_APP=target/release/dray DRAY_BUNDLE=${process.argv[1]} DRAY_ROOTS=${[app.pid, ...roots].join(",")}`);
' $src
