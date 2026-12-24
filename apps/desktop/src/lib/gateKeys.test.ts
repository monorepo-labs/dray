import { beforeEach, expect, test, vi } from "vitest";

import { gateKey } from "@/lib/gateKeys";

type Button = { focus: (options?: FocusOptions) => void };
let focused: unknown;
const button = (): Button => ({ focus: () => (focused = undefined) });
const [first, second, last] = [button(), button(), button()];
const all = [first, second, last];
for (const b of all) b.focus = (options) => void (focused = options?.focusVisible && b);
const gate = { contains: (n: unknown) => all.includes(n as Button), querySelectorAll: () => all } as unknown as Element;
const app = {};

const press = (key: string, target: unknown, shiftKey = false, code = key) => {
  const e = { key, code, shiftKey, target, preventDefault: vi.fn(), stopPropagation: vi.fn() };
  gateKey(e as never, gate);
  return e;
};

beforeEach(() => (focused = null));

test("Tab gets into the gate from the app under it, from either end", () => {
  press("Tab", app);
  expect(focused).toBe(first);
  press("Tab", app, true);
  expect(focused).toBe(last);
});

test("Tab goes round the gate and never out into the app", () => {
  press("Tab", first);
  expect(focused).toBe(second);
  press("Tab", last);
  expect(focused).toBe(first);
  press("Tab", first, true);
  expect(focused).toBe(last);
});

test("Shift+Tab goes back where the webview names its key otherwise", () => {
  press("Unidentified", second, true, "Tab");
  expect(focused).toBe(first);
});

test("the gate's own controls keep their keys, and the app gets none", () => {
  const enter = press("Enter", second);
  expect(enter.preventDefault).not.toHaveBeenCalled();
  expect(enter.stopPropagation).toHaveBeenCalled();
  expect(press("Escape", second).stopPropagation).toHaveBeenCalled();
  expect(press("k", app).preventDefault).toHaveBeenCalled();
  expect(focused).toBeNull();
});
