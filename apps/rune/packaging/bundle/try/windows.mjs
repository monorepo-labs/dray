// What windows.ps1 can't reach by itself. `classic-level` is read from the folder
// TRY_MODULES names.
//
//   store <profile> [key=value…]        writes a closed WebView2's settings, prints them all by store
//   call <dray home> <command> [args]   one command to the running server, answer as JSON
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const [, , what, at, ...rest] = process.argv;
const PAGE = Buffer.from("_http://tauri.localhost\0", "latin1");
// Chromium leads each key and value with how it is written: 1 is Latin-1, 0 UTF-16.
const latin = (text) => Buffer.concat([Buffer.from([1]), Buffer.from(text, "latin1")]);
const written = (bytes) => bytes.subarray(1).toString(bytes[0] === 1 ? "latin1" : "utf16le");

async function leveldb(folder, pairs) {
  const { ClassicLevel } = createRequire(join(process.env.TRY_MODULES, "x.js"))("classic-level");
  const db = new ClassicLevel(folder, { keyEncoding: "buffer", valueEncoding: "buffer", createIfMissing: false });
  await db.open();
  for (const [key, value] of pairs) await db.put(Buffer.concat([PAGE, latin(key)]), latin(value), { sync: true });
  const kept = {};
  for await (const [key, value] of db.iterator({ gte: PAGE })) {
    if (!key.subarray(0, PAGE.length).equals(PAGE)) break;
    kept[written(key.subarray(PAGE.length))] = written(value).slice(0, 200);
  }
  await db.close();
  return kept;
}

function sqlite(file, pairs) {
  const { DatabaseSync } = createRequire(import.meta.url)("node:sqlite");
  const db = new DatabaseSync(file);
  const page = db.prepare("SELECT row_id FROM maps WHERE storage_key = ?").get(Buffer.from("http://tauri.localhost/"));
  if (!page) throw new Error("the app's page kept nothing in the SQLite store");
  const put = db.prepare("INSERT OR REPLACE INTO map_entries (map_id, value_compression_type, key, value) VALUES (?, 0, ?, ?)");
  for (const [key, value] of pairs) put.run(page.row_id, latin(key), latin(value));
  const kept = {};
  for (const row of db.prepare("SELECT * FROM map_entries WHERE map_id = ?").all(page.row_id)) {
    const [key, value] = [Buffer.from(row.key), Buffer.from(row.value)];
    kept[written(key)] = row.value_compression_type ? "(compressed)" : written(value).slice(0, 200);
  }
  db.close();
  return kept;
}

if (what === "store") {
  // Chromium moved these from LevelDB to SQLite: a profile has whichever its
  // WebView2 made, and both while one is moved into the other.
  const [folder, file] = [join(at, "Local Storage", "leveldb"), join(at, "LocalStorage")];
  const pairs = rest.map((pair) => [pair.slice(0, pair.indexOf("=")), pair.slice(pair.indexOf("=") + 1)]);
  const found = {};
  if (existsSync(join(folder, "CURRENT"))) found.leveldb = await leveldb(folder, pairs);
  if (existsSync(file)) found.sqlite = sqlite(file, pairs);
  if (!Object.keys(found).length) throw new Error(`no web settings under ${at}`);
  console.log(JSON.stringify(found));
} else if (what === "call") {
  const [port] = readFileSync(join(at, "serve-port"), "utf8").split(/\r?\n/);
  const token = readFileSync(join(at, "serve-token"), "utf8").trim();
  const [cmd, args = "{}"] = rest;
  const ws = new WebSocket(`ws://127.0.0.1:${port.trim()}`);
  const end = (code, text) => {
    (code ? console.error : console.log)(text);
    process.exit(code);
  };
  setTimeout(() => end(1, "the server did not answer in 30s"), 30_000);
  ws.onerror = () => end(1, "the server refused the connection");
  ws.onopen = () => ws.send(JSON.stringify({ v: 1, token }));
  ws.onmessage = ({ data }) => {
    const frame = JSON.parse(data);
    if ("id" in frame) return "err" in frame ? end(1, JSON.stringify(frame.err)) : end(0, JSON.stringify(frame.ok ?? null));
    if (frame.err) return end(1, `refused: ${frame.err}`);
    if ("v" in frame) ws.send(JSON.stringify({ id: 1, cmd, args: JSON.parse(args) }));
  };
} else {
  console.error(`no such thing: ${what}`);
  process.exit(1);
}
