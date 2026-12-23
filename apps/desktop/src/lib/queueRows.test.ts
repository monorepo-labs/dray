import { expect, it, vi } from "vitest";

/// The file on this machine, and what each upload carried to the server.
let contents = "before";
const landed = new Map<string, string>();

vi.mock("@/lib/transport", async (original) => ({
  ...(await original<typeof import("@/lib/transport")>()),
  listen: () => Promise.resolve(() => {}),
  invoke: async (_command: string, args: { path: string }) => {
    const copy = `/srv/${landed.size}${args.path}`;
    landed.set(copy, contents);
    return copy;
  },
}));

import { queueRows } from "@/lib/queueRows";
import { forget, upload } from "@/lib/uploads";
import type { Attachment, QueuedMessage } from "@/types/events";

const described = (path: string) => ({ path, name: "notes.txt", size: 6 }) as Attachment;
const queuedWith = (id: string, path: string) => ({ id, attachmentPaths: [path] }) as QueuedMessage;

it("hands back a cancelled prompt's file, not the server's copy of it", async () => {
  const sent = await upload("vps", "/notes.txt", 6);
  forget(["/notes.txt"]);
  // The server's read lands after the send's reply, so no row is drawn yet.
  const [row] = queueRows([], [queuedWith("q1", sent)], [described(sent)], "vps");

  contents = "after";
  const [file] = row.attachments;
  forget([file.path]);
  expect(landed.get(await upload("vps", file.path, file.size))).toBe("after");
});

it("passes a file another client queued through as the server's own copy", async () => {
  const [row] = queueRows([], [queuedWith("q2", "/srv/x/theirs.txt")], [described("/srv/x/theirs.txt")], "vps");
  await expect(upload("vps", row.attachments[0].path, 6)).resolves.toBe("/srv/x/theirs.txt");
});

it("keeps a row already drawn", () => {
  const drawn = { message: queuedWith("q3", "/srv/y/a.txt"), attachments: [described("/a.txt")] };
  expect(queueRows([drawn], [drawn.message], [described("/srv/y/a.txt")], "vps")).toEqual([drawn]);
});
