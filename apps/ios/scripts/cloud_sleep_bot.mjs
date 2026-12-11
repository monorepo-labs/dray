// For CloudSleepTests: starts the Ops bot's chat on Haiku, low effort, and waits for its kickoff turn to end.
const bot = process.argv[2];
const ws = new WebSocket("ws://127.0.0.1:47198/");
let chat = null;
const quit = setTimeout(() => { console.log("timeout"); process.exit(1); }, 180000);
ws.onopen = () => ws.send(JSON.stringify({ v: 1, token: "1978".repeat(16) }));
ws.onmessage = (m) => {
  const f = JSON.parse(String(m.data));
  if (f.v) {
    ws.send(JSON.stringify({ id: 1, cmd: "start_bot", args: { id: bot, harness: "claude_code", model: "haiku", effort: "low", permissionMode: "auto", fast: false } }));
  } else if (f.id === 1) {
    if (f.error) { console.log("error", JSON.stringify(f.error)); process.exit(1); }
    chat = f.result?.sessionId ?? f.data?.sessionId ?? JSON.stringify(f).match(/"sessionId":"([^"]+)"/)?.[1];
    console.log("chat", chat);
  } else if (chat && JSON.stringify(f).includes('"turn_completed"') && JSON.stringify(f).includes(chat)) {
    console.log("turn done");
    clearTimeout(quit);
    ws.close();
  }
};
