import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  clearSizes,
  dataUrlSize,
  drainSizeProbes,
  headerSize,
  knownSize,
  learnSize,
  noteSize,
  placeholderSrc,
  watchSizes,
} from "@/lib/pictureSize";

const be32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const png = (w: number, h: number) =>
  new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, ...[..."IHDR"].map((c) => c.charCodeAt(0)), ...be32(w), ...be32(h), 8, 6, 0, 0, 0]);

describe("headerSize", () => {
  it("reads a PNG's IHDR", () => {
    expect(headerSize(png(2880, 1800))).toEqual({ w: 2880, h: 1800 });
  });

  it("reads a GIF", () => {
    expect(headerSize(new Uint8Array([...[..."GIF89a"].map((c) => c.charCodeAt(0)), 0x40, 0x01, 0xf0, 0x00]))).toEqual({ w: 320, h: 240 });
  });

  it("reads a JPEG's frame header past the segments before it", () => {
    const app0 = [0xff, 0xe0, 0x00, 0x10, ...new Array(14).fill(0)];
    const sof2 = [0xff, 0xc2, 0x00, 0x11, 0x08, 0x07, 0x08, 0x0b, 0x40, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    expect(headerSize(new Uint8Array([0xff, 0xd8, ...app0, ...sof2]))).toEqual({ w: 2880, h: 1800 });
  });

  it("reads a lossless WebP", () => {
    // 1920×1080: 14 bits of width-1, then 14 of height-1.
    const bits = (1919 & 0x3fff) | ((1079 & 0x3fff) << 14);
    const bytes = [
      ...[..."RIFF"].map((c) => c.charCodeAt(0)), 0, 0, 0, 0,
      ...[..."WEBPVP8L"].map((c) => c.charCodeAt(0)), 0, 0, 0, 0, 0x2f,
      bits & 255, (bits >> 8) & 255, (bits >> 16) & 255, (bits >> 24) & 255, 0, 0, 0, 0, 0,
    ];
    expect(headerSize(new Uint8Array(bytes))).toEqual({ w: 1920, h: 1080 });
  });

  it("answers null for bytes that are no picture, or cut short", () => {
    expect(headerSize(new TextEncoder().encode("hello, this is plainly text"))).toBeNull();
    expect(headerSize(png(2880, 1800).subarray(0, 20))).toBeNull();
  });
});

describe("dataUrlSize", () => {
  it("reads the size out of a base64 data URL", () => {
    const url = `data:image/png;base64,${Buffer.from(png(1179, 2556)).toString("base64")}`;
    expect(dataUrlSize(url)).toEqual({ w: 1179, h: 2556 });
  });

  it("answers null for a data URL that is not base64", () => {
    expect(dataUrlSize("data:image/svg+xml,%3Csvg%3E")).toBeNull();
  });
});

describe("placeholderSrc", () => {
  it("carries the picture's size and nothing to draw", () => {
    const src = placeholderSrc({ w: 2880, h: 1800 });
    expect(decodeURIComponent(src)).toBe("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='2880' height='1800'></svg>");
  });
});

describe("the size map", () => {
  let stored: Record<string, string>;
  beforeEach(() => {
    stored = {};
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => stored[k] ?? null,
      setItem: (k: string, v: string) => void (stored[k] = v),
    });
    vi.useFakeTimers();
    clearSizes();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    clearSizes();
  });

  it("outlives a launch, so a picture is unknown once per install", () => {
    noteSize("/tmp/a.png", 2880, 1800);
    vi.advanceTimersByTime(1000);
    clearSizes();
    expect(knownSize("/tmp/a.png")).toEqual({ w: 2880, h: 1800 });
  });

  it("tells watchers what changed, and ignores sizes no picture has", () => {
    const seen: string[] = [];
    watchSizes((key) => seen.push(key));
    noteSize("/a.png", 10, 20);
    noteSize("/a.png", 10, 20);
    noteSize("/b.png", 0, 20);
    expect(seen).toEqual(["/a.png"]);
    expect(knownSize("/b.png")).toBeNull();
  });

  it("ignores a stored list it cannot read", () => {
    stored["dray.pictureSizes"] = JSON.stringify([["/ok.png", 4, 3], "junk", ["/bad.png", -1, 3]]);
    clearSizes();
    expect(knownSize("/ok.png")).toEqual({ w: 4, h: 3 });
    expect(knownSize("/bad.png")).toBeNull();
  });
});

describe("learnSize", () => {
  beforeEach(() => clearSizes());

  it("learns the nearest unknown picture first, one at a time", async () => {
    const order: string[] = [];
    let running = 0;
    let most = 0;
    const probe = (key: string) => async () => {
      running++;
      most = Math.max(most, running);
      order.push(key);
      await Promise.resolve();
      running--;
      return { w: 4, h: 3 };
    };
    learnSize("/far.png", probe("/far.png"), () => 5000);
    learnSize("/close.png", probe("/close.png"), () => 10);
    learnSize("/mid.png", probe("/mid.png"), () => 900);
    await drainSizeProbes();
    expect(order).toEqual(["/close.png", "/mid.png", "/far.png"]);
    expect(most).toBe(1);
    expect(knownSize("/far.png")).toEqual({ w: 4, h: 3 });
  });

  it("skips a known size, a cancelled probe, and asks a broken file once", async () => {
    noteSize("/known.png", 1, 1);
    let calls = 0;
    const probe = async () => {
      calls++;
      return null;
    };
    learnSize("/known.png", probe);
    const cancel = learnSize("/gone.png", probe);
    cancel();
    learnSize("/broken.png", probe);
    await drainSizeProbes();
    learnSize("/broken.png", probe);
    await drainSizeProbes();
    expect(calls).toBe(1);
  });
});
