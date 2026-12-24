#!/usr/bin/env node
// Edits a checkout so that neither app built from it keeps a server of its own.
// A release build does, in launchd, under one name for the whole Mac: run on the
// bench's home it would unload the reader's real server, and end every session.
// On Linux it would swap the load's server for its own.
//
//   node bench/unhook.mjs [repo root]
//
// Never commit what it leaves.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repo = path.resolve(process.argv[2] ?? path.join(path.dirname(fileURLToPath(import.meta.url)), "../../.."));
const JOB = ['"com.yogesh.dray.server"', '"com.yogesh.dray.bench.server"'];
const edits = {
  "apps/desktop/src-tauri/src/launchd.rs": [JOB, ['crate::is_dev() || cfg!(not(target_os = "macos"))', "true || crate::is_dev()"]],
  "apps/rune/packaging/server/src/launchd.rs": [JOB],
  "apps/rune/parts/desktop/src/server.rs": [JOB],
  "apps/rune/packaging/server/src/lib.rs": [
    ["if cfg!(debug_assertions) {\n            return host;", "if true {\n            return host;"],
    [".filter(|_| !cfg!(debug_assertions))", ".filter(|_| false)"],
  ],
};
for (const [file, swaps] of Object.entries(edits)) {
  const at = path.join(repo, file);
  // main has no Rune app yet.
  if (!fs.existsSync(at)) {
    console.log(`not here: ${file}`);
    continue;
  }
  let text = fs.readFileSync(at, "utf8");
  for (const [from, to] of swaps) {
    if (!text.includes(from) && !text.includes(to)) throw new Error(`${file} no longer says ${from}: build nothing from here until this script knows what it says now`);
    text = text.replaceAll(from, to);
  }
  fs.writeFileSync(at, text);
  console.log(`done: ${file}`);
}
