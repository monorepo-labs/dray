import { describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  splitPath: (path: string) => {
    const m = /^dray:\/\/([^/]+)(\/.*)$/.exec(path);
    return m ? { server: m[1], path: m[2] } : { server: "local", path };
  },
  invoke: (...args: unknown[]) => invoke(...args),
  listen: () => Promise.resolve(() => {}),
}));

import { forget, keepUploading, MAX_UPLOAD_BYTES, originalOf, upload } from "@/lib/uploads";

describe("upload", () => {
  it("sends a file once, and again only after it failed", async () => {
    invoke.mockReset();
    invoke.mockRejectedValueOnce("connection reset").mockResolvedValueOnce("/srv/a.png");

    await expect(upload("vps", "/a.png", 10)).rejects.toBe("connection reset");
    const retried = upload("vps", "/a.png", 10);
    expect(upload("vps", "/a.png", 10)).toBe(retried);
    await expect(retried).resolves.toBe("/srv/a.png");
    expect(invoke).toHaveBeenCalledTimes(2);
  });

  it("passes a server's own copy through, and never confuses it with a local file", async () => {
    invoke.mockReset();
    invoke.mockResolvedValueOnce("/srv/ctx.txt");

    await expect(upload("vps", "dray://vps/tmp/ctx.txt", 10)).resolves.toBe("/tmp/ctx.txt");
    await expect(upload("box", "dray://vps/tmp/ctx.txt", 10)).rejects.toThrow();
    // The same path on this Mac is still read and sent.
    await expect(upload("vps", "/tmp/ctx.txt", 10)).resolves.toBe("/srv/ctx.txt");
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it("sends a file again once a send has used it", async () => {
    invoke.mockReset();
    invoke.mockResolvedValueOnce("/srv/1/b.txt").mockResolvedValueOnce("/srv/2/b.txt");

    await expect(upload("vps", "/b.txt", 10)).resolves.toBe("/srv/1/b.txt");
    forget(["/b.txt"]);
    await expect(upload("vps", "/b.txt", 10)).resolves.toBe("/srv/2/b.txt");
  });

  it("lets a forgotten transfer's late failure say nothing about its replacement", async () => {
    invoke.mockReset();
    let failFirst!: (e: string) => void;
    invoke
      .mockReturnValueOnce(new Promise((_, reject) => (failFirst = reject)))
      .mockResolvedValueOnce("/srv/c.log");

    const first = upload("vps", "/c.log", 10);
    forget(["/c.log"]);
    const second = upload("vps", "/c.log", 10);
    failFirst("reset");
    await expect(first).rejects.toBe("reset");
    await expect(second).resolves.toBe("/srv/c.log");
    // Still the replacement's upload, not restarted on the old error.
    expect(upload("vps", "/c.log", 10)).toBe(second);
  });

  it("starts a pinned file again when forgotten, and a removed one never", async () => {
    invoke.mockReset();
    invoke.mockResolvedValue("/srv/d.png");

    let pinned = [{ path: "/d.png", size: 10 }];
    const stop = keepUploading("vps", () => pinned);
    await upload("vps", "/d.png", 10);
    forget(["/d.png"]);
    expect(invoke).toHaveBeenCalledTimes(2);

    // Taken off the tray before the tray re-renders: forgotten, and left so.
    pinned = [];
    forget(["/d.png"]);
    expect(invoke).toHaveBeenCalledTimes(2);
    stop();
  });

  it("sends nothing to a server passed before the wait is out", async () => {
    vi.useFakeTimers();
    invoke.mockReset();
    invoke.mockResolvedValue("/srv/e.png");
    const pinned = () => [{ path: "/e.png", size: 10 }];

    const leave = keepUploading("vps", pinned, 1000);
    vi.advanceTimersByTime(900);
    // Another tray's upload wakes every one, and must not cut the wait short.
    forget(["/other.png"]);
    leave();
    const stop = keepUploading("box", pinned, 1000);
    vi.advanceTimersByTime(999);
    expect(invoke).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1);
    expect(invoke.mock.calls.map(([, args]) => args.server)).toEqual(["box"]);
    stop();
    vi.useRealTimers();
  });

  it("refuses a file over the cap during the wait, so its tile says so", () => {
    vi.useFakeTimers();
    invoke.mockReset();
    const stop = keepUploading("vps", () => [{ path: "/huge.mov", size: MAX_UPLOAD_BYTES + 1 }], 1000);
    const refused = upload("vps", "/huge.mov", 10);
    expect(invoke).toHaveBeenCalledTimes(0);
    stop();
    vi.useRealTimers();
    return expect(refused).rejects.toThrow("100MB");
  });

  it("forgets a file on every server it went to", async () => {
    invoke.mockReset();
    invoke.mockResolvedValue("/srv/f.txt");
    await Promise.all([upload("vps", "/f.txt", 10), upload("box", "/f.txt", 10)]);
    forget(["/f.txt"]);
    await Promise.all([upload("vps", "/f.txt", 10), upload("box", "/f.txt", 10)]);
    expect(invoke).toHaveBeenCalledTimes(4);
  });

  it("names the file a server's copy came from, after a send forgot the upload", async () => {
    invoke.mockReset();
    invoke.mockResolvedValue("/srv/9/g.txt");
    await upload("vps", "/g.txt", 10);
    forget(["/g.txt"]);
    expect(originalOf("vps", "/srv/9/g.txt")).toBe("/g.txt");
    expect(originalOf("box", "/srv/9/g.txt")).toBeUndefined();
  });

  it("refuses a file over the cap without sending it", async () => {
    invoke.mockReset();
    await expect(upload("vps", "/big.mov", MAX_UPLOAD_BYTES + 1)).rejects.toThrow("100MB");
    expect(invoke).not.toHaveBeenCalled();
  });
});
