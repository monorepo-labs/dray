// Retakes the homepage's phone hero stills, `public/hero-mobile.webp` and
// `hero-mobile-light.webp`, from the live window the desktop homepage draws, at
// its opening state. Needs a running site and Chrome or Chromium:
//
//   node scripts/hero-stills.mts [http://localhost:3000] [--quality 86] [--out public]
//
// `CHROME` names the browser where it isn't `chromium` on the PATH.

import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { parseArgs } from "node:util";

const { values, positionals } = parseArgs({
  allowPositionals: true,
  options: { quality: { type: "string", default: "86" }, out: { type: "string", default: "public" } },
});
const site = positionals[0] ?? "http://localhost:3000";

// The window is 1200 wide at full size, and the widest common phone draws it
// 400 CSS pixels wide at 3x.
const SCALE = 1.2;
const FILES = { dark: "hero-mobile.webp", light: "hero-mobile-light.webp" };

const profile = mkdtempSync(join(tmpdir(), "hero-stills-"));
const chrome = spawn(
  process.env.CHROME ?? "chromium",
  ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "about:blank"],
  { stdio: ["ignore", "ignore", "pipe"] },
);

try {
  const endpoint = await new Promise<string>((resolve, reject) => {
    let log = "";
    chrome.on("error", reject);
    chrome.on("exit", () => reject(new Error(`Chrome closed early:\n${log}`)));
    chrome.stderr.on("data", (chunk) => {
      log += chunk;
      const found = log.match(/ws:\/\/\S+/);
      if (found) resolve(found[0]);
    });
  });
  const pages = await (await fetch(`http://${new URL(endpoint).host}/json`)).json();
  const socket = new WebSocket(pages.find((p: { type: string }) => p.type === "page").webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });

  let id = 0;
  const waiting = new Map<number, (reply: any) => void>();
  socket.onmessage = ({ data }) => {
    const reply = JSON.parse(data);
    waiting.get(reply.id)?.(reply);
    waiting.delete(reply.id);
  };
  const send = async (method: string, params = {}) => {
    const reply = await new Promise<any>((resolve) => {
      waiting.set(++id, resolve);
      socket.send(JSON.stringify({ id, method, params }));
    });
    if (reply.error) throw new Error(`${method}: ${reply.error.message}`);
    return reply.result;
  };
  const run = async (expression: string) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
    return result.value;
  };
  const until = async (expression: string) => {
    for (let i = 0; i < 150; i++) {
      if (await run(expression)) return;
      await new Promise((resolve) => setTimeout(resolve, 200));
    }
    throw new Error(`Timed out waiting for ${expression}`);
  };

  await send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 1600, deviceScaleFactor: SCALE, mobile: false });
  await send("Page.navigate", { url: site });
  await until(`document.readyState === "complete" && !!document.querySelector("#hero [data-app-window]")`);
  await run(`document.fonts.ready.then(() => true)`);
  await until(`[...document.querySelectorAll("#hero [data-app-window] video")].every((v) => v.readyState >= 2)`);

  // The blue field behind the window shows through its corners and its hairline.
  await run(`document.querySelectorAll("#hero > [aria-hidden]").forEach((el) => { el.style.visibility = "hidden"; })`);

  for (const scheme of ["dark", "light"] as const) {
    if ((await run(`document.documentElement.dataset.scheme`)) !== scheme) {
      await run(`[...document.querySelectorAll("button")].find((b) => b.textContent.includes("Switch between light and dark")).click()`);
      await until(`document.documentElement.dataset.scheme === "${scheme}"`);
      await new Promise((resolve) => setTimeout(resolve, 600));
    }
    const clip = await run(`(() => {
      const box = document.querySelector("#hero [data-app-window]").getBoundingClientRect();
      return { x: box.x + scrollX, y: box.y + scrollY, width: box.width, height: box.height, scale: 1 };
    })()`);
    const { data } = await send("Page.captureScreenshot", { format: "webp", quality: Number(values.quality), clip });
    const file = join(values.out, FILES[scheme]);
    const bytes = Buffer.from(data, "base64");
    writeFileSync(file, bytes);
    console.log(`${file}: ${Math.round(clip.width * SCALE)}×${Math.round(clip.height * SCALE)}, ${Math.round(bytes.length / 1024)} KB`);
  }
} finally {
  if (chrome.exitCode === null) {
    const closed = new Promise((resolve) => chrome.once("exit", resolve));
    chrome.kill();
    await closed;
  }
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
}
