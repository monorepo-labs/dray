import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  cachedBytes,
  cachedImage,
  clearImageCache,
  forgetImage,
  holdImage,
  KEPT_FOR_MS,
  markRefused,
  readImage,
  rememberImage,
  wasRefused,
} from "@/lib/imageCache";

const dataUrl = (bytes: number[]) => `data:image/png;base64,${Buffer.from(bytes).toString("base64")}`;

describe("imageCache", () => {
  let revoked: string[];
  beforeEach(() => {
    clearImageCache();
    revoked = [];
    vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => void revoked.push(url));
  });
  afterEach(() => vi.restoreAllMocks());

  it("remembers a URL the webview loaded, with nothing to recheck", () => {
    rememberImage("/a.png", "asset://localhost/a.png");
    expect(cachedImage("/a.png")).toEqual({ src: "asset://localhost/a.png", recheck: false });
    expect(cachedImage("/b.png")).toBeNull();
  });

  it("reads a file once into a blob, and a recheck of the same bytes swaps nothing", async () => {
    const src = await readImage("/tmp/shot.png", async () => dataUrl([1, 2, 3]));
    expect(src).toMatch(/^blob:/);
    expect(cachedImage("/tmp/shot.png")).toEqual({ src, recheck: true });
    expect(await readImage("/tmp/shot.png", async () => dataUrl([1, 2, 3]))).toBe(src);
    expect(revoked).toEqual([]);
  });

  it("swaps in a rewritten file and revokes the old blob once nothing shows it", async () => {
    const release = holdImage("/tmp/shot.png");
    const first = await readImage("/tmp/shot.png", async () => dataUrl([1, 2, 3]));
    const second = await readImage("/tmp/shot.png", async () => dataUrl([4, 5, 6]));
    expect(second).not.toBe(first);
    expect(cachedImage("/tmp/shot.png")?.src).toBe(second);
    // Still mounted, so still drawn from the old URL until it remounts.
    expect(revoked).toEqual([]);
    release(true);
    expect(revoked).toEqual([first]);
  });

  it("keeps a picture past its unmount only if it was in view", async () => {
    const shown = holdImage("/shown.png");
    const scrolled = holdImage("/scrolled.png");
    const kept = await readImage("/shown.png", async () => dataUrl([1]));
    const freed = await readImage("/scrolled.png", async () => dataUrl([2]));
    shown(true);
    scrolled(false);
    expect(cachedImage("/shown.png")?.src).toBe(kept);
    expect(cachedImage("/scrolled.png")).toBeNull();
    expect(revoked).toEqual([freed]);
    expect(cachedBytes()).toBe(1);
  });

  it("drops a kept picture two minutes after its chat was left", async () => {
    vi.useFakeTimers();
    try {
      const release = holdImage("/left.png");
      const src = await readImage("/left.png", async () => dataUrl([1]));
      release(true);
      vi.advanceTimersByTime(KEPT_FOR_MS - 1);
      expect(cachedImage("/left.png")?.src).toBe(src);
      vi.advanceTimersByTime(1);
      expect(cachedImage("/left.png")).toBeNull();
      expect(revoked).toEqual([src]);
      expect(cachedBytes()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps a picture whose chat was come back to before it expired", async () => {
    vi.useFakeTimers();
    try {
      const first = holdImage("/back.png");
      const src = await readImage("/back.png", async () => dataUrl([1]));
      first(true);
      vi.advanceTimersByTime(KEPT_FOR_MS - 1000);
      const again = holdImage("/back.png");
      vi.advanceTimersByTime(KEPT_FOR_MS);
      expect(cachedImage("/back.png")?.src).toBe(src);
      // Left again: the two minutes start over from here.
      again(true);
      vi.advanceTimersByTime(KEPT_FOR_MS - 1);
      expect(cachedImage("/back.png")).not.toBeNull();
      vi.advanceTimersByTime(1);
      expect(cachedImage("/back.png")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps a picture unmounted before anything said whether it was in view", async () => {
    const brief = holdImage("/brief.png");
    await readImage("/brief.png", async () => dataUrl([1]));
    brief(null);
    expect(cachedImage("/brief.png")).not.toBeNull();
  });

  it("keeps a path two pictures show if either unmounts in view", async () => {
    const first = holdImage("/both.png");
    const second = holdImage("/both.png");
    await readImage("/both.png", async () => dataUrl([1]));
    first(true);
    second(false);
    expect(cachedImage("/both.png")).not.toBeNull();
  });

  it("joins reads of one path already running", async () => {
    let calls = 0;
    const read = async () => {
      calls++;
      return dataUrl([7]);
    };
    const [a, b] = await Promise.all([readImage("/x.png", read), readImage("/x.png", read)]);
    expect(a).toBe(b);
    expect(calls).toBe(1);
  });

  it("answers null for a file that is no picture, caching nothing", async () => {
    expect(await readImage("/notes.txt", async () => null)).toBeNull();
    expect(cachedImage("/notes.txt")).toBeNull();
  });

  it("evicts the least recently drawn past the budget, never one on screen", async () => {
    clearImageCache(10);
    const held = holdImage("/a.png");
    const a = await readImage("/a.png", async () => dataUrl([1, 1, 1, 1]));
    const b = await readImage("/b.png", async () => dataUrl([2, 2, 2, 2]));
    const c = await readImage("/c.png", async () => dataUrl([3, 3, 3, 3]));
    // /a.png is oldest but held, so /b.png goes instead.
    expect(cachedImage("/a.png")?.src).toBe(a);
    expect(cachedImage("/b.png")).toBeNull();
    expect(cachedImage("/c.png")?.src).toBe(c);
    expect(revoked).toEqual([b]);
    expect(cachedBytes()).toBe(8);
    // Back under the budget, so a release in view evicts nothing more.
    held(true);
    expect(cachedImage("/a.png")?.src).toBe(a);
  });

  it("forgets a path whose URL stopped loading", () => {
    rememberImage("/gone.png", "asset://localhost/gone.png");
    forgetImage("/gone.png");
    expect(cachedImage("/gone.png")).toBeNull();
    expect(cachedBytes()).toBe(0);
  });

  it("remembers paths the asset protocol refused, capped", () => {
    markRefused("/tmp/first.png");
    expect(wasRefused("/tmp/first.png")).toBe(true);
    for (let i = 0; i < 1000; i++) markRefused(`/tmp/${i}.png`);
    expect(wasRefused("/tmp/first.png")).toBe(false);
    expect(wasRefused("/tmp/999.png")).toBe(true);
  });
});
