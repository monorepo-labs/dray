import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  cachedBytes,
  cachedImage,
  clearImageCache,
  forgetImage,
  holdImage,
  imageRevision,
  isDrawn,
  isLiveImage,
  KEPT_FOR_MS,
  markRefused,
  needsRead,
  planImages,
  rankDrawn,
  readImage,
  readLanded,
  rememberImage,
  wantsBytes,
  wasRefused,
  watchImage,
  viewedAround,
  type View,
} from "@/lib/imageCache";
import { clearSizes, noteSize } from "@/lib/pictureSize";

const dataUrl = (bytes: number[]) => `data:image/png;base64,${Buffer.from(bytes).toString("base64")}`;

/// Every picture decodes at 10×10 here: 400 bytes of pixels.
const DECODED = 400;
class FakeImage {
  src = "";
  naturalWidth = 10;
  naturalHeight = 10;
  decode() {
    return Promise.resolve();
  }
}

/// Lets the plan run and the pins' decodes land.
async function settle() {
  for (let i = 0; i < 5; i++) {
    planImages();
    await Promise.resolve();
  }
}

function hold(key: string, view: View, distance = 0) {
  const h = holdImage(key);
  h.see(view, () => distance);
  return h;
}

describe("imageCache", () => {
  let revoked: string[];
  beforeEach(() => {
    clearImageCache();
    clearSizes();
    revoked = [];
    vi.stubGlobal("Image", FakeImage);
    vi.spyOn(URL, "revokeObjectURL").mockImplementation((url) => void revoked.push(url));
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it("remembers a URL the webview loaded, with nothing to recheck", async () => {
    hold("/a.png", "visible");
    await settle();
    rememberImage("/a.png", "asset://localhost/a.png");
    await settle();
    expect(cachedImage("/a.png")).toEqual({ src: "asset://localhost/a.png", recheck: false, decoded: false });
    expect(cachedImage("/b.png")).toBeNull();
  });

  it("reads a file once into a blob, and a recheck of the same bytes swaps nothing", async () => {
    hold("/tmp/shot.png", "visible");
    await settle();
    const src = await readImage("/tmp/shot.png", async () => dataUrl([1, 2, 3]));
    expect(src).toMatch(/^blob:/);
    expect(cachedImage("/tmp/shot.png")).toMatchObject({ src, recheck: true });
    expect(await readImage("/tmp/shot.png", async () => dataUrl([1, 2, 3]))).toBe(src);
    expect(revoked).toEqual([]);
  });

  it("swaps in a rewritten file and revokes the old blob once nothing shows it", async () => {
    const h = hold("/tmp/shot.png", "visible");
    await settle();
    const first = await readImage("/tmp/shot.png", async () => dataUrl([1, 2, 3]));
    const second = await readImage("/tmp/shot.png", async () => dataUrl([4, 5, 6]));
    expect(second).not.toBe(first);
    expect(cachedImage("/tmp/shot.png")?.src).toBe(second);
    // Still mounted, so still drawn from the old URL until it remounts.
    expect(revoked).toEqual([]);
    expect(isLiveImage("/tmp/shot.png", first!)).toBe(true);
    h.release();
    expect(revoked).toEqual([first]);
  });

  it("keeps a picture past its unmount only if it was in view", async () => {
    const shown = hold("/shown.png", "visible");
    const scrolled = hold("/scrolled.png", "near");
    await settle();
    const kept = await readImage("/shown.png", async () => dataUrl([1]));
    const freed = await readImage("/scrolled.png", async () => dataUrl([2]));
    await settle();
    shown.release();
    scrolled.release();
    await settle();
    expect(cachedImage("/shown.png")?.src).toBe(kept);
    expect(cachedImage("/scrolled.png")).toBeNull();
    expect(revoked).toEqual([freed]);
    expect(cachedBytes()).toBe(1 + DECODED);
  });

  it("drops a kept picture two minutes after its chat was left", async () => {
    vi.useFakeTimers();
    const h = hold("/left.png", "visible");
    await settle();
    const src = await readImage("/left.png", async () => dataUrl([1]));
    h.release();
    await settle();
    vi.advanceTimersByTime(KEPT_FOR_MS - 1);
    expect(cachedImage("/left.png")?.src).toBe(src);
    vi.advanceTimersByTime(1);
    await settle();
    expect(cachedImage("/left.png")).toBeNull();
    expect(isDrawn("/left.png")).toBe(false);
    expect(revoked).toEqual([src]);
    expect(cachedBytes()).toBe(0);
  });

  it("keeps a picture whose chat was come back to before it expired", async () => {
    vi.useFakeTimers();
    const first = hold("/back.png", "visible");
    await settle();
    const src = await readImage("/back.png", async () => dataUrl([1]));
    first.release();
    vi.advanceTimersByTime(KEPT_FOR_MS - 1000);
    const again = holdImage("/back.png");
    await settle();
    vi.advanceTimersByTime(KEPT_FOR_MS);
    expect(cachedImage("/back.png")?.src).toBe(src);
    // Left again: the two minutes start over from here.
    again.see("visible");
    again.release();
    vi.advanceTimersByTime(KEPT_FOR_MS - 1);
    expect(cachedImage("/back.png")).not.toBeNull();
    vi.advanceTimersByTime(1);
    expect(cachedImage("/back.png")).toBeNull();
  });

  it("keeps a picture unmounted before anything said whether it was in view", async () => {
    const h = hold("/brief.png", "visible");
    await settle();
    await readImage("/brief.png", async () => dataUrl([1]));
    h.release();
    // A switch: mounted, unmounted before the observer reported, mounted again.
    const brief = holdImage("/brief.png");
    await settle();
    brief.release();
    await settle();
    expect(cachedImage("/brief.png")).not.toBeNull();
    const again = holdImage("/brief.png");
    await settle();
    expect(isDrawn("/brief.png")).toBe(true);
    again.release();
  });

  it("admits nothing new for a copy the observer has not reported", async () => {
    holdImage("/fresh.png");
    await settle();
    expect(isDrawn("/fresh.png")).toBe(false);
  });

  it("keeps a path two pictures show if either unmounts in view", async () => {
    const first = hold("/both.png", "visible");
    const second = hold("/both.png", "far");
    await settle();
    await readImage("/both.png", async () => dataUrl([1]));
    first.release();
    second.release();
    expect(cachedImage("/both.png")).not.toBeNull();
  });

  it("joins reads of one path already running", async () => {
    hold("/x.png", "visible");
    await settle();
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
    hold("/notes.txt", "visible");
    expect(await readImage("/notes.txt", async () => null)).toBeNull();
    expect(cachedImage("/notes.txt")).toBeNull();
  });

  it("forgets a path whose URL stopped loading", async () => {
    hold("/gone.png", "visible");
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

  it("moves a picture's revision on a change made before anything watched it", async () => {
    // A remount: rendered, then held, then planned, all before its subscription exists.
    noteSize("/tmp/b-01.png", 10, 10);
    const rendered = imageRevision("/tmp/b-01.png");
    const h = holdImage("/tmp/b-01.png");
    h.see("visible");
    await settle();
    expect(isDrawn("/tmp/b-01.png")).toBe(true);
    // What `useSyncExternalStore` checks once it subscribes, and re-renders on.
    expect(imageRevision("/tmp/b-01.png")).not.toBe(rendered);
    const seen = imageRevision("/tmp/b-01.png");
    h.see("far");
    await settle();
    expect(imageRevision("/tmp/b-01.png")).not.toBe(seen);
  });

  it("remembers refusals across a launch, so a near picture of known size reads ahead", async () => {
    const stored = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => stored.get(k) ?? null,
      setItem: (k: string, v: string) => void stored.set(k, v),
    });
    clearImageCache();
    markRefused("/home/files/b-14.png");
    // A launch: memory gone, storage kept, the size known, so no probe runs.
    clearImageCache();
    noteSize("/home/files/b-14.png", 10, 10);
    hold("/home/files/b-14.png", "near", 500);
    await settle();
    expect(wasRefused("/home/files/b-14.png")).toBe(true);
    expect(needsRead("/home/files/b-14.png", null)).toBe(true);
  });

  describe("by scroll position", () => {
    it("draws a picture near the view and lets one far off go", async () => {
      noteSize("/near.png", 10, 10);
      const near = hold("/near.png", "near", 500);
      hold("/far.png", "far");
      await settle();
      expect(isDrawn("/near.png")).toBe(true);
      expect(isDrawn("/far.png")).toBe(false);
      rememberImage("/near.png", "asset://localhost/near.png");
      await settle();
      expect(cachedBytes()).toBe(DECODED);
      // Scrolled far: undrawn, the URL kept for when it comes back.
      near.see("far");
      await settle();
      expect(isDrawn("/near.png")).toBe(false);
      expect(cachedImage("/near.png")).toMatchObject({ src: "asset://localhost/near.png", decoded: false });
      expect(cachedBytes()).toBe(0);
    });

    it("frees a read file's blob when its picture goes far, to read again when near", async () => {
      const h = hold("/tmp/far.png", "visible");
      await settle();
      const src = await readImage("/tmp/far.png", async () => dataUrl([1, 2]));
      h.see("far");
      await settle();
      expect(cachedImage("/tmp/far.png")).toBeNull();
      expect(revoked).toEqual([src]);
      expect(isLiveImage("/tmp/far.png", src!)).toBe(false);
      expect(cachedBytes()).toBe(0);
    });

    it("drops a read that lands after its picture went far", async () => {
      const h = hold("/tmp/late.png", "near");
      await settle();
      let land!: (url: string) => void;
      const read = readImage("/tmp/late.png", () => new Promise((r) => (land = r)));
      h.see("far");
      await settle();
      land(dataUrl([9]));
      const src = await read;
      await settle();
      expect(isLiveImage("/tmp/late.png", src!)).toBe(false);
      expect(cachedImage("/tmp/late.png")).toBeNull();
    });

    it("reads again when a picture whose read was dropped while far comes near, and draws it", async () => {
      noteSize("/tmp/back.png", 10, 10);
      const h = hold("/tmp/back.png", "near", 100);
      await settle();
      // The read starts, the picture goes far, the read finishes.
      let land!: (url: string) => void;
      const first = readImage("/tmp/back.png", () => new Promise((r) => (land = r)));
      h.see("far");
      await settle();
      land(dataUrl([1]));
      const dropped = await first;
      await settle();
      // Dropped: the picture keeps no read, so nothing waits on one that is gone.
      expect(readLanded("/tmp/back.png", dropped, null)).toBeNull();
      // The picture comes near again: a read starts, and the picture draws.
      h.see("near", () => 100);
      await settle();
      expect(wantsBytes("/tmp/back.png")).toBe(true);
      const again = await readImage("/tmp/back.png", async () => dataUrl([1]));
      await settle();
      expect(again).not.toBe(dropped);
      expect(readLanded("/tmp/back.png", again, null)).toEqual({ path: "/tmp/back.png", src: again, failed: false });
      expect(isDrawn("/tmp/back.png")).toBe(true);
      expect(cachedImage("/tmp/back.png")?.src).toBe(again);
    });

    it("needs a read once a near picture's path turns out refused, not before", async () => {
      noteSize("/tmp/later.png", 10, 10);
      hold("/tmp/later.png", "near", 100);
      await settle();
      expect(needsRead("/tmp/later.png", null)).toBe(false);
      // The size probe learns the asset protocol refuses it, with nothing else changing.
      markRefused("/tmp/later.png");
      expect(needsRead("/tmp/later.png", null)).toBe(true);
      // A read of its own running, or a far picture, needs none.
      expect(needsRead("/tmp/later.png", { path: "/tmp/later.png", src: null, failed: false })).toBe(false);
      markRefused("/tmp/far.png");
      hold("/tmp/far.png", "far");
      await settle();
      expect(needsRead("/tmp/far.png", null)).toBe(false);
    });

    it("keeps a far picture's blob while its message's viewer is open", async () => {
      const h = hold("/tmp/view.png", "visible");
      await settle();
      const src = await readImage("/tmp/view.png", async () => dataUrl([1]));
      h.see("viewing");
      await settle();
      expect(cachedImage("/tmp/view.png")?.src).toBe(src);
      expect(revoked).toEqual([]);
    });

    it("tells a watcher when its picture is drawn and let go", async () => {
      let calls = 0;
      watchImage("/w.png", () => calls++);
      const h = hold("/w.png", "near");
      await settle();
      expect(calls).toBe(1);
      h.see("far");
      await settle();
      expect(calls).toBe(2);
    });

    it("counts a known size before the picture ever decodes", () => {
      noteSize("/big.png", 2880, 1800);
      expect(rankDrawn([{ key: "/big.png", tier: 2, order: 0, cost: 2880 * 1800 * 4 }], 1)).toEqual(new Set());
    });
  });

  describe("the budget", () => {
    // Every picture here decodes to 400 bytes, so a budget of 800 fits two.
    const BUDGET = 2 * DECODED;
    const shown = async (key: string, view: View, distance = 0) => {
      const h = hold(key, view, distance);
      await settle();
      rememberImage(key, `asset://localhost${key}`);
      await settle();
      return h;
    };

    it("keeps the chat just left over pictures near the view, so a switch back beats pre-decoding", async () => {
      clearImageCache(BUDGET);
      noteSize("/a1.png", 10, 10);
      noteSize("/b1.png", 10, 10);
      noteSize("/b2.png", 10, 10);
      noteSize("/b3.png", 10, 10);
      (await shown("/a1.png", "visible")).release();
      await shown("/b1.png", "visible");
      hold("/b2.png", "near", 100);
      hold("/b3.png", "near", 200);
      await settle();
      expect(isDrawn("/a1.png")).toBe(true);
      expect(isDrawn("/b1.png")).toBe(true);
      expect(isDrawn("/b2.png")).toBe(false);
      expect(isDrawn("/b3.png")).toBe(false);
    });

    it("lets a chat left earlier go before pictures near the view", async () => {
      vi.useFakeTimers();
      clearImageCache(BUDGET);
      for (const key of ["/old.png", "/last.png", "/near.png"]) noteSize(key, 10, 10);
      (await shown("/old.png", "visible")).release();
      vi.advanceTimersByTime(5000);
      (await shown("/last.png", "visible")).release();
      hold("/near.png", "near", 100);
      await settle();
      expect(isDrawn("/last.png")).toBe(true);
      expect(isDrawn("/near.png")).toBe(true);
      expect(isDrawn("/old.png")).toBe(false);
      expect(cachedImage("/old.png")).toBeNull();
    });

    it("lets the farthest near picture go first", async () => {
      clearImageCache(BUDGET);
      for (const key of ["/n1.png", "/n2.png", "/n3.png"]) noteSize(key, 10, 10);
      hold("/n3.png", "near", 3000);
      hold("/n1.png", "near", 100);
      hold("/n2.png", "near", 900);
      await settle();
      expect([...["/n1.png", "/n2.png", "/n3.png"]].map(isDrawn)).toEqual([true, true, false]);
    });

    it("plans again when a drawn picture's size grows, letting the farthest go", async () => {
      clearImageCache(3 * DECODED);
      for (const key of ["/tmp/on.png", "/tmp/n1.png", "/tmp/n2.png"]) noteSize(key, 10, 10);
      await shown("/tmp/on.png", "visible");
      hold("/tmp/n1.png", "near", 100);
      hold("/tmp/n2.png", "near", 200);
      await settle();
      expect(["/tmp/on.png", "/tmp/n1.png", "/tmp/n2.png"].map(isDrawn)).toEqual([true, true, true]);
      // Rewritten wider under the same name: learned on its load, nothing else moves.
      noteSize("/tmp/on.png", 20, 10);
      await settle();
      expect(["/tmp/on.png", "/tmp/n1.png", "/tmp/n2.png"].map(isDrawn)).toEqual([true, true, false]);
      expect(cachedBytes()).toBeLessThanOrEqual(3 * DECODED);
    });

    it("never lets a picture on screen go, even past the budget", async () => {
      clearImageCache(DECODED / 2);
      noteSize("/on1.png", 10, 10);
      noteSize("/on2.png", 10, 10);
      await shown("/on1.png", "visible");
      await shown("/on2.png", "visible");
      expect(isDrawn("/on1.png")).toBe(true);
      expect(isDrawn("/on2.png")).toBe(true);
      expect(cachedBytes()).toBe(2 * DECODED);
    });

    it("holds a picture on screen in one of two visible panes as on screen", async () => {
      clearImageCache(DECODED);
      noteSize("/other.png", 10, 10);
      await shown("/split.png", "visible");
      // The same picture in the second pane, scrolled far there.
      hold("/split.png", "far");
      await shown("/other.png", "visible");
      expect(isDrawn("/split.png")).toBe(true);
      expect(isDrawn("/other.png")).toBe(true);
    });

    it("freezes a hidden pane's pictures, and lets the longest hidden go first", async () => {
      vi.useFakeTimers();
      clearImageCache(BUDGET);
      for (const key of ["/h1.png", "/h2.png", "/on.png"]) noteSize(key, 10, 10);
      const first = await shown("/h1.png", "visible");
      first.see("hidden");
      vi.advanceTimersByTime(5000);
      const second = await shown("/h2.png", "visible");
      second.see("hidden");
      await settle();
      // Hidden is not let go of: showing the pane draws them at once.
      expect(isDrawn("/h1.png")).toBe(true);
      expect(isDrawn("/h2.png")).toBe(true);
      // But it is no claim on the budget against what is on screen.
      await shown("/on.png", "visible");
      expect(isDrawn("/h1.png")).toBe(false);
      expect(isDrawn("/h2.png")).toBe(true);
      expect(cachedImage("/h1.png")?.decoded).toBe(false);
    });
  });

  describe("an open viewer", () => {
    it("keeps the picture it is on and one step either way, wrapping", () => {
      const ids = ["a", "b", "c", "d", "e"];
      expect(viewedAround(ids, 2)).toEqual(new Set(["b", "c", "d"]));
      expect(viewedAround(ids, 0)).toEqual(new Set(["e", "a", "b"]));
      expect(viewedAround(ids, 4)).toEqual(new Set(["d", "e", "a"]));
      expect(viewedAround(["a"], 0)).toEqual(new Set(["a"]));
      expect(viewedAround([], 0)).toEqual(new Set());
    });

    it("reads a far picture of no known size once the viewer steps beside it, and draws it", async () => {
      const ids = ["/tmp/a.png", "/tmp/b.png", "/tmp/c.png", "/tmp/diagram.svg", "/tmp/d.png", "/tmp/e.png"];
      const diagram = ids[3];
      for (const key of ids) if (key !== diagram) noteSize(key, 10, 10);
      markRefused(diagram);
      const holds = ids.map((key, i) => hold(key, i === 0 ? "visible" : "far"));
      const step = async (at: number) => {
        const around = viewedAround(ids, at);
        ids.forEach((key, i) => holds[i].see(i === 0 ? "visible" : around.has(key) ? "viewing" : "far"));
        await settle();
      };

      await step(0);
      expect(needsRead(diagram, null)).toBe(false);

      await step(2);
      expect(needsRead(diagram, null)).toBe(true);
      const src = await readImage(diagram, async () => dataUrl([60, 115, 118, 103]));
      await settle();
      expect(cachedImage(diagram)?.src).toBe(src);
      expect(isDrawn(diagram)).toBe(true);

      await step(3);
      expect(cachedImage(diagram)?.src).toBe(src);
      expect(isDrawn(diagram)).toBe(true);
    });

    it("holds a 60-picture message inside the budget, the current picture and its neighbours' bytes kept", async () => {
      const BLOB = 100;
      clearImageCache(3000);
      const keys = Array.from({ length: 60 }, (_, i) => `/tmp/s${i}.png`);
      for (const key of keys) noteSize(key, 10, 10);
      const holds = keys.map((key, i) => hold(key, i < 2 ? "visible" : "far"));
      // What each `ProofImage` does: read while it wants its bytes.
      const readWanted = async () => {
        for (const [i, key] of keys.entries()) {
          if (wantsBytes(key) && !cachedImage(key)) await readImage(key, async () => dataUrl(Array(BLOB).fill(i)));
        }
        await settle();
      };
      const open = async (at: number) => {
        const around = viewedAround(keys, at);
        keys.forEach((key, i) => holds[i].see(i < 2 ? "visible" : around.has(key) ? "viewing" : "far"));
        await settle();
        await readWanted();
      };

      await open(30);
      expect(cachedBytes()).toBeLessThanOrEqual(3000);
      for (const key of [keys[29], keys[30], keys[31]]) expect(cachedImage(key)?.src).toMatch(/^blob:/);
      expect(keys.filter((key) => cachedImage(key)?.src.startsWith("blob:")).length).toBe(5);

      // A step on: the one left behind goes, the next one ahead reads.
      await open(31);
      expect(cachedBytes()).toBeLessThanOrEqual(3000);
      expect(cachedImage(keys[29])).toBeNull();
      for (const key of [keys[30], keys[31], keys[32]]) expect(cachedImage(key)?.src).toMatch(/^blob:/);

      // A jump down the strip reads the picture it lands on.
      await open(50);
      expect(cachedBytes()).toBeLessThanOrEqual(3000);
      for (const key of [keys[49], keys[50], keys[51]]) expect(cachedImage(key)?.src).toMatch(/^blob:/);
      expect(cachedImage(keys[31])).toBeNull();
    });
  });

  describe("three tiers", () => {
    it("counts drawn pictures at 4 × w × h each, every picture once, on screen or not", async () => {
      noteSize("/on.png", 10, 10);
      noteSize("/off.png", 20, 10);
      hold("/on.png", "visible");
      hold("/on.png", "near", 100);
      hold("/off.png", "near", 300);
      await settle();
      expect(isDrawn("/off.png")).toBe(true);
      expect(cachedBytes()).toBe(DECODED + 2 * DECODED);
    });

    it("keeps a near picture the budget cannot draw warm: its read file's bytes held, nothing drawn", async () => {
      clearImageCache(DECODED);
      for (const key of ["/tmp/on.png", "/tmp/warm.png"]) noteSize(key, 10, 10);
      hold("/tmp/on.png", "visible");
      hold("/tmp/warm.png", "near", 100);
      await settle();
      expect(isDrawn("/tmp/warm.png")).toBe(false);
      expect(wantsBytes("/tmp/warm.png")).toBe(true);
      const src = await readImage("/tmp/warm.png", async () => dataUrl([1, 2, 3]));
      await settle();
      expect(cachedImage("/tmp/warm.png")?.src).toBe(src);
      expect(cachedBytes()).toBe(DECODED + 3);
    });

    it("takes warm bytes off the budget before drawing near pictures", async () => {
      clearImageCache(2 * DECODED);
      for (const key of ["/tmp/a.png", "/tmp/b.png"]) noteSize(key, 10, 10);
      hold("/tmp/a.png", "near", 100);
      hold("/tmp/b.png", "near", 200);
      await settle();
      expect([isDrawn("/tmp/a.png"), isDrawn("/tmp/b.png")]).toEqual([true, true]);
      await readImage("/tmp/a.png", async () => dataUrl([1]));
      await settle();
      expect([isDrawn("/tmp/a.png"), isDrawn("/tmp/b.png")]).toEqual([true, false]);
      expect(wantsBytes("/tmp/b.png")).toBe(true);
    });

    it("counts a kept pin as decoded, and drops it once the page draws the picture again", async () => {
      noteSize("/kept.png", 10, 10);
      const first = hold("/kept.png", "visible");
      await settle();
      rememberImage("/kept.png", "asset://localhost/kept.png");
      first.release();
      await settle();
      expect(cachedImage("/kept.png")?.decoded).toBe(true);
      expect(cachedBytes()).toBe(DECODED);
      // Switched back: drawn from the kept URL, synchronously, until the observer reports.
      const again = holdImage("/kept.png");
      await settle();
      expect(isDrawn("/kept.png")).toBe(true);
      expect(cachedImage("/kept.png")?.decoded).toBe(true);
      again.see("visible");
      await settle();
      expect(cachedImage("/kept.png")?.decoded).toBe(false);
      expect(cachedBytes()).toBe(DECODED);
    });
  });

  it("ranks by tier, then order, and always draws what is on screen", () => {
    const picked = rankDrawn(
      [
        { key: "near-far", tier: 2, order: 900, cost: 5 },
        { key: "near-close", tier: 2, order: 10, cost: 5 },
        { key: "screen", tier: 4, order: 0, cost: 20 },
        { key: "left", tier: 3, order: 0, cost: 5 },
      ],
      30,
    );
    expect(picked).toEqual(new Set(["screen", "left", "near-close"]));
  });
});
