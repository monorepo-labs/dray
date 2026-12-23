import { beforeEach, describe, expect, it, vi } from "vitest";

/// Path → contents and size, standing in for the reader's disk.
const disk = new Map<string, { text: string; size: number }>();
/// What each upload carried, by the path it landed at.
const landed = new Map<string, string>();

vi.mock("@/lib/filePicker", () => ({ pickPaths: () => Promise.resolve([]) }));
vi.mock("@/lib/transport", () => ({
  LOCAL: "local",
  splitPath: (path: string) => ({ server: "local", path }),
  listen: () => Promise.resolve(() => {}),
  invoke: async (command: string, args: { paths: string[]; path: string }) => {
    if (command === "read_attachments") {
      return args.paths.filter((p) => disk.has(p)).map((path) => ({ path, name: path, size: disk.get(path)!.size }));
    }
    const copy = `/srv/${landed.size}${args.path}`;
    landed.set(copy, disk.get(args.path)!.text);
    return copy;
  },
}));

import { addAttachmentPaths, clearAttachments, readAttachments } from "@/hooks/useAttachments";
import { keepUploading, upload } from "@/lib/uploads";

const put = (text: string, size = 5) => disk.set("/notes.txt", { text, size });
const attach = (tray: string | null) => addAttachmentPaths(tray, ["/notes.txt"]);
/// What the agent on `vps` reads for a send made from `tray` now.
const read = async (tray: string | null) => {
  const [file] = readAttachments(tray);
  return landed.get(await upload("vps", file.path, file.size));
};

describe("attaching a file again after an edit", () => {
  beforeEach(() => {
    disk.clear();
    landed.clear();
    for (const tray of [null, "a", "b", "draft:1"]) clearAttachments(tray);
  });

  it("sends the new contents after a draft or session holding it is gone", async () => {
    put("one");
    await attach("draft:1");
    expect(await read("draft:1")).toBe("one");
    clearAttachments("draft:1");
    put("two");
    await attach(null);
    expect(await read(null)).toBe("two");
  });

  it("sends the new contents while another tray still holds the file", async () => {
    put("one");
    await attach("a");
    expect(await read("a")).toBe("one");
    put("two");
    await attach("b");
    expect(await read("b")).toBe("two");
  });

  it("sends the new contents, once, of a file still pinned to the same tray", async () => {
    put("one");
    await attach("a");
    const stop = keepUploading("vps", () => readAttachments("a"));
    expect(await read("a")).toBe("one");
    put("three", 9);
    await expect(attach("a")).resolves.toBe(true);
    expect(await read("a")).toBe("three");
    expect(readAttachments("a").map((a) => a.size)).toEqual([9]);
    expect(landed.size).toBe(2);
    stop();
  });

  it("still counts a pinned file that can no longer be read", async () => {
    put("one");
    await attach("a");
    disk.clear();
    await expect(attach("a")).resolves.toBe(true);
    await expect(attach("b")).resolves.toBe(false);
  });
});
