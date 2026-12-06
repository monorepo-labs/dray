// Track B capture. ADEMark puts mitmproxy in front of every process; this Mac has no trusted mitm cert, so the arena's
// .claude/settings.local.json points ANTHROPIC_BASE_URL here instead. Every request the arena's claude processes make
// (the agent and Dray's title call alike) passes through and its usage is logged. Bodies and auth are never written.
//   bun proxy.ts <port> <log.jsonl>
import { appendFileSync } from "node:fs";

const port = Number(process.argv[2] ?? 8788);
const log = process.argv[3] ?? "/tmp/ademark-run/capture.jsonl";
const UPSTREAM = "https://api.anthropic.com";

function usageFromSse(text: string) {
  const u = { input: 0, cache_write: 0, cache_read: 0, output: 0 };
  for (const line of text.split("\n")) {
    if (!line.startsWith("data:")) continue;
    let j: any;
    try { j = JSON.parse(line.slice(5)); } catch { continue; }
    const x = j.type === "message_start" ? j.message?.usage : j.type === "message_delta" ? j.usage : null;
    if (!x) continue;
    // message_delta repeats the cumulative counts; the last value of each field wins
    if (x.input_tokens != null) u.input = x.input_tokens;
    if (x.cache_creation_input_tokens != null) u.cache_write = x.cache_creation_input_tokens;
    if (x.cache_read_input_tokens != null) u.cache_read = x.cache_read_input_tokens;
    if (x.output_tokens != null) u.output = x.output_tokens;
  }
  return u;
}

Bun.serve({
  port,
  hostname: "127.0.0.1",
  idleTimeout: 255,
  async fetch(req) {
    const url = new URL(req.url);
    const body = req.method === "POST" ? await req.arrayBuffer() : undefined;
    let model = "", stream = false, nMessages = 0;
    try {
      const j = JSON.parse(new TextDecoder().decode(body));
      model = j.model ?? ""; stream = !!j.stream; nMessages = j.messages?.length ?? 0;
    } catch {}
    const headers = new Headers(req.headers);
    headers.delete("host");
    headers.set("accept-encoding", "identity");
    const t = Date.now();
    appendFileSync(log, JSON.stringify({ t, start: true, path: url.pathname, model }) + "\n");
    const res = await fetch(UPSTREAM + url.pathname + url.search, { method: req.method, headers, body });
    const out = new Headers(res.headers);
    out.delete("content-encoding");
    out.delete("content-length");
    const [a, b] = res.body!.tee();
    new Response(b).text().then((text) => {
      let usage: any = null;
      if (url.pathname.endsWith("/v1/messages")) {
        if (stream) usage = usageFromSse(text);
        else try {
          const u = JSON.parse(text).usage;
          usage = { input: u.input_tokens ?? 0, cache_write: u.cache_creation_input_tokens ?? 0, cache_read: u.cache_read_input_tokens ?? 0, output: u.output_tokens ?? 0 };
        } catch {}
      }
      appendFileSync(log, JSON.stringify({ t, path: url.pathname, status: res.status, model, stream, messages: nMessages,
        bytes: body?.byteLength ?? 0, ua: req.headers.get("user-agent"), usage }) + "\n");
    });
    return new Response(a, { status: res.status, headers: out });
  },
});
console.log(`proxy on ${port} -> ${UPSTREAM}, log ${log}`);
