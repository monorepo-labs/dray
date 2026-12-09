// Sits between the phone and a scratch dray-serve: says the server can dictate, and answers
// each transcribe_upload with the next outcome from argv ("fail" or words), so the
// simulator's silent microphone still gets words back. What `DictationAgainTests` runs against.
//   node dictation_proxy.mjs <listen> <upstream> fail "first words" "second words" …
// Needs `pnpm install` at the repo root, for the `ws` the desktop app already pulls in.
import fs from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";

const pnpm = new URL("../../../node_modules/.pnpm/", import.meta.url).pathname;
const ws = fs.readdirSync(pnpm).find((d) => d.startsWith("ws@"));
const WebSocket = createRequire(import.meta.url)(`${pnpm}${ws}/node_modules/ws`);
const { WebSocketServer } = WebSocket;

const [listen, up, ...outcomes] = process.argv.slice(2);
let n = 0;
const wss = new WebSocketServer({ noServer: true });
const server = http.createServer((req, res) => {
  const fwd = http.request({ host: "127.0.0.1", port: up, path: req.url, method: req.method, headers: req.headers }, (r) => {
    res.writeHead(r.statusCode, r.headers);
    r.pipe(res);
  });
  req.pipe(fwd);
  console.log(new Date().toISOString(), "http", req.method, req.url);
});
server.on("upgrade", (req, socket, head) => {
  wss.handleUpgrade(req, socket, head, (client) => {
    const upstream = new WebSocket(`ws://127.0.0.1:${up}${req.url}`, { headers: { authorization: req.headers.authorization ?? "" } });
    const early = [];
    upstream.on("open", () => early.splice(0).forEach((m) => upstream.send(m)));
    upstream.on("message", (data, binary) => {
      let text = data.toString();
      if (!binary && text.includes('"dictation"')) {
        text = text.replace('"dictation":false', '"dictation":true');
        console.log("welcome", text.slice(0, 300));
      }
      client.send(binary ? data : text);
    });
    upstream.on("close", () => client.close());
    client.on("close", () => upstream.close());
    client.on("message", (data) => {
      let msg = {};
      try { msg = JSON.parse(data.toString()); } catch {}
      if (msg.cmd === "transcribe_upload") {
        const next = outcomes[Math.min(n++, outcomes.length - 1)];
        const ok = next === "fail" ? { kind: "failed", value: { message: "the model crashed" } } : { kind: "text", value: next };
        console.log(new Date().toISOString(), "transcribe_upload", JSON.stringify(msg.args), "->", JSON.stringify(ok));
        return setTimeout(() => client.send(JSON.stringify({ id: msg.id, ok })), 1500);
      }
      if (upstream.readyState === WebSocket.OPEN) upstream.send(data.toString());
      else early.push(data.toString());
    });
  });
});
server.listen(Number(listen), "127.0.0.1", () => console.log("proxy on", listen, "->", up));
