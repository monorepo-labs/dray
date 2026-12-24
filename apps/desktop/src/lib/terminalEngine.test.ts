import { beforeAll, expect, it, vi } from "vitest";

vi.mock("@xterm/xterm/css/xterm.css", () => ({}));

beforeAll(() => {
  vi.stubGlobal("document", { createElement: () => ({ style: {} }) });
});

/// Every question a CLI asks its terminal on the way in.
const QUESTIONS = "\x1b[c\x1b[>c\x1b[5n\x1b[6n\x1b[?6n\x1b[?2004$p\x1b[4$p\x1bP$qm\x1b\\";

it("counts an emoji as the two cells a shell does", async () => {
  const { createEngine } = await import("@/lib/terminalEngine");
  const engine = createEngine({}, () => {});
  let at = "";
  engine.onData((data) => (at = data));
  await new Promise<void>((done) => engine.write("\u{1F600}\x1b[6n", done));
  expect(at).toBe("\x1b[1;3R");
});

it("answers a running shell's questions, and none in output drawn again", async () => {
  const { createEngine } = await import("@/lib/terminalEngine");
  const engine = createEngine({}, () => {});
  const said: string[] = [];
  engine.onData((data) => said.push(data));

  await new Promise<void>((done) => engine.replay(`$ vim\r\n${QUESTIONS}`, done));
  expect(said).toEqual([]);

  await new Promise<void>((done) => engine.write(QUESTIONS, done));
  expect(said).toHaveLength(8);
});
